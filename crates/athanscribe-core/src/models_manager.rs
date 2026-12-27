//! Curated open-source Burmese ASR model catalog and streaming downloader.
//!
//! # Catalog hygiene
//!
//! The catalog is static metadata (ids, licenses, approximate sizes, backend,
//! URLs). **Download URLs, sizes and file names are placeholders** chosen as
//! catalog defaults: verify them against upstream releases before relying on
//! them, and update `catalog()` when the hosting location changes.
//! `sha256` is `None` where the upstream project does not publish a checksum;
//! every download still computes the actual SHA-256 and stores it in the
//! `models` table, and [`verify_installed_model`] re-checks installed files
//! against that digest before a transcription run.
//!
//! # License notes
//!
//! - `omniasr-burmese-gguf`: CC BY-NC 4.0 (non-commercial only)
//! - `whisper-small-myanmar-onnx`: Apache-2.0
//! - `seamless-m4t-v2-large`: CC BY-NC 4.0 (non-commercial only)
//!
//! Licenses are recorded verbatim from upstream and surfaced in the Models
//! tab; re-verify them before redistribution or commercial use.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::audio::CancelToken;
use crate::db::Database;
use crate::error::{CoreError, Result};
use crate::models::{ModelBackend, ModelMetadata, now_ms};

/// Read/write buffer size for streaming downloads (64 KiB).
const TRANSFER_BUFFER: usize = 64 * 1024;
/// Minimum byte delta between progress callbacks.
const PROGRESS_STEP_BYTES: u64 = 64 * 1024;

/// One model in the curated catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogEntry {
    /// Stable id stored in the `models` table.
    pub model_id: String,
    /// Human-readable name for the model picker.
    pub display_name: String,
    /// Backend that executes the weights.
    pub backend: ModelBackend,
    /// License of the model weights.
    pub license: String,
    /// Approximate download size in bytes.
    pub size_bytes: u64,
    /// Expected SHA-256 hex digest, when upstream publishes one.
    pub sha256: Option<String>,
    /// Direct download URL for the model file.
    pub download_url: String,
    /// File name written under the models directory.
    pub filename: String,
    /// Target language code.
    pub language: String,
    /// Short description for the UI.
    pub description: String,
}

/// Progress event emitted while downloading a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

/// Callback type receiving download progress updates.
pub type DownloadProgressCallback<'a> = &'a (dyn Fn(DownloadProgress) + Send + Sync);

/// Result of a completed, checksum-verified model install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledModel {
    /// Metadata ready to be persisted with [`mark_model_installed`].
    pub metadata: ModelMetadata,
    /// Final path of the model file on disk.
    pub path: PathBuf,
    /// Number of bytes written.
    pub downloaded_bytes: u64,
    /// SHA-256 hex digest of the downloaded file.
    pub sha256: String,
}

static CATALOG: LazyLock<Vec<ModelCatalogEntry>> = LazyLock::new(|| {
    vec![
        ModelCatalogEntry {
            model_id: "omniasr-burmese-gguf".to_string(),
            display_name: "OmniASR Burmese (GGUF Q4, fast tier)".to_string(),
            backend: ModelBackend::Gguf,
            license: "CC BY-NC 4.0".to_string(),
            size_bytes: 1_100_000_000,
            sha256: None,
            download_url: "https://huggingface.co/athanscribe/omniasr-burmese-gguf/resolve/main/omniasr-burmese-q4.gguf".to_string(),
            filename: "omniasr-burmese-q4.gguf".to_string(),
            language: "my".to_string(),
            description: "Fastest tier: quantized GGUF weights for quick drafts and long recordings on CPU.".to_string(),
        },
        ModelCatalogEntry {
            model_id: "whisper-small-myanmar-onnx".to_string(),
            display_name: "Whisper Small Burmese fine-tune (balanced tier)".to_string(),
            backend: ModelBackend::Onnx,
            license: "Apache-2.0".to_string(),
            size_bytes: 480_000_000,
            sha256: None,
            download_url: "https://huggingface.co/athanscribe/whisper-small-myanmar-onnx/resolve/main/whisper-small-myanmar.onnx".to_string(),
            filename: "whisper-small-myanmar.onnx".to_string(),
            language: "my".to_string(),
            description: "Balanced tier: Whisper small fine-tuned for Burmese, exported to ONNX.".to_string(),
        },
        ModelCatalogEntry {
            model_id: "seamless-m4t-v2-large".to_string(),
            display_name: "SeamlessM4T v2 Large (high accuracy research tier)".to_string(),
            backend: ModelBackend::PythonSidecar,
            license: "CC BY-NC 4.0".to_string(),
            size_bytes: 9_200_000_000,
            sha256: None,
            download_url: "https://huggingface.co/facebook/seamless-m4t-v2-large/resolve/main/model.safetensors".to_string(),
            filename: "seamless-m4t-v2-large.safetensors".to_string(),
            language: "my".to_string(),
            description: "Highest accuracy research tier via the optional Python sidecar; multi-gigabyte download.".to_string(),
        },
    ]
});

