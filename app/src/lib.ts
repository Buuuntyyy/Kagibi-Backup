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

/** « light » : un fichier inchangé est partagé entre les versions ; « full » : recopié. */
export type CopyVersionMode = "light" | "full";

/** Anciennes versions d'une copie ; `days` null : sans limite. */
export interface CopyVersions {
  days: number | null;
  mode: CopyVersionMode;
}

/** Une version d'une copie : un dossier daté de la destination. */
export interface CopyVersion {
  name: string;
  path: string;
  /** Création, en secondes. */
  at: number;
}

/** Nombre de versions gardées par une sauvegarde sécurisée, quand on le choisit. */
export interface Retention {
  latest: number;
  daily: number;
  weekly: number;
  monthly: number;
  annual: number;
}

/** Résultat de la dernière vérification d'un plan (`verify.rs`). */
export interface VerifyStatus {
  at: number;
  ok: boolean;
  message: string;
  problems: string[];
  filesRead: number;
  filesTotal: number;
}

export interface Job {
  id: string;
  kind: JobKind;
  name: string;
  repoDir: string;
  sources: string[];
  schedule: Schedule;
  createdAt: number;
  changedAt?: number | null;
  /** Vérification automatique activée. */
  verify: boolean;
  lastVerify?: VerifyStatus | null;
  versions?: CopyVersions | null;
  retention?: Retention | null;
  lastRun?: RunStatus | null;
  overdue?: string | null;
  scheduled: boolean;
}

/** Compteur d'une exécution en cours (`progress.rs`). */
export interface Progress {
  startedAt: number;
  /** Faux : compteur désactivé, seul le début est connu. */
  detailed: boolean;
  /** Les fichiers sont encore en train d'être comptés. */
  counting: boolean;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  /** C'est une vérification, pas une sauvegarde. */
  verifying?: boolean;
}

/** Temps écoulé : « 12 s », « 2 min 05 s », « 1 h 12 min ». */
export function elapsed(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s`;
  return `${Math.floor(s / 3600)} h ${String(Math.floor((s % 3600) / 60)).padStart(2, "0")} min`;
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

/** Un disque de l'ordinateur autre que celui du système, et ce qui en est sauvegardé. */
export interface DriveCover extends Drive {
  entry: CoverageEntry;
  /** Sauvegardes dont la destination est sur ce disque. */
  destinationOf: string[];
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
  copied: "Copié",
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

/** La fréquence en clair. Un plan à la demande : « Sauvegarde non programmée » ou
 *  « Copie non programmée » selon son type. */
export function describeSchedule(s: Schedule, kind?: JobKind): string {
  switch (s.kind) {
    case "daily":
      return `Tous les jours à ${s.time}`;
    case "weekly":
      return `Chaque ${DAYS[s.day]} à ${s.time}`;
    case "manual":
      return kind === "simple" ? "Copie non programmée" : kind === "protected" ? "Sauvegarde non programmée" : "Non programmée";
  }
}

/** Prochaine exécution prévue (secondes), ou null pour un plan manuel. Une réussite le jour
 *  même remplace le passage prévu ce jour-là (voir `catchup.rs`). */
export function nextRun(job: Job, now = new Date()): number | null {
  const s = job.schedule;
  const last = job.lastRun?.lastSuccess;
  const done = last && last >= (job.changedAt ?? job.createdAt) ? new Date(last * 1000) : null;
  const skipped = (d: Date) => d <= now || (done !== null && dayDiff(d, done) === 0);
  if (s.kind === "manual") return null;
  const [h, m] = s.time.split(":").map(Number);
  const d = new Date(now);
  d.setHours(h, m, 0, 0);
  if (s.kind === "daily") {
    if (skipped(d)) d.setDate(d.getDate() + 1);
  } else {
    const target = (s.day + 1) % 7; // 0 = lundi ici, 0 = dimanche pour getDay()
    let delta = (target - d.getDay() + 7) % 7;
    if (delta === 0 && skipped(d)) delta = 7;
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

/** La lettre d'un chemin qui désigne un disque entier (« D:\ »). */
function wholeDrive(path: string): string | null {
  return /^([A-Za-z]):[\\/]*$/.exec(path)?.[1].toUpperCase() ?? null;
}

/** Le même dossier, quelles que soient la casse et les barres obliques. */
export function samePath(a: string, b: string): boolean {
  const norm = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return norm(a) === norm(b);
}

/** Comme `baseName`, mais un disque entier porte son nom (« Données ») s'il en a un. */
export function sourceName(path: string, drives: Drive[] | null): string {
  const letter = wholeDrive(path);
  const label = letter && drives?.find((d) => d.root.toUpperCase().startsWith(`${letter}:`))?.label;
  return label || baseName(path);
}

/** Dernier élément d'un chemin : « C:\Users\moi\Documents » → « Documents ». Un disque
 *  entier : « Disque D ». */
export function baseName(path: string): string {
  const letter = wholeDrive(path);
  if (letter) return `Disque ${letter}`;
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
  return isAutomatic(job.schedule) && (h === "overdue" || h === "failed" || h === "unscheduled" || verifyFailed(job));
}

/** La dernière vérification a trouvé un problème (et la vérification est activée). */
export function verifyFailed(job: Job): boolean {
  return job.verify && !!job.lastVerify && !job.lastVerify.ok;
}

/** Tout ce qui ne va pas avec un plan : retard, raison du dernier échec, planification
 *  disparue. */
export function problemText(j: Job): string {
  const parts = [
    j.overdue,
    j.lastRun && !j.lastRun.ok ? `La dernière a échoué. ${j.lastRun.message}` : null,
    verifyFailed(j) ? `La vérification a trouvé un problème. ${j.lastVerify?.message ?? ""}` : null,
    j.scheduled
      ? null
      : "La planification a disparu du système (supprimée à la main ou par un antivirus) : elle ne se lance plus toute seule.",
  ];
  return parts.filter(Boolean).join(" ");
}

export function capitalize(s: string): string {
  return s.replace(/^./, (c) => c.toUpperCase());
}

/** « la sauvegarde « Bureau » », « la copie « Images » » : un nom de plan seul se confond
 *  avec le dossier du même nom, les titres et les messages disent donc toujours de quoi il
 *  s'agit. */
export function jobTitle(job: Pick<Job, "kind" | "name">): string {
  return `${job.kind === "simple" ? "la copie" : "la sauvegarde"} «\u00a0${job.name}\u00a0»`;
}

/** Termine une phrase par un seul point (« le 18 nov. » en a déjà un). */
export function sentence(s: string): string {
  return s.replace(/\.?$/, ".");
}

export type Tone = "ok" | "bad" | "idle" | "busy";

/** État d'un plan en quelques mots, pour la barre latérale et les listes. */
export function jobStatus(job: Job, running: boolean): { tone: Tone; text: string } {
  const h = health(job, running);
  if (h === "running") return { tone: "busy", text: "en cours…" };
  if (h === "overdue") return { tone: "bad", text: "en retard" };
  if (h === "failed") return { tone: "bad", text: "échec" };
  if (h === "unscheduled") return { tone: "bad", text: "ne se lance plus" };
  const manual = !isAutomatic(job.schedule);
  if (h === "never") return { tone: "idle", text: manual ? "à la demande" : "à venir" };
  if (manual) return { tone: "idle", text: "à la demande" };
  return { tone: "ok", text: ago(job.lastRun?.lastSuccess ?? job.lastRun?.at ?? 0) };
}

export function isInside(child: string, parent: string): boolean {
  const norm = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return norm(child) === norm(parent) || norm(child).startsWith(norm(parent) + "/");
}

export function driveTitle(d: Drive): string {
  const letter = d.root.replace(/[\\/]+$/, "");
  if (d.label) return `${d.label} (${letter})`;
  if (d.system) return `Disque de l'ordinateur (${letter})`;
  return d.kind === "network" ? `Lecteur réseau (${letter})` : `Disque (${letter})`;
}

