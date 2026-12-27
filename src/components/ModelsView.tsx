import { useState } from "react";

import { api, errorMessage, formatBytes } from "../api";
import type {
  CustomModelSpec,
  DownloadProgress,
  ModelBackend,
  ModelMetadata,
  ModelSourceKind,
} from "../types";
import type { ToastData } from "./Toast";

interface Props {
  models: ModelMetadata[];
  progress: Record<string, DownloadProgress>;
  downloading: Record<string, boolean>;
  onDownload: (modelId: string) => void;
  onCancel: (modelId: string) => void;
  onRefresh: () => void;
  onRegisterCustom: (spec: CustomModelSpec) => Promise<boolean>;
  onRemoveCustom: (modelId: string) => void;
  notify: (kind: ToastData["kind"], message: string) => void;
}

const BACKEND_LABELS: Record<ModelBackend, string> = {
  gguf: "GGUF · local runner",
  onnx: "ONNX · native (no Python)",
  seamless: "Seamless · Python sidecar",
  custom_sidecar: "Custom sidecar",
};

function backendLabel(model: ModelMetadata): string {
  if (model.backend === "onnx" && !model.vocab_path) {
    return "ONNX · sidecar (no vocab.json)";
  }
  return model.backend ? BACKEND_LABELS[model.backend] : "Unknown backend";
}

const BACKEND_OPTIONS: { value: ModelBackend; label: string }[] = [
  { value: "onnx", label: "ONNX (sidecar ONNX runtime)" },
  { value: "gguf", label: "GGUF (whisper.cpp)" },
  { value: "seamless", label: "Seamless (Python sidecar)" },
  { value: "custom_sidecar", label: "Custom sidecar script" },
];

const SOURCE_LABELS: Record<ModelSourceKind, string> = {
  catalog: "Catalog",
  local_file: "Local file",
  local_dir: "Local folder",
  hf_repo: "Hugging Face repo",
};

