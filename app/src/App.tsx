import { useCallback, useEffect, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import "./App.css";
import Wizard from "./Wizard";
import Recover from "./Recover";
import Computer from "./Computer";
import Help from "./Help";
import {
  Health,
  Job,
  JobKind,
  KIND_LABEL,
  Notice,
  RunStatus,
  SetNotice,
  ago,
  baseName,
  describeSchedule,
  formatDate,
  CoverageEntry,
  OPTIONAL_FOLDERS,
  isCovered,
  health,
  isAutomatic,
  joinPath,
  needsAttention,
  nextRun,
  upcoming,
} from "./lib";
import {
  IconAlert,
  IconClock,
  IconCopy,
  IconDownload,
  IconEdit,
  IconExternal,
  IconHelp,
  IconHome,
  IconLock,
  IconMonitor,
  IconPlay,
  IconPlus,
  IconRestore,
  IconSettings,
  IconShield,
  IconShieldAlert,
  IconTrash,
  Logo,
} from "./icons";

type View = "home" | "computer" | "recover" | "settings" | "help";

interface UpdateInfo {
  version: string;
  current: string;
  notes: string;
}

interface AppInfo {
  version: string;
  updatesEnabled: boolean;
}

type UpdateProgress =
  | { event: "downloading"; downloaded: number; total: number | null }
  | { event: "installing" };

/** Où en est l'installation d'une mise à jour (null : rien en cours). */
type InstallState = null | { step: "downloading"; percent: number | null } | { step: "installing" };

// Nouvelle version disponible : sur toutes les pages, jusqu'à « Plus tard » (qui ne vaut
// que pour cette ouverture de la fenêtre ; la surveillance quotidienne le rappellera par
// une notification, une fois par version).
function UpdateBanner({
  update,
  installing,
  onInstall,
  onLater,
}: {
  update: UpdateInfo;
  installing: InstallState;
  onInstall: () => void;
  onLater: () => void;
}) {
  return (
    <section className="update-banner" role="status">
      <IconDownload size={20} />
      <div className="update-text">
        <p>
          <strong>Kagibi Backup {update.version} est disponible.</strong>{" "}
          <span className="muted">Tu as la version {update.current}.</span>
        </p>
        {update.notes && <p className="small update-notes">{update.notes}</p>}
        {installing && (
          <p className="small">
            {installing.step === "downloading"
              ? `Téléchargement${installing.percent !== null ? ` : ${installing.percent} %` : "…"}`
              : "Installation : l'application va se fermer puis se rouvrir toute seule."}
          </p>
        )}
      </div>
      {!installing && (
        <>
          <button className="primary" onClick={onInstall}>
            Installer la mise à jour
          </button>
          <button className="link" onClick={onLater}>
            Plus tard
          </button>
        </>
      )}
      {installing && <span className="spinner" />}
    </section>
  );
}

// Ligne du tableau de bord : n'apparaît que si des dossiers personnels ne sont pas
// sauvegardés. Le détail est dans « Mon ordinateur ».
function CoverageBanner({
  coverage,
  onAdd,
  onShow,
}: {
  coverage: CoverageEntry[];
  onAdd: (paths: string[]) => void;
  onShow: () => void;
}) {
  const counted = coverage.filter((e) => e.personal && !OPTIONAL_FOLDERS.includes(e.label ?? ""));
  const missing = counted.filter((e) => !isCovered(e));
  if (missing.length === 0) return null;
  const names = missing.map((e) => e.label ?? baseName(e.path));
  const list = names.length === 1 ? names[0] : `${names.slice(0, -1).join(", ")} et ${names[names.length - 1]}`;
  const covered = counted.length - missing.length;
  return (
    <section className="coverage-banner">
      <IconMonitor size={20} />
      <p>
        <strong>
          {covered} dossier{covered > 1 ? "s" : ""} personnel{covered > 1 ? "s" : ""} sur {counted.length} sauvegardé
          {covered > 1 ? "s" : ""}.
        </strong>{" "}
        {list} {missing.length > 1 ? "ne le sont pas" : "ne l'est pas"} (ou seulement en partie, ou une fois).
      </p>
      <button className="link" onClick={onShow}>Voir le détail</button>
      <button className="small-btn" onClick={() => onAdd(missing.map((e) => e.path))}>
        <IconPlus size={14} /> Ajouter
      </button>
    </section>
  );
}

const HEALTH_LABEL: Record<Health, string> = {
  running: "En cours…",
  ok: "À jour",
  failed: "Échec",
  overdue: "En retard",
  unscheduled: "Ne se lance plus",
  never: "Jamais lancée",
};

const HEALTH_TONE: Record<Health, string> = {
  running: "info",
  ok: "ok",
  failed: "bad",
  overdue: "bad",
  unscheduled: "warn",
  never: "neutral",
};

// ---------------------------------------------------------------------------------------
// Tableau de bord

function StatusHero({
  jobs,
  running,
  onCreate,
  onRun,
  onReschedule,
}: {
  jobs: Job[];
  running: string[];
  onCreate: (k: JobKind | null) => void;
  onRun: (j: Job) => void;
  onReschedule: (j: Job) => void;
}) {
  const problems = jobs.filter(needsAttention);
  const automatic = jobs.filter((j) => isAutomatic(j.schedule));

  if (jobs.length === 0) {
    return (
      <section className="hero welcome">
        <div className="hero-text">
          <h2>Protège tes fichiers en quelques clics</h2>
          <p>Choisis ce que tu veux faire. Tu pourras en ajouter d'autres ensuite.</p>
        </div>
        <div className="hero-actions">
          <button className="hero-choice" onClick={() => onCreate("protected")}>
            <span className="big-icon protected"><IconLock size={24} /></span>
            <span>
              <strong>Sauvegarde sécurisée</strong>
              <span className="muted small">Versions, mot de passe, automatique</span>
            </span>
          </button>
          <button className="hero-choice" onClick={() => onCreate("simple")}>
            <span className="big-icon simple"><IconCopy size={24} /></span>
            <span>
              <strong>Copie de fichiers</strong>
              <span className="muted small">Une copie lisible partout, une fois ou régulièrement</span>
            </span>
          </button>
        </div>
      </section>
    );
  }

  if (problems.length > 0) {
    return (
      <section className="hero bad">
        <span className="hero-icon"><IconShieldAlert size={34} /></span>
        <div className="hero-text">
          <h2>
            {problems.length === 1 ? "Une sauvegarde demande ton attention" : `${problems.length} sauvegardes demandent ton attention`}
          </h2>
          <ul className="problems">
            {problems.map((j) => (
              <li key={j.id}>
                <span>
                  <strong>{j.name}</strong> : {problemText(j)}
                </span>
                {health(j, false) === "unscheduled" ? (
                  <button className="small-btn" disabled={running.includes(j.id)} onClick={() => onReschedule(j)}>
                    Réactiver
                  </button>
                ) : (
                  <button className="small-btn" disabled={running.includes(j.id)} onClick={() => onRun(j)}>
                    {running.includes(j.id) ? "En cours…" : "Relancer"}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </div>
      </section>
    );
  }

  if (automatic.length === 0) {
    return (
      <section className="hero neutral">
        <span className="hero-icon"><IconClock size={34} /></span>
        <div className="hero-text">
          <h2>Aucune sauvegarde automatique</h2>
          <p>Tes copies ne se font que lorsque tu les lances. Programme une sauvegarde pour être protégé en continu.</p>
        </div>
        <button className="primary" onClick={() => onCreate("protected")}>Programmer une sauvegarde</button>
      </section>
    );
  }

  const lastOk = Math.max(0, ...automatic.map((j) => j.lastRun?.lastSuccess ?? 0));
  if (!lastOk) {
    // Rien n'a encore réussi : on ne dit pas « protégé » trop tôt.
    const inProgress = automatic.some((j) => running.includes(j.id));
    const nexts = automatic.map((j) => nextRun(j.schedule)).filter((n): n is number => n !== null);
    return (
      <section className="hero neutral">
        <span className="hero-icon">{inProgress ? <span className="spinner big" /> : <IconClock size={34} />}</span>
        <div className="hero-text">
          <h2>{inProgress ? "Première sauvegarde en cours…" : "Bientôt protégé"}</h2>
          <p>
            {inProgress
              ? "Selon la quantité de fichiers, la première fois peut être longue. Les suivantes seront bien plus rapides."
              : `La première sauvegarde aura lieu ${nexts.length ? upcoming(Math.min(...nexts)) : "bientôt"}. Tu peux aussi la lancer maintenant.`}
          </p>
        </div>
      </section>
    );
  }
  return (
    <section className="hero ok">
      <span className="hero-icon"><IconShield size={34} /></span>
      <div className="hero-text">
        <h2>Tes fichiers sont protégés</h2>
        <p>
          Dernière sauvegarde réussie {ago(lastOk)}.{" "}
          {automatic.length === 1 ? "1 sauvegarde automatique" : `${automatic.length} sauvegardes automatiques`} en place.
        </p>
      </div>
    </section>
  );
}

function problemText(j: Job): string {
  if (j.overdue) return j.overdue.replace(/^./, (c) => c.toLowerCase());
  if (j.lastRun && !j.lastRun.ok) return `la dernière a échoué. ${j.lastRun.message}`;
  return "la planification a disparu du système, elle ne se lance plus toute seule.";
}

function Stats({ jobs }: { jobs: Job[] }) {
  // Une copie faite à la main ne dit rien de la protection en continu : la dernière
  // réussite est celle des sauvegardes automatiques, s'il y en a.
  const automaticJobs = jobs.filter((j) => isAutomatic(j.schedule));
  const reference = automaticJobs.length ? automaticJobs : jobs;
  const lastOk = Math.max(0, ...reference.map((j) => j.lastRun?.lastSuccess ?? 0));
  const nexts = jobs.map((j) => nextRun(j.schedule)).filter((n): n is number => n !== null);
  const next = nexts.length ? Math.min(...nexts) : null;
  const auto = jobs.filter((j) => isAutomatic(j.schedule)).length;
  return (
    <div className="stats">
      <div className="stat">
        <span className="stat-label">Sauvegardes</span>
        <span className="stat-value">{jobs.length}</span>
        <span className="muted small">
          {[
            auto > 0 && `${auto} automatique${auto > 1 ? "s" : ""}`,
            jobs.length - auto > 0 && `${jobs.length - auto} à la demande`,
          ]
            .filter(Boolean)
            .join(", ")}
        </span>
      </div>
      <div className="stat">
        <span className="stat-label">Dernière réussite</span>
        <span className="stat-value" title={lastOk ? formatDate(lastOk) : undefined}>{lastOk ? ago(lastOk) : "—"}</span>
        <span className="muted small">{lastOk ? formatDate(lastOk) : "Pas encore"}</span>
      </div>
      <div className="stat">
        <span className="stat-label">Prochaine</span>
        <span className="stat-value">{next ? upcoming(next) : "—"}</span>
        <span className="muted small">{next ? "Sauvegarde automatique" : "Aucune programmée"}</span>
      </div>
    </div>
  );
}

function JobTile({
  job,
  running,
  onRun,
  onRecover,
  onDelete,
  onReschedule,
  onEdit,
  onVersions,
}: {
  job: Job;
  running: boolean;
  onRun: () => void;
  onRecover: () => void;
  onEdit: () => void;
  onVersions: () => void;
  onDelete: () => void;
  onReschedule: () => void;
}) {
  const h = health(job, running);
  const last = job.lastRun;
  const next = nextRun(job.schedule);
  const isSimple = job.kind === "simple";
  return (
    <article className={`tile tone-${HEALTH_TONE[h]}`}>
      <header className="tile-head">
        <span className={`kind-icon ${job.kind}`}>{isSimple ? <IconCopy /> : <IconLock />}</span>
        <div className="tile-title">
          <h3 title={job.name}>{job.name}</h3>
          <span className="muted small">{KIND_LABEL[job.kind]}</span>
        </div>
        <span className={`pill ${HEALTH_TONE[h]}`}>
          {h === "running" && <span className="spinner" />}
          {/* « À jour » n'a pas de sens pour une copie faite à la demande. */}
          {h === "ok" && !isAutomatic(job.schedule) ? "Faite" : HEALTH_LABEL[h]}
        </span>
      </header>

      <dl className="facts">
        <dt>Dernière</dt>
        <dd title={last ? formatDate(last.at) : undefined}>
          {last ? (last.ok ? `réussie ${ago(last.at)}` : `échec ${ago(last.at)}`) : "jamais"}
        </dd>
        <dt>Prochaine</dt>
        <dd title={describeSchedule(job.schedule)}>{next ? upcoming(next) : "quand tu la lances"}</dd>
        <dt>Contenu</dt>
        <dd title={job.sources.join("\n")}>{job.sources.map(baseName).join(", ")}</dd>
        <dt>Vers</dt>
        <dd title={job.repoDir}>{job.repoDir}</dd>
        {job.versions && (
          <>
            <dt>Versions</dt>
            <dd>
              {job.versions.days ? `gardées ${job.versions.days === 365 ? "1 an" : `${job.versions.days} jours`}` : "gardées sans limite"}{" "}
              <button className="link" onClick={onVersions}>Voir</button>
            </dd>
          </>
        )}
      </dl>

      {last && !last.ok && !running && (
        <p className="tile-error">
          {last.message}
          {last.lastSuccess ? ` Dernière réussite : ${formatDate(last.lastSuccess)}.` : ""}
        </p>
      )}
      {!job.scheduled && (
        <div className="tile-error with-action">
          <span>La planification a disparu du système (supprimée à la main ou par un antivirus) : elle ne se lance plus toute seule.</span>
          <button className="small-btn" disabled={running} onClick={onReschedule}>Réactiver</button>
        </div>
      )}

      <footer className="tile-actions">
        <button className="primary" disabled={running} onClick={onRun}>
          <IconPlay size={16} />
          {isSimple ? (isAutomatic(job.schedule) || !last ? "Copier" : "Refaire la copie") : "Sauvegarder"}
        </button>
        {isSimple ? (
          <button disabled={running} onClick={onRecover}>
            <IconExternal size={16} /> Ouvrir
          </button>
        ) : (
          <button disabled={running} onClick={onRecover}>
            <IconRestore size={16} /> Récupérer
          </button>
        )}
        <span className="tile-tools">
          <button className="icon-btn" disabled={running} onClick={onEdit} aria-label={`Modifier ${job.name}`} title="Modifier">
            <IconEdit size={18} />
          </button>
          <button className="icon-btn danger" disabled={running} onClick={onDelete} aria-label={`Supprimer ${job.name}`} title="Supprimer">
            <IconTrash size={18} />
          </button>
        </span>
      </footer>
    </article>
  );
}

// ---------------------------------------------------------------------------------------
// Réglages

function Settings({
  kopia,
  kopiaError,
  setNotice,
  onCheckUpdate,
}: {
  kopia: string | null;
  kopiaError: string | null;
  setNotice: SetNotice;
  onCheckUpdate: () => Promise<void>;
}) {
  const [notifications, setNotifications] = useState<boolean | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [checking, setChecking] = useState(false);

  useEffect(() => {
    invoke<{ notifications: boolean }>("settings_get")
      .then((s) => setNotifications(s.notifications))
      .catch(() => setNotifications(true));
    invoke<AppInfo>("app_info").then(setInfo).catch(() => {});
  }, []);

  async function check() {
    setChecking(true);
    try {
      await onCheckUpdate();
    } finally {
      setChecking(false);
    }
  }

  async function toggle(enabled: boolean) {
    setNotifications(enabled);
    try {
      await invoke("settings_set_notifications", { enabled });
    } catch (e) {
      setNotifications(!enabled);
      setNotice({ kind: "error", text: String(e) });
    }
  }

  async function test() {
    try {
      await invoke("notification_test");
      setNotice({
        kind: "ok",
        text: "Notification d'essai envoyée. Si tu ne la vois pas, vérifie les notifications de Windows (mode « Ne pas déranger »).",
      });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
  }

  return (
    <>
      <section className="panel">
        <h3>Alertes</h3>
        {notifications !== null && (
          <label className="switch-row">
            <span>
              <strong>Me prévenir si une sauvegarde échoue ou n'a plus lieu</strong>
              <span className="muted small">Une notification Windows, même quand l'application est fermée.</span>
            </span>
            <input type="checkbox" className="switch" checked={notifications} onChange={(e) => toggle(e.currentTarget.checked)} />
          </label>
        )}
        <button onClick={test}>Envoyer une notification d'essai</button>
      </section>
      <section className="panel">
        <h3>À propos</h3>
        {info && (
          <div className="version-row">
            <p className="small">
              Kagibi Backup, version <strong>{info.version}</strong>
              {!info.updatesEnabled && <span className="muted"> (mises à jour automatiques non activées dans cette version)</span>}
            </p>
            {info.updatesEnabled && (
              <button disabled={checking} onClick={check}>
                {checking ? "Recherche…" : "Rechercher une mise à jour"}
              </button>
            )}
          </div>
        )}
        <p className="small">
          Moteur de sauvegarde (Kopia) :{" "}
          {kopiaError ? <span className="bad">{kopiaError}</span> : <code>{kopia ?? "…"}</code>}
        </p>
      </section>
    </>
  );
}

// ---------------------------------------------------------------------------------------

function Toast({ notice, onClose }: { notice: Notice; onClose: () => void }) {
  // Les confirmations s'effacent seules ; les erreurs restent jusqu'à ce qu'on les ferme.
  useEffect(() => {
    if (notice.kind !== "ok") return;
    const t = setTimeout(onClose, 8000);
    return () => clearTimeout(t);
  }, [notice, onClose]);

  return (
    <div className={`toast ${notice.kind}`} role={notice.kind === "error" ? "alert" : "status"}>
      {notice.kind === "info" ? <span className="spinner" /> : notice.kind === "ok" ? <IconShield size={18} /> : <IconAlert size={18} />}
      <span className="toast-text">{notice.text}</span>
      {notice.path && (
        <button
          className="link"
          onClick={() => revealItemInDir(notice.path!).catch(() => {})}
        >
          Afficher
        </button>
      )}
      {notice.kind !== "info" && (
        <button className="link" onClick={onClose} aria-label="Fermer">
          Fermer
        </button>
      )}
    </div>
  );
}

function App() {
  const [kopia, setKopia] = useState<string | null>(null);
  const [kopiaError, setKopiaError] = useState<string | null>(null);
  const [jobs, setJobs] = useState<Job[] | null>(null);
  const [view, setView] = useState<View>("home");
  const [wizard, setWizard] = useState<{ kind: JobKind | null; sources?: string[]; quick?: boolean; edit?: Job } | null>(null);
  const [recoverJob, setRecoverJob] = useState<string | null>(null);
  const [running, setRunning] = useState<string[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [coverage, setCoverage] = useState<CoverageEntry[] | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [updateHidden, setUpdateHidden] = useState(false);
  const [installing, setInstalling] = useState<InstallState>(null);
  const closeNotice = useCallback(() => setNotice(null), []);

  // Recherche discrète à l'ouverture puis toutes les 6 heures : hors ligne, on ne dit rien.
  useEffect(() => {
    const quiet = () =>
      invoke<UpdateInfo | null>("update_check")
        .then((u) => u && setUpdate(u))
        .catch(() => {});
    quiet();
    const t = setInterval(quiet, 6 * 3600_000);
    return () => clearInterval(t);
  }, []);

  // Recherche demandée depuis les réglages : là, on dit toujours ce qu'il en est.
  async function checkUpdate() {
    try {
      const u = await invoke<UpdateInfo | null>("update_check");
      if (u) {
        setUpdate(u);
        setUpdateHidden(false);
      } else {
        setNotice({ kind: "ok", text: "Kagibi Backup est à jour." });
      }
    } catch (e) {
      setNotice({ kind: "error", text: `${e}. Vérifie la connexion à Internet.` });
    }
  }

  async function installUpdate() {
    setInstalling({ step: "downloading", percent: null });
    const progress = new Channel<UpdateProgress>();
    progress.onmessage = (p) => {
      if (p.event === "installing") setInstalling({ step: "installing" });
      else setInstalling({ step: "downloading", percent: p.total ? Math.min(100, Math.round((p.downloaded / p.total) * 100)) : null });
    };
    try {
      // En cas de succès l'application se ferme : la suite n'est atteinte qu'en cas d'échec.
      await invoke("update_install", { onProgress: progress });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
    setInstalling(null);
  }

  const loadJobs = useCallback(async () => {
    try {
      setJobs(await invoke<Job[]>("jobs_list"));
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
      setJobs([]);
    }
    // Après les plans : la couverture dépend de leur état.
    invoke<CoverageEntry[]>("coverage_list")
      .then(setCoverage)
      .catch(() => setCoverage([]));
  }, []);

  // Avec un type (boutons Sauvegarder / Copier d'une ligne) : assistant raccourci, qui
  // saute le type, le contenu et la fréquence. Sans type : l'assistant le demande.
  const addFolders = (sources: string[], kind?: JobKind) =>
    setWizard({ kind: kind ?? null, sources, quick: kind !== undefined });

  // Destination de la dernière sauvegarde créée : son disque ou son dossier synchronisé
  // est proposé d'office aux suivantes.
  const lastRepoDir = [...(jobs ?? [])].sort((a, b) => b.createdAt - a.createdAt)[0]?.repoDir;

  useEffect(() => {
    invoke<string>("kopia_status")
      .then(setKopia)
      .catch((e) => setKopiaError(String(e)));
    loadJobs();
    // Les sauvegardes planifiées tournent sans la fenêtre : on rafraîchit les statuts.
    const t = setInterval(loadJobs, 30_000);
    return () => clearInterval(t);
  }, [loadJobs]);

  async function runNow(job: Job) {
    setRunning((r) => [...r, job.id]);
    try {
      const status = await invoke<RunStatus>("job_run_now", { jobId: job.id });
      setNotice(status.ok ? { kind: "ok", text: `« ${job.name} » : ${status.message}` } : { kind: "error", text: `« ${job.name} » : ${status.message}` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setRunning((r) => r.filter((x) => x !== job.id));
      loadJobs();
    }
  }

  async function reschedule(job: Job) {
    try {
      await invoke("job_reschedule", { jobId: job.id });
      setNotice({ kind: "ok", text: `« ${job.name} » se relancera toute seule : ${describeSchedule(job.schedule).toLowerCase()}.` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
    loadJobs();
  }

  async function remove(job: Job) {
    const yes = await ask(
      `Supprimer « ${job.name} » ?\n\nLes sauvegardes ou copies déjà faites sur la destination ne sont pas effacées. Elle ne se lancera simplement plus.`,
      { title: "Supprimer", kind: "warning", okLabel: "Supprimer", cancelLabel: "Annuler" },
    );
    if (!yes) return;
    try {
      await invoke("job_delete", { jobId: job.id });
      setNotice({ kind: "ok", text: `« ${job.name} » supprimée.` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
    loadJobs();
  }

  // Anciennes versions d'une copie : le dossier n'existe qu'après le premier remplacement.
  function showVersions(job: Job) {
    revealItemInDir(joinPath(job.repoDir, "_copie-simple", "versions")).catch(() =>
      setNotice({ kind: "ok", text: "Pas encore d'ancienne version : aucun fichier modifié depuis l'activation, ou destination débranchée." }),
    );
  }

  function recover(job: Job) {
    if (job.kind === "simple") {
      revealItemInDir(job.repoDir).catch((e) => setNotice({ kind: "error", text: `Impossible d'ouvrir le dossier : ${e}` }));
      return;
    }
    setRecoverJob(job.id);
    setView("recover");
  }

  const attention = (jobs ?? []).filter(needsAttention).length;

  // Les plans à problème d'abord, puis les automatiques, puis ceux à la demande.
  const sorted = [...(jobs ?? [])].sort((a, b) => {
    const rank = (j: Job) => (needsAttention(j) ? 0 : isAutomatic(j.schedule) ? 1 : 2);
    return rank(a) - rank(b) || a.name.localeCompare(b.name, "fr");
  });

  const TITLES: Record<View, string> = {
    home: "Tableau de bord",
    computer: "Mon ordinateur",
    recover: "Récupérer mes fichiers",
    settings: "Réglages",
    help: "Aide",
  };

  return (
    <div className="shell">
      <nav className="sidebar" aria-label="Navigation">
        <div className="brand">
          <span className="brand-mark"><Logo size={32} /></span>
          <span className="brand-name">Kagibi Backup</span>
        </div>
        <button className={`nav ${view === "home" ? "current" : ""}`} title="Tableau de bord" onClick={() => setView("home")}>
          <IconHome /> <span>Tableau de bord</span>
          {attention > 0 && <span className="nav-badge">{attention}</span>}
        </button>
        <button className={`nav ${view === "computer" ? "current" : ""}`} title="Mon ordinateur" onClick={() => setView("computer")}>
          <IconMonitor /> <span>Mon ordinateur</span>
        </button>
        <button
          className={`nav ${view === "recover" ? "current" : ""}`}
          title="Récupérer"
          onClick={() => {
            setRecoverJob(null);
            setView("recover");
          }}
        >
          <IconRestore /> <span>Récupérer</span>
        </button>
        <button className={`nav nav-end ${view === "settings" ? "current" : ""}`} title="Réglages" onClick={() => setView("settings")}>
          <IconSettings /> <span>Réglages</span>
        </button>
        <button className={`nav ${view === "help" ? "current" : ""}`} title="Aide" onClick={() => setView("help")}>
          <IconHelp /> <span>Aide</span>
        </button>
      </nav>

      <main className="main">
        <header className="page-head">
          <h1>{TITLES[view]}</h1>
          {view === "home" && jobs && jobs.length > 0 && (
            <button className="primary" onClick={() => setWizard({ kind: null })}>
              <IconPlus size={18} /> Nouvelle sauvegarde
            </button>
          )}
        </header>

        {update && (!updateHidden || installing) && (
          <UpdateBanner update={update} installing={installing} onInstall={installUpdate} onLater={() => setUpdateHidden(true)} />
        )}

        {kopiaError && view !== "settings" && (
          <p className="callout bad">{kopiaError}</p>
        )}

        {jobs === null && <p className="muted">Chargement…</p>}

        {view === "home" && jobs && (
          <>
            <StatusHero jobs={jobs} running={running} onCreate={(k) => setWizard({ kind: k })} onRun={runNow} onReschedule={reschedule} />
            {jobs.length > 0 && (
              <>
                {coverage && <CoverageBanner coverage={coverage} onAdd={addFolders} onShow={() => setView("computer")} />}
                <Stats jobs={jobs} />
                <h2 className="section-title">Mes sauvegardes</h2>
                <div className="tiles">
                  {sorted.map((job) => (
                    <JobTile
                      key={job.id}
                      job={job}
                      running={running.includes(job.id)}
                      onRun={() => runNow(job)}
                      onRecover={() => recover(job)}
                      onDelete={() => remove(job)}
                      onEdit={() => setWizard({ kind: job.kind, edit: job })}
                      onVersions={() => showVersions(job)}
                      onReschedule={() => reschedule(job)}
                    />
                  ))}
                  <button className="tile add-tile" onClick={() => setWizard({ kind: null })}>
                    <IconPlus size={26} />
                    <span>Nouvelle sauvegarde ou copie</span>
                  </button>
                </div>
              </>
            )}
          </>
        )}

        {view === "computer" && <Computer coverage={coverage} onAdd={addFolders} />}

        {view === "recover" && jobs && (
          <Recover key={recoverJob ?? "all"} jobs={jobs} initialJobId={recoverJob} setNotice={setNotice} />
        )}

        {view === "settings" && <Settings kopia={kopia} kopiaError={kopiaError} setNotice={setNotice} onCheckUpdate={checkUpdate} />}

        {view === "help" && <Help />}
      </main>

      {wizard && (
        <Wizard
          initialKind={wizard.kind}
          initialSources={wizard.sources}
          quick={wizard.quick}
          lastRepoDir={lastRepoDir}
          edit={wizard.edit}
          onClose={() => setWizard(null)}
          onCreated={(job, now) => {
            const edited = Boolean(wizard.edit);
            setWizard(null);
            setView("home");
            loadJobs();
            if (now) runNow(job);
            else {
              const state = edited ? "est modifiée" : "est prête";
              setNotice({ kind: "ok", text: `« ${job.name} » ${state} : ${describeSchedule(job.schedule).toLowerCase()}.` });
            }
          }}
        />
      )}

      {notice && <Toast notice={notice} onClose={closeNotice} />}
    </div>
  );
}

export default App;