/** Où se trouve une destination, en clair, avec la place disponible d'un disque. */
export interface Place {
  key: string;
  title: string;
  /** Chemin à l'intérieur du disque ou du dossier synchronisé. */
  inside: string;
  free: number | null;
  total: number | null;
  /** Faux : le disque n'est pas branché. */
  present: boolean;
  /** Disque de l'ordinateur ou branché dessus : le seul dont la place libre veut dire
   *  quelque chose. Un dossier synchronisé annoncerait celle du disque local sous le nom
   *  du service ; un partage réseau ou un lecteur virtuel ne sont pas des disques. */
  physical: boolean;
}

export function placeOf(repoDir: string, drives: Drive[] | null, clouds: CloudFolder[] | null): Place {
  const parts = (s: string) => s.split(/[\\/]+/).filter(Boolean).join(" \\ ");
  const cloud = clouds?.find((c) => isInside(repoDir, c.path));
  if (cloud) {
    return {
      key: cloud.path,
      title: cloud.name,
      inside: parts(repoDir.slice(cloud.path.length)),
      free: cloud.free ?? null,
      total: cloud.total ?? null,
      present: true,
      physical: false,
    };
  }
  const letter = /^[A-Za-z]:/.exec(repoDir)?.[0];
  if (letter) {
    const key = letter.toLowerCase();
    const drive = drives?.find((d) => d.root.toLowerCase().startsWith(key));
    return {
      key,
      title: drive ? driveTitle(drive) : `Disque (${letter.toUpperCase()})`,
      inside: parts(repoDir.slice(letter.length)),
      free: drive?.free ?? null,
      total: drive?.total ?? null,
      present: drives === null || drive !== undefined,
      physical:
        drive?.kind !== "network" && !clouds?.some((c) => c.driveRoot?.toLowerCase().startsWith(key)),
    };
  }
  return { key: repoDir, title: repoDir, inside: "", free: null, total: null, present: true, physical: false };
}

/** Date d'une version, en clair : « Aujourd'hui, 12:00 », « Lundi 23, 12:00 ». */
export function versionDate(iso: string, now = new Date()): { day: string; time: string } {
  const d = new Date(iso);
  const days = dayDiff(now, d);
  const day =
    days === 0
      ? "Aujourd'hui"
      : days === 1
        ? "Hier"
        : days < 7
          ? d.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric" }).replace(/^./, (c) => c.toUpperCase())
          : d.toLocaleDateString("fr-FR", {
              day: "numeric",
              month: "short",
              year: d.getFullYear() === now.getFullYear() ? undefined : "numeric",
            });
  return { day, time: hhmm(d) };
}

/** Pour chacun des `count` derniers jours, du plus ancien à aujourd'hui : y a-t-il une
 *  version ? */
export function versionDays(snapshots: Snapshot[], count: number, now = new Date()): boolean[] {
  const days = new Array<boolean>(count).fill(false);
  for (const s of snapshots) {
    const i = count - 1 - dayDiff(now, new Date(s.startTime));
    if (i >= 0 && i < count) days[i] = true;
  }
  return days;
}
