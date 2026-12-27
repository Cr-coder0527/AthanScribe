import { useEffect, useState } from "react";

import { api, basename, errorMessage, formatTimestamp } from "../api";
import type { Encoding, JobTranscript, TranscriptSegment } from "../types";
import type { ToastData } from "./Toast";

interface Props {
  transcript: JobTranscript;
  onSegmentUpdated: (segment: TranscriptSegment) => void;
  notify: (kind: ToastData["kind"], message: string) => void;
  onOpenExport: () => void;
}

type Notify = (kind: ToastData["kind"], message: string) => void;

function SegmentRow({
  segment,
  viewedText,
  encoding,
  showRaw,
  onUpdated,
  notify,
}: {
  segment: TranscriptSegment;
  viewedText: string;
  encoding: Encoding;
  showRaw: boolean;
  onUpdated: (segment: TranscriptSegment) => void;
  notify: Notify;
}) {
  const [draft, setDraft] = useState(segment.edited_text ?? segment.raw_text);
  const [speakerDraft, setSpeakerDraft] = useState(segment.speaker ?? "");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft(segment.edited_text ?? segment.raw_text);
  }, [segment.edited_text, segment.raw_text]);

  useEffect(() => {
    setSpeakerDraft(segment.speaker ?? "");
  }, [segment.speaker]);

  const editable = encoding === "unicode" && !showRaw;
  const dirty = draft !== (segment.edited_text ?? segment.raw_text);
  const hasEdit = segment.edited_text !== null;

  const saveText = async () => {
    setSaving(true);
    try {
      const nextEdited = draft === segment.raw_text ? null : draft;
      const updated = await api.updateSegmentText(segment.id, nextEdited);
      onUpdated(updated);
      notify("success", `Segment ${segment.chunk_index + 1} saved`);
    } catch (error) {
      notify("error", `Could not save segment: ${errorMessage(error)}`);
    } finally {
      setSaving(false);
    }
  };

  const resetToRaw = async () => {
    setSaving(true);
    try {
      const updated = await api.updateSegmentText(segment.id, null);
      onUpdated(updated);
      notify("success", `Segment ${segment.chunk_index + 1} reset to raw text`);
    } catch (error) {
      notify("error", `Could not reset segment: ${errorMessage(error)}`);
    } finally {
      setSaving(false);
    }
  };

  const saveSpeaker = async () => {
    const next = speakerDraft.trim();
    const normalized = next === "" ? null : next;
    if (normalized === segment.speaker) return;
    try {
      const updated = await api.updateSegmentSpeaker(segment.id, normalized);
      onUpdated(updated);
      notify("success", `Speaker updated for segment ${segment.chunk_index + 1}`);
    } catch (error) {
      notify("error", `Could not save speaker: ${errorMessage(error)}`);
    }
  };

  const copyTimestamp = async () => {
    const stamp = formatTimestamp(segment.start_ms);
    try {
      await navigator.clipboard.writeText(stamp);
      notify("info", `Copied ${stamp}`);
    } catch {
      notify("info", `Timestamp: ${stamp}`);
    }
  };

  return (
    <li className={`segment-row ${hasEdit ? "edited" : ""}`}>
      <div className="segment-meta">
        <button
          type="button"
          className="timestamp-btn"
          onClick={copyTimestamp}
          title="Click to copy timestamp"
        >
          {formatTimestamp(segment.start_ms)}
        </button>
        <span className="muted timestamp-end">→ {formatTimestamp(segment.end_ms)}</span>
        <span className="seq muted">#{segment.chunk_index + 1}</span>
        {hasEdit && <span className="edited-flag">edited</span>}
        {encoding === "zawgyi" && <span className="preview-flag">Zawgyi preview</span>}
      </div>

      <div className="segment-speaker">
        <label className="field compact">
          <span className="field-label">Speaker</span>
          <input
            type="text"
            value={speakerDraft}
            placeholder="Unassigned"
            onChange={(event) => setSpeakerDraft(event.target.value)}
            onBlur={() => void saveSpeaker()}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.currentTarget.blur();
              }
            }}
          />
        </label>
      </div>

      <div className="segment-body">
        {editable ? (
          <>
            <textarea
              className="segment-editor"
              value={draft}
              rows={Math.min(6, Math.max(2, Math.ceil(draft.length / 70)))}
              onChange={(event) => setDraft(event.target.value)}
              spellCheck={false}
            />
            <div className="segment-actions">
              <button
                type="button"
                className="btn primary small"
                onClick={() => void saveText()}
                disabled={!dirty || saving}
              >
                {saving ? "Saving…" : "Save"}
              </button>
              {hasEdit && (
                <button
                  type="button"
                  className="btn secondary small"
                  onClick={() => void resetToRaw()}
                  disabled={saving}
                >
                  Reset to raw
                </button>
              )}
              <button
                type="button"
                className="btn ghost small"
                onClick={() => setDraft(segment.raw_text)}
                disabled={draft === segment.raw_text || saving}
              >
                Copy raw into editor
              </button>
            </div>
          </>
        ) : (
          <div className="segment-preview" lang="my">
            {viewedText}
          </div>
        )}
        {showRaw && <p className="hint raw-hint">Viewing untouched raw text (read-only).</p>}
      </div>
    </li>
  );
}

