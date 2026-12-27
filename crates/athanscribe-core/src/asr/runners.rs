//! Adapter stubs for real local runners (GGUF/ONNX) and optional Python
//! sidecars (for example `SeamlessM4T v2`).
//!
//! Both types implement [`Transcriber`] so they can be dropped into the
//! pipeline today; they return a clear error until inference is wired up in a
//! later milestone. No ML runtime is required by `athanscribe-core`.

use std::path::PathBuf;

use async_trait::async_trait;

use crate::asr::{ChunkTranscription, Transcriber, TranscriptionRequest};
use crate::error::{CoreError, Result};
use crate::models::ModelBackend;

/// Adapter boundary for a local quantized runner (GGUF or ONNX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalModelRunner {
    /// Path to the downloaded model weights.
    pub model_path: PathBuf,
    /// Which native runtime will execute the weights.
    pub backend: ModelBackend,
    /// Language hint forwarded to the model.
    pub language: String,
}

impl LocalModelRunner {
    /// Create a runner for `model_path` on `backend`.
    pub fn new(model_path: impl Into<PathBuf>, backend: ModelBackend) -> Self {
        Self {
            model_path: model_path.into(),
            backend,
            language: "my".to_string(),
        }
    }

    /// Override the language hint.
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }
}

#[async_trait]
impl Transcriber for LocalModelRunner {
    fn name(&self) -> &str {
        match self.backend {
            ModelBackend::Gguf => "local-gguf-runner",
            ModelBackend::Onnx => "local-onnx-runner",
            ModelBackend::PythonSidecar => "local-python-sidecar-runner",
        }
    }

    async fn transcribe(&self, request: &TranscriptionRequest) -> Result<ChunkTranscription> {
        await_inference_stub(
            self.name(),
            &self.model_path,
            request,
            "local quantized inference (GGUF/ONNX) is not wired up yet",
        )
    }
}

/// Adapter stub for an external Python sidecar process (for example a
/// `SeamlessM4T v2` runner). The request payload can be serialized for the
/// sidecar to consume once the process bridge is implemented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PythonSidecarTranscriber {
    /// Interpreter or runner executable (for example `python3`).
    pub program: String,
    /// Script implementing the sidecar protocol.
    pub script_path: PathBuf,
    /// Extra arguments appended when spawning the sidecar.
    pub args: Vec<String>,
}

impl PythonSidecarTranscriber {
    /// Build a sidecar adapter for `program script_path`.
    pub fn new(program: impl Into<String>, script_path: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            script_path: script_path.into(),
            args: Vec::new(),
        }
    }

    /// Append an extra argument for the sidecar process.
    pub fn with_arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }
}

#[async_trait]
impl Transcriber for PythonSidecarTranscriber {
    fn name(&self) -> &str {
        "python-sidecar-transcriber"
    }

    async fn transcribe(&self, request: &TranscriptionRequest) -> Result<ChunkTranscription> {
        await_inference_stub(
            self.name(),
            &self.script_path,
            request,
            "python sidecar runner (for example SeamlessM4T v2) is not wired up yet",
        )
    }
}

fn await_inference_stub(
    runner: &str,
    artifact: &std::path::Path,
    request: &TranscriptionRequest,
    reason: &str,
) -> Result<ChunkTranscription> {
    if artifact.as_os_str().is_empty() || !artifact.exists() {
        return Err(CoreError::Asr(format!(
            "{runner}: model/script path `{}` does not exist",
            artifact.display()
        )));
    }
    Err(CoreError::Asr(format!(
        "{runner}: {reason} (chunk {} at {}..{} ms)",
        request.chunk_index, request.start_ms, request.end_ms
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> TranscriptionRequest {
        TranscriptionRequest {
            chunk_index: 0,
            audio_path: PathBuf::from("/tmp/chunk_0000.wav"),
            start_ms: 0,
            end_ms: 1_000,
            language: "my".to_string(),
        }
    }

    #[tokio::test]
    async fn local_runner_stub_reports_missing_and_unimplemented() {
        let missing = LocalModelRunner::new("/nonexistent/model.gguf", ModelBackend::Gguf);
        assert_eq!(missing.name(), "local-gguf-runner");
        let err = missing.transcribe(&request()).await.expect_err("stub");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("does not exist")));

        let existing = std::env::temp_dir();
        let runner = LocalModelRunner::new(&existing, ModelBackend::Onnx);
        assert_eq!(runner.name(), "local-onnx-runner");
        let err = runner.transcribe(&request()).await.expect_err("stub");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("not wired up")));
    }

    #[tokio::test]
    async fn python_sidecar_stub_reports_unimplemented() {
        let sidecar = PythonSidecarTranscriber::new("python3", std::env::temp_dir())
            .with_arg("--model")
            .with_arg("seamless-m4t-v2");
        assert_eq!(sidecar.name(), "python-sidecar-transcriber");
        assert_eq!(sidecar.args, vec!["--model", "seamless-m4t-v2"]);
        let err = sidecar.transcribe(&request()).await.expect_err("stub");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("sidecar")));
    }
}
