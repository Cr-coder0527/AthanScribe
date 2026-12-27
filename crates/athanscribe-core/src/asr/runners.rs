//! Adapters for real local runners and optional external sidecars.
//!
//! [`PythonSidecarTranscriber`] is a real execution path: it spawns an
//! external sidecar process per chunk, checks that the program, script and
//! model file exist, and parses the JSON protocol described in
//! `crates/athanscribe-core/sidecar/athanscribe_sidecar.py` (bundled as
//! [`SIDECAR_SCRIPT`]).
//!
//! [`LocalModelRunner`] remains an in-process adapter stub for future native
//! GGUF/ONNX execution without an external process.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;

use crate::asr::{ChunkTranscription, Transcriber, TranscriptionRequest};
use crate::error::{CoreError, Result};
use crate::models::ModelBackend;

/// The bundled reference sidecar script (Python, stdlib only).
pub const SIDECAR_SCRIPT: &str = include_str!("../../sidecar/athanscribe_sidecar.py");

/// Adapter boundary for a future in-process local quantized runner (GGUF/ONNX).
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
        if !self.model_path.exists() {
            return Err(CoreError::Model(format!(
                "model file not found at `{}`; download the model again from the Models tab",
                self.model_path.display()
            )));
        }
        Err(CoreError::Asr(format!(
            "{}: in-process GGUF/ONNX inference is not implemented yet; \
             select an installed model through the Python sidecar adapter instead \
             (chunk {} at {}..{} ms)",
            self.name(),
            request.chunk_index,
            request.start_ms,
            request.end_ms
        )))
    }
}

/// Real external-process adapter that runs the AthanScribe Python sidecar
/// (or any script speaking the same JSON protocol) once per audio chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PythonSidecarTranscriber {
    /// Interpreter or runner executable (for example `python3`).
    pub program: String,
    /// Script implementing the sidecar protocol.
    pub script_path: PathBuf,
    /// Installed local model file/directory passed via `--model`.
    pub model_path: Option<PathBuf>,
    /// Extra arguments appended to every invocation (e.g. `--backend onnx`).
    pub args: Vec<String>,
    /// Optional per-chunk timeout.
    pub timeout: Option<Duration>,
}

impl PythonSidecarTranscriber {
    /// Build a sidecar adapter for `program script_path`.
    pub fn new(program: impl Into<String>, script_path: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            script_path: script_path.into(),
            model_path: None,
            args: Vec::new(),
            timeout: None,
        }
    }

    /// Pass the installed local model path via `--model`.
    pub fn with_model_path(mut self, model_path: impl Into<PathBuf>) -> Self {
        self.model_path = Some(model_path.into());
        self
    }

    /// Append an extra argument for the sidecar process.
    pub fn with_arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Abort a chunk if the sidecar exceeds `timeout`.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Check that the interpreter, script and model file are present.
    ///
    /// Returns [`CoreError::ToolMissing`] when the interpreter is not on
    /// `PATH`, and [`CoreError::Model`] with an actionable message when the
    /// script or model file is missing.
    pub async fn check_available(&self) -> Result<()> {
        let status = tokio::process::Command::new(&self.program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map_err(|err| match err.kind() {
                std::io::ErrorKind::NotFound => CoreError::ToolMissing(self.program.clone()),
                _ => CoreError::Io(err),
            })?;
        if !status.success() {
            return Err(CoreError::Asr(format!(
                "sidecar interpreter `{}` failed to start; install it or set ATHANSCRIBE_PYTHON",
                self.program
            )));
        }

        if !self.script_path.is_file() {
            return Err(CoreError::Model(format!(
                "sidecar script not found at `{}`; reinstall the app or set ATHANSCRIBE_SIDECAR_SCRIPT",
                self.script_path.display()
            )));
        }

        if let Some(model_path) = &self.model_path
            && !model_path.exists()
        {
            return Err(CoreError::Model(format!(
                "model file not found at `{}`; download the model again from the Models tab",
                model_path.display()
            )));
        }

        Ok(())
    }

    fn build_command(&self, request: &TranscriptionRequest) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.program);
        command
            .arg(&self.script_path)
            .arg("--audio")
            .arg(&request.audio_path)
            .arg("--start-ms")
            .arg(request.start_ms.to_string())
            .arg("--end-ms")
            .arg(request.end_ms.to_string())
            .arg("--language")
            .arg(&request.language);
        if let Some(model_path) = &self.model_path {
            command.arg("--model").arg(model_path);
        }
        command.args(&self.args);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }
}

#[async_trait]
impl Transcriber for PythonSidecarTranscriber {
    fn name(&self) -> &str {
        "python-sidecar-transcriber"
    }

