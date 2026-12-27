//! SQLite persistence for jobs, chunks, models, runs and transcript segments.

use std::path::Path;
use std::str::FromStr;

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::{CoreError, Result};
use crate::models::{
    AudioChunk, JobStatus, ModelBackend, ModelMetadata, ModelSourceKind, RunStatus,
    TranscriptSegment, TranscriptionJob, TranscriptionRun, now_ms,
};

/// Embedded schema. Idempotent so it can run on every database open.
const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS jobs (
    id           TEXT PRIMARY KEY,
    source_path  TEXT NOT NULL,
    status       TEXT NOT NULL CHECK (status IN
        ('queued', 'preprocessing', 'transcribing', 'merging', 'completed', 'failed', 'cancelled')),
    duration_ms  INTEGER,
    error        TEXT,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS chunks (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id      TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL,
    start_ms    INTEGER NOT NULL,
    end_ms      INTEGER NOT NULL,
    audio_path  TEXT,
    UNIQUE (job_id, chunk_index),
    CHECK (start_ms >= 0 AND end_ms > start_ms)
);

CREATE TABLE IF NOT EXISTS models (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    language    TEXT NOT NULL,
    version     TEXT,
    path        TEXT,
    description TEXT,
    backend     TEXT,
    license     TEXT,
    size_bytes  INTEGER,
    sha256      TEXT,
    installed   INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    source_kind TEXT NOT NULL DEFAULT 'catalog',
    model_path  TEXT,
    vocab_path  TEXT,
    extra_args  TEXT
);

CREATE TABLE IF NOT EXISTS runs (
    id          TEXT PRIMARY KEY,
    job_id      TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    model_id    TEXT REFERENCES models(id) ON DELETE SET NULL,
    status      TEXT NOT NULL CHECK (status IN
        ('pending', 'running', 'completed', 'failed', 'cancelled')),
    error       TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS segments (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id      TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    chunk_id    INTEGER REFERENCES chunks(id) ON DELETE SET NULL,
    chunk_index INTEGER NOT NULL,
    start_ms    INTEGER NOT NULL,
    end_ms      INTEGER NOT NULL,
    raw_text    TEXT NOT NULL,
    edited_text TEXT,
    speaker     TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    CHECK (start_ms >= 0 AND end_ms >= start_ms)
);

CREATE INDEX IF NOT EXISTS idx_chunks_job ON chunks(job_id, chunk_index);
CREATE INDEX IF NOT EXISTS idx_runs_job ON runs(job_id);
CREATE INDEX IF NOT EXISTS idx_segments_run ON segments(run_id, chunk_index, start_ms);
"#;

/// Offsets of one audio chunk relative to the start of its job's audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkSpan {
    pub chunk_index: u32,
    pub start_ms: i64,
    pub end_ms: i64,
}

/// Handle to the AthanScribe SQLite database.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open (creating if needed) a database file and apply the schema.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        let db = Self { conn };
        db.conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        db.conn.pragma_update(None, "journal_mode", "WAL")?;
        db.initialize()?;
        Ok(db)
    }

    /// Open an in-memory database with the schema applied; useful for tests.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        db.initialize()?;
        Ok(db)
    }

    /// Apply the embedded schema (idempotent) and any column migrations.
    pub fn initialize(&self) -> Result<()> {
        self.conn.execute_batch(SCHEMA_SQL)?;
        // Older database files predate these columns.
        self.ensure_column("segments", "speaker", "TEXT")?;
        self.ensure_column("models", "backend", "TEXT")?;
        self.ensure_column("models", "license", "TEXT")?;
        self.ensure_column("models", "size_bytes", "INTEGER")?;
        self.ensure_column("models", "sha256", "TEXT")?;
        self.ensure_column("models", "installed", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_column("models", "source_kind", "TEXT NOT NULL DEFAULT 'catalog'")?;
        self.ensure_column("models", "model_path", "TEXT")?;
        self.ensure_column("models", "vocab_path", "TEXT")?;
        self.ensure_column("models", "extra_args", "TEXT")?;
        // Migrate legacy rows created before BYO-model support landed.
        self.conn.execute_batch(
            "UPDATE models SET model_path = path
                WHERE model_path IS NULL AND path IS NOT NULL;
             UPDATE models SET backend = 'seamless' WHERE backend = 'python_sidecar';
             UPDATE models SET source_kind = 'catalog'
                WHERE source_kind IS NULL OR source_kind = '';",
        )?;
        Ok(())
    }

    /// Add `column` to `table` when it is missing.
    fn ensure_column(&self, table: &str, column: &str, definition: &str) -> Result<()> {
        let mut has_column = false;
        {
            let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for name in rows {
                if name? == column {
                    has_column = true;
                    break;
                }
            }
        }
        if !has_column {
            // Table and column names are compile-time constants from `initialize`.
            self.conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {definition};"
            ))?;
        }
        Ok(())
    }

    /// Access the underlying connection (for advanced queries and tests).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    // ------------------------------------------------------------------
    // Jobs
    // ------------------------------------------------------------------

    /// Insert a job as-is.
    pub fn insert_job(&self, job: &TranscriptionJob) -> Result<()> {
        self.conn.execute(
            "INSERT INTO jobs (id, source_path, status, duration_ms, error, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                job.id,
                job.source_path,
                job.status.as_str(),
                job.duration_ms,
                job.error,
                job.created_at,
                job.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Create and persist a new queued job for `source_path`.
    pub fn create_job(&self, source_path: &str) -> Result<TranscriptionJob> {
        let job = TranscriptionJob::new(source_path);
        self.insert_job(&job)?;
        Ok(job)
    }

    /// Fetch a job by id.
    pub fn get_job(&self, id: &str) -> Result<TranscriptionJob> {
        let job = self
            .conn
            .query_row(
                "SELECT id, source_path, status, duration_ms, error, created_at, updated_at
                 FROM jobs WHERE id = ?1",
                params![id],
                row_to_job,
            )
            .optional()?;
        job.ok_or_else(|| CoreError::NotFound(format!("job `{id}`")))
    }

    /// List all jobs, newest first.
    pub fn list_jobs(&self) -> Result<Vec<TranscriptionJob>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, source_path, status, duration_ms, error, created_at, updated_at
             FROM jobs ORDER BY created_at DESC, id",
        )?;
        let rows = stmt.query_map([], row_to_job)?;
        let mut jobs = Vec::new();
        for row in rows {
            jobs.push(row?);
        }
        Ok(jobs)
    }

    /// Update a job's status (and optional error message); returns the updated job.
    pub fn update_job_status(
        &self,
        id: &str,
        status: JobStatus,
        error: Option<&str>,
    ) -> Result<TranscriptionJob> {
        let updated = self.conn.execute(
            "UPDATE jobs SET status = ?2, error = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, status.as_str(), error, now_ms()],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!("job `{id}`")));
        }
        self.get_job(id)
    }

    /// Record the probed duration of a job's source audio.
    pub fn set_job_duration(&self, id: &str, duration_ms: i64) -> Result<TranscriptionJob> {
        let updated = self.conn.execute(
            "UPDATE jobs SET duration_ms = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, duration_ms, now_ms()],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!("job `{id}`")));
        }
        self.get_job(id)
    }

    /// Delete a job and (by cascade) its chunks, runs and segments.
    pub fn delete_job(&self, id: &str) -> Result<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM jobs WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    // ------------------------------------------------------------------
    // Chunks
    // ------------------------------------------------------------------

    /// Store one chunk offset pair for a job.
    pub fn insert_chunk(
        &self,
        job_id: &str,
        span: &ChunkSpan,
        audio_path: Option<&str>,
    ) -> Result<AudioChunk> {
        self.conn.execute(
            "INSERT INTO chunks (job_id, chunk_index, start_ms, end_ms, audio_path)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                job_id,
                span.chunk_index,
                span.start_ms,
                span.end_ms,
                audio_path
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(AudioChunk {
            id,
            job_id: job_id.to_string(),
            chunk_index: span.chunk_index,
            start_ms: span.start_ms,
            end_ms: span.end_ms,
            audio_path: audio_path.map(str::to_string),
        })
    }

    /// Delete all chunk rows of a job (used when re-running preprocessing).
    pub fn clear_chunks(&self, job_id: &str) -> Result<u32> {
        let deleted = self
            .conn
            .execute("DELETE FROM chunks WHERE job_id = ?1", params![job_id])?;
        Ok(deleted as u32)
    }

    /// Clear `audio_path` for chunks of `job_id` whose stored path points into
    /// `dir`, leaving spans and rows intact (used once a job work directory has
    /// been removed).
    pub fn clear_chunk_audio_paths_in(&self, job_id: &str, dir: &Path) -> Result<u32> {
        let mut cleared = 0u32;
        for chunk in self.list_chunks(job_id)? {
            let Some(path) = chunk.audio_path.as_deref() else {
                continue;
            };
            if !Path::new(path).starts_with(dir) {
                continue;
            }
            let updated = self.conn.execute(
                "UPDATE chunks SET audio_path = NULL WHERE id = ?1",
                params![chunk.id],
            )?;
            cleared += updated as u32;
        }
        Ok(cleared)
    }

    /// List a job's chunks ordered by chunk index.
    pub fn list_chunks(&self, job_id: &str) -> Result<Vec<AudioChunk>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, job_id, chunk_index, start_ms, end_ms, audio_path
             FROM chunks WHERE job_id = ?1 ORDER BY chunk_index",
        )?;
        let rows = stmt.query_map(params![job_id], |row| {
            Ok(AudioChunk {
                id: row.get(0)?,
                job_id: row.get(1)?,
                chunk_index: row.get(2)?,
                start_ms: row.get(3)?,
                end_ms: row.get(4)?,
                audio_path: row.get(5)?,
            })
        })?;
        let mut chunks = Vec::new();
        for row in rows {
            chunks.push(row?);
        }
        Ok(chunks)
    }

    // ------------------------------------------------------------------
    // Models
    // ------------------------------------------------------------------

    /// Insert or replace a model record.
    pub fn save_model(&self, model: &ModelMetadata) -> Result<()> {
        self.conn.execute(
            "INSERT INTO models
                (id, name, language, version, path, description, backend, license, size_bytes, sha256,
                 installed, created_at, source_kind, model_path, vocab_path, extra_args)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                language = excluded.language,
                version = excluded.version,
                path = excluded.path,
                description = excluded.description,
                backend = excluded.backend,
                license = excluded.license,
                size_bytes = excluded.size_bytes,
                sha256 = excluded.sha256,
                installed = excluded.installed,
                source_kind = excluded.source_kind,
                model_path = excluded.model_path,
                vocab_path = excluded.vocab_path,
                extra_args = excluded.extra_args",
            params![
                model.id,
                model.name,
                model.language,
                model.version,
                model.model_path,
                model.description,
                model.backend.map(|b| b.as_str()),
                model.license,
                model.size_bytes.map(|bytes| bytes as i64),
                model.sha256,
                installed_to_sql(model.installed),
                model.created_at,
                model.source_kind.as_str(),
                model.model_path,
                model.vocab_path,
                model.extra_args,
            ],
        )?;
        Ok(())
    }

    /// Fetch a model by id.
    pub fn get_model(&self, id: &str) -> Result<ModelMetadata> {
        let model = self
            .conn
            .query_row(
                "SELECT id, name, language, version, COALESCE(model_path, path),
                        source_kind, vocab_path, extra_args, description,
                        backend, license, size_bytes, sha256, installed, created_at
                 FROM models WHERE id = ?1",
                params![id],
                row_to_model,
            )
            .optional()?;
        model.ok_or_else(|| CoreError::NotFound(format!("model `{id}`")))
    }

    /// List all registered models, oldest first.
    pub fn list_models(&self) -> Result<Vec<ModelMetadata>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, language, version, COALESCE(model_path, path),
                    source_kind, vocab_path, extra_args, description,
                    backend, license, size_bytes, sha256, installed, created_at
             FROM models ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([], row_to_model)?;
        let mut models = Vec::new();
        for row in rows {
            models.push(row?);
        }
        Ok(models)
    }

    /// Delete a model record.
    pub fn delete_model(&self, id: &str) -> Result<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM models WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    // ------------------------------------------------------------------
    // Runs
    // ------------------------------------------------------------------

    /// Insert a run as-is.
    pub fn insert_run(&self, run: &TranscriptionRun) -> Result<()> {
        self.conn.execute(
            "INSERT INTO runs (id, job_id, model_id, status, error, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                run.id,
                run.job_id,
                run.model_id,
                run.status.as_str(),
                run.error,
                run.created_at,
                run.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Create a pending run for `job_id`, optionally tied to `model_id`.
    pub fn create_run(&self, job_id: &str, model_id: Option<&str>) -> Result<TranscriptionRun> {
        let run = TranscriptionRun::new(job_id, model_id.map(str::to_string));
        self.insert_run(&run)?;
        Ok(run)
    }

    /// Fetch a run by id.
    pub fn get_run(&self, id: &str) -> Result<TranscriptionRun> {
        let run = self
            .conn
            .query_row(
                "SELECT id, job_id, model_id, status, error, created_at, updated_at
                 FROM runs WHERE id = ?1",
                params![id],
                row_to_run,
            )
            .optional()?;
        run.ok_or_else(|| CoreError::NotFound(format!("run `{id}`")))
    }

    /// List a job's runs, oldest first (one per model when comparing models).
    pub fn list_runs(&self, job_id: &str) -> Result<Vec<TranscriptionRun>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, job_id, model_id, status, error, created_at, updated_at
             FROM runs WHERE job_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map(params![job_id], row_to_run)?;
        let mut runs = Vec::new();
        for row in rows {
            runs.push(row?);
        }
        Ok(runs)
    }

    /// Update a run's status (and optional error message); returns the updated run.
    pub fn update_run_status(
        &self,
        id: &str,
        status: RunStatus,
        error: Option<&str>,
    ) -> Result<TranscriptionRun> {
        let updated = self.conn.execute(
            "UPDATE runs SET status = ?2, error = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, status.as_str(), error, now_ms()],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!("run `{id}`")));
        }
        self.get_run(id)
    }

    /// Delete a run and (by cascade) its segments.
    pub fn delete_run(&self, id: &str) -> Result<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM runs WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    // ------------------------------------------------------------------
    // Segments
    // ------------------------------------------------------------------

    /// Insert a transcript segment with its untouched model output.
    pub fn insert_segment(
        &self,
        run_id: &str,
        chunk_id: Option<i64>,
        chunk_index: u32,
        start_ms: i64,
        end_ms: i64,
        raw_text: &str,
    ) -> Result<TranscriptSegment> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO segments
                (run_id, chunk_id, chunk_index, start_ms, end_ms, raw_text, edited_text, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8)",
            params![
                run_id,
                chunk_id,
                chunk_index,
                start_ms,
                end_ms,
                raw_text,
                now,
                now
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(TranscriptSegment {
            id,
            run_id: run_id.to_string(),
            chunk_id,
            chunk_index,
            start_ms,
            end_ms,
            raw_text: raw_text.to_string(),
            edited_text: None,
            speaker: None,
            created_at: now,
            updated_at: now,
        })
    }

    /// Fetch a segment by id.
    pub fn get_segment(&self, id: i64) -> Result<TranscriptSegment> {
        let segment = self
            .conn
            .query_row(
                "SELECT id, run_id, chunk_id, chunk_index, start_ms, end_ms,
                        raw_text, edited_text, speaker, created_at, updated_at
                 FROM segments WHERE id = ?1",
                params![id],
                row_to_segment,
            )
            .optional()?;
        segment.ok_or_else(|| CoreError::NotFound(format!("segment `{id}`")))
    }

    /// Set or clear a segment's edited text, leaving `raw_text` untouched.
    pub fn update_segment_edited_text(
        &self,
        segment_id: i64,
        edited_text: Option<&str>,
    ) -> Result<TranscriptSegment> {
        let updated = self.conn.execute(
            "UPDATE segments SET edited_text = ?2, updated_at = ?3 WHERE id = ?1",
            params![segment_id, edited_text, now_ms()],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!("segment `{segment_id}`")));
        }
        self.get_segment(segment_id)
    }

    /// Set or clear a segment's speaker label.
    pub fn update_segment_speaker(
        &self,
        segment_id: i64,
        speaker: Option<&str>,
    ) -> Result<TranscriptSegment> {
        let updated = self.conn.execute(
            "UPDATE segments SET speaker = ?2, updated_at = ?3 WHERE id = ?1",
            params![segment_id, speaker, now_ms()],
        )?;
        if updated == 0 {
            return Err(CoreError::NotFound(format!("segment `{segment_id}`")));
        }
        self.get_segment(segment_id)
    }

    /// List a run's segments in transcript order (chunk index, then start time).
    pub fn list_segments(&self, run_id: &str) -> Result<Vec<TranscriptSegment>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, run_id, chunk_id, chunk_index, start_ms, end_ms,
                    raw_text, edited_text, speaker, created_at, updated_at
             FROM segments WHERE run_id = ?1 ORDER BY chunk_index, start_ms, id",
        )?;
        let rows = stmt.query_map(params![run_id], row_to_segment)?;
        let mut segments = Vec::new();
        for row in rows {
            segments.push(row?);
        }
        Ok(segments)
    }

    /// Delete all segments of a run (used when re-running transcription).
    pub fn clear_segments(&self, run_id: &str) -> Result<u32> {
        let deleted = self
            .conn
            .execute("DELETE FROM segments WHERE run_id = ?1", params![run_id])?;
        Ok(deleted as u32)
    }

    /// Delete a segment.
    pub fn delete_segment(&self, id: i64) -> Result<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM segments WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }
}

