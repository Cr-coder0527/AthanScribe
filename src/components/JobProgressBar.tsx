import type { PipelineStage, ProgressEvent } from "../types";

interface Props {
  progress: ProgressEvent;
  canCancel: boolean;
  onCancel: () => void;
}

const STAGE_LABELS: Record<PipelineStage, string> = {
  preprocessing: "Preprocessing",
  transcribing: "Transcribing",
  merging: "Merging",
  persisting: "Persisting",
  completed: "Completed",
  failed: "Failed",
  cancelled: "Cancelled",
};

export default function JobProgressBar({ progress, canCancel, onCancel }: Props) {
  const terminal =
    progress.stage === "completed" ||
    progress.stage === "failed" ||
    progress.stage === "cancelled";
  const percent = Math.max(0, Math.min(100, progress.percent));

  return (
    <section className={`card progress-card stage-${progress.stage}`}>
      <div className="progress-top">
        <div className="progress-title">
          <span className={`stage-dot stage-${progress.stage}`} aria-hidden="true" />
          <strong>{STAGE_LABELS[progress.stage]}</strong>
          {progress.total_chunks > 0 && (
            <span className="muted chunk-counter">
              chunk {Math.min(progress.current_chunk, progress.total_chunks)} /{" "}
              {progress.total_chunks}
            </span>
          )}
        </div>
        <div className="progress-actions">
          <span className="percent" aria-label="Progress percent">
            {percent}%
          </span>
          {canCancel && !terminal && (
            <button type="button" className="btn danger small" onClick={onCancel}>
              Cancel
            </button>
          )}
        </div>
      </div>

      <div
        className="progress-track"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
      >
        <div className="progress-fill" style={{ width: `${percent}%` }} />
      </div>

      {progress.message && <p className="progress-message">{progress.message}</p>}
    </section>
  );
}
