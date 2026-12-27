import { basename, formatDateTime, formatDuration, statusLabel } from "../api";
import type { TranscriptionJob } from "../types";

interface Props {
  jobs: TranscriptionJob[];
  loading: boolean;
  onOpenJob: (jobId: string) => void;
  onRefresh: () => void;
}

export default function JobsHistory({ jobs, loading, onOpenJob, onRefresh }: Props) {
  return (
    <section className="card">
      <div className="card-header">
        <h2>Jobs history</h2>
        <button type="button" className="btn secondary small" onClick={onRefresh} disabled={loading}>
          {loading ? "Refreshing…" : "Refresh"}
        </button>
      </div>

      {jobs.length === 0 ? (
        <p className="empty-state">
          No transcription jobs yet. Start one from the <strong>Transcribe</strong> tab.
        </p>
      ) : (
        <ul className="job-list">
          {jobs.map((job) => (
            <li key={job.id}>
              <button type="button" className="job-row" onClick={() => onOpenJob(job.id)}>
                <span className="job-main">
                  <strong className="file-name" title={job.source_path}>
                    {basename(job.source_path)}
                  </strong>
                  <span className="muted job-sub">
                    {formatDuration(job.duration_ms)} · {formatDateTime(job.created_at)}
                  </span>
                </span>
                <span className={`badge status-${job.status}`}>{statusLabel(job.status)}</span>
                <span className="job-open">Open →</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
