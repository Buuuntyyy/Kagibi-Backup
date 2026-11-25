// Page d'une sauvegarde : son état et le bouton pour la lancer, ses versions à remonter
// dans le temps (ou, pour une copie, ses dossiers), et ses réglages à droite.

import { useState } from "react";
import {
  CloudFolder,
  Drive,
  Job,
  ago,
  baseName,
  describeSchedule,
  formatSize,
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
import { retentionLabel } from "./VersionOptions";
import { Dot, Section, Space, Strip } from "./parts";

const PAGE = 40;

function statusLine(job: Job, running: boolean): { tone: "ok" | "bad" | "idle" | "busy"; text: string } {
  const next = nextRun(job.schedule);
  const verb = job.kind === "simple" ? "Copie" : "Sauvegarde";
  if (running) return { tone: "busy", text: `${verb} en cours…` };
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
          <Strip days={versionDays(state.list, 30)} tall />
          <div className="strip-axis muted">
            <span>{start.toLocaleDateString("fr-FR", { day: "numeric", month: "short" })}</span>
            <span>Aujourd'hui</span>
          </div>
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

function CopyFiles({ job, onOpen }: { job: Job; onOpen: (path: string, missing: string) => void }) {
  const kept = job.versions?.days;
  const rows = [
    {
      title: "Dossier de la copie",
      note: "Des fichiers ordinaires, lisibles sans l'application.",
      path: job.repoDir,
      missing: "Dossier introuvable : le disque est-il branché ?",
    },
    ...(job.versions
      ? [
          {
            title: "Anciennes versions",
            note: kept ? `Gardées ${kept === 365 ? "1 an" : `${kept} jours`}.` : "Gardées sans limite.",
            path: joinPath(job.repoDir, "_copie-simple", "versions"),
            missing: "Pas encore d'ancienne version : aucun fichier modifié depuis l'activation, ou destination débranchée.",
          },
        ]
      : []),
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
      {!job.versions && (
        <p className="muted empty">Un fichier modifié est remplacé. Pour garder l'ancien contenu, active les versions dans les réglages.</p>
      )}
    </Section>
  );
}

export default function JobPage({
  job,
  running,
  snapshots,
  drives,
  clouds,
  onRun,
  onReschedule,
  onEdit,
  onDelete,
  onRecover,
  onReload,
  onOpen,
}: {
  job: Job;
  running: boolean;
  snapshots: SnapState | undefined;
  drives: Drive[] | null;
  clouds: CloudFolder[] | null;
  onRun: () => void;
  onReschedule: () => void;
  /** Ouvre la modification à une étape de l'assistant (4 : le résumé). */
  onEdit: (step: number) => void;
  onDelete: () => void;
  onRecover: (snapshotId: string) => void;
  onReload: () => void;
  onOpen: (path: string, missing: string) => void;
}) {
  const simple = job.kind === "simple";
  const status = statusLine(job, running);
  const place = placeOf(job.repoDir, drives, clouds);
  const problem = !running && (needsAttention(job) || (job.lastRun && !job.lastRun.ok));
  const days = job.versions?.days;
  const settings: [string, string, string | null, number][] = [
    ["Nom", job.name, null, 4],
    ["Contenu", job.sources.map(baseName).join(", "), null, 1],
    ["Destination", place.title, place.inside || null, 2],
    ["Fréquence", describeSchedule(job.schedule), null, 3],
    simple
      ? [
          "Anciennes versions",
          !job.versions ? "Non gardées" : days ? `Gardées ${days === 365 ? "1 an" : `${days} jours`}` : "Gardées sans limite",
          null,
          4,
        ]
      : ["Historique", retentionLabel(job.retention), null, 4],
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
      {!problem && job.lastRun?.ok && <p className="muted last-run">Dernier passage : {job.lastRun.message}</p>}

      <div className="columns">
        {simple ? (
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
            <button className="link danger" disabled={running} onClick={onDelete}>
              Supprimer cette {simple ? "copie" : "sauvegarde"}
            </button>
          </Section>
        </div>
      </div>
    </>
  );
}
