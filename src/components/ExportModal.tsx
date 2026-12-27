import { useState } from "react";

import { api, errorMessage } from "../api";
import {
  defaultExportOptions,
  type Encoding,
  type ExportFormat,
  type ExportOptions,
} from "../types";
import type { ToastData } from "./Toast";

interface Props {
  jobId: string;
  runId: string;
  onClose: () => void;
  onExported: (path: string) => void;
  notify: (kind: ToastData["kind"], message: string) => void;
}

const FORMATS: { value: ExportFormat; label: string; description: string }[] = [
  { value: "srt", label: "SRT", description: "Subtitle cues with timestamps" },
  { value: "txt", label: "TXT", description: "Plain text transcript" },
  { value: "json", label: "JSON", description: "Structured payload for tools" },
  { value: "docx", label: "DOCX", description: "Word document with Myanmar font" },
];

export default function ExportModal({ jobId, runId, onClose, onExported, notify }: Props) {
  const [format, setFormat] = useState<ExportFormat>("srt");
  const [encoding, setEncoding] = useState<Encoding>("unicode");
  const [useEdited, setUseEdited] = useState(true);
  const [cleanup, setCleanup] = useState(true);
  const [includeMetadata, setIncludeMetadata] = useState(true);
  const [includeTimestamps, setIncludeTimestamps] = useState(true);
  const [includeSpeakers, setIncludeSpeakers] = useState(true);
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);

  const choosePath = async () => {
    try {
      const picked = await api.pickSavePath(`transcript.${format}`);
      if (picked) setPath(picked);
    } catch (error) {
      notify("error", `Could not open save dialog: ${errorMessage(error)}`);
    }
  };

  const handleExport = async () => {
    if (!path.trim()) {
      notify("error", "Choose a save location first.");
      return;
    }
    let finalPath = path.trim();
    if (!finalPath.toLowerCase().endsWith(`.${format}`)) {
      finalPath = `${finalPath}.${format}`;
    }
    const options: ExportOptions = {
      ...defaultExportOptions(),
      encoding,
      use_edited_text: useEdited,
      cleanup_text: cleanup,
      include_metadata: includeMetadata,
      include_timestamps: includeTimestamps,
      include_speakers: includeSpeakers,
    };
    setBusy(true);
    try {
      const written = await api.exportTranscript(jobId, runId, format, options, finalPath);
      onExported(written);
      onClose();
    } catch (error) {
      notify("error", `Export failed: ${errorMessage(error)}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Export transcript">
      <div className="modal">
        <div className="modal-header">
          <h2>Export transcript</h2>
          <button type="button" className="btn ghost small" onClick={onClose} disabled={busy}>
            Close
          </button>
        </div>

        <div className="modal-body">
          <fieldset className="option-group">
            <legend>Format</legend>
            <div className="format-grid">
              {FORMATS.map((item) => (
                <button
                  key={item.value}
                  type="button"
                  className={`format-option ${format === item.value ? "active" : ""}`}
                  onClick={() => setFormat(item.value)}
                >
                  <strong>{item.label}</strong>
                  <span className="muted">{item.description}</span>
                </button>
              ))}
            </div>
          </fieldset>

          <fieldset className="option-group">
            <legend>Script &amp; text source</legend>
            <div className="row gap wrap">
              <label className="field">
                <span className="field-label">Encoding</span>
                <select
                  value={encoding}
                  onChange={(event) => setEncoding(event.target.value as Encoding)}
                >
                  <option value="unicode">Unicode (recommended)</option>
                  <option value="zawgyi">Zawgyi (legacy viewers)</option>
                </select>
              </label>
              <label className="field">
                <span className="field-label">Segment text</span>
                <select
                  value={useEdited ? "edited" : "raw"}
                  onChange={(event) => setUseEdited(event.target.value === "edited")}
                >
                  <option value="edited">Edited text when available</option>
                  <option value="raw">Raw model output only</option>
                </select>
              </label>
            </div>
          </fieldset>

          <fieldset className="option-group">
            <legend>Include</legend>
            <div className="checkbox-grid">
              <label className="toggle">
                <input
                  type="checkbox"
                  checked={includeMetadata}
                  onChange={(event) => setIncludeMetadata(event.target.checked)}
                />
                <span>Metadata header</span>
              </label>
              <label className="toggle">
                <input
                  type="checkbox"
                  checked={includeTimestamps}
                  onChange={(event) => setIncludeTimestamps(event.target.checked)}
                />
                <span>Timestamps</span>
              </label>
              <label className="toggle">
                <input
                  type="checkbox"
                  checked={includeSpeakers}
                  onChange={(event) => setIncludeSpeakers(event.target.checked)}
                />
                <span>Speaker labels</span>
              </label>
              <label className="toggle">
                <input
                  type="checkbox"
                  checked={cleanup}
                  onChange={(event) => setCleanup(event.target.checked)}
                />
                <span>Clean whitespace / punctuation</span>
              </label>
            </div>
          </fieldset>

          <div className="row gap">
            <label className="field grow">
              <span className="field-label">Save to</span>
              <input
                type="text"
                value={path}
                readOnly
                placeholder="Choose a destination file…"
              />
            </label>
            <button type="button" className="btn secondary" onClick={() => void choosePath()}>
              Choose…
            </button>
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn secondary" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button
            type="button"
            className="btn primary"
            onClick={() => void handleExport()}
            disabled={busy || !path}
          >
            {busy ? "Exporting…" : `Export ${format.toUpperCase()}`}
          </button>
        </div>
      </div>
    </div>
  );
}