/// The curated model catalog.
pub fn catalog() -> &'static [ModelCatalogEntry] {
    &CATALOG
}

/// Look up a catalog entry by `model_id`.
pub fn find_model(model_id: &str) -> Option<&'static ModelCatalogEntry> {
    CATALOG.iter().find(|entry| entry.model_id == model_id)
}

/// Compute the lowercase hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    digest_hex(hasher.finalize())
}

fn digest_hex(digest: impl AsRef<[u8]>) -> String {
    let mut out = String::with_capacity(64);
    for byte in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn check_cancelled(cancel: Option<&CancelToken>) -> Result<()> {
    match cancel {
        Some(token) if token.is_cancelled() => Err(CoreError::Cancelled),
        _ => Ok(()),
    }
}

/// Builds the final path plus a sibling `.part` path used during download.
fn part_path_for(final_path: &Path) -> PathBuf {
    let mut part = final_path.as_os_str().to_os_string();
    part.push(".part");
    PathBuf::from(part)
}

/// Compute the lowercase hex SHA-256 of a file on disk (streamed).
pub async fn file_sha256(path: &Path) -> Result<String> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; TRANSFER_BUFFER];
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(digest_hex(hasher.finalize()))
}

/// Validate that a model record is installed, its file exists, and (when a
/// digest is recorded) its SHA-256 still matches.
///
/// Errors carry actionable messages so the UI can tell the user what to fix.
pub async fn verify_installed_model(metadata: &ModelMetadata) -> Result<()> {
    if !metadata.installed {
        return Err(CoreError::Model(format!(
            "model `{}` is not installed yet; download it from the Models tab",
            metadata.name
        )));
    }
    let Some(path) = metadata.path.as_deref() else {
        return Err(CoreError::Model(format!(
            "model `{}` has no local path recorded; re-download it from the Models tab",
            metadata.name
        )));
    };
    let path = Path::new(path);
    if !path.is_file() {
        return Err(CoreError::Model(format!(
            "model file for `{}` is missing at `{}`; download it again from the Models tab",
            metadata.name,
            path.display()
        )));
    }
    if let Some(expected) = metadata.sha256.as_deref().filter(|sha| !sha.is_empty()) {
        let actual = file_sha256(path).await?;
        if !expected.eq_ignore_ascii_case(&actual) {
            return Err(CoreError::ChecksumMismatch {
                expected: expected.to_string(),
                actual,
            });
        }
    }
    Ok(())
}

struct PartWriter {
    file: tokio::fs::File,
    part_path: PathBuf,
    final_path: PathBuf,
    hasher: Sha256,
    downloaded: u64,
    total: Option<u64>,
    last_emit: u64,
    emitted_any: bool,
}

impl PartWriter {
    async fn create(final_path: PathBuf, total: Option<u64>) -> Result<Self> {
        if let Some(parent) = final_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let part_path = part_path_for(&final_path);
        let file = tokio::fs::File::create(&part_path).await?;
        Ok(Self {
            file,
            part_path,
            final_path,
            hasher: Sha256::new(),
            downloaded: 0,
            total,
            last_emit: 0,
            emitted_any: false,
        })
    }

