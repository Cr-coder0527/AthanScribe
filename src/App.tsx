import { useCallback, useEffect, useRef, useState } from "react";

import { api, errorMessage, formatBytes } from "./api";
import logo from "./assets/logo.png";
import AudioDropzone from "./components/AudioDropzone";
import ExportModal from "./components/ExportModal";
import JobProgressBar from "./components/JobProgressBar";
import JobsHistory from "./components/JobsHistory";
import ModelsView from "./components/ModelsView";
import Toast, { type ToastData } from "./components/Toast";
import TranscriptEditor from "./components/TranscriptEditor";
import type {
  AppInfo,
  AudioProbe,
  CustomModelSpec,
  DownloadProgress,
  JobTranscript,
  ModelActionResult,
  ModelMetadata,
  PipelineStage,
  ProgressEvent,
  TranscriptSegment,
  TranscriptionJob,
} from "./types";

type Tab = "workspace" | "jobs" | "models";

const TERMINAL_STAGES: PipelineStage[] = ["completed", "failed", "cancelled"];

function isTerminal(stage: PipelineStage): boolean {
  return TERMINAL_STAGES.includes(stage);
}

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [tab, setTab] = useState<Tab>("workspace");
  const [toast, setToast] = useState<ToastData | null>(null);

  const [jobs, setJobs] = useState<TranscriptionJob[]>([]);
  const [jobsLoading, setJobsLoading] = useState(false);
  const [models, setModels] = useState<ModelMetadata[]>([]);

  const [selectedJobId, setSelectedJobId] = useState<string | null>(null);
  const [transcript, setTranscript] = useState<JobTranscript | null>(null);
  const selectedJobIdRef = useRef<string | null>(null);

  const [activeJobId, setActiveJobId] = useState<string | null>(null);
  const [jobProgress, setJobProgress] = useState<Record<string, ProgressEvent>>({});
  // Jobs started from this UI that use an installed model, keyed by job id.
  const [activeModelJobs, setActiveModelJobs] = useState<Record<string, string>>({});
  const finishedJobIdsRef = useRef<Set<string>>(new Set());

  const [downloadProgress, setDownloadProgress] = useState<Record<string, DownloadProgress>>({});
  const [downloading, setDownloading] = useState<Record<string, boolean>>({});

  const [audioPath, setAudioPath] = useState<string | null>(null);
  const [audioProbe, setAudioProbe] = useState<AudioProbe | null>(null);
  const [probing, setProbing] = useState(false);
  const [modelChoice, setModelChoice] = useState("mock");
  const [starting, setStarting] = useState(false);
  const [exportOpen, setExportOpen] = useState(false);

  const notify = useCallback((kind: ToastData["kind"], message: string) => {
    setToast({ kind, message });
  }, []);

  useEffect(() => {
    selectedJobIdRef.current = selectedJobId;
  }, [selectedJobId]);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 6000);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const refreshJobs = useCallback(async () => {
    setJobsLoading(true);
    try {
      setJobs(await api.listJobs());
    } catch (error) {
      notify("error", `Could not load jobs: ${errorMessage(error)}`);
    } finally {
      setJobsLoading(false);
    }
  }, [notify]);

  const refreshModels = useCallback(async () => {
    try {
      setModels(await api.listModels());
    } catch (error) {
      notify("error", `Could not load models: ${errorMessage(error)}`);
    }
  }, [notify]);

  const openJob = useCallback(
    async (jobId: string) => {
      try {
        const data = await api.getJobTranscript(jobId);
        setTranscript(data);
        setSelectedJobId(jobId);
        setTab("workspace");
        setExportOpen(false);
      } catch (error) {
        notify("error", `Could not load transcript: ${errorMessage(error)}`);
      }
    },
    [notify],
  );

  useEffect(() => {
    void (async () => {
      try {
        setInfo(await api.appInfo());
      } catch (error) {
        notify("error", `Backend unavailable: ${errorMessage(error)}`);
      }
    })();
    void refreshJobs();
    void refreshModels();
  }, [notify, refreshJobs, refreshModels]);

  useEffect(() => {
    let active = true;
    const unlisteners: Array<() => void> = [];

    void (async () => {
      try {
        unlisteners.push(
          await api.onJobProgress((payload) => {
            if (!active) return;
            setJobProgress((prev) => ({ ...prev, [payload.job_id]: payload.event }));
            const stage = payload.event.stage;
            if (!isTerminal(stage)) return;

            setActiveJobId((current) => (current === payload.job_id ? null : current));
            finishedJobIdsRef.current.add(payload.job_id);
            setActiveModelJobs((prev) => {
              if (!(payload.job_id in prev)) return prev;
              const next = { ...prev };
              delete next[payload.job_id];
              return next;
            });
            void refreshJobs();
            if (stage === "failed") {
              notify("error", `Transcription failed: ${payload.event.message ?? "unknown error"}`);
            } else if (stage === "cancelled") {
              notify("info", "Transcription cancelled.");
            }
            if (selectedJobIdRef.current === payload.job_id) {
              void openJob(payload.job_id);
            }
          }),
        );

        unlisteners.push(
          await api.onModelDownloadProgress((payload) => {
            if (!active) return;
            setDownloadProgress((prev) => ({ ...prev, [payload.model_id]: payload.progress }));
          }),
        );

        unlisteners.push(
          await api.onModelDownloadFinished((payload) => {
            if (!active) return;
            setDownloading((prev) => {
              const next = { ...prev };
              delete next[payload.model_id];
              return next;
            });
            setDownloadProgress((prev) => {
              const next = { ...prev };
              delete next[payload.model_id];
              return next;
            });
            void refreshModels();
            if (payload.success) {
              notify("success", `Model installed${payload.model ? `: ${payload.model.name}` : ""}.`);
            } else if ((payload.error ?? "").toLowerCase().includes("cancel")) {
              notify("info", "Model download cancelled.");
            } else {
              notify("error", `Model download failed: ${payload.error ?? "unknown error"}`);
            }
          }),
        );
      } catch (error) {
        if (active) {
          notify("error", `Could not subscribe to backend events: ${errorMessage(error)}`);
        }
      }
    })();

    return () => {
      active = false;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [notify, openJob, refreshJobs, refreshModels]);

  const handlePickAudio = async () => {
    try {
      const path = await api.pickAudioFile();
      if (!path) return;
      setAudioPath(path);
      setAudioProbe(null);
      setProbing(true);
      try {
        setAudioProbe(await api.probeAudioFile(path));
      } catch (error) {
        notify("error", `Could not probe audio file: ${errorMessage(error)}`);
      } finally {
        setProbing(false);
      }
    } catch (error) {
      notify("error", `Could not open file picker: ${errorMessage(error)}`);
    }
  };

  const handleStartJob = async () => {
    if (!audioPath) return;
    setStarting(true);
    try {
      const modelId = modelChoice === "mock" ? null : modelChoice;
      const job = await api.createAndStartJob(audioPath, modelId);
      setActiveJobId(job.id);
      if (modelId && !finishedJobIdsRef.current.has(job.id)) {
        setActiveModelJobs((prev) => ({ ...prev, [job.id]: modelId }));
      }
      setSelectedJobId(job.id);
      setTranscript(null);
      setJobProgress((prev) => ({
        ...prev,
        [job.id]: {
          stage: "preprocessing",
          current_chunk: 0,
          total_chunks: 0,
          percent: 0,
          message: null,
        },
      }));
      setTab("workspace");
      await refreshJobs();
    } catch (error) {
      notify("error", `Could not start transcription: ${errorMessage(error)}`);
    } finally {
      setStarting(false);
    }
  };

  const handleCancelJob = async () => {
    if (!activeJobId) return;
    try {
      const cancelled = await api.cancelJob(activeJobId);
      if (!cancelled) {
        notify("info", "Job is no longer running.");
      }
    } catch (error) {
      notify("error", `Could not cancel job: ${errorMessage(error)}`);
    }
  };

  const handleSegmentUpdated = useCallback((updated: TranscriptSegment) => {
    setTranscript((prev) =>
      prev
        ? { ...prev, segments: prev.segments.map((s) => (s.id === updated.id ? updated : s)) }
        : prev,
    );
  }, []);

  const handleRefreshModels = useCallback(() => {
    void refreshModels();
  }, [refreshModels]);

  const handleRegisterCustomModel = async (spec: CustomModelSpec): Promise<boolean> => {
    try {
      const model = await api.registerCustomModel(spec);
      notify("success", `Registered custom model: ${model.name}`);
      await refreshModels();
      return true;
    } catch (error) {
      notify("error", `Could not register custom model: ${errorMessage(error)}`);
      return false;
    }
  };

  const handleRemoveCustomModel = async (modelId: string): Promise<ModelActionResult> => {
    try {
      const removed = await api.removeCustomModel(modelId);
      if (!removed) {
        const message = "Model was not found in the database.";
        notify("error", message);
        return { ok: false, error: message };
      }
      notify("success", "Custom model removed.");
      await refreshModels();
      setModelChoice((current) => (current === modelId ? "mock" : current));
      return { ok: true };
    } catch (error) {
      const message = errorMessage(error);
      notify("error", `Could not remove custom model: ${message}`);
      return { ok: false, error: message };
    }
  };

  const handleUninstallModel = async (modelId: string): Promise<ModelActionResult> => {
    try {
      const result = await api.uninstallModel(modelId);
      notify(
        "success",
        `Uninstalled ${result.model.name} (freed ${formatBytes(result.freed_bytes)}).`,
      );
      await refreshModels();
      setModelChoice((current) => (current === modelId ? "mock" : current));
      return { ok: true };
    } catch (error) {
      const message = errorMessage(error);
      notify("error", `Could not uninstall model: ${message}`);
      return { ok: false, error: message };
    }
  };

  const handleDownloadModel = async (modelId: string) => {
    setDownloading((prev) => ({ ...prev, [modelId]: true }));
    setDownloadProgress((prev) => {
      const next = { ...prev };
      delete next[modelId];
      return next;
    });
    try {
      await api.downloadModel(modelId);
    } catch (error) {
      setDownloading((prev) => {
        const next = { ...prev };
        delete next[modelId];
        return next;
      });
      notify("error", `Could not start model download: ${errorMessage(error)}`);
    }
  };

  const handleCancelDownload = async (modelId: string) => {
    try {
      await api.cancelModelDownload(modelId);
    } catch (error) {
      notify("error", `Could not cancel download: ${errorMessage(error)}`);
    }
  };

  const progressToShow: ProgressEvent | null = activeJobId
    ? (jobProgress[activeJobId] ?? null)
    : selectedJobId
      ? (jobProgress[selectedJobId] ?? null)
      : null;

  const installedModels = models.filter((model) => model.installed).length;
  const activeModelIds = Object.values(activeModelJobs);

  return (
    <div className="shell">
      <header className="topbar">
        <div className="brand">
          <img className="brand-mark" src={logo} alt="" aria-hidden="true" />
          <div>
            <h1>AthanScribe</h1>
            <span className="muted">{info ? `v${info.version}` : "Burmese speech-to-text"}</span>
          </div>
        </div>

        <nav className="tabs" role="tablist" aria-label="Views">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "workspace"}
            className={tab === "workspace" ? "tab active" : "tab"}
            onClick={() => setTab("workspace")}
          >
            Transcribe
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "jobs"}
            className={tab === "jobs" ? "tab active" : "tab"}
            onClick={() => {
              setTab("jobs");
              void refreshJobs();
            }}
          >
            Jobs
            {jobs.length > 0 && <span className="tab-count">{jobs.length}</span>}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "models"}
            className={tab === "models" ? "tab active" : "tab"}
            onClick={() => {
              setTab("models");
              void refreshModels();
            }}
          >
            Models
          </button>
        </nav>
      </header>

      <main className="content">
        {tab === "workspace" && (
          <div className="stack">
            <AudioDropzone
              filePath={audioPath}
              probe={audioProbe}
              probing={probing}
              models={models}
              modelChoice={modelChoice}
              starting={starting}
              onPick={() => void handlePickAudio()}
              onClear={() => {
                setAudioPath(null);
                setAudioProbe(null);
              }}
              onModelChoice={setModelChoice}
              onStart={() => void handleStartJob()}
            />

            {progressToShow && (
              <JobProgressBar
                progress={progressToShow}
                canCancel={Boolean(activeJobId)}
                onCancel={() => void handleCancelJob()}
              />
            )}

            {transcript ? (
              <TranscriptEditor
                transcript={transcript}
                onSegmentUpdated={handleSegmentUpdated}
                notify={notify}
                onOpenExport={() => setExportOpen(true)}
              />
            ) : (
              <section className="card">
                <p className="empty-state">
                  Start a transcription or open a job from the <strong>Jobs</strong> tab to edit its
                  transcript here.
                </p>
              </section>
            )}
          </div>
        )}

        {tab === "jobs" && (
          <JobsHistory
            jobs={jobs}
            loading={jobsLoading}
            onOpenJob={(jobId) => void openJob(jobId)}
            onRefresh={() => void refreshJobs()}
          />
        )}

        {tab === "models" && (
          <ModelsView
            models={models}
            progress={downloadProgress}
            downloading={downloading}
            onDownload={(modelId) => void handleDownloadModel(modelId)}
            onCancel={(modelId) => void handleCancelDownload(modelId)}
            onRefresh={handleRefreshModels}
            onRegisterCustom={handleRegisterCustomModel}
            onRemoveCustom={handleRemoveCustomModel}
            onUninstall={handleUninstallModel}
            activeModelIds={activeModelIds}
            notify={notify}
          />
        )}
      </main>

      {exportOpen && transcript && transcript.run_id && (
        <ExportModal
          jobId={transcript.job.id}
          runId={transcript.run_id}
          onClose={() => setExportOpen(false)}
          onExported={(path) => notify("success", `Exported to ${path}`)}
          notify={notify}
        />
      )}

      <Toast toast={toast} onDismiss={() => setToast(null)} />

      <footer className="footer muted">
        <span className="burmese-sample">မင်္ဂလာပါ — AthanScribe</span>
        <span>
          {installedModels} model{installedModels === 1 ? "" : "s"} installed · MockTranscriber
          ready
        </span>
      </footer>
    </div>
  );
}
