import { basename, formatDuration } from "../api";
import type { AudioProbe, ModelMetadata } from "../types";

interface Props {
  filePath: string | null;
  probe: AudioProbe | null;
  probing: boolean;
  models: ModelMetadata[];
  modelChoice: string;
  starting: boolean;
  onPick: () => void;
  onClear: () => void;
  onModelChoice: (value: string) => void;
  onStart: () => void;
}

export default function AudioDropzone({
  filePath,
  probe,
  probing,
  models,
  modelChoice,
  starting,
  onPick,
  onClear,
  onModelChoice,
  onStart,
}: Props) {
  const installedModels = models.filter((model) => model.installed);

  return (
    <section className="card audio-dropzone">
      <div className="card-header">
        <h2>Audio source</h2>
        <span className="muted">WAV · MP3 · M4A · FLAC · OGG</span>
      </div>

      {filePath ? (
        <div className="file-summary">
          <div className="file-icon" aria-hidden="true">
            ♪
          </div>
          <div className="file-meta">
            <strong className="file-name" title={filePath}>
              {basename(filePath)}
            </strong>
            <span className="file-path" title={filePath}>
              {filePath}
            </span>
            <span className="muted">
              {probing
                ? "Probing duration…"
                : probe
                  ? `${formatDuration(probe.duration_ms)} · ${probe.sample_rate} Hz · ${probe.channels} ch · ${probe.format_name}`
                  : "Duration not available"}
            </span>
          </div>
          <div className="file-actions">
            <button type="button" className="btn secondary" onClick={onPick} disabled={starting}>
              Change…
            </button>
            <button type="button" className="btn ghost" onClick={onClear} disabled={starting}>
              Clear
            </button>
          </div>
        </div>
      ) : (
        <button type="button" className="dropzone-empty" onClick={onPick} disabled={starting}>
          <span className="dropzone-glyph" aria-hidden="true">
            ⇪
          </span>
          <span>
            <strong>Choose an audio file</strong>
            <span className="muted">Pick a local recording to transcribe</span>
          </span>
        </button>
      )}

      <div className="row gap">
        <label className="field grow">
          <span className="field-label">Transcription engine</span>
          <select
            value={modelChoice}
            onChange={(event) => onModelChoice(event.target.value)}
            disabled={starting}
          >
            <option value="mock">MockTranscriber (offline test output)</option>
            {installedModels.map((model) => (
              <option key={model.id} value={model.id}>
                {model.name}
                {model.source_kind !== "catalog" ? " (custom)" : ""}
              </option>
            ))}
          </select>
        </label>
        <div className="start-area">
          <button
            type="button"
            className="btn primary"
            onClick={onStart}
            disabled={!filePath || starting || probing}
          >
            {starting ? "Starting…" : "Start transcription"}
          </button>
        </div>
      </div>

      {installedModels.length === 0 ? (
        <p className="hint">
          No local models installed yet — download one in the <strong>Models</strong> tab. ONNX CTC
          models run natively (no Python); other backends use the Python sidecar
          (<code>python3</code> plus the backend&apos;s packages). MockTranscriber always works
          offline.
        </p>
      ) : (
        <p className="hint">
          ONNX CTC models with a vocabulary run natively (no Python). Other backends use the
          Python sidecar (<code>python3</code> and backend packages; override with{" "}
          <code>ATHANSCRIBE_PYTHON</code> / <code>ATHANSCRIBE_SIDECAR_SCRIPT</code>).
        </p>
      )}
    </section>
  );
}