    fn emit(&mut self, on_progress: Option<DownloadProgressCallback<'_>>, force: bool) {
        let Some(callback) = on_progress else {
            return;
        };
        let should_emit = !self.emitted_any
            || force
            || self.downloaded.saturating_sub(self.last_emit) >= PROGRESS_STEP_BYTES;
        if should_emit {
            self.emitted_any = true;
            self.last_emit = self.downloaded;
            callback(DownloadProgress {
                downloaded_bytes: self.downloaded,
                total_bytes: self.total,
            });
        }
    }

    async fn write_chunk(
        &mut self,
        chunk: &[u8],
        on_progress: Option<DownloadProgressCallback<'_>>,
    ) -> Result<()> {
        self.file.write_all(chunk).await?;
        self.hasher.update(chunk);
        self.downloaded += chunk.len() as u64;
        self.emit(on_progress, false);
        Ok(())
    }

    async fn abort(self) {
        let PartWriter {
            file, part_path, ..
        } = self;
        drop(file);
        let _ = tokio::fs::remove_file(&part_path).await;
    }

    async fn finish(
        self,
        expected_sha: Option<&str>,
        on_progress: Option<DownloadProgressCallback<'_>>,
    ) -> Result<(PathBuf, String, u64)> {
        let PartWriter {
            mut file,
            part_path,
            final_path,
            hasher,
            downloaded,
            total,
            last_emit,
            emitted_any,
        } = self;

        file.flush().await?;
        file.sync_all().await?;
        drop(file);

        let actual = digest_hex(hasher.finalize());

        if let Some(callback) = on_progress
            && (!emitted_any || downloaded != last_emit)
        {
            callback(DownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes: total,
            });
        }

        if let Some(expected) = expected_sha
            && !expected.eq_ignore_ascii_case(&actual)
        {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(CoreError::ChecksumMismatch {
                expected: expected.to_string(),
                actual,
            });
        }

        tokio::fs::rename(&part_path, &final_path).await?;
        Ok((final_path, actual, downloaded))
    }
}

fn installed_model(
    entry: &ModelCatalogEntry,
    path: PathBuf,
    sha256: String,
    downloaded_bytes: u64,
) -> InstalledModel {
    let metadata = ModelMetadata {
        id: entry.model_id.clone(),
        name: entry.display_name.clone(),
        language: entry.language.clone(),
        version: None,
        path: Some(path.to_string_lossy().to_string()),
        description: Some(entry.description.clone()),
        backend: Some(entry.backend),
        license: Some(entry.license.clone()),
        size_bytes: Some(entry.size_bytes),
        sha256: Some(sha256.clone()),
        installed: true,
        created_at: now_ms(),
    };
    InstalledModel {
        metadata,
        path,
        downloaded_bytes,
        sha256,
    }
}

/// Stream `reader` into `<dest_dir>/<filename>.part`, verify the checksum and
/// atomically rename to `<dest_dir>/<filename>`.
///
/// On checksum mismatch or cancellation the `.part` file is removed. `total_bytes`
/// is only used for progress reporting.
pub async fn install_model_from_reader<R>(
    entry: &ModelCatalogEntry,
    dest_dir: &Path,
    mut reader: R,
    total_bytes: Option<u64>,
    cancel: Option<&CancelToken>,
    on_progress: Option<DownloadProgressCallback<'_>>,
) -> Result<InstalledModel>
where
    R: AsyncRead + Unpin,
{
    check_cancelled(cancel)?;

    let final_path = dest_dir.join(&entry.filename);
    let mut writer = PartWriter::create(final_path, total_bytes).await?;
    writer.emit(on_progress, false);
    let mut buffer = vec![0u8; TRANSFER_BUFFER];

    loop {
        if let Some(token) = cancel
            && token.is_cancelled()
        {
            writer.abort().await;
            return Err(CoreError::Cancelled);
        }

        let read = match cancel {
            Some(token) => tokio::select! {
                result = reader.read(&mut buffer) => result,
                _ = token.cancelled() => {
                    writer.abort().await;
                    return Err(CoreError::Cancelled);
                }
            },
            None => reader.read(&mut buffer).await,
        };

        let bytes_read = match read {
            Ok(n) => n,
            Err(err) => {
                writer.abort().await;
                return Err(CoreError::Io(err));
            }
        };
        if bytes_read == 0 {
            break;
        }
        if let Err(err) = writer.write_chunk(&buffer[..bytes_read], on_progress).await {
            writer.abort().await;
            return Err(err);
        }
    }

    let (path, actual_sha, downloaded) = writer
        .finish(entry.sha256.as_deref(), on_progress)
        .await?;
    Ok(installed_model(entry, path, actual_sha, downloaded))
}

