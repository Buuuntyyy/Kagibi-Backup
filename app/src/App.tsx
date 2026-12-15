// Fenêtre principale : la barre latérale (les écrans et les sauvegardes), l'écran choisi, et
// ce qui les traverse (lancement d'un plan, assistant, mises à jour, messages).

import { useCallback, useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import "./App.css";
import Wizard from "./Wizard";
import Recover from "./Recover";
import Computer from "./Computer";
import Disks from "./Disks";
import Help from "./Help";
import Overview from "./Overview";
import JobPage from "./JobPage";
import Settings from "./Settings";
import Carry from "./Carry";
import { useSnapshots } from "./useSnapshots";
import {
  CloudFolder,
  CoverageEntry,
  Drive,
  DriveCover,
  Job,
  JobKind,
  Notice,
  Progress,
  RunStatus,
  VerifyStatus,
  capitalize,
  samePath,
  describeSchedule,
  jobStatus,
  jobTitle,
} from "./lib";
import { Dot } from "./parts";
import { IconPlus, Logo } from "./icons";

type View = "home" | "job" | "folders" | "recover" | "disks" | "settings" | "help";

interface UpdateInfo {
  version: string;
  current: string;
  notes: string;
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
      <div className="update-text">
        <p>
          <strong>Kagibi Backup {update.version} est disponible.</strong>{" "}
          <span className="muted">Tu as la version {update.current}.</span>
        </p>
        {update.notes && <p className="update-notes">{update.notes}</p>}
        {installing && (
          <p>
            {installing.step === "downloading"
              ? `Téléchargement${installing.percent !== null ? ` : ${installing.percent} %` : "…"}`
              : "Installation : l'application va se fermer puis se rouvrir toute seule."}
          </p>
        )}
      </div>
      {!installing && (
        <>
          <button onClick={onInstall}>Installer la mise à jour</button>
          <button className="link" onClick={onLater}>Plus tard</button>
        </>
      )}
      {installing && <span className="spinner" />}
    </section>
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
      <Dot tone={notice.kind === "info" ? "busy" : notice.kind === "ok" ? "ok" : "bad"} />
      <span className="toast-text">{notice.text}</span>
      {notice.path && (
        <button
          className="link strong"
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
  const [wizard, setWizard] = useState<{
    kind: JobKind | null;
    sources?: string[];
    quick?: boolean;
    edit?: Job;
    step?: number;
  } | null>(null);
  const [openId, setOpenId] = useState<string | null>(null);
  // Fenêtre « Exporter une sauvegarde » : la sauvegarde déjà choisie, s'il y en a une.
  const [carry, setCarry] = useState<{ jobId: string | null } | null>(null);
  // `n` change à chaque demande : l'écran repart de la version demandée.
  const [recovery, setRecovery] = useState<{ job: string | null; snapshot: string | null; n: number }>({ job: null, snapshot: null, n: 0 });
  const [drives, setDrives] = useState<Drive[] | null>(null);
  const [clouds, setClouds] = useState<CloudFolder[] | null>(null);
  const [running, setRunning] = useState<string[]>([]);
  // Plans en cours de vérification lancée d'ici (celles de la tâche planifiée se voient dans `progress`).
  const [verifying, setVerifying] = useState<string[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [coverage, setCoverage] = useState<CoverageEntry[] | null>(null);
  const [disks, setDisks] = useState<DriveCover[] | null>(null);
  const main = useRef<HTMLElement>(null);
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
    // Destinations : disques branchés et dossiers synchronisés.
    invoke<Drive[]>("drives_list")
      .then((l) => setDrives(l ?? []))
      .catch(() => {});
    invoke<CloudFolder[]>("cloud_folders")
      .then((l) => setClouds(l ?? []))
      .catch(() => {});
    // Après les plans : la couverture dépend de leur état.
    invoke<CoverageEntry[]>("coverage_list")
      .then(setCoverage)
      .catch(() => setCoverage([]));
    invoke<DriveCover[]>("drives_coverage")
      .then((l) => setDisks(l ?? []))
      .catch(() => setDisks([]));
  }, []);

  // Un disque sauvegardé entier figure déjà sous « Autres disques » : pas une seconde fois
  // parmi les dossiers. Débranché, il n'y est plus et reste donc dans les dossiers.
  const folders = coverage?.filter((e) => e.personal || !disks?.some((d) => samePath(d.root, e.path))) ?? null;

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
      setNotice({ kind: status.ok ? "ok" : "error", text: `${capitalize(jobTitle(job))} : ${status.message}` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setRunning((r) => r.filter((x) => x !== job.id));
      loadJobs();
    }
  }

  async function verifyNow(job: Job) {
    setVerifying((v) => [...v, job.id]);
    try {
      const status = await invoke<VerifyStatus>("job_verify", { jobId: job.id });
      setNotice({ kind: status.ok ? "ok" : "error", text: `${capitalize(jobTitle(job))} : ${status.message}` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setVerifying((v) => v.filter((x) => x !== job.id));
      loadJobs();
    }
  }

  async function setVerify(job: Job, enabled: boolean) {
    try {
      await invoke("job_set_verify", { jobId: job.id, enabled });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
    loadJobs();
  }

  async function reschedule(job: Job) {
    try {
      await invoke("job_reschedule", { jobId: job.id });
      setNotice({ kind: "ok", text: `${capitalize(jobTitle(job))} se relancera toute seule : ${describeSchedule(job.schedule).toLowerCase()}.` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
    loadJobs();
  }

  async function remove(job: Job) {
    const yes = await ask(
      `Supprimer ${jobTitle(job)} ?\n\nLes sauvegardes ou copies déjà faites sur la destination ne sont pas effacées. Elle ne se lancera simplement plus.`,
      { title: "Supprimer", kind: "warning", okLabel: "Supprimer", cancelLabel: "Annuler" },
    );
    if (!yes) return;
    try {
      await invoke("job_delete", { jobId: job.id });
      setNotice({ kind: "ok", text: `${capitalize(jobTitle(job))} est supprimée.` });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
    loadJobs();
  }

  // Compteurs des plans en cours, lus chaque seconde : les sauvegardes planifiées tournent
  // sans la fenêtre, qui les découvre ainsi.
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const counted = useRef<string[]>([]);
  useEffect(() => {
    let stopped = false;
    const poll = () =>
      invoke<Record<string, Progress>>("jobs_progress")
        .then((read) => {
          if (stopped) return;
          const next = read ?? {};
          const ids = Object.keys(next);
          // Au repos, rien ne change : pas de nouvel affichage chaque seconde.
          setProgress((prev) => (ids.length === 0 && Object.keys(prev).length === 0 ? prev : next));
          // Un plan vient de finir : son résultat est à relire.
          if (counted.current.some((id) => !(id in next))) loadJobs();
          counted.current = ids;
        })
        .catch(() => {});
    poll();
    const t = setInterval(poll, 1000);
    return () => {
      stopped = true;
      clearInterval(t);
    };
  }, [loadJobs]);
  // En cours : lancés d'ici, ou vus en train de tourner.
  const busy = [...new Set([...running, ...verifying, ...Object.keys(progress)])];

  const { states: snapshots, reload } = useSnapshots(jobs);
  const open = jobs?.find((j) => j.id === openId) ?? null;
  // Une sauvegarde supprimée n'a plus de page.
  const shown: View = view === "job" && !open ? "home" : view;

  function openJob(id: string) {
    setOpenId(id);
    setView("job");
  }

  function recover(job: string | null, snapshot: string | null = null) {
    setRecovery((r) => ({ job, snapshot, n: r.n + 1 }));
    setView("recover");
  }

  function openFolder(path: string, missing: string) {
    revealItemInDir(path).catch(() => setNotice({ kind: "error", text: missing }));
  }

  // Marge en bas de page seulement quand le contenu dépasse déjà la fenêtre. La mesure
  // ignore cette marge : l'ajouter ne change pas la réponse.
  useEffect(() => {
    const page = main.current;
    if (!page) return;
    let frame = 0;
    const check = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const last = page.lastElementChild;
        const bottom = last ? last.getBoundingClientRect().bottom + window.scrollY : 0;
        page.classList.toggle("overflowing", bottom > window.innerHeight + 0.5);
      });
    };
    // La hauteur de la page change quand son contenu dépasse (ou ne dépasse plus) la
    // fenêtre ; la hauteur de la fenêtre, elle, se suit à part.
    const observer = new ResizeObserver(check);
    observer.observe(page);
    window.addEventListener("resize", check);
    check();
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      window.removeEventListener("resize", check);
    };
  }, [shown, openId]);

  // Un écran neuf commence en haut.
  useEffect(() => {
    window.scrollTo(0, 0);
  }, [shown, openId]);

  const nav = (target: View, label: string, onClick = () => setView(target)) => (
    <button className={`nav ${shown === target ? "current" : ""}`} aria-current={shown === target ? "page" : undefined} onClick={onClick}>
      {label}
    </button>
  );

  return (
    <div className="shell">
      <nav className="sidebar" aria-label="Navigation">
        <div className="brand">
          <Logo />
        </div>
        {nav("home", "Vue d'ensemble")}
        {nav("recover", "Récupérer", () => recover(null))}
        {jobs && jobs.length > 0 && <p className="nav-title">Mes sauvegardes</p>}
        <div className="nav-jobs">
          {[...(jobs ?? [])]
            .sort((a, b) => a.name.localeCompare(b.name, "fr"))
            .map((job) => {
              const status = jobStatus(job, busy.includes(job.id));
              const current = shown === "job" && openId === job.id;
              return (
                <button
                  key={job.id}
                  className={`nav nav-job ${current ? "current" : ""}`}
                  aria-current={current ? "page" : undefined}
                  onClick={() => openJob(job.id)}
                >
                  <Dot tone={status.tone} />
                  <span>
                    <span className="nav-name">{job.name}</span>
                    <span className={`nav-state ${status.tone === "bad" ? "text-bad" : "muted"}`}>{status.text}</span>
                  </span>
                </button>
              );
            })}
        </div>
        <button className="nav nav-add" onClick={() => setWizard({ kind: null })}>
          <IconPlus size={16} /> Nouvelle sauvegarde
        </button>
        <div className="nav-end">
          {nav("disks", "Mes disques")}
          {nav("settings", "Réglages")}
          {nav("help", "Aide")}
        </div>
      </nav>

      <main className="main" ref={main}>
        {update && (!updateHidden || installing) && (
          <UpdateBanner update={update} installing={installing} onInstall={installUpdate} onLater={() => setUpdateHidden(true)} />
        )}

        {kopiaError && shown !== "settings" && <p className="problem">{kopiaError}</p>}

        {jobs === null && <p className="muted">Chargement…</p>}

        {shown === "home" && jobs && (
          <Overview
            jobs={jobs}
            running={busy}
            progress={progress}
            coverage={folders}
            disks={disks}
            snapshots={snapshots}
            drives={drives}
            clouds={clouds}
            onRun={runNow}
            onReschedule={reschedule}
            onCreate={(kind) => setWizard({ kind })}
            onAdd={(paths) => addFolders(paths)}
            onOpenJob={openJob}
            onRecoverAny={() => recover(null)}
            onCarry={() => setCarry({ jobId: null })}
            onFolders={() => setView("folders")}
          />
        )}

        {shown === "job" && open && (
          <JobPage
            key={open.id}
            job={open}
            running={busy.includes(open.id)}
            progress={progress[open.id]}
            verifying={verifying.includes(open.id) || !!progress[open.id]?.verifying}
            snapshots={snapshots[open.id]}
            drives={drives}
            clouds={clouds}
            onRun={() => runNow(open)}
            onVerify={() => verifyNow(open)}
            onSetVerify={(enabled) => setVerify(open, enabled)}
            onReschedule={() => reschedule(open)}
            onEdit={(step) => setWizard({ kind: open.kind, edit: open, step })}
            onDelete={() => remove(open)}
            onCarry={() => setCarry({ jobId: open.id })}
            onRecover={(snapshot) => recover(open.id, snapshot)}
            onReload={() => reload(open.id)}
            onOpen={openFolder}
          />
        )}

        {shown === "folders" && (
          <>
            <header className="page-head">
              <div>
                <button className="link back" onClick={() => setView("home")}>‹ Vue d'ensemble</button>
                <h1>Mes dossiers</h1>
              </div>
            </header>
            <Computer coverage={folders} disks={disks} onAdd={addFolders} />
          </>
        )}

        {shown === "recover" && jobs && (
          <Recover key={recovery.n} jobs={jobs} initialJobId={recovery.job} initialSnapshotId={recovery.snapshot} setNotice={setNotice} />
        )}

        {shown === "disks" && <Disks />}

        {shown === "settings" && <Settings kopia={kopia} kopiaError={kopiaError} setNotice={setNotice} onCheckUpdate={checkUpdate} />}

        {shown === "help" && (
          <div className="narrow">
            <Help />
          </div>
        )}
      </main>

      {wizard && (
        <Wizard
          initialKind={wizard.kind}
          initialSources={wizard.sources}
          quick={wizard.quick}
          lastRepoDir={lastRepoDir}
          edit={wizard.edit}
          initialStep={wizard.step}
          onClose={() => setWizard(null)}
          onCreated={(job, now) => {
            const edited = Boolean(wizard.edit);
            setWizard(null);
            // Après une modification on reste sur la sauvegarde ; une nouvelle s'affiche.
            openJob(job.id);
            loadJobs();
            if (now) runNow(job);
            else {
              const state = edited ? "est modifiée" : "est prête";
              // Un plan à la demande n'a pas de fréquence à rappeler.
              const when = job.schedule.kind === "manual" ? "" : ` : ${describeSchedule(job.schedule).toLowerCase()}`;
              setNotice({ kind: "ok", text: `${capitalize(jobTitle(job))} ${state}${when}.` });
            }
          }}
        />
      )}

      {carry && jobs && (
        <Carry jobs={jobs} initialJobId={carry.jobId} drives={drives} onClose={() => setCarry(null)} />
      )}

      {notice && <Toast notice={notice} onClose={closeNotice} />}
    </div>
  );
}

export default App;
