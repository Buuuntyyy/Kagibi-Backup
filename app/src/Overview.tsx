// Vue d'ensemble : une réponse (« suis-je protégé ? »), les trois actions courantes (créer,
// récupérer, exporter), les sauvegardes avec leur historique récent, les dossiers de
// l'ordinateur et les destinations. Un seul bouton plein à l'écran, celui de la chose à faire.

import {
  CloudFolder,
  CoverageEntry,
  Drive,
  DriveCover,
  Job,
  JobKind,
  Progress,
  LEVEL_LABEL,
  OPTIONAL_FOLDERS,
  ago,
  baseName,
  capitalize,
  describeSchedule,
  driveTitle,
  formatSize,
  isAutomatic,
  isCovered,
  jobTitle,
  needsAttention,
  nextRun,
  placeOf,
  problemText,
  sentence,
  upcoming,
  versionDays,
} from "./lib";
import { useSizes } from "./Computer";
import { SnapState } from "./useSnapshots";
import { keepsHistory, retentionLabel } from "./VersionOptions";
import { Counter, Dot, Section, Space, Strip } from "./parts";
import { IconCopy, IconExternal, IconLock, IconPlus, IconRestore } from "./icons";

export interface OverviewProps {
  jobs: Job[];
  running: string[];
  /** Compteurs des plans en cours, par identifiant. */
  progress: Record<string, Progress>;
  coverage: CoverageEntry[] | null;
  /** Les autres disques de l'ordinateur (hors celui du système). */
  disks: DriveCover[] | null;
  snapshots: Record<string, SnapState>;
  drives: Drive[] | null;
  clouds: CloudFolder[] | null;
  onRun: (j: Job) => void;
  onReschedule: (j: Job) => void;
  onCreate: (k: JobKind | null) => void;
  onAdd: (paths: string[]) => void;
  onOpenJob: (id: string) => void;
  /** L'écran « Récupérer », sans sauvegarde choisie. */
  onRecoverAny: () => void;
  /** Exporter une sauvegarde entière ailleurs. */
  onCarry: () => void;
  onFolders: () => void;
}

/** Les trois choses qu'on vient faire : en grand, juste sous la réponse. */
function Actions({ onCreate, onRecoverAny, onCarry }: OverviewProps) {
  const actions = [
    {
      icon: <IconPlus />,
      title: "Créer une sauvegarde",
      text: "Protéger des dossiers, une fois ou automatiquement.",
      run: () => onCreate(null),
    },
    {
      icon: <IconRestore />,
      title: "Récupérer des fichiers",
      text: "Retrouver un fichier perdu ou revenir à une version d'avant.",
      run: onRecoverAny,
    },
    {
      icon: <IconExternal />,
      title: "Exporter une sauvegarde",
      text: "La copier entière sur un autre disque, pour l'emporter ou en garder un double.",
      run: onCarry,
    },
  ];
  return (
    <nav className="welcome actions" aria-label="Actions">
      {actions.map((a) => (
        <button key={a.title} onClick={a.run}>
          {a.icon}
          <span>
            <strong>{a.title}</strong>
            <span className="muted">{a.text}</span>
          </span>
        </button>
      ))}
    </nav>
  );
}