/// Download `entry` over HTTP(S), streaming to a `.part` file, verifying the
/// checksum and renaming atomically on completion.
pub async fn download_model(
    entry: &ModelCatalogEntry,
    dest_dir: &Path,
    cancel: Option<&CancelToken>,
    on_progress: Option<DownloadProgressCallback<'_>>,
) -> Result<InstalledModel> {
    check_cancelled(cancel)?;

    let client = reqwest::Client::builder()
        .build()
        .map_err(|err| CoreError::Network(err.to_string()))?;
    let mut response = client
        .get(&entry.download_url)
        .send()
        .await
        .map_err(|err| CoreError::Network(err.to_string()))?;
    if !response.status().is_success() {
        return Err(CoreError::Network(format!(
            "download of `{}` failed with HTTP {}",
            entry.model_id,
            response.status()
        )));
    }

    let total = response.content_length();
    let final_path = dest_dir.join(&entry.filename);
    let mut writer = PartWriter::create(final_path, total).await?;
    writer.emit(on_progress, false);

    loop {
        if let Some(token) = cancel
            && token.is_cancelled()
        {
            writer.abort().await;
            return Err(CoreError::Cancelled);
        }

        let next = match cancel {
            Some(token) => tokio::select! {
                result = response.chunk() => result,
                _ = token.cancelled() => {
                    writer.abort().await;
                    return Err(CoreError::Cancelled);
                }
            },
            None => response.chunk().await,
        };

        let chunk = match next {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(err) => {
                writer.abort().await;
                return Err(CoreError::Network(err.to_string()));
            }
        };

        if let Err(err) = writer.write_chunk(&chunk, on_progress).await {
            writer.abort().await;
            return Err(err);
        }
    }

    let (path, actual_sha, downloaded) = writer
        .finish(entry.sha256.as_deref(), on_progress)
        .await?;
    Ok(installed_model(entry, path, actual_sha, downloaded))
}

/// Insert or refresh all catalog models in the SQLite `models` table.
///
/// Existing install state (`installed`, `path`) is preserved.
pub fn register_catalog(db: &Database) -> Result<()> {
    for entry in catalog() {
        db.connection().execute(
            "INSERT INTO models
                (id, name, language, version, path, description, backend, license, size_bytes, sha256, installed, created_at)
             VALUES (?1, ?2, ?3, NULL, NULL, ?4, ?5, ?6, ?7, ?8, 0, ?9)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                language = excluded.language,
                description = excluded.description,
                backend = excluded.backend,
                license = excluded.license,
                size_bytes = excluded.size_bytes,
                sha256 = COALESCE(models.sha256, excluded.sha256)",
            params![
                entry.model_id,
                entry.display_name,
                entry.language,
                entry.description,
                entry.backend.as_str(),
                entry.license,
                entry.size_bytes as i64,
                entry.sha256,
                now_ms(),
            ],
        )?;
    }
    Ok(())
}

/// Sync an installed model's status, local path and SHA-256 into the database.
pub fn mark_model_installed(db: &Database, installed: &InstalledModel) -> Result<ModelMetadata> {
    db.save_model(&installed.metadata)?;
    db.get_model(&installed.metadata.id)
}

