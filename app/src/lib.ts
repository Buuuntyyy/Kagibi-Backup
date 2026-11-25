// Types partagés avec le cœur Rust, et petites fonctions de mise en forme.

import { open } from "@tauri-apps/plugin-dialog";

export type Schedule =
  | { kind: "daily"; time: string }
  | { kind: "weekly"; day: number; time: string }
  | { kind: "manual" };

export type JobKind = "protected" | "simple";

export interface RunStatus {
  at: number;
  ok: boolean;
  message: string;
  lastSuccess?: number | null;
}

/** Anciennes versions d'une copie ; `days` null : sans limite. */
export interface CopyVersions {
  days: number | null;
}

/** Nombre de versions gardées par une sauvegarde sécurisée, quand on le choisit. */
export interface Retention {
  latest: number;
  daily: number;
  weekly: number;
  monthly: number;
  annual: number;
}

export interface Job {
  id: string;
  kind: JobKind;
  name: string;
  repoDir: string;
  sources: string[];
  schedule: Schedule;
  createdAt: number;
  versions?: CopyVersions | null;
  retention?: Retention | null;
  lastRun?: RunStatus | null;
  overdue?: string | null;
  scheduled: boolean;
}

export interface Snapshot {
  id: string;
  source: { path: string; host?: string; userName?: string };
  startTime: string;
  stats?: { totalSize: number; fileCount: number; errorCount: number };
}

export interface Drive {
  root: string;
  label: string;
  kind: "removable" | "fixed" | "network";
  system: boolean;
  free?: number | null;
  total?: number | null;
}

/** Dossier synchronisé avec un service en ligne (OneDrive, Google Drive, Dropbox…). */
export interface CloudFolder {
  provider: "onedrive" | "googledrive" | "dropbox" | "nextcloud" | "icloud";
  name: string;
  path: string;
  /** Lecteur virtuel qui porte le dossier (Google Drive), à ne pas proposer en double. */
  driveRoot?: string | null;
  free?: number | null;
  total?: number | null;
}

/** Niveau de protection d'un dossier, du meilleur au pire. */
export type CoverLevel = "protected" | "copied" | "pending" | "late" | "oneOff" | "partial" | "none";

export interface Cover {
  planId: string;
  planName: string;
  level: CoverLevel;
  lastSuccess?: number | null;
  subfolder?: string | null;
}

export interface CoverageEntry {
  label?: string | null;
  path: string;
  personal: boolean;
  level: CoverLevel;
  full: Cover[];
  partial: Cover[];
}

export const LEVEL_LABEL: Record<CoverLevel, string> = {
  protected: "Protégé",
  copied: "Copié, sans versions",
  pending: "Bientôt sauvegardé",
  late: "En retard",
  oneOff: "Copie ponctuelle",
  partial: "En partie",
  none: "Non sauvegardé",
};

export const LEVEL_TONE: Record<CoverLevel, string> = {
  protected: "ok",
  copied: "info",
  pending: "neutral",
  late: "bad",
  oneOff: "warn",
  partial: "warn",
  none: "bad",
};

/** Dossiers personnels dont l'absence de sauvegarde n'est pas signalée : leur contenu se
 *  retélécharge en général. */
export const OPTIONAL_FOLDERS = ["Téléchargements"];

/** Un dossier « réellement » sauvegardé : entièrement, et autrement qu'une seule fois. */
export function isCovered(e: CoverageEntry): boolean {
  return e.level === "protected" || e.level === "copied" || e.level === "pending" || e.level === "late";
}

export type Notice ={ kind: "info" | "ok" | "error"; text: string; path?: string };
export type SetNotice = (n: Notice | null) => void;

export const DAYS = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

export const KIND_LABEL: Record<JobKind, string> = {
  protected: "Sauvegarde sécurisée",
  simple: "Copie de fichiers",
};

export function isAutomatic(s: Schedule): boolean {
  return s.kind !== "manual";
}

export function describeSchedule(s: Schedule): string {
  switch (s.kind) {
    case "daily":
      return `Tous les jours à ${s.time}`;
    case "weekly":
      return `Chaque ${DAYS[s.day]} à ${s.time}`;
    case "manual":
      return "Quand tu la lances";
  }
}