fn status_error(column: usize, message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        Type::Text,
        Box::new(CoreError::InvalidConfig(message)),
    )
}

fn installed_to_sql(installed: bool) -> i64 {
    if installed { 1 } else { 0 }
}

fn row_to_model(row: &Row<'_>) -> rusqlite::Result<ModelMetadata> {
    let backend: Option<String> = row.get(9)?;
    let backend = match backend {
        Some(value) => Some(
            ModelBackend::from_str(&value)
                .map_err(|e| status_error(9, format!("invalid model backend: {e}")))?,
        ),
        None => None,
    };
    let source_kind: String = row.get(5)?;
    let source_kind = ModelSourceKind::from_str(&source_kind)
        .map_err(|e| status_error(5, format!("invalid model source kind: {e}")))?;
    let installed: i64 = row.get(13)?;
    Ok(ModelMetadata {
        id: row.get(0)?,
        name: row.get(1)?,
        language: row.get(2)?,
        version: row.get(3)?,
        model_path: row.get(4)?,
        source_kind,
        vocab_path: row.get(6)?,
        extra_args: row.get(7)?,
        description: row.get(8)?,
        backend,
        license: row.get(10)?,
        size_bytes: row.get::<_, Option<i64>>(11)?.map(|bytes| bytes.max(0) as u64),
        sha256: row.get(12)?,
        installed: installed != 0,
        created_at: row.get(14)?,
    })
}

