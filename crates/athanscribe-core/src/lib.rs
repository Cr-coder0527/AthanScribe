//! Core library for AthanScribe: domain models, SQLite persistence, audio
//! preprocessing, Myanmar text handling, chunk merging and exporters.

pub mod audio;
pub mod db;
pub mod error;
pub mod export;
pub mod merge;
pub mod models;
pub mod myanmar;

pub use audio::{
    AudioProbe, CancelToken, ChunkConfig, ChunkWindow, PreparedAudio, PreparedChunk, TempWorkDir,
    chunk_windows, preprocess_audio, probe_audio, split_wav_into_chunks,
    transcode_to_normalized_wav,
};
pub use db::{ChunkSpan, Database};
pub use error::{CoreError, Result};
pub use export::{
    DEFAULT_DOCX_FONT, ExportFormat, ExportMetadata, ExportOptions, JsonSegment, JsonTranscript,
    export_to_bytes, export_to_file, format_srt_timestamp, to_docx_bytes, to_json, to_srt, to_txt,
    wrap_text, write_docx, write_json, write_srt, write_txt,
};
pub use merge::{
    ChunkTranscript, MergedSegment, MergedTranscript, merge_chunk_transcripts, merge_segments,
};
pub use models::{
    AudioChunk, JobStatus, ModelMetadata, RunStatus, TranscriptSegment, TranscriptionJob,
    TranscriptionRun, new_id, now_ms,
};
pub use myanmar::{
    CleanupOptions, Encoding, clean_text, convert_text, detect_encoding, is_zawgyi,
    unicode_to_zawgyi, zawgyi_to_unicode,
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