/** Prochaine exécution prévue (secondes), ou null pour un plan manuel. */
export function nextRun(s: Schedule, now = new Date()): number | null {
  if (s.kind === "manual") return null;
  const [h, m] = s.time.split(":").map(Number);
  const d = new Date(now);
  d.setHours(h, m, 0, 0);
  if (s.kind === "daily") {
    if (d <= now) d.setDate(d.getDate() + 1);
  } else {
    const target = (s.day + 1) % 7; // 0 = lundi ici, 0 = dimanche pour getDay()
    let delta = (target - d.getDay() + 7) % 7;
    if (delta === 0 && d <= now) delta = 7;
    d.setDate(d.getDate() + delta);
  }
  return Math.floor(d.getTime() / 1000);
}

export function formatDate(secs: number): string {
  return new Date(secs * 1000).toLocaleString("fr-FR", { dateStyle: "medium", timeStyle: "short" });
}

function hhmm(d: Date): string {
  return d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
}

function dayDiff(a: Date, b: Date): number {
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  return Math.round((start(a) - start(b)) / 86_400_000);
}

/** « à l'instant », « il y a 3 h », « hier à 14:02 », « le 12 nov. à 14:02 ». */
export function ago(secs: number, now = new Date()): string {
  const d = new Date(secs * 1000);
  const diff = (now.getTime() - d.getTime()) / 1000;
  if (diff < 60) return "à l'instant";
  if (diff < 3600) return `il y a ${Math.floor(diff / 60)} min`;
  const days = dayDiff(now, d);
  if (days === 0) return `il y a ${Math.floor(diff / 3600)} h`;
  if (days === 1) return `hier à ${hhmm(d)}`;
  if (days < 7) return `il y a ${days} jours`;
  return `le ${d.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })}`;
}

/** « aujourd'hui à 12:00 », « demain à 12:00 », « lundi à 08:30 ». */
export function upcoming(secs: number, now = new Date()): string {
  const d = new Date(secs * 1000);
  const days = dayDiff(d, now);
  if (days === 0) return `aujourd'hui à ${hhmm(d)}`;
  if (days === 1) return `demain à ${hhmm(d)}`;
  if (days < 7) return `${d.toLocaleDateString("fr-FR", { weekday: "long" })} à ${hhmm(d)}`;
  return `le ${d.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })} à ${hhmm(d)}`;
}

export function formatSize(bytes: number): string {
  const units = ["o", "Ko", "Mo", "Go", "To"];
  let value = bytes;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i++;
  }
  return `${value.toFixed(i === 0 ? 0 : 1).replace(".", ",")} ${units[i]}`;
}

/** Dernier élément d'un chemin : « C:\Users\moi\Documents » → « Documents ». */
export function baseName(path: string): string {
  const parts = path.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/** Nom utilisable comme nom de dossier (Windows est le plus strict). */
export function folderSafe(name: string): string {
  return name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, " ").replace(/[. ]+$/, "").trim() || "Sauvegarde";
}

export function joinPath(root: string, ...parts: string[]): string {
  const sep = root.includes("/") && !root.includes("\\") ? "/" : "\\";
  return [root.replace(/[\\/]+$/, ""), ...parts].join(sep);
}

export async function pickFolders(title: string, multiple: boolean): Promise<string[]> {
  const chosen = await open({ directory: true, multiple, title });
  if (!chosen) return [];
  return Array.isArray(chosen) ? chosen : [chosen];
}

/** Libellé de date en heure locale, utilisé dans le nom du dossier exporté. */
export function exportLabel(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}h${p(d.getMinutes())}`;
}

export type Health = "running" | "ok" | "failed" | "overdue" | "unscheduled" | "never";

/** État d'un plan, du plus grave au plus rassurant. */
export function health(job: Job, running: boolean): Health {
  if (running) return "running";
  if (job.overdue) return "overdue";
  if (job.lastRun && !job.lastRun.ok) return "failed";
  if (!job.scheduled) return "unscheduled";
  if (!job.lastRun) return "never";
  return "ok";
}

/** Un plan automatique dans cet état demande l'attention de l'utilisateur. */
export function needsAttention(job: Job): boolean {
  const h = health(job, false);
  return isAutomatic(job.schedule) && (h === "overdue" || h === "failed" || h === "unscheduled");
}
