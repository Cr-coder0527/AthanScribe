//! Serializable domain models shared by the transcription pipeline.

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{CoreError, Result};

/// Current wall-clock time in milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Generate a new random UUID string used as a record identifier.
pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Lifecycle of a transcription job (probe → transcode → transcribe → merge).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    /// Created, nothing has run yet.
    Queued,
    /// Probing and transcoding the source audio.
    Preprocessing,
    /// Transcribing audio chunks.
    Transcribing,
    /// Merging chunk transcripts.
    Merging,
    /// Finished successfully.
    Completed,
    /// Stopped because of an error.
    Failed,
    /// Stopped on request.
    Cancelled,
}

impl JobStatus {
    /// Stable string used in the database and over IPC.
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Preprocessing => "preprocessing",
            JobStatus::Transcribing => "transcribing",
            JobStatus::Merging => "merging",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }

    /// Whether this is a terminal status.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
        )
    }
}

impl fmt::Display for JobStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for JobStatus {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "queued" => Ok(JobStatus::Queued),
            "preprocessing" => Ok(JobStatus::Preprocessing),
            "transcribing" => Ok(JobStatus::Transcribing),
            "merging" => Ok(JobStatus::Merging),
            "completed" => Ok(JobStatus::Completed),
            "failed" => Ok(JobStatus::Failed),
            "cancelled" => Ok(JobStatus::Cancelled),
            other => Err(CoreError::InvalidConfig(format!(
                "unknown job status `{other}`"
            ))),
        }
    }
}

/// Lifecycle of one transcription run (one model applied to one job).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// Created, not started.
    Pending,
    /// Currently transcribing.
    Running,
    /// Finished successfully.
    Completed,
    /// Stopped because of an error.
    Failed,
    /// Stopped on request.
    Cancelled,
}

impl RunStatus {
    /// Stable string used in the database.
    pub fn as_str(&self) -> &'static str {
        match self {
            RunStatus::Pending => "pending",
            RunStatus::Running => "running",
            RunStatus::Completed => "completed",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
        }
    }
}

impl fmt::Display for RunStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RunStatus {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "pending" => Ok(RunStatus::Pending),
            "running" => Ok(RunStatus::Running),
            "completed" => Ok(RunStatus::Completed),
            "failed" => Ok(RunStatus::Failed),
            "cancelled" => Ok(RunStatus::Cancelled),
            other => Err(CoreError::InvalidConfig(format!(
                "unknown run status `{other}`"
            ))),
        }
    }
}

/// A transcription job: one source audio file and its overall lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptionJob {
    pub id: String,
    pub source_path: String,
    pub status: JobStatus,
    pub duration_ms: Option<i64>,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl TranscriptionJob {
    /// Build a fresh queued job for `source_path`.
    pub fn new(source_path: impl Into<String>) -> Self {
        let now = now_ms();
        Self {
            id: new_id(),
            source_path: source_path.into(),
            status: JobStatus::Queued,
            duration_ms: None,
            error: None,
            created_at: now,
            updated_at: now,
        }
    }
}

/// One transcription run of a job with a specific model.
///
/// A job can have several runs so outputs of different Burmese models can be
/// compared side by side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptionRun {
    pub id: String,
    pub job_id: String,
    pub model_id: Option<String>,
    pub status: RunStatus,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl TranscriptionRun {
    /// Build a fresh pending run for `job_id`, optionally tied to a model.
    pub fn new(job_id: impl Into<String>, model_id: Option<String>) -> Self {
        let now = now_ms();
        Self {
            id: new_id(),
            job_id: job_id.into(),
            model_id,
            status: RunStatus::Pending,
            error: None,
            created_at: now,
            updated_at: now,
        }
    }
}

/// A slice of the normalized source audio, identified by wall-clock offsets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioChunk {
    pub id: i64,
    pub job_id: String,
    pub chunk_index: u32,
    pub start_ms: i64,
    pub end_ms: i64,
    pub audio_path: Option<String>,
}

impl AudioChunk {
    /// Duration of this chunk in milliseconds.
    pub fn duration_ms(&self) -> i64 {
        self.end_ms - self.start_ms
    }
}