    async fn transcribe(&self, request: &TranscriptionRequest) -> Result<ChunkTranscription> {
        self.check_available().await?;

        if !request.audio_path.is_file() {
            return Err(CoreError::Asr(format!(
                "audio chunk not found at `{}`",
                request.audio_path.display()
            )));
        }

        let mut command = self.build_command(request);
        let output = match self.timeout {
            Some(timeout) => tokio::time::timeout(timeout, command.output())
                .await
                .map_err(|_| {
                    CoreError::Asr(format!(
                        "sidecar timed out after {} ms on chunk {}",
                        timeout.as_millis(),
                        request.chunk_index
                    ))
                })?
                .map_err(|err| match err.kind() {
                    std::io::ErrorKind::NotFound => CoreError::ToolMissing(self.program.clone()),
                    _ => CoreError::Io(err),
                })?,
            None => command.output().await.map_err(|err| match err.kind() {
                std::io::ErrorKind::NotFound => CoreError::ToolMissing(self.program.clone()),
                _ => CoreError::Io(err),
            })?,
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(CoreError::Asr(format!(
                "sidecar exited with status {:?} on chunk {}: {}",
                output.status.code(),
                request.chunk_index,
                if stderr.is_empty() {
                    "no error output"
                } else {
                    stderr.as_str()
                }
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let trimmed = stdout.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Asr(format!(
                "sidecar produced no output on chunk {}; expected JSON {{\"segments\": [...]}}",
                request.chunk_index
            )));
        }

        serde_json::from_str::<ChunkTranscription>(trimmed).map_err(|err| {
            let preview: String = trimmed.chars().take(200).collect();
            CoreError::Asr(format!(
                "invalid sidecar JSON output on chunk {}: {err} (stdout started with: {preview})",
                request.chunk_index
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::TempWorkDir;
    use std::fs;
    use std::path::Path;

    fn request(audio: &Path, chunk_index: u32) -> TranscriptionRequest {
        TranscriptionRequest {
            chunk_index,
            audio_path: audio.to_path_buf(),
            start_ms: 58_000,
            end_ms: 118_000,
            language: "my".to_string(),
        }
    }

    fn has_python() -> bool {
        std::process::Command::new("python3")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
    }

    #[tokio::test]
    async fn local_runner_stub_reports_missing_and_unimplemented() {
        let missing = LocalModelRunner::new("/nonexistent/model.gguf", ModelBackend::Gguf);
        assert_eq!(missing.name(), "local-gguf-runner");
        let err = missing
            .transcribe(&request(Path::new("/tmp/chunk_0000.wav"), 0))
            .await
            .expect_err("stub");
        assert!(matches!(err, CoreError::Model(m) if m.contains("model file not found")));

        let existing = std::env::temp_dir();
        let runner = LocalModelRunner::new(&existing, ModelBackend::Onnx);
        assert_eq!(runner.name(), "local-onnx-runner");
        let err = runner
            .transcribe(&request(Path::new("/tmp/chunk_0000.wav"), 0))
            .await
            .expect_err("stub");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("not implemented yet")));
    }

    #[test]
    fn bundled_sidecar_script_is_available() {
        assert!(SIDECAR_SCRIPT.contains("def main"));
        assert!(SIDECAR_SCRIPT.contains("--start-ms"));
        assert!(SIDECAR_SCRIPT.contains("seamless"));
        assert!(SIDECAR_SCRIPT.contains("gguf"));
    }

    #[tokio::test]
    async fn sidecar_reports_missing_interpreter_script_and_model() {
        let work = TempWorkDir::new("athanscribe-sidecar-check").expect("temp dir");
        let audio = work.path().join("chunk.wav");
        fs::write(&audio, b"RIFF").expect("audio");

        // Missing interpreter.
        let transcriber = PythonSidecarTranscriber::new("definitely-not-a-python-xyz", &audio);
        let err = transcriber
            .transcribe(&request(&audio, 0))
            .await
            .expect_err("missing interpreter");
        assert!(
            matches!(err, CoreError::ToolMissing(tool) if tool == "definitely-not-a-python-xyz")
        );

        if !has_python() {
            eprintln!("skipping python-dependent sidecar checks: python3 not installed");
            return;
        }

        // Missing script.
        let transcriber = PythonSidecarTranscriber::new("python3", work.path().join("missing.py"));
        let err = transcriber
            .transcribe(&request(&audio, 0))
            .await
            .expect_err("missing script");
        assert!(matches!(err, CoreError::Model(m) if m.contains("sidecar script not found")));

        // Missing model file.
        let script = work.path().join("sidecar.py");
        fs::write(&script, "print('{}')").expect("script");
        let transcriber = PythonSidecarTranscriber::new("python3", &script)
            .with_model_path(work.path().join("missing-model.bin"));
        let err = transcriber
            .transcribe(&request(&audio, 0))
            .await
            .expect_err("missing model");
        assert!(matches!(err, CoreError::Model(m) if m.contains("model file not found")));
    }

    const STUB_SCRIPT: &str = r#"
import argparse, json, sys
parser = argparse.ArgumentParser()
parser.add_argument("--audio")
parser.add_argument("--model", default=None)
parser.add_argument("--start-ms", type=int, default=0)
parser.add_argument("--end-ms", type=int, default=0)
parser.add_argument("--language", default="my")
parser.add_argument("--backend", default=None)
parser.add_argument("--mode", default="ok")
args = parser.parse_args()
if args.mode == "fail":
    sys.stderr.write("faster-whisper is not installed")
    sys.exit(3)
if args.mode == "garbage":
    print("not json at all")
    sys.exit(0)
segments = [{
    "start_ms": args.start_ms + 500,
    "end_ms": args.start_ms + 2500,
    "text": "မင်္ဂလာပါ chunk " + str(args.start_ms),
    "speaker": None,
}]
json.dump({"segments": segments}, sys.stdout, ensure_ascii=False)
sys.stdout.write("\n")
"#;

    #[tokio::test]
    async fn sidecar_executes_process_and_parses_json_protocol() {
        if !has_python() {
            eprintln!("skipping: python3 not installed");
            return;
        }
        let work = TempWorkDir::new("athanscribe-sidecar-run").expect("temp dir");
        let audio = work.path().join("chunk.wav");
        fs::write(&audio, b"RIFF").expect("audio");
        let model = work.path().join("model.bin");
        fs::write(&model, b"weights").expect("model");
        let script = work.path().join("stub_sidecar.py");
        fs::write(&script, STUB_SCRIPT).expect("script");

        let transcriber = PythonSidecarTranscriber::new("python3", &script)
            .with_model_path(&model)
            .with_arg("--backend")
            .with_arg("seamless")
            .with_timeout(Duration::from_secs(20));
        transcriber.check_available().await.expect("available");

        let result = transcriber
            .transcribe(&request(&audio, 4))
            .await
            .expect("sidecar output");
        assert_eq!(result.segments.len(), 1);
        assert_eq!(result.segments[0].start_ms, 58_500);
        assert_eq!(result.segments[0].end_ms, 60_500);
        assert_eq!(result.segments[0].text, "မင်္ဂလာပါ chunk 58000");
        assert!(result.segments[0].speaker.is_none());

        // Script-side failure surfaces stderr in the error message.
        let failing = PythonSidecarTranscriber::new("python3", &script)
            .with_arg("--mode")
            .with_arg("fail");
        let err = failing
            .transcribe(&request(&audio, 1))
            .await
            .expect_err("must fail");
        match &err {
            CoreError::Asr(message) => {
                assert!(message.contains("status Some(3)"), "{message}");
                assert!(message.contains("faster-whisper is not installed"), "{message}");
            }
            other => panic!("unexpected error: {other:?}"),
        }

        // Invalid JSON surfaces a clear parse error.
        let garbage = PythonSidecarTranscriber::new("python3", &script)
            .with_arg("--mode")
            .with_arg("garbage");
        let err = garbage
            .transcribe(&request(&audio, 1))
            .await
            .expect_err("must fail");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("invalid sidecar JSON")));

        // Missing audio chunk is reported before spawning.
        let missing_audio = request(&work.path().join("nope.wav"), 0);
        let err = transcriber
            .transcribe(&missing_audio)
            .await
            .expect_err("missing audio");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("audio chunk not found")));
    }

    #[tokio::test]
    async fn sidecar_times_out_and_reports_it() {
        if !has_python() {
            eprintln!("skipping: python3 not installed");
            return;
        }
        let work = TempWorkDir::new("athanscribe-sidecar-timeout").expect("temp dir");
        let audio = work.path().join("chunk.wav");
        fs::write(&audio, b"RIFF").expect("audio");
        let script = work.path().join("slow.py");
        fs::write(&script, "import time\ntime.sleep(30)\n").expect("script");

        let transcriber = PythonSidecarTranscriber::new("python3", &script)
            .with_timeout(Duration::from_millis(150));
        let started = std::time::Instant::now();
        let err = transcriber
            .transcribe(&request(&audio, 0))
            .await
            .expect_err("timeout");
        assert!(matches!(err, CoreError::Asr(m) if m.contains("timed out")));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
