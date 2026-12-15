// Page d'une sauvegarde : son état et le bouton pour la lancer, ses versions à remonter
// dans le temps (ou, pour une copie, ses dossiers), et ses réglages à droite.

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  CloudFolder,
  CopyVersion,
  Drive,
  Job,
  Progress,
  ago,
  baseName,
  describeSchedule,
  formatSize,
  sourceName,
  health,
  isAutomatic,
  joinPath,
  needsAttention,
  nextRun,
  placeOf,
  problemText,
  sentence,
  upcoming,
  versionDate,
  versionDays,
} from "./lib";
import { SnapState } from "./useSnapshots";
import { MODE_LABEL, durationLabel, keepsHistory, retentionLabel } from "./VersionOptions";
import { Counter, Dot, Section, Space, Strip } from "./parts";

const PAGE = 40;

function statusLine(job: Job, running: boolean, verifying: boolean): { tone: "ok" | "bad" | "idle" | "busy"; text: string } {
  const next = nextRun(job);
  const verb = job.kind === "simple" ? "Copie" : "Sauvegarde";
  if (running) return { tone: "busy", text: verifying ? "Vérification en cours…" : `${verb} en cours…` };
  const h = health(job, false);
  if (needsAttention(job) || h === "failed") {
    const words = { overdue: "En retard.", failed: "La dernière a échoué.", unscheduled: "Ne se lance plus toute seule." };
    return { tone: "bad", text: words[h as keyof typeof words] ?? "À vérifier." };
  }
  if (!isAutomatic(job.schedule)) {
    const last = job.lastRun?.lastSuccess;
    return { tone: "idle", text: last ? `${sentence(`Dernière ${ago(last)}`)} Se lance quand tu le décides.` : "Pas encore lancée." };
  }
  if (h === "never") return { tone: "idle", text: `Première ${next ? upcoming(next) : "bientôt"}.` };
  return { tone: "ok", text: `À jour. Prochaine ${next ? upcoming(next) : "bientôt"}.` };
}

/** Dernière vérification de la sauvegarde, à lancer à la demande, et réglage automatique. */
function Verification({
  job,
  running,
  onVerify,
  onSetVerify,
}: {
  job: Job;
  running: boolean;
  onVerify: () => void;
  onSetVerify: (enabled: boolean) => void;
}) {
  const last = job.lastVerify;
  const automatic = isAutomatic(job.schedule);
  return (
    <Section title="Vérification">
      <p className={last && !last.ok && job.verify ? "verify-line bad" : "verify-line"}>
        {last ? (
          <>
            <span className="cell-label">{sentence(`Vérifiée ${ago(last.at)}`)}</span>
            {last.message}
          </>
        ) : (
          <span className="muted">Jamais vérifiée.</span>
        )}
      </p>
      {last && last.problems.length > 0 && (
        <details className="verify-problems">
          <summary>Voir les fichiers concernés</summary>
          <ul>
            {last.problems.map((p) => (
              <li key={p}>{p}</li>
            ))}
          </ul>
        </details>
      )}
      <button disabled={running || !job.lastRun?.lastSuccess} onClick={onVerify}>
        Vérifier maintenant
      </button>
      {automatic && (
        <label className="switch-row">
          <span>
            Vérifier automatiquement
            <span className="muted">
              Chaque jour, après une sauvegarde réussie, en relisant 20 % des fichiers. Rien n'est écrit sur ton disque.
            </span>
          </span>
          <input type="checkbox" className="switch" checked={job.verify} onChange={(e) => onSetVerify(e.currentTarget.checked)} />
        </label>
      )}
    </Section>
  );
}

