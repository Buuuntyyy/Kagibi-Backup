// Exporter une sauvegarde : la copier entière sur un autre disque, pour l'emporter ou en
// garder un double (`carry.rs`). Une fenêtre en une seule page : quelle sauvegarde, où,
// puis le résultat et comment s'en servir.

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Drive, Job, capitalize, driveTitle, elapsed, folderSafe, formatSize, jobTitle, joinPath, pickFolders } from "./lib";
import { IconCheck, IconClose, IconDrive, IconFolder, IconUsb } from "./icons";

type Target = { type: "drive"; root: string } | { type: "folder"; path: string };

function letter(path: string): string | null {
  return /^[A-Za-z]:/.exec(path)?.[0].toLowerCase() ?? null;
}

export default function Carry({
  jobs,
  initialJobId,
  drives,
  onClose,
}: {
  jobs: Job[];
  initialJobId: string | null;
  drives: Drive[] | null;
  onClose: () => void;
}) {
  const [jobId, setJobId] = useState<string | null>(initialJobId ?? (jobs.length === 1 ? jobs[0].id : null));
  const [size, setSize] = useState<{ id: string; bytes: number | null; error?: string } | null>(null);
  const [target, setTarget] = useState<Target | null>(null);
  const [busy, setBusy] = useState(false);
  const [started, setStarted] = useState(0);
  const [now, setNow] = useState(Date.now());
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const job = jobs.find((j) => j.id === jobId) ?? null;
  const simple = job?.kind === "simple";

  useEffect(() => {
    if (!jobId) return;
    let cancelled = false;
    setSize({ id: jobId, bytes: null });
    invoke<number>("job_carry_size", { jobId })
      .then((bytes) => !cancelled && setSize({ id: jobId, bytes }))
      .catch((e) => !cancelled && setSize({ id: jobId, bytes: null, error: String(e) }));
    return () => {
      cancelled = true;
    };
  }, [jobId]);

  useEffect(() => {
    if (!busy) return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [busy]);

  // Les disques autres que celui de la sauvegarde d'abord, celui de l'ordinateur en dernier.
  const rank = (d: Drive) => (d.system ? 3 : d.kind === "removable" ? 0 : d.kind === "network" ? 1 : 2);
  const list = [...(drives ?? [])].sort((a, b) => rank(a) - rank(b) || a.root.localeCompare(b.root));
  const parent = target ? (target.type === "drive" ? target.root : target.path) : "";
  const folder = job && parent ? joinPath(parent, folderSafe(job.name)) : "";
  const targetDrive = list.find((d) => letter(d.root) === letter(parent)) ?? null;
  const sameDisk = Boolean(job && parent && letter(parent) && letter(parent) === letter(job.repoDir));
  const bytes = size && size.id === jobId ? size.bytes : null;
  const tooBig = Boolean(bytes !== null && targetDrive?.free != null && bytes > targetDrive.free);
  const ready = Boolean(job && target && bytes !== null && !tooBig && !busy);

  async function start() {
    if (!job || !parent) return;
    setBusy(true);
    setError(null);
    setStarted(Date.now());
    setNow(Date.now());
    try {
      setDone(await invoke<string>("job_carry", { jobId: job.id, target: parent }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-labelledby="carry-title">
      <div className="wizard">
        <header className="wizard-head">
          <h2 id="carry-title">Exporter une sauvegarde</h2>
          <button className="icon-btn" onClick={onClose} disabled={busy} aria-label="Fermer">
            <IconClose />
          </button>
        </header>

        <div className="wizard-body">
          {done && job ? (
            <div className="carry-done" role="status">
              <p className="lead">
                <IconCheck /> {capitalize(jobTitle(job))} est exportée.
              </p>
              <p>
                Dans <code>{done}</code>
              </p>
              {simple ? (
                <p className="muted">
                  Des fichiers ordinaires, tels qu'ils sont aujourd'hui : ils s'ouvrent sur n'importe quel ordinateur,
                  sans l'application.
                </p>
              ) : (
                <p className="muted">
                  Une copie complète de la sauvegarde, toujours chiffrée, avec toutes ses versions. Pour l'ouvrir sur
                  un autre ordinateur : installe Kagibi Backup, puis « Récupérer », « Un autre disque de sauvegarde », et
                  le même mot de passe. Elle n'est pas mise à jour toute seule : exporte de nouveau pour la
                  rafraîchir.
                </p>
              )}
            </div>
          ) : (
            <>
              <p className="lead">Quelle sauvegarde ?</p>
              <div className="options">
                {jobs.map((j) => (
                  <label key={j.id} className={`option ${jobId === j.id ? "selected" : ""}`}>
                    <input type="radio" name="carry-job" checked={jobId === j.id} disabled={busy} onChange={() => setJobId(j.id)} />
                    <span>
                      <strong>{j.name}</strong>
                      <span className="muted small">
                        {j.kind === "simple" ? "Copie de fichiers" : "Sauvegarde sécurisée"}
                        {jobId === j.id &&
                          (size?.error
                            ? ""
                            : bytes === null
                              ? " · calcul de la taille…"
                              : ` · ${formatSize(bytes)}`)}
                      </span>
                    </span>
                  </label>
                ))}
              </div>
              {size?.error && size.id === jobId && <p className="callout bad">{size.error}</p>}
              {job && (
                <p className="hint">
                  {simple
                    ? "Les fichiers sont copiés tels qu'ils sont aujourd'hui (la dernière version s'il y en a), sans les anciennes versions."
                    : "Toute la sauvegarde est copiée, chiffrée, avec ses anciennes versions. Elle s'ouvre avec le même mot de passe."}
                </p>
              )}

              <p className="lead carry-where">Où ?</p>
              <div className="drives">
                {drives === null && <p className="hint">Recherche des disques…</p>}
                {list.map((d) => {
                  const on = target?.type === "drive" && target.root === d.root;
                  return (
                    <button key={d.root} className={`drive ${on ? "selected" : ""}`} disabled={busy} onClick={() => setTarget({ type: "drive", root: d.root })}>
                      <span className="drive-icon">{d.kind === "removable" ? <IconUsb size={22} /> : <IconDrive size={22} />}</span>
                      <span className="drive-main">
                        <strong>
                          {driveTitle(d)}
                          {d.system && <span className="pill warn">Cet ordinateur</span>}
                          {!d.system && d.kind === "removable" && <span className="pill ok">Externe</span>}
                        </strong>
                        {d.free != null && <span className="muted small">{formatSize(d.free)} libres</span>}
                      </span>
                      {on && <IconCheck />}
                    </button>
                  );
                })}
                <button
                  className={`drive ${target?.type === "folder" ? "selected" : ""}`}
                  disabled={busy}
                  onClick={async () => {
                    const [dir] = await pickFolders("Exporter dans", false);
                    if (dir) setTarget({ type: "folder", path: dir });
                  }}
                >
                  <span className="drive-icon"><IconFolder size={22} /></span>
                  <span className="drive-main">
                    <strong>Choisir un dossier…</strong>
                    <span className="muted small">{target?.type === "folder" ? target.path : "NAS, dossier partagé, autre emplacement"}</span>
                  </span>
                  {target?.type === "folder" && <IconCheck />}
                </button>
              </div>

              {sameDisk && (
                <p className="callout warn">
                  C'est le disque où se trouve déjà la sauvegarde : ce double disparaîtrait avec lui en cas de panne.
                  Préfère un autre disque ou une clé.
                </p>
              )}
              {tooBig && (
                <p className="callout bad">
                  Pas assez de place : {formatSize(targetDrive!.free!)} libres pour {formatSize(bytes!)}.
                </p>
              )}
              {folder && !tooBig && (
                <p className="hint">
                  Un nouveau dossier est créé, rien n'est remplacé : <code>{folder}</code>
                </p>
              )}
              {busy && (
                <p className="callout" role="status">
                  <span className="spinner" /> Export en cours depuis {elapsed((now - started) / 1000)}… Ne débranche pas
                  le disque.
                </p>
              )}
              {error && <p className="callout bad">{error}</p>}
            </>
          )}
        </div>

        <footer className="wizard-foot">
          {done ? (
            <>
              <button onClick={() => revealItemInDir(done).catch(() => {})}>Afficher le dossier</button>
              <button className="primary" onClick={onClose}>Fermer</button>
            </>
          ) : (
            <>
              <button onClick={onClose} disabled={busy}>Annuler</button>
              <button className="primary" disabled={!ready} onClick={start}>
                {busy ? "Export…" : "Exporter"}
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
