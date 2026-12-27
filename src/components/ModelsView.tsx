import { formatBytes } from "../api";
import type { DownloadProgress, ModelBackend, ModelMetadata } from "../types";

interface Props {
  models: ModelMetadata[];
  progress: Record<string, DownloadProgress>;
  downloading: Record<string, boolean>;
  onDownload: (modelId: string) => void;
  onCancel: (modelId: string) => void;
  onRefresh: () => void;
}

const BACKEND_LABELS: Record<ModelBackend, string> = {
  gguf: "GGUF · local runner",
  onnx: "ONNX · local runner",
  python_sidecar: "Python sidecar",
};

export default function ModelsView({
  models,
  progress,
  downloading,
  onDownload,
  onCancel,
  onRefresh,
}: Props) {
  return (
    <section className="card">
      <div className="card-header">
        <h2>Open-source models</h2>
        <button type="button" className="btn secondary small" onClick={onRefresh}>
          Refresh
        </button>
      </div>

      <p className="license-note">
        <strong>License &amp; catalog note:</strong> weights marked CC BY-NC 4.0 are for
        non-commercial use only; re-check each model&apos;s upstream license before redistribution
        or commercial use. Download URLs and sizes are catalog placeholders until verified.
        Installed models run through the Python sidecar (<code>python3</code> + the backend&apos;s
        packages) — missing runtimes surface as actionable job errors.
      </p>

      {models.length === 0 ? (
        <p className="empty-state">No models registered yet.</p>
      ) : (
        <ul className="model-list">
          {models.map((model) => {
            const isDownloading = Boolean(downloading[model.id]);
            const dl = progress[model.id];
            const percent =
              dl && dl.total_bytes && dl.total_bytes > 0
                ? Math.min(100, Math.round((dl.downloaded_bytes / dl.total_bytes) * 100))
                : null;

            return (
              <li key={model.id} className="model-card">
                <div className="model-head">
                  <div>
                    <strong>{model.name}</strong>
                    <p className="muted model-desc">{model.description ?? model.id}</p>
                  </div>
                  <span className={`badge ${model.installed ? "status-completed" : "status-queued"}`}>
                    {model.installed ? "Installed" : "Not installed"}
                  </span>
                </div>

                <div className="chip-row">
                  <span className="chip">
                    {model.backend ? BACKEND_LABELS[model.backend] : "Unknown backend"}
                  </span>
                  <span
                    className={
                      (model.license ?? "").includes("NC") ? "chip chip-warn" : "chip"
                    }
                  >
                    License: {model.license ?? "unknown"}
                    {(model.license ?? "").includes("NC") ? " (non-commercial)" : ""}
                  </span>
                  <span className="chip">Size: {formatBytes(model.size_bytes)}</span>
                </div>

                {model.installed && model.path && (
                  <p className="model-path" title={model.path}>
                    {model.path}
                  </p>
                )}

                {dl && (
                  <div className="model-progress">
                    <div className="model-progress-top">
                      <span className="muted">
                        {formatBytes(dl.downloaded_bytes)}
                        {dl.total_bytes ? ` / ${formatBytes(dl.total_bytes)}` : ""}
                      </span>
                      {percent !== null && <span className="muted">{percent}%</span>}
                    </div>
                    <div
                      className="progress-track"
                      role="progressbar"
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={percent ?? 0}
                    >
                      <div
                        className={`progress-fill ${percent === null ? "indeterminate" : ""}`}
                        style={percent !== null ? { width: `${percent}%` } : undefined}
                      />
                    </div>
                  </div>
                )}

                <div className="model-actions">
                  {isDownloading ? (
                    <button
                      type="button"
                      className="btn danger small"
                      onClick={() => onCancel(model.id)}
                    >
                      Cancel download
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn primary small"
                      onClick={() => onDownload(model.id)}
                    >
                      {model.installed ? "Re-download" : "Download"}
                    </button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
