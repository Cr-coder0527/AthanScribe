import Icon from "./Icon";

interface ToastData {
  kind: "success" | "error" | "info";
  message: string;
  title?: string;
}

interface Props {
  toast: ToastData | null;
  onDismiss: () => void;
}

const DEFAULT_TITLE: Record<ToastData["kind"], string> = {
  success: "Saved",
  error: "Something went wrong",
  info: "Notice",
};

export default function Toast({ toast, onDismiss }: Props) {
  if (!toast) return null;
  const icon = toast.kind === "success" ? "checkCircle" : toast.kind === "error" ? "xCircle" : "info";
  return (
    <div className={`toast toast-${toast.kind}`} role={toast.kind === "error" ? "alert" : "status"}>
      <span className="toast-icon">
        <Icon name={icon} size={18} />
      </span>
      <div className="toast-body">
        <strong>{toast.title ?? DEFAULT_TITLE[toast.kind]}</strong>
        <span className="toast-detail">{toast.message}</span>
      </div>
      <button type="button" className="toast-close" onClick={onDismiss} aria-label="Dismiss">
        <Icon name="close" size={14} />
      </button>
    </div>
  );
}

export type { ToastData };