function Versions({
  job,
  state,
  onReload,
  onRecover,
}: {
  job: Job;
  state: SnapState | undefined;
  onReload: () => void;
  onRecover: (snapshotId: string) => void;
}) {
  const [shown, setShown] = useState(PAGE);
  const history = keepsHistory(job.retention);
  const start = new Date();
  start.setDate(start.getDate() - 29);
  return (
    <Section title="Versions de cette sauvegarde" className="grow">
      {!state || state.status === "loading" ? (
        <p className="muted empty">
          <span className="spinner" /> Lecture de la sauvegarde…
        </p>
      ) : state.status === "error" ? (
        <div className="empty">
          <p>Impossible de lire la sauvegarde. Le disque est-il branché ?</p>
          <p className="muted">{state.message}</p>
          <button onClick={onReload}>Réessayer</button>
        </div>
      ) : state.list.length === 0 ? (
        <p className="muted empty">Aucune version pour le moment. La première apparaîtra ici.</p>
      ) : (
        <>
          {history ? (
            <>
              <Strip days={versionDays(state.list, 30)} tall />
              <div className="strip-axis muted">
                <span>{start.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })}</span>
                <span>Aujourd'hui</span>
              </div>
            </>
          ) : (
            <p className="muted empty">
              Les anciennes versions ne sont pas gardées : chaque sauvegarde remplace la précédente.
              {state.list.length > job.sources.length && " Celles d'avant seront effacées à la prochaine sauvegarde."}
            </p>
          )}
          <ul className="rows">
            {state.list.slice(0, shown).map((s) => {
              const d = versionDate(s.startTime);
              return (
                <li key={s.id} className="version-row">
                  <span>
                    {d.day}, {d.time}
                    {job.sources.length > 1 && <span className="muted"> · {baseName(s.source.path)}</span>}
                  </span>
                  <span className="muted num">
                    {s.stats ? `${formatSize(s.stats.totalSize)}, ${s.stats.fileCount.toLocaleString("fr-FR")} fichiers` : ""}
                  </span>
                  <button className="link strong" onClick={() => onRecover(s.id)} aria-label={`Récupérer la version du ${d.day} à ${d.time}`}>
                    Récupérer
                  </button>
                </li>
              );
            })}
          </ul>
          {state.list.length > shown && (
            <button className="link" onClick={() => setShown((n) => n + PAGE)}>
              Afficher les versions plus anciennes
            </button>
          )}
        </>
      )}
    </Section>
  );
}

const UNPLUGGED = "Dossier introuvable : le disque est-il branché ?";

/** Les versions d'une copie : un dossier daté par version. */
function CopyHistory({ job, running, onOpen }: { job: Job; running: boolean; onOpen: (path: string, missing: string) => void }) {
  const [list, setList] = useState<CopyVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [shown, setShown] = useState(PAGE);
  // Relue après chaque passage et quand la destination change.
  useEffect(() => {
    if (running) return;
    let cancelled = false;
    invoke<CopyVersion[]>("copy_versions", { jobId: job.id })
      .then((v) => {
        if (cancelled) return;
        setList(v);
        setError(null);
      })
      .catch((e) => !cancelled && setError(String(e)));
    return () => {
      cancelled = true;
    };
  }, [job.id, job.repoDir, job.lastRun?.at, running]);

  return (
    <Section title="Versions de cette copie" className="grow">
      <ul className="rows">
        <li className="open-row">
          <span>
            Dossier de la copie
            <span className="muted">Un dossier daté par version, des fichiers lisibles sans l'application.</span>
          </span>
          <button className="link strong" onClick={() => onOpen(job.repoDir, UNPLUGGED)} aria-label="Ouvrir le dossier de la copie">
            Ouvrir
          </button>
        </li>
        {!error &&
          list?.slice(0, shown).map((v) => {
            const d = versionDate(new Date(v.at * 1000).toISOString());
            const dated = /^\d{4}-/.test(v.name);
            const title = dated ? `${d.day}, ${d.time}` : v.name;
            return (
              <li key={v.path} className="open-row">
                <span>
                  {title}
                  {!dated && <span className="muted">La copie telle qu'elle était à l'activation des versions.</span>}
                </span>
                <button
                  className="link strong"
                  onClick={() => onOpen(v.path, "Version introuvable : le disque est-il branché ?")}
                  aria-label={`Ouvrir la version : ${title}`}
                >
                  Ouvrir
                </button>
              </li>
            );
          })}
      </ul>
      {error ? (
        <p className="muted empty">{error}</p>
      ) : list === null ? (
        <p className="muted empty">
          <span className="spinner" /> Lecture des versions…
        </p>
      ) : list.length === 0 ? (
        <p className="muted empty">Aucune version pour le moment. La première apparaîtra ici.</p>
      ) : (
        list.length > shown && (
          <button className="link" onClick={() => setShown((n) => n + PAGE)}>
            Afficher les versions plus anciennes
          </button>
        )
      )}
    </Section>
  );
}

/** Les dossiers d'une copie sans versions. */
function CopyFiles({ job, onOpen }: { job: Job; onOpen: (path: string, missing: string) => void }) {
  const rows = [
    {
      title: "Dossier de la copie",
      note: "Des fichiers ordinaires, lisibles sans l'application.",
      path: job.repoDir,
      missing: UNPLUGGED,
    },
    {
      title: "Fichiers supprimés",
      note: "Gardés 30 jours après leur suppression.",
      path: joinPath(job.repoDir, "_copie-simple", "supprimés"),
      missing: "Aucun fichier supprimé pour le moment, ou destination débranchée.",
    },
  ];
  return (
    <Section title="Fichiers de cette copie" className="grow">
      <ul className="rows">
        {rows.map((r) => (
          <li key={r.title} className="open-row">
            <span>
              {r.title}
              <span className="muted">{r.note}</span>
            </span>
            <button className="link strong" onClick={() => onOpen(r.path, r.missing)} aria-label={`Ouvrir : ${r.title}`}>
              Ouvrir
            </button>
          </li>
        ))}
      </ul>
      <p className="muted empty">Un fichier modifié est remplacé. Pour garder l'ancien contenu, active les versions dans les réglages.</p>
    </Section>
  );
}

