//! Core library for AthanScribe: domain models, SQLite persistence, audio
//! preprocessing and chunk transcript merging.

pub mod audio;
pub mod db;
pub mod error;
pub mod merge;
pub mod models;

pub use audio::{
    AudioProbe, CancelToken, ChunkConfig, ChunkWindow, PreparedAudio, PreparedChunk, TempWorkDir,
    chunk_windows, preprocess_audio, probe_audio, split_wav_into_chunks,
    transcode_to_normalized_wav,
};
pub use db::{ChunkSpan, Database};
pub use error::{CoreError, Result};
pub use merge::{ChunkTranscript, MergedSegment, MergedTranscript, merge_chunk_transcripts, merge_segments};
pub use models::{
    AudioChunk, JobStatus, ModelMetadata, RunStatus, TranscriptSegment, TranscriptionJob,
    TranscriptionRun, new_id, now_ms,
};

/// Returns the version of the `athanscribe-core` crate.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_0_1_0() {
        assert_eq!(version(), "0.1.0");
    }
}