function listNames(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} et ${names[names.length - 1]}`;
}

function Headline({ jobs, running, coverage, onRun, onReschedule, onCreate, onAdd }: OverviewProps) {
  const problems = jobs.filter(needsAttention);
  const automatic = jobs.filter((j) => isAutomatic(j.schedule));
  const missing = (coverage ?? []).filter(
    (e) => e.personal && !OPTIONAL_FOLDERS.includes(e.label ?? "") && !isCovered(e),
  );
  const lastOk = Math.max(0, ...automatic.map((j) => j.lastRun?.lastSuccess ?? 0));

  let tone: "ok" | "warn" | "bad" | "idle" | "busy";
  let title: string;
  let text: string;
  let action: { label: string; run: () => void; disabled?: boolean } | null = null;

  if (problems.length > 0) {
    tone = "bad";
    title = problems.length === 1 ? "Une sauvegarde demande ton attention" : `${problems.length} sauvegardes demandent ton attention`;
    text = `${capitalize(listNames(problems.map(jobTitle)))}. Le détail est juste en dessous.`;
    const only = problems.length === 1 ? problems[0] : null;
    if (only) {
      const busy = running.includes(only.id);
      action = only.scheduled
        ? { label: busy ? "En cours…" : "Relancer", run: () => onRun(only), disabled: busy }
        : { label: "Réactiver", run: () => onReschedule(only), disabled: busy };
    }
  } else if (coverage === null) {
    tone = "busy";
    title = "Lecture de tes dossiers…";
    text = "Un instant.";
  } else if (missing.length > 0) {
    tone = "warn";
    title = missing.length === 1 ? "1 dossier n'est pas protégé en continu" : `${missing.length} dossiers ne sont pas protégés en continu`;
    const upToDate = jobs.every((j) => j.lastRun?.ok);
    text = `${listNames(missing.map((e) => e.label ?? baseName(e.path)))}.${upToDate ? " Tes sauvegardes sont à jour." : ""}`;
    action = {
      label: missing.length === 1 ? "Protéger ce dossier" : "Protéger ces dossiers",
      run: () => onAdd(missing.map((e) => e.path)),
    };
  } else if (automatic.length === 0) {
    tone = "idle";
    title = "Aucune sauvegarde automatique";
    text = "Tes copies ne se font que lorsque tu les lances.";
    action = { label: "Programmer une sauvegarde", run: () => onCreate("protected") };
  } else if (!lastOk) {
    // Rien n'a encore réussi : on ne dit pas « protégé » trop tôt.
    const busy = automatic.some((j) => running.includes(j.id));
    const nexts = automatic.map((j) => nextRun(j.schedule)).filter((n): n is number => n !== null);
    tone = busy ? "busy" : "idle";
    title = busy ? "Première sauvegarde en cours…" : "Bientôt protégé";
    text = busy
      ? "La première fois peut être longue ; les suivantes seront bien plus rapides."
      : `La première sauvegarde aura lieu ${nexts.length ? upcoming(Math.min(...nexts)) : "bientôt"}.`;
  } else {
    tone = "ok";
    title = "Tes fichiers sont protégés";
    text = sentence(`Dernière sauvegarde réussie ${ago(lastOk)}`);
  }

  return (
    <header className="page-head">
      <div>
        <h1 className="headline">
          <Dot tone={tone} />
          {title}
        </h1>
        <p className="sub">{text}</p>
      </div>
      {action && (
        <button className="primary" disabled={action.disabled} onClick={action.run}>
          {action.label}
        </button>
      )}
    </header>
  );
}

function Recent({ job, state }: { job: Job; state: SnapState | undefined }) {
  const simple = job.kind === "simple";
  // Sans anciennes versions, une frise des jours n'aurait rien à montrer.
  if (simple || !keepsHistory(job.retention)) {
    return (
      <>
        <span className="cell-label">{simple ? "Dernière copie" : "Dernière sauvegarde"}</span>
        <span>
          {job.lastRun?.lastSuccess ? ago(job.lastRun.lastSuccess) : "jamais"}
          {job.versions ? ", anciennes versions gardées" : ""}
        </span>
      </>
    );
  }
  return (
    <>
      <span className="cell-label">Versions des 14 derniers jours</span>
      {!state || state.status === "loading" ? (
        <span className="muted">Lecture…</span>
      ) : state.status === "error" ? (
        <span className="muted" title={state.message}>Historique illisible (disque débranché ?)</span>
      ) : (
        <Strip days={versionDays(state.list, 14)} />
      )}
    </>
  );
}

function Backups({ jobs, running, progress, snapshots, drives, clouds, onRun, onReschedule, onOpenJob }: OverviewProps) {
  // Les plans à problème d'abord, puis les automatiques, puis ceux à la demande.
  const sorted = [...jobs].sort((a, b) => {
    const rank = (j: Job) => (needsAttention(j) ? 0 : isAutomatic(j.schedule) ? 1 : 2);
    return rank(a) - rank(b) || a.name.localeCompare(b.name, "fr");
  });
  return (
    <Section title="Mes sauvegardes">
      <ul className="rows">
        {sorted.map((job) => {
          const busy = running.includes(job.id);
          const next = nextRun(job.schedule);
          const place = placeOf(job.repoDir, drives, clouds);
          const simple = job.kind === "simple";
          const failed = job.lastRun && !job.lastRun.ok;
          return (
            <li key={job.id} className="backup-row">
              <button className="row-title" onClick={() => onOpenJob(job.id)}>
                <strong>{job.name}</strong>
                <span className="muted">
                  {simple
                    ? `Copie sur ${place.title}`
                    : keepsHistory(job.retention)
                      ? `${place.title}, historique ${retentionLabel(job.retention).toLowerCase()}`
                      : `${place.title}, sans anciennes versions`}
                </span>
              </button>
              <div className="cell">
                <span className="cell-label">{simple ? "Prochaine copie" : "Prochaine sauvegarde"}</span>
                <span>{next ? upcoming(next) : describeSchedule(job.schedule, job.kind)}</span>
              </div>
              <div className="cell wide">
                <Recent job={job} state={snapshots[job.id]} />
              </div>
              {job.scheduled ? (
                <button className="row-action" disabled={busy} onClick={() => onRun(job)}>
                  {busy ? <span className="spinner" /> : null}
                  {simple ? "Copier" : "Sauvegarder"}
                </button>
              ) : (
                <button className="row-action" disabled={busy} onClick={() => onReschedule(job)}>
                  Réactiver
                </button>
              )}
              {busy && (
                <p className="row-progress">
                  <Dot tone="busy" />
                  <Counter progress={progress[job.id]} />
                </p>
              )}
              {!busy && (needsAttention(job) || failed) && (
                <p className="row-problem">
                  <Dot tone="bad" />
                  <span>{problemText(job)}</span>
                </p>
              )}
            </li>
          );
        })}
      </ul>
    </Section>
  );
}

function Folders({ jobs, coverage, onAdd, onFolders }: OverviewProps) {
  const entries = coverage ?? [];
  const sizes = useSizes(entries.map((e) => e.path));
  const label = (e: CoverageEntry) => {
    if (e.level !== "protected") return LEVEL_LABEL[e.level];
    const job = jobs.find((j) => j.id === e.full[0]?.planId);
    return job?.schedule.kind === "weekly" ? "Chaque semaine" : "Chaque jour";
  };
  return (
    <Section
      title="Dossiers de cet ordinateur"
      className="grow"
      action={<button className="link" onClick={onFolders}>Voir les sous-dossiers</button>}
    >
      {coverage === null ? (
        <p className="muted empty">Lecture…</p>
      ) : (
        <ul className="rows">
          {entries.map((e) => (
            <li key={e.path} className="folder-row">
              <span title={e.path}>{e.label ?? baseName(e.path)}</span>
              <span className="muted num">{sizes[e.path] !== undefined ? formatSize(sizes[e.path]) : "…"}</span>
              <span
                className={
                  isCovered(e) ? (e.level === "late" ? "text-bad" : "muted") : OPTIONAL_FOLDERS.includes(e.label ?? "") && e.level === "none" ? "muted" : "text-warn"
                }
              >
                {label(e)}
              </span>
              {isCovered(e) ? (
                <span />
              ) : (
                <button className="link strong" onClick={() => onAdd([e.path])} aria-label={`Ajouter ${e.label ?? baseName(e.path)}`}>
                  Ajouter
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

/** Ce que l'état d'un disque dit en quelques mots, et s'il est à proposer. */
function diskState(d: DriveCover, jobs: Job[]): { text: string; tone: string; offer: boolean } {
  // Un disque qui reçoit des sauvegardes n'est pas à sauvegarder lui-même.
  if (d.destinationOf.length > 0 && !isCovered(d.entry)) {
    const text = d.destinationOf.length === 1 ? `Reçoit « ${d.destinationOf[0]} »` : `Reçoit ${d.destinationOf.length} sauvegardes`;
    return { text, tone: "muted", offer: false };
  }
  if (d.entry.level === "protected") {
    const job = jobs.find((j) => j.id === d.entry.full[0]?.planId);
    return { text: job?.schedule.kind === "weekly" ? "Sauvegardé chaque semaine" : "Sauvegardé chaque jour", tone: "muted", offer: false };
  }
  if (isCovered(d.entry)) return { text: LEVEL_LABEL[d.entry.level], tone: d.entry.level === "late" ? "text-bad" : "muted", offer: false };
  return { text: LEVEL_LABEL[d.entry.level], tone: d.entry.level === "partial" ? "muted" : "text-warn", offer: true };
}

function Side({ jobs, disks, drives, clouds, onAdd }: OverviewProps) {
  const list = disks ?? [];
  // Place libre des autres destinations physiques (le disque de l'ordinateur, par exemple) :
  // celles de la liste des disques y sont déjà.
  const listed = (key: string) => list.some((d) => d.root.toLowerCase().startsWith(key));
  const places = new Map(
    jobs
      .map((j) => placeOf(j.repoDir, drives, clouds))
      .filter((p) => p.physical && !listed(p.key))
      .map((p) => [p.key, p] as const),
  );
  if (list.length === 0 && places.size === 0) return null;
  return (
    <div className="side-column">
      {list.length > 0 && (
        <Section title="Autres disques">
          <ul className="rows">
            {list.map((d) => {
              const name = driveTitle(d);
              const state = diskState(d, jobs);
              const used = d.total && d.free != null ? Math.round((1 - d.free / d.total) * 100) : null;
              return (
                <li key={d.root} className="disk-row">
                  <div className="disk-head">
                    <strong title={d.root}>{name}</strong>
                    {state.offer && (
                      <button className="link strong" onClick={() => onAdd([d.root])} aria-label={`Ajouter ${name}`}>
                        Ajouter
                      </button>
                    )}
                  </div>
                  <span className={state.tone}>{state.text}</span>
                  {used !== null && (
                    <div className="meter" role="img" aria-label={`${used} % utilisés`}>
                      <span style={{ width: `${used}%` }} />
                    </div>
                  )}
                  {d.free != null && (
                    <span className="muted small">
                      {formatSize(d.free)} libres{d.total ? ` sur ${formatSize(d.total)}` : ""}
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        </Section>
      )}
      {[...places.values()].slice(0, 2).map((p) => (
        <Section key={p.key} title={`Place libre : ${p.title}`}>
          <Space place={p} />
        </Section>
      ))}
    </div>
  );
}

function Welcome(props: OverviewProps) {
  return (
    <>
      <header className="page-head">
        <div>
          <h1 className="headline">Protège tes fichiers</h1>
          <p className="sub">Choisis ce que tu veux faire. Tu pourras en ajouter d'autres ensuite.</p>
        </div>
      </header>
      <div className="welcome">
        <button onClick={() => props.onCreate("protected")}>
          <IconLock />
          <span>
            <strong>Sauvegarde sécurisée</strong>
            <span className="muted">Anciennes versions, mot de passe, automatique. Le bon choix pour se protéger.</span>
          </span>
        </button>
        <button onClick={() => props.onCreate("simple")}>
          <IconCopy />
          <span>
            <strong>Copie de fichiers</strong>
            <span className="muted">Des fichiers lisibles partout, une fois ou régulièrement.</span>
          </span>
        </button>
        <button onClick={props.onRecoverAny}>
          <IconRestore />
          <span>
            <strong>J'ai déjà une sauvegarde</strong>
            <span className="muted">La récupérer depuis son disque, par exemple sur un nouvel ordinateur.</span>
          </span>
        </button>
      </div>
      <Folders {...props} />
    </>
  );
}

export default function Overview(props: OverviewProps) {
  if (props.jobs.length === 0) return <Welcome {...props} />;
  return (
    <>
      <Headline {...props} />
      <Actions {...props} />
      <Backups {...props} />
      <div className="columns">
        <Folders {...props} />
        <Side {...props} />
      </div>
    </>
  );
}