export default function JobPage({
  job,
  running,
  progress,
  verifying,
  snapshots,
  drives,
  clouds,
  onRun,
  onVerify,
  onSetVerify,
  onReschedule,
  onEdit,
  onDelete,
  onCarry,
  onRecover,
  onReload,
  onOpen,
}: {
  job: Job;
  running: boolean;
  progress: Progress | undefined;
  /** Ce qui tourne est une vérification, pas une sauvegarde. */
  verifying: boolean;
  snapshots: SnapState | undefined;
  drives: Drive[] | null;
  clouds: CloudFolder[] | null;
  onRun: () => void;
  onVerify: () => void;
  onSetVerify: (enabled: boolean) => void;
  onReschedule: () => void;
  /** Ouvre la modification à une étape de l'assistant (4 : le résumé). */
  onEdit: (step: number) => void;
  onDelete: () => void;
  /** Exporter cette sauvegarde entière ailleurs. */
  onCarry: () => void;
  onRecover: (snapshotId: string) => void;
  onReload: () => void;
  onOpen: (path: string, missing: string) => void;
}) {
  const simple = job.kind === "simple";
  const status = statusLine(job, running, verifying);
  const place = placeOf(job.repoDir, drives, clouds);
  const problem = !running && (needsAttention(job) || (job.lastRun && !job.lastRun.ok));
  const settings: [string, string, string | null, number][] = [
    ["Nom", job.name, null, 4],
    ["Contenu", job.sources.map((s) => sourceName(s, drives)).join(", "), null, 1],
    ["Destination", place.title, place.inside || null, 2],
    ["Fréquence", describeSchedule(job.schedule, job.kind), null, 3],
    simple
      ? [
          "Anciennes versions",
          job.versions ? MODE_LABEL[job.versions.mode] : "Non gardées",
          job.versions ? `Gardées ${durationLabel(job.versions.days)}` : null,
          4,
        ]
      : keepsHistory(job.retention)
        ? ["Historique", retentionLabel(job.retention), null, 4]
        : ["Anciennes versions", "Non gardées", null, 4],
  ];

  return (
    <>
      <header className="page-head">
        <div>
          <h1>
            {simple ? "Copie" : "Sauvegarde"} «&nbsp;{job.name}&nbsp;»
          </h1>
          <p className="sub status">
            <Dot tone={status.tone} />
            {status.text}
          </p>
          {running && (
            <p className="sub">
              <Counter progress={progress} />
            </p>
          )}
        </div>
        <button className="primary" disabled={running} onClick={onRun}>
          {simple ? "Copier maintenant" : "Sauvegarder maintenant"}
        </button>
      </header>

      {problem && (
        <div className="problem" role="alert">
          <p>{problemText(job)}</p>
          {job.lastRun?.lastSuccess && !job.lastRun.ok && <p className="muted">{sentence(`Dernière réussite ${ago(job.lastRun.lastSuccess)}`)}</p>}
          {!job.scheduled && (
            <button disabled={running} onClick={onReschedule}>
              Réactiver
            </button>
          )}
        </div>
      )}
      {!running && !problem && job.lastRun?.ok && <p className="muted last-run">Dernier passage : {job.lastRun.message}</p>}

      <div className="columns">
        {simple && job.versions ? (
          <CopyHistory key={job.id} job={job} running={running} onOpen={onOpen} />
        ) : simple ? (
          <CopyFiles job={job} onOpen={onOpen} />
        ) : (
          <Versions job={job} state={snapshots} onReload={onReload} onRecover={onRecover} />
        )}

        <div className="side-column">
          <Section title={simple ? "Réglages de cette copie" : "Réglages de cette sauvegarde"}>
            <ul className="rows">
              {settings.map(([label, value, detail, step]) => (
                <li key={label}>
                  <button className="setting" disabled={running} onClick={() => onEdit(step)}>
                    <span>
                      <span className="cell-label">{label}</span>
                      {value}
                      {detail && <span className="muted">{detail}</span>}
                    </span>
                    <strong>Modifier</strong>
                  </button>
                </li>
              ))}
            </ul>
            <Space place={place} />
            <button className="link" disabled={running} onClick={onCarry}>
              Exporter cette {simple ? "copie" : "sauvegarde"}
            </button>
            <button className="link danger" disabled={running} onClick={onDelete}>
              Supprimer cette {simple ? "copie" : "sauvegarde"}
            </button>
          </Section>
          <Verification job={job} running={running} onVerify={onVerify} onSetVerify={onSetVerify} />
        </div>
      </div>
    </>
  );
}
