import type { ExportFormat } from "./types";

const TRANSCRIPT_EXTENSIONS = ["srt", "txt", "json", "docx"];

/** Normalize only the last known extension, keeping the rest of the path intact. */
export function normalizeExportPath(path: string, format: ExportFormat): string {
  const basenameStart = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1;
  const dot = path.lastIndexOf(".");
  const extension = dot > basenameStart ? path.slice(dot + 1).toLowerCase() : "";

  if (extension === format) return path;
  if (TRANSCRIPT_EXTENSIONS.includes(extension)) {
    return `${path.slice(0, dot)}.${format}`;
  }

  return `${path}.${format}`;
}