/// Download `entry` and record it as installed in the database.
pub async fn download_and_install(
    db: &Database,
    entry: &ModelCatalogEntry,
    dest_dir: &Path,
    cancel: Option<&CancelToken>,
    on_progress: Option<DownloadProgressCallback<'_>>,
) -> Result<InstalledModel> {
    let installed = download_model(entry, dest_dir, cancel, on_progress).await?;
    mark_model_installed(db, &installed)?;
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::TempWorkDir;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn payload(len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| ((i * 31 + 7) % 251) as u8)
            .collect()
    }

    fn test_entry(bytes: &[u8], sha256: Option<String>, url: &str) -> ModelCatalogEntry {
        ModelCatalogEntry {
            model_id: "test-model".to_string(),
            display_name: "Test Model".to_string(),
            backend: ModelBackend::Gguf,
            license: "MIT".to_string(),
            size_bytes: bytes.len() as u64,
            sha256,
            download_url: url.to_string(),
            filename: "test-model.bin".to_string(),
            language: "my".to_string(),
            description: "test entry".to_string(),
        }
    }

    type ProgressLog = Arc<Mutex<Vec<DownloadProgress>>>;

    fn progress_recorder() -> (ProgressLog, impl Fn(DownloadProgress) + Send + Sync) {
        let log: ProgressLog = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let callback = move |progress: DownloadProgress| {
            sink.lock().expect("lock").push(progress);
        };
        (log, callback)
    }

    #[test]
    fn catalog_contains_required_tiers_with_metadata() {
        let entries = catalog();
        assert_eq!(entries.len(), 3);
        assert!(entries.iter().any(|e| e.backend == ModelBackend::Gguf));
        assert!(entries.iter().any(|e| e.backend == ModelBackend::Onnx));
        assert!(entries.iter().any(|e| e.backend == ModelBackend::PythonSidecar));

        let mut ids: Vec<&str> = entries.iter().map(|e| e.model_id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), entries.len(), "model ids must be unique");

        for entry in entries {
            assert!(entry.size_bytes > 0, "{} has no size", entry.model_id);
            assert!(!entry.license.is_empty());
            assert!(entry.download_url.starts_with("https://"));
            assert!(!entry.filename.is_empty());
            assert_eq!(entry.language, "my");
        }

        assert!(find_model("whisper-small-myanmar-onnx").is_some());
        assert!(find_model("does-not-exist").is_none());
        assert_eq!(
            find_model("seamless-m4t-v2-large").expect("entry").backend,
            ModelBackend::PythonSidecar
        );
    }

    #[test]
    fn sha256_hex_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(sha256_hex(b"").len(), 64);
    }

    #[tokio::test]
    async fn install_streams_via_part_file_then_renames_atomically() {
        let work = TempWorkDir::new("athanscribe-install").expect("temp dir");
        let bytes = payload(200_000);
        let entry = test_entry(&bytes, Some(sha256_hex(&bytes)), "http://127.0.0.1:1/unused");
        let (log, callback) = progress_recorder();

        let reader: &[u8] = &bytes;
        let installed = install_model_from_reader(
            &entry,
            work.path(),
            reader,
            Some(bytes.len() as u64),
            None,
            Some(&callback),
        )
        .await
        .expect("install");

        let expected_path = work.path().join("test-model.bin");
        assert_eq!(installed.path, expected_path);
        assert_eq!(installed.downloaded_bytes, bytes.len() as u64);
        assert_eq!(installed.sha256, sha256_hex(&bytes));
        assert_eq!(std::fs::read(&expected_path).expect("read"), bytes);

        // The .part file is gone after the atomic rename.
        assert!(!work.path().join("test-model.bin.part").exists());

        // Database metadata is fully populated.
        let meta = &installed.metadata;
        assert!(meta.installed);
        assert_eq!(meta.path.as_deref(), Some(expected_path.to_string_lossy().as_ref()));
        assert_eq!(meta.backend, Some(ModelBackend::Gguf));
        assert_eq!(meta.license.as_deref(), Some("MIT"));
        assert_eq!(meta.size_bytes, Some(bytes.len() as u64));
        assert_eq!(meta.sha256.as_deref(), Some(installed.sha256.as_str()));

        // Progress is monotonic, starts at 0 and ends at the full size.
        let events = log.lock().expect("lock").clone();
        assert!(events.len() >= 2, "expected multiple progress events: {events:?}");
        assert_eq!(events.first().expect("first").downloaded_bytes, 0);
        assert_eq!(
            events.last().expect("last").downloaded_bytes,
            bytes.len() as u64
        );
        assert!(
            events
                .windows(2)
                .all(|pair| pair[0].downloaded_bytes <= pair[1].downloaded_bytes)
        );
        assert!(events.iter().all(|e| e.total_bytes == Some(bytes.len() as u64)));
    }

    #[tokio::test]
    async fn checksum_mismatch_deletes_part_file_and_returns_error() {
        let work = TempWorkDir::new("athanscribe-mismatch").expect("temp dir");
        let bytes = payload(10_000);
        let wrong = "0".repeat(64);
        let entry = test_entry(&bytes, Some(wrong.clone()), "http://127.0.0.1:1/unused");

        let reader: &[u8] = &bytes;
        let err = install_model_from_reader(&entry, work.path(), reader, None, None, None)
            .await
            .expect_err("checksum mismatch");

        match err {
            CoreError::ChecksumMismatch { expected, actual } => {
                assert_eq!(expected, wrong);
                assert_eq!(actual, sha256_hex(&bytes));
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(!work.path().join("test-model.bin").exists());
        assert!(!work.path().join("test-model.bin.part").exists());
        // Cleanup message mentions the mismatch clearly.
    }

    #[tokio::test]
    async fn install_without_expected_checksum_still_computes_sha256() {
        let work = TempWorkDir::new("athanscribe-nosha").expect("temp dir");
        let bytes = payload(1_024);
        let entry = test_entry(&bytes, None, "http://127.0.0.1:1/unused");
        let reader: &[u8] = &bytes;
        let installed = install_model_from_reader(&entry, work.path(), reader, None, None, None)
            .await
            .expect("install");
        assert_eq!(installed.sha256, sha256_hex(&bytes));
        assert!(installed.metadata.installed);
    }

    #[tokio::test]
    async fn cancelled_download_leaves_no_files() {
        let work = TempWorkDir::new("athanscribe-cancel-dl").expect("temp dir");
        let bytes = payload(1_000);
        let entry = test_entry(&bytes, None, "http://127.0.0.1:1/unused");
        let token = CancelToken::new();
        token.cancel();

        let reader: &[u8] = &bytes;
        let err = install_model_from_reader(&entry, work.path(), reader, None, Some(&token), None)
            .await
            .expect_err("cancelled");
        assert!(matches!(err, CoreError::Cancelled));
        assert!(!work.path().join("test-model.bin").exists());
        assert!(!work.path().join("test-model.bin.part").exists());
    }

    #[tokio::test]
    async fn http_download_streams_from_local_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let work = TempWorkDir::new("athanscribe-http").expect("temp dir");
        let bytes = payload(150_000);
        let body = bytes.clone();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut request = vec![0u8; 1024];
            let _ = socket.read(&mut request).await;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                body.len()
            );
            socket.write_all(header.as_bytes()).await.expect("header");
            socket.write_all(&body).await.expect("body");
            socket.flush().await.expect("flush");
        });

        let url = format!("http://127.0.0.1:{}/test-model.bin", addr.port());
        let entry = test_entry(&bytes, Some(sha256_hex(&bytes)), &url);
        let (log, callback) = progress_recorder();

        let installed = tokio::time::timeout(
            Duration::from_secs(15),
            download_model(&entry, work.path(), None, Some(&callback)),
        )
        .await
        .expect("timeout")
        .expect("download");
        server.await.expect("server");

        assert_eq!(installed.downloaded_bytes, bytes.len() as u64);
        assert_eq!(
            std::fs::read(work.path().join("test-model.bin")).expect("read"),
            bytes
        );
        assert!(!work.path().join("test-model.bin.part").exists());

        let events = log.lock().expect("lock").clone();
        assert_eq!(
            events.last().expect("last").total_bytes,
            Some(bytes.len() as u64)
        );
        assert_eq!(
            events.last().expect("last").downloaded_bytes,
            bytes.len() as u64
        );
    }

    #[tokio::test]
    async fn verify_installed_model_checks_presence_and_checksum() {
        let work = TempWorkDir::new("athanscribe-verify-model").expect("temp dir");
        let bytes = payload(6_000);
        let entry = test_entry(&bytes, Some(sha256_hex(&bytes)), "http://127.0.0.1:1/unused");
        let reader: &[u8] = &bytes;
        let installed = install_model_from_reader(&entry, work.path(), reader, None, None, None)
            .await
            .expect("install");

        verify_installed_model(&installed.metadata)
            .await
            .expect("intact install");

        // Tampered checksum is reported as a checksum mismatch.
        let mut tampered = installed.metadata.clone();
        tampered.sha256 = Some("0".repeat(64));
        let err = verify_installed_model(&tampered)
            .await
            .expect_err("checksum mismatch");
        assert!(matches!(err, CoreError::ChecksumMismatch { .. }));

        // Missing file on disk.
        let mut missing = installed.metadata.clone();
        missing.path = Some(
            work.path()
                .join("gone.bin")
                .to_string_lossy()
                .to_string(),
        );
        let err = verify_installed_model(&missing)
            .await
            .expect_err("missing file");
        assert!(matches!(err, CoreError::Model(message) if message.contains("missing")));

        // Not marked installed.
        let mut not_installed = installed.metadata.clone();
        not_installed.installed = false;
        let err = verify_installed_model(&not_installed)
            .await
            .expect_err("not installed");
        assert!(matches!(err, CoreError::Model(message) if message.contains("not installed")));

        // Metadata without any recorded checksum only checks presence.
        let mut no_sha = installed.metadata.clone();
        no_sha.sha256 = None;
        verify_installed_model(&no_sha)
            .await
            .expect("presence-only check");

        // file_sha256 matches the in-memory digest.
        let digest = file_sha256(&installed.path).await.expect("hash file");
        assert_eq!(digest, sha256_hex(&bytes));
    }

    #[tokio::test]
    async fn catalog_sync_and_install_status_round_trip_through_database() {
        let db = Database::open_in_memory().expect("open");
        register_catalog(&db).expect("register");

        let models = db.list_models().expect("list");
        assert_eq!(models.len(), catalog().len());
        assert!(models.iter().all(|m| !m.installed && m.path.is_none()));
        assert!(models.iter().all(|m| m.backend.is_some() && m.license.is_some()));
        for entry in catalog() {
            let saved = db.get_model(&entry.model_id).expect("entry in db");
            assert_eq!(saved.name, entry.display_name);
            assert_eq!(saved.backend, Some(entry.backend));
            assert_eq!(saved.license.as_deref(), Some(entry.license.as_str()));
            assert_eq!(saved.size_bytes, Some(entry.size_bytes));
        }

        let entry = find_model("whisper-small-myanmar-onnx").expect("entry");
        let work = TempWorkDir::new("athanscribe-db-install").expect("temp dir");
        let local_path = work.path().join(&entry.filename);
        let installed = InstalledModel {
            metadata: ModelMetadata {
                id: entry.model_id.clone(),
                name: entry.display_name.clone(),
                language: entry.language.clone(),
                version: None,
                path: Some(local_path.to_string_lossy().to_string()),
                description: Some(entry.description.clone()),
                backend: Some(entry.backend),
                license: Some(entry.license.clone()),
                size_bytes: Some(entry.size_bytes),
                sha256: Some("a".repeat(64)),
                installed: true,
                created_at: now_ms(),
            },
            path: local_path.clone(),
            downloaded_bytes: entry.size_bytes,
            sha256: "a".repeat(64),
        };

        let saved = mark_model_installed(&db, &installed).expect("mark installed");
        assert!(saved.installed);
        assert_eq!(
            saved.path.as_deref(),
            Some(local_path.to_string_lossy().as_ref())
        );
        assert_eq!(saved.sha256.as_deref(), Some("a".repeat(64).as_str()));

        // Re-registering the catalog keeps install state and local path.
        register_catalog(&db).expect("re-register");
        let after = db.get_model(&entry.model_id).expect("reload");
        assert!(after.installed);
        assert_eq!(
            after.path.as_deref(),
            Some(local_path.to_string_lossy().as_ref())
        );
        assert_eq!(after.sha256.as_deref(), Some("a".repeat(64).as_str()));
    }
}