export default function TranscriptEditor({
  transcript,
  onSegmentUpdated,
  notify,
  onOpenExport,
}: Props) {
  const [encoding, setEncoding] = useState<Encoding>("unicode");
  const [showRaw, setShowRaw] = useState(false);
  const [zawgyiText, setZawgyiText] = useState<Record<number, string>>({});
  const segments = transcript.segments;

  useEffect(() => {
    let cancelled = false;
    if (encoding !== "zawgyi") {
      setZawgyiText({});
      return;
    }
    const run = async () => {
      const entries: [number, string][] = [];
      for (const segment of segments) {
        const base = showRaw ? segment.raw_text : segment.edited_text ?? segment.raw_text;
        try {
          entries.push([segment.id, await api.convertMyanmarText(base, "zawgyi")]);
        } catch {
          entries.push([segment.id, base]);
        }
      }
      if (!cancelled) {
        setZawgyiText(Object.fromEntries(entries));
      }
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [encoding, showRaw, segments]);

  const runId = transcript.run_id;

  return (
    <section className="card transcript-editor">
      <div className="card-header">
        <div>
          <h2>Transcript</h2>
          <p className="muted transcript-sub">
            {basename(transcript.job.source_path)} · {segments.length} segment
            {segments.length === 1 ? "" : "s"}
            {runId ? ` · run ${runId.slice(0, 8)}` : ""}
          </p>
        </div>
        <div className="transcript-toolbar">
          <div className="segmented" role="group" aria-label="Display script">
            <button
              type="button"
              className={encoding === "unicode" ? "active" : ""}
              onClick={() => setEncoding("unicode")}
            >
              Unicode
            </button>
            <button
              type="button"
              className={encoding === "zawgyi" ? "active" : ""}
              onClick={() => setEncoding("zawgyi")}
            >
              Zawgyi
            </button>
          </div>
          <label className="toggle">
            <input
              type="checkbox"
              checked={showRaw}
              onChange={(event) => setShowRaw(event.target.checked)}
            />
            <span>View raw text</span>
          </label>
          <button
            type="button"
            className="btn primary small"
            onClick={onOpenExport}
            disabled={!runId || segments.length === 0}
          >
            Export…
          </button>
        </div>
      </div>

      {!runId || segments.length === 0 ? (
        <p className="empty-state">No transcript segments for this job yet.</p>
      ) : (
        <ul className="segment-list">
          {segments.map((segment) => {
            const base = showRaw ? segment.raw_text : segment.edited_text ?? segment.raw_text;
            const viewedText = encoding === "zawgyi" ? (zawgyiText[segment.id] ?? base) : base;
            return (
              <SegmentRow
                key={segment.id}
                segment={segment}
                viewedText={viewedText}
                encoding={encoding}
                showRaw={showRaw}
                onUpdated={onSegmentUpdated}
                notify={notify}
              />
            );
          })}
        </ul>
      )}
    </section>
  );
}