export default function ModelsView({
  models,
  progress,
  downloading,
  onDownload,
  onCancel,
  onRefresh,
  onRegisterCustom,
  onRemoveCustom,
  notify,
}: Props) {
  const [formOpen, setFormOpen] = useState(false);
  const [name, setName] = useState("");
  const [sourceKind, setSourceKind] = useState<ModelSourceKind>("local_file");
  const [backend, setBackend] = useState<ModelBackend>("onnx");
  const [modelPath, setModelPath] = useState("");
  const [vocabPath, setVocabPath] = useState("");
  const [extraArgs, setExtraArgs] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const chooseModelPath = async () => {
    try {
      const picked =
        sourceKind === "local_dir" ? await api.pickModelDirectory() : await api.pickModelFile();
      if (picked) setModelPath(picked);
    } catch (error) {
      notify("error", `Could not open picker: ${errorMessage(error)}`);
    }
  };

  const chooseVocabPath = async () => {
    try {
      const picked = await api.pickVocabFile();
      if (picked) setVocabPath(picked);
    } catch (error) {
      notify("error", `Could not open picker: ${errorMessage(error)}`);
    }
  };

  const resetForm = () => {
    setName("");
    setSourceKind("local_file");
    setBackend("onnx");
    setModelPath("");
    setVocabPath("");
    setExtraArgs("");
  };

  const canSubmit = name.trim().length > 0 && modelPath.trim().length > 0 && !submitting;

  const handleSubmit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    try {
      const spec: CustomModelSpec = {
        name: name.trim(),
        backend,
        source_kind: sourceKind,
        model_path: modelPath.trim(),
        vocab_path: vocabPath.trim() ? vocabPath.trim() : null,
        extra_args: extraArgs.trim() ? extraArgs.trim() : null,
        language: "my",
      };
      const ok = await onRegisterCustom(spec);
      if (ok) {
        resetForm();
        setFormOpen(false);
      }
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <section className="card">
      <div className="card-header">
        <h2>Models</h2>
        <div className="row gap">
          <button
            type="button"
            className="btn primary small"
            onClick={() => setFormOpen((open) => !open)}
          >
            {formOpen ? "Close custom model form" : "Add custom model"}
          </button>
          <button type="button" className="btn secondary small" onClick={onRefresh}>
            Refresh
          </button>
        </div>
      </div>

      <p className="license-note">
        <strong>License &amp; catalog note:</strong> weights marked CC BY-NC 4.0 are for
        non-commercial use only; re-check each model&apos;s upstream license before redistribution
        or commercial use. Unverified catalog entries say so in their description. ONNX CTC models
        with a <code>vocab.json</code> run natively inside the app (ONNX Runtime, no Python);
        Seamless, GGUF, Whisper-ONNX and custom sidecar models use the Python sidecar
        (<code>python3</code> + the backend&apos;s packages) — missing runtimes surface as actionable
        job errors.
      </p>

      {formOpen && (
        <div className="custom-model-form">
          <h3>Register a bring-your-own model</h3>
          <p className="hint">
            Run any local or Hugging Face ASR model through the sidecar. Local files/folders must
            exist on this machine; Hugging Face ids look like <code>owner/repo</code> and are
            resolved by the backend at transcription time. Backend <code>custom_sidecar</code>{" "}
            requires <code>ATHANSCRIBE_SIDECAR_SCRIPT</code> to point at your own runner script.
          </p>

          <div className="row gap wrap">
            <label className="field grow">
              <span className="field-label">Display name</span>
              <input
                type="text"
                value={name}
                placeholder="My Burmese model"
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <label className="field">
              <span className="field-label">Source</span>
              <select
                value={sourceKind}
                onChange={(event) => {
                  setSourceKind(event.target.value as ModelSourceKind);
                  setModelPath("");
                }}
              >
                <option value="local_file">Local model file</option>
                <option value="local_dir">Local model folder</option>
                <option value="hf_repo">Hugging Face repo</option>
              </select>
            </label>
            <label className="field">
              <span className="field-label">Backend</span>
              <select
                value={backend}
                onChange={(event) => setBackend(event.target.value as ModelBackend)}
              >
                {BACKEND_OPTIONS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="row gap">
            <label className="field grow">
              <span className="field-label">
                {sourceKind === "hf_repo"
                  ? "Hugging Face repo id"
                  : sourceKind === "local_dir"
                    ? "Model folder"
                    : "Model file"}
              </span>
              {sourceKind === "hf_repo" ? (
                <input
                  type="text"
                  value={modelPath}
                  placeholder="owner/repo"
                  onChange={(event) => setModelPath(event.target.value)}
                />
              ) : (
                <input
                  type="text"
                  value={modelPath}
                  placeholder={sourceKind === "local_dir" ? "/path/to/model-folder" : "/path/to/model.onnx"}
                  onChange={(event) => setModelPath(event.target.value)}
                />
              )}
            </label>
            {sourceKind !== "hf_repo" && (
              <button type="button" className="btn secondary" onClick={() => void chooseModelPath()}>
                Choose…
              </button>
            )}
          </div>

          <div className="row gap">
            <label className="field grow">
              <span className="field-label">Vocabulary file (optional)</span>
              <input
                type="text"
                value={vocabPath}
                placeholder="/path/to/vocab.json"
                onChange={(event) => setVocabPath(event.target.value)}
              />
            </label>
            <button type="button" className="btn secondary" onClick={() => void chooseVocabPath()}>
              Choose…
            </button>
          </div>

          <label className="field">
            <span className="field-label">Extra sidecar arguments (optional)</span>
            <input
              type="text"
              value={extraArgs}
              placeholder="--beam 5 --hotwords 'my words'"
              onChange={(event) => setExtraArgs(event.target.value)}
            />
          </label>

          <div className="row gap">
            <button
              type="button"
              className="btn primary"
              onClick={() => void handleSubmit()}
              disabled={!canSubmit}
            >
              {submitting ? "Registering…" : "Register custom model"}
            </button>
            <button
              type="button"
              className="btn ghost"
              onClick={() => {
                resetForm();
                setFormOpen(false);
              }}
              disabled={submitting}
            >
              Cancel
            </button>
          </div>
        </div>
      )}

      {models.length === 0 ? (
        <p className="empty-state">No models registered yet.</p>
      ) : (
        <ul className="model-list">
          {models.map((model) => {
            const isCustom = model.source_kind !== "catalog";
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
                  <div className="model-badges">
                    {isCustom && <span className="badge status-queued">Custom</span>}
                    <span
                      className={`badge ${model.installed ? "status-completed" : "status-queued"}`}
                    >
                      {model.installed ? "Installed" : "Not installed"}
                    </span>
                  </div>
                </div>

                <div className="chip-row">
                  <span className="chip">{backendLabel(model)}</span>
                  <span
                    className={
                      (model.license ?? "").includes("NC") ? "chip chip-warn" : "chip"
                    }
                  >
                    License: {model.license ?? "unknown"}
                    {(model.license ?? "").includes("NC") ? " (non-commercial)" : ""}
                  </span>
                  <span className="chip">Size: {formatBytes(model.size_bytes)}</span>
                  {isCustom && (
                    <span className="chip">Source: {SOURCE_LABELS[model.source_kind]}</span>
                  )}
                </div>

                {model.installed && model.model_path && (
                  <p className="model-path" title={model.model_path}>
                    {model.model_path}
                  </p>
                )}
                {model.vocab_path && (
                  <p className="model-path" title={model.vocab_path}>
                    Vocab: {model.vocab_path}
                  </p>
                )}
                {model.extra_args && (
                  <p className="model-path" title={model.extra_args}>
                    Extra args: {model.extra_args}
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
                  {isCustom ? (
                    <button
                      type="button"
                      className="btn secondary small"
                      onClick={() => onRemoveCustom(model.id)}
                    >
                      Remove
                    </button>
                  ) : isDownloading ? (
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
