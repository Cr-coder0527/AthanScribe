use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use athanscribe_core::{CancelToken, CoreError, Database, SIDECAR_SCRIPT, register_catalog};

type CancelMap = Arc<Mutex<HashMap<String, CancelToken>>>;

/// Shared application state managed by Tauri.
pub struct AppState {
    /// Primary database connection used by synchronous IPC commands.
    pub db: Mutex<Database>,
    /// Path of the SQLite file, reopened by background pipeline/download tasks.
    pub db_path: PathBuf,
    /// Directory where downloaded model files are stored.
    pub models_dir: PathBuf,
    /// Directory for per-job preprocessing work (normalized WAV + chunks).
    pub jobs_dir: PathBuf,
    /// Bundled Python sidecar script written into app data on startup.
    pub sidecar_script: PathBuf,
    /// Cancel tokens for running pipeline jobs, keyed by job id.
    pub job_cancels: CancelMap,
    /// Cancel tokens for running model downloads, keyed by model id.
    pub download_cancels: CancelMap,
}

impl AppState {
    /// Open the SQLite database (creating it if needed), register the curated
    /// model catalog and prepare the data directories.
    pub fn initialize(app_data_dir: PathBuf) -> Result<Self, CoreError> {
        std::fs::create_dir_all(&app_data_dir)?;
        let db_path = app_data_dir.join("athanscribe.db");
        let db = Database::open(&db_path)?;
        register_catalog(&db)?;

        let models_dir = app_data_dir.join("models");
        let jobs_dir = app_data_dir.join("jobs");
        std::fs::create_dir_all(&models_dir)?;
        std::fs::create_dir_all(&jobs_dir)?;

        // Ship the reference sidecar script with the app data directory so
        // installed models can run through python3 without extra setup.
        let sidecar_dir = app_data_dir.join("sidecar");
        std::fs::create_dir_all(&sidecar_dir)?;
        let sidecar_script = sidecar_dir.join("athanscribe_sidecar.py");
        std::fs::write(&sidecar_script, SIDECAR_SCRIPT)?;

        Ok(Self {
            db: Mutex::new(db),
            db_path,
            models_dir,
            jobs_dir,
            sidecar_script,
            job_cancels: Arc::new(Mutex::new(HashMap::new())),
            download_cancels: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Run a synchronous database operation, mapping lock and core errors to
    /// IPC-friendly strings.
    pub fn db_op<T>(
        &self,
        op: impl FnOnce(&Database) -> Result<T, CoreError>,
    ) -> Result<T, String> {
        let guard = self
            .db
            .lock()
            .map_err(|_| "database lock poisoned".to_string())?;
        op(&guard).map_err(|err| err.to_string())
    }

    /// Register a cancel token for a running job.
    pub fn register_job_cancel(&self, job_id: &str) -> CancelToken {
        let token = CancelToken::new();
        if let Ok(mut map) = self.job_cancels.lock() {
            map.insert(job_id.to_string(), token.clone());
        }
        token
    }

    /// Cancel a running job by id; returns whether a job was active.
    pub fn cancel_job(&self, job_id: &str) -> Result<bool, String> {
        let map = self
            .job_cancels
            .lock()
            .map_err(|_| "cancel map lock poisoned".to_string())?;
        Ok(match map.get(job_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        })
    }

    /// Register a cancel token for a running model download.
    pub fn register_download_cancel(&self, model_id: &str) -> CancelToken {
        let token = CancelToken::new();
        if let Ok(mut map) = self.download_cancels.lock() {
            map.insert(model_id.to_string(), token.clone());
        }
        token
    }

    /// Cancel a running model download by id; returns whether one was active.
    pub fn cancel_download(&self, model_id: &str) -> Result<bool, String> {
        let map = self
            .download_cancels
            .lock()
            .map_err(|_| "download cancel map lock poisoned".to_string())?;
        Ok(match map.get(model_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        })
    }
}