/// A transcript segment produced from one audio chunk in one run.
///
/// `raw_text` is the untouched model output; `edited_text` holds user
/// corrections and never overwrites `raw_text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub id: i64,
    pub run_id: String,
    pub chunk_id: Option<i64>,
    pub chunk_index: u32,
    pub start_ms: i64,
    pub end_ms: i64,
    pub raw_text: String,
    pub edited_text: Option<String>,
    pub speaker: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl TranscriptSegment {
    /// Text to display: the edited version when present, otherwise the raw one.
    pub fn display_text(&self) -> &str {
        self.edited_text.as_deref().unwrap_or(&self.raw_text)
    }
}

/// Runtime backend used to execute a speech-recognition model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelBackend {
    /// Quantized GGUF model executed by a local runner.
    Gguf,
    /// ONNX model executed by a local runner.
    Onnx,
    /// External Python sidecar process (for example SeamlessM4T).
    PythonSidecar,
}

impl ModelBackend {
    /// Stable string used in the database and JSON payloads.
    pub fn as_str(&self) -> &'static str {
        match self {
            ModelBackend::Gguf => "gguf",
            ModelBackend::Onnx => "onnx",
            ModelBackend::PythonSidecar => "python_sidecar",
        }
    }
}

impl fmt::Display for ModelBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ModelBackend {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gguf" => Ok(ModelBackend::Gguf),
            "onnx" => Ok(ModelBackend::Onnx),
            "python_sidecar" | "python-sidecar" => Ok(ModelBackend::PythonSidecar),
            other => Err(CoreError::InvalidConfig(format!(
                "unknown model backend `{other}`"
            ))),
        }
    }
}

/// Metadata describing a local speech-recognition model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelMetadata {
    pub id: String,
    pub name: String,
    pub language: String,
    pub version: Option<String>,
    /// Local path of the installed model file, when downloaded.
    pub path: Option<String>,
    pub description: Option<String>,
    /// Execution backend (GGUF / ONNX / Python sidecar).
    pub backend: Option<ModelBackend>,
    /// License of the model weights.
    pub license: Option<String>,
    /// Approximate download size in bytes.
    pub size_bytes: Option<u64>,
    /// Expected or verified SHA-256 of the model file.
    pub sha256: Option<String>,
    /// Whether the model is downloaded and ready on disk.
    pub installed: bool,
    pub created_at: i64,
}

impl ModelMetadata {
    /// Build model metadata with a generated id for the given language.
    pub fn new(name: impl Into<String>, language: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            language: language.into(),
            version: None,
            path: None,
            description: None,
            backend: None,
            license: None,
            size_bytes: None,
            sha256: None,
            installed: false,
            created_at: now_ms(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_status_round_trips_through_strings() {
        let statuses = [
            JobStatus::Queued,
            JobStatus::Preprocessing,
            JobStatus::Transcribing,
            JobStatus::Merging,
            JobStatus::Completed,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ];
        for status in statuses {
            assert_eq!(status.as_str().parse::<JobStatus>().ok(), Some(status));
        }
    }

    #[test]
    fn run_status_round_trips_through_strings() {
        let statuses = [
            RunStatus::Pending,
            RunStatus::Running,
            RunStatus::Completed,
            RunStatus::Failed,
            RunStatus::Cancelled,
        ];
        for status in statuses {
            assert_eq!(status.as_str().parse::<RunStatus>().ok(), Some(status));
        }
    }

    #[test]
    fn statuses_serialize_as_snake_case() {
        let json = serde_json::to_string(&JobStatus::Preprocessing).expect("serialize");
        assert_eq!(json, "\"preprocessing\"");
        let parsed: JobStatus = serde_json::from_str("\"preprocessing\"").expect("deserialize");
        assert_eq!(parsed, JobStatus::Preprocessing);
    }

    #[test]
    fn display_text_prefers_edited_text() {
        let mut segment = TranscriptSegment {
            id: 1,
            run_id: "run".to_string(),
            chunk_id: None,
            chunk_index: 0,
            start_ms: 0,
            end_ms: 1000,
            raw_text: "raw".to_string(),
            edited_text: None,
            speaker: None,
            created_at: 0,
            updated_at: 0,
        };
        assert_eq!(segment.display_text(), "raw");
        segment.edited_text = Some("fixed".to_string());
        assert_eq!(segment.display_text(), "fixed");
        assert_eq!(segment.raw_text, "raw");
    }
}