fn row_to_job(row: &Row<'_>) -> rusqlite::Result<TranscriptionJob> {
    let status: String = row.get(2)?;
    let status = JobStatus::from_str(&status)
        .map_err(|e| status_error(2, format!("invalid job status: {e}")))?;
    Ok(TranscriptionJob {
        id: row.get(0)?,
        source_path: row.get(1)?,
        status,
        duration_ms: row.get(3)?,
        error: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn row_to_run(row: &Row<'_>) -> rusqlite::Result<TranscriptionRun> {
    let status: String = row.get(3)?;
    let status = RunStatus::from_str(&status)
        .map_err(|e| status_error(3, format!("invalid run status: {e}")))?;
    Ok(TranscriptionRun {
        id: row.get(0)?,
        job_id: row.get(1)?,
        model_id: row.get(2)?,
        status,
        error: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn row_to_segment(row: &Row<'_>) -> rusqlite::Result<TranscriptSegment> {
    Ok(TranscriptSegment {
        id: row.get(0)?,
        run_id: row.get(1)?,
        chunk_id: row.get(2)?,
        chunk_index: row.get(3)?,
        start_ms: row.get(4)?,
        end_ms: row.get(5)?,
        raw_text: row.get(6)?,
        edited_text: row.get(7)?,
        speaker: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_names(db: &Database) -> Vec<String> {
        let mut stmt = db
            .connection()
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .expect("prepare");
        let rows = stmt.query_map([], |row| row.get::<_, String>(0)).expect("query");
        rows.map(|r| r.expect("row")).collect()
    }

    #[test]
    fn schema_initializes_all_tables() {
        let db = Database::open_in_memory().expect("open");
        let tables = table_names(&db);
        for expected in ["jobs", "chunks", "models", "runs", "segments"] {
            assert!(
                tables.iter().any(|t| t == expected),
                "missing table {expected} in {tables:?}"
            );
        }
        // initialize() is idempotent
        db.initialize().expect("re-initialize");
    }

    #[test]
    fn job_crud_lifecycle() {
        let db = Database::open_in_memory().expect("open");
        let job = db.create_job("/audio/khutba.mp3").expect("create");
        assert_eq!(job.status, JobStatus::Queued);
        assert!(job.duration_ms.is_none());

        let fetched = db.get_job(&job.id).expect("get");
        assert_eq!(fetched, job);

        let job = db
            .update_job_status(&job.id, JobStatus::Preprocessing, None)
            .expect("update");
        assert_eq!(job.status, JobStatus::Preprocessing);

        let job = db.set_job_duration(&job.id, 5_400_000).expect("duration");
        assert_eq!(job.duration_ms, Some(5_400_000));

        let job = db
            .update_job_status(&job.id, JobStatus::Failed, Some("ffmpeg missing"))
            .expect("fail");
        assert_eq!(job.status, JobStatus::Failed);
        assert_eq!(job.error.as_deref(), Some("ffmpeg missing"));
        assert!(job.status.is_terminal());

        assert_eq!(db.list_jobs().expect("list").len(), 1);
        assert!(db.delete_job(&job.id).expect("delete"));
        assert!(matches!(
            db.get_job(&job.id),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            db.update_job_status("missing", JobStatus::Cancelled, None),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn chunks_store_offsets_in_order() {
        let db = Database::open_in_memory().expect("open");
        let job = db.create_job("/audio/long.wav").expect("create job");
        let spans = [
            ChunkSpan {
                chunk_index: 0,
                start_ms: 0,
                end_ms: 60_000,
            },
            ChunkSpan {
                chunk_index: 1,
                start_ms: 58_000,
                end_ms: 118_000,
            },
            ChunkSpan {
                chunk_index: 2,
                start_ms: 116_000,
                end_ms: 150_000,
            },
        ];
        for (i, span) in spans.iter().enumerate() {
            db.insert_chunk(&job.id, span, Some(&format!("chunk_{i:04}.wav")))
                .expect("insert chunk");
        }

        let chunks = db.list_chunks(&job.id).expect("list chunks");
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].start_ms, 0);
        assert_eq!(chunks[0].end_ms, 60_000);
        assert_eq!(chunks[1].start_ms, 58_000);
        assert_eq!(chunks[2].end_ms, 150_000);
        assert_eq!(
            chunks[2].audio_path.as_deref(),
            Some("chunk_0002.wav")
        );
        assert_eq!(chunks[0].duration_ms(), 60_000);

        // Deleting the job removes its chunks.
        db.delete_job(&job.id).expect("delete job");
        assert!(db.list_chunks(&job.id).expect("list").is_empty());
    }

    #[test]
    fn multiple_runs_per_job_keep_transcripts_separate() {
        let db = Database::open_in_memory().expect("open");
        let job = db.create_job("/audio/khutba.mp3").expect("create job");

        let mut model_a = ModelMetadata::new("whisper-small-mm", "my");
        model_a.version = Some("1.0".to_string());
        let model_b = ModelMetadata::new("wav2vec2-burmese", "my");
        db.save_model(&model_a).expect("save model a");
        db.save_model(&model_b).expect("save model b");

        let run_a = db
            .create_run(&job.id, Some(&model_a.id))
            .expect("run a");
        let run_b = db
            .create_run(&job.id, Some(&model_b.id))
            .expect("run b");
        db.update_run_status(&run_a.id, RunStatus::Running, None)
            .expect("update run");

        let chunk = db
            .insert_chunk(
                &job.id,
                &ChunkSpan {
                    chunk_index: 0,
                    start_ms: 0,
                    end_ms: 60_000,
                },
                None,
            )
            .expect("chunk");

        db.insert_segment(&run_a.id, Some(chunk.id), 0, 0, 60_000, "model a text")
            .expect("segment a");
        db.insert_segment(&run_b.id, Some(chunk.id), 0, 0, 60_000, "model b text")
            .expect("segment b");

        let runs = db.list_runs(&job.id).expect("list runs");
        assert_eq!(runs.len(), 2);
        // Runs created in the same millisecond tie-break on their random ids,
        // so assert membership rather than a fixed order.
        let model_ids: Vec<&str> = runs.iter().filter_map(|r| r.model_id.as_deref()).collect();
        assert!(model_ids.contains(&model_a.id.as_str()));
        assert!(model_ids.contains(&model_b.id.as_str()));
        assert_eq!(
            db.get_run(&run_a.id).expect("get run").status,
            RunStatus::Running
        );
        assert_eq!(db.list_segments(&run_a.id).unwrap().len(), 1);
        assert_eq!(db.list_segments(&run_b.id).unwrap().len(), 1);

        let models = db.list_models().expect("list models");
        assert_eq!(models.len(), 2);

        // Upsert updates model metadata without adding a row.
        let mut updated = model_a.clone();
        updated.description = Some("updated".to_string());
        db.save_model(&updated).expect("upsert");
        assert_eq!(db.list_models().unwrap().len(), 2);
        assert_eq!(
            db.get_model(&model_a.id).unwrap().description.as_deref(),
            Some("updated")
        );

        // Removing the model clears the run's model reference instead of deleting the run.
        db.delete_model(&model_b.id).expect("delete model");
        assert!(db.get_run(&run_b.id).expect("run b").model_id.is_none());
    }

    #[test]
    fn updating_edited_text_preserves_raw_text() {
        let db = Database::open_in_memory().expect("open");
        let job = db.create_job("/audio/khutba.mp3").expect("job");
        let run = db.create_run(&job.id, None).expect("run");
        let segment = db
            .insert_segment(&run.id, None, 0, 0, 60_000, "မင်္ဂလာပါ")
            .expect("segment");
        assert!(segment.edited_text.is_none());

        let updated = db
            .update_segment_edited_text(segment.id, Some("မင်္ဂလာပါခင်ဗျာ"))
            .expect("edit");
        assert_eq!(updated.raw_text, "မင်္ဂလာပါ");
        assert_eq!(updated.edited_text.as_deref(), Some("မင်္ဂလာပါခင်ဗျာ"));
        assert_eq!(updated.display_text(), "မင်္ဂလာပါခင်ဗျာ");

        // Clearing the edit falls back to the untouched raw text.
        let cleared = db
            .update_segment_edited_text(segment.id, None)
            .expect("clear");
        assert_eq!(cleared.raw_text, "မင်္ဂလာပါ");
        assert!(cleared.edited_text.is_none());
        assert_eq!(cleared.display_text(), "မင်္ဂလာပါ");

        // Raw text survives a reload from the database.
        let reloaded = db.get_segment(segment.id).expect("reload");
        assert_eq!(reloaded.raw_text, "မင်္ဂလာပါ");

        assert!(matches!(
            db.update_segment_edited_text(9_999, Some("x")),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn speaker_label_can_be_set_and_preserves_raw_text() {
        let db = Database::open_in_memory().expect("open");
        let job = db.create_job("/audio/khutba.mp3").expect("job");
        let run = db.create_run(&job.id, None).expect("run");
        let segment = db
            .insert_segment(&run.id, None, 0, 0, 60_000, "မင်္ဂလာပါ")
            .expect("segment");
        assert!(segment.speaker.is_none());

        let updated = db
            .update_segment_speaker(segment.id, Some("Speaker 1"))
            .expect("speaker");
        assert_eq!(updated.speaker.as_deref(), Some("Speaker 1"));
        assert_eq!(updated.raw_text, "မင်္ဂလာပါ");
        assert_eq!(
            db.list_segments(&run.id).expect("list")[0]
                .speaker
                .as_deref(),
            Some("Speaker 1")
        );

        let cleared = db
            .update_segment_speaker(segment.id, None)
            .expect("clear speaker");
        assert!(cleared.speaker.is_none());
        assert!(matches!(
            db.update_segment_speaker(9_999, Some("x")),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn segments_are_returned_in_transcript_order() {
        let db = Database::open_in_memory().expect("open");
        let job = db.create_job("/audio/long.wav").expect("job");
        let run = db.create_run(&job.id, None).expect("run");

        // Insert out of order to prove the query sorts.
        db.insert_segment(&run.id, None, 1, 58_000, 118_000, "second")
            .expect("insert");
        db.insert_segment(&run.id, None, 2, 116_000, 150_000, "third")
            .expect("insert");
        db.insert_segment(&run.id, None, 0, 0, 60_000, "first")
            .expect("insert");

        let segments = db.list_segments(&run.id).expect("list");
        let texts: Vec<&str> = segments.iter().map(|s| s.raw_text.as_str()).collect();
        assert_eq!(texts, vec!["first", "second", "third"]);
        assert!(segments.windows(2).all(|w| w[0].chunk_index < w[1].chunk_index));

        // Deleting a run removes its segments.
        db.delete_run(&run.id).expect("delete run");
        assert!(db.list_segments(&run.id).expect("list").is_empty());
    }
}
