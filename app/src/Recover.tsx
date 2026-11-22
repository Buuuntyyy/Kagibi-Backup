// Récupérer des fichiers d'une sauvegarde sécurisée : depuis un de ses plans (le mot de
// passe est déjà dans le trousseau) ou depuis un disque ouvert directement, par exemple sur
// un nouvel ordinateur. Rien n'est modifié sur la sauvegarde ; le mot de passe d'un disque
// n'est gardé que tant que cet écran est ouvert.

import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Job, SetNotice, Snapshot, exportLabel, formatDate, formatSize, pickFolders } from "./lib";
import { IconDrive, IconExternal, IconLock } from "./icons";

interface ExportItem {
  id: string;
  createdAt: number;
  planName?: string | null;
  sourcePath: string;
  host: string;
  versionTime: string;
  target: string;
  files: number;
  bytes: number;
  exists: boolean;
}

// Historique des exports. Retirer une ligne ne supprime jamais les fichiers.
function ExportsList({ rev, setNotice }: { rev: number; setNotice: SetNotice }) {
  const [items, setItems] = useState<ExportItem[] | null>(null);

  const load = useCallback(() => {
    invoke<ExportItem[]>("exports_list")
      .then(setItems)
      .catch((e) => {
        setItems([]);
        setNotice({ kind: "error", text: String(e) });
      });
  }, [setNotice]);

  useEffect(() => {
    load();
  }, [load, rev]);

  async function forget(id: string) {
    try {
      await invoke("export_forget", { exportId: id });
      load();
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
  }

  return (
    <section className="panel">
      <h3>Fichiers déjà récupérés</h3>
      {items === null ? (
        <p className="hint">Chargement…</p>
      ) : items.length === 0 ? (
        <p className="hint">Rien pour le moment. Les versions que tu récupères apparaîtront ici.</p>
      ) : (
        <>
          <ul className="list">
            {items.map((x) => (
              <li key={x.id}>
                <div className="list-main">
                  <strong>{x.planName ?? "Disque ouvert"}{x.host ? ` · ${x.host}` : ""}</strong>
                  <span className="muted small">
                    Version du {new Date(x.versionTime).toLocaleString("fr-FR")} · récupérée le {formatDate(x.createdAt)} ·{" "}
                    {x.files.toLocaleString("fr-FR")} fichiers, {formatSize(x.bytes)}
                  </span>
                  <span className={`small ${x.exists ? "muted" : "bad"}`} title={x.target}>
                    {x.exists ? x.target : "Dossier introuvable (déplacé ou supprimé)"}
                  </span>
                </div>
                <div className="list-actions">
                  <button
                    disabled={!x.exists}
                    onClick={() =>
                      revealItemInDir(x.target).catch((e) =>
                        setNotice({ kind: "error", text: `Impossible d'ouvrir le dossier : ${e}` }),
                      )
                    }
                  >
                    <IconExternal size={16} /> Ouvrir
                  </button>
                  <button className="link" onClick={() => forget(x.id)}>Retirer</button>
                </div>
              </li>
            ))}
          </ul>
          <p className="hint">Ces dossiers sont des copies ordinaires, non protégées. « Retirer » n'efface aucun fichier.</p>
        </>
      )}
    </section>
  );
}

export default function Recover({
  jobs,
  initialJobId,
  setNotice,
}: {
  jobs: Job[];
  initialJobId: string | null;
  setNotice: SetNotice;
}) {
  const protectedJobs = jobs.filter((j) => j.kind === "protected");
  const [mode, setMode] = useState<"plan" | "disk">(protectedJobs.length > 0 ? "plan" : "disk");
  const [jobId, setJobId] = useState(initialJobId ?? "");
  const [repoDir, setRepoDir] = useState("");
  const [password, setPassword] = useState("");
  const [snaps, setSnaps] = useState<Snapshot[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [rev, setRev] = useState(0);

  const selectedId = protectedJobs.some((j) => j.id === jobId) ? jobId : protectedJobs[0]?.id ?? "";
  const canLoad = mode === "plan" ? Boolean(selectedId) : Boolean(repoDir && password);

  const loadVersions = useCallback(
    async (m: "plan" | "disk", id: string) => {
      setBusy(true);
      setSnaps(null);
      setNotice({ kind: "info", text: "Lecture de la sauvegarde…" });
      try {
        const list =
          m === "plan"
            ? await invoke<Snapshot[]>("job_snapshots", { jobId: id })
            : await invoke<Snapshot[]>("library_open", { repoDir, password });
        setSnaps(list);
        setNotice(list.length === 0 ? { kind: "info", text: "Cette sauvegarde ne contient encore aucune version." } : null);
      } catch (e) {
        setNotice({ kind: "error", text: String(e) });
      } finally {
        setBusy(false);
      }
    },
    [repoDir, password, setNotice],
  );

  // Arrivée depuis le tableau de bord sur un plan précis : ses versions s'affichent tout de suite.
  useEffect(() => {
    if (initialJobId && protectedJobs.some((j) => j.id === initialJobId)) {
      loadVersions("plan", initialJobId);
    }
  }, [initialJobId]); // eslint-disable-line react-hooks/exhaustive-deps

  async function exportOne(s: Snapshot) {
    const [target] = await pickFolders("Où mettre les fichiers récupérés ? Un nouveau dossier y sera créé.", false);
    if (!target) return;
    setBusy(true);
    setNotice({ kind: "info", text: "Récupération en cours (selon la taille, cela peut durer)…" });
    try {
      const label = exportLabel(new Date(s.startTime));
      const path =
        mode === "plan"
          ? await invoke<string>("job_export", { jobId: selectedId, snapshotId: s.id, target, label })
          : await invoke<string>("library_export", { repoDir, password, snapshotId: s.id, target, label });
      setNotice({ kind: "ok", text: `Fichiers récupérés dans ${path}`, path });
      setRev((r) => r + 1);
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <section className="panel">
        <p className="lead">
          Choisis une version, puis « Récupérer » : les fichiers sont copiés dans un nouveau dossier,
          lisibles dans l'Explorateur sans l'application ni mot de passe. La sauvegarde n'est pas modifiée.
        </p>

        <div className="choices">
          <button
            className={`choice ${mode === "plan" ? "selected" : ""}`}
            disabled={busy || protectedJobs.length === 0}
            onClick={() => {
              setMode("plan");
              setSnaps(null);
            }}
          >
            <IconLock />
            <span>
              <strong>Une de mes sauvegardes</strong>
              <span className="muted small">
                {protectedJobs.length === 0 ? "Aucune sauvegarde sécurisée sur cet ordinateur." : "Faites depuis cet ordinateur."}
              </span>
            </span>
          </button>
          <button
            className={`choice ${mode === "disk" ? "selected" : ""}`}
            disabled={busy}
            onClick={() => {
              setMode("disk");
              setSnaps(null);
            }}
          >
            <IconDrive />
            <span>
              <strong>Un disque de sauvegarde</strong>
              <span className="muted small">Ancien PC, autre ordinateur : branche le disque.</span>
            </span>
          </button>
        </div>

        {mode === "plan" ? (
          <div className="form-row">
            <select
              value={selectedId}
              disabled={busy}
              onChange={(e) => {
                setJobId(e.currentTarget.value);
                setSnaps(null);
              }}
              aria-label="Sauvegarde"
            >
              {protectedJobs.map((j) => (
                <option key={j.id} value={j.id}>
                  {j.name} — {j.repoDir}
                </option>
              ))}
            </select>
            <button className="primary" disabled={busy || !canLoad} onClick={() => loadVersions("plan", selectedId)}>
              Afficher les versions
            </button>
          </div>
        ) : (
          <>
            <label className="field-label" htmlFor="repo">Dossier de la sauvegarde</label>
            <div className="form-row">
              <input
                id="repo"
                value={repoDir}
                onChange={(e) => {
                  setRepoDir(e.currentTarget.value);
                  setSnaps(null);
                }}
                placeholder="E:\Sauvegardes\Documents"
              />
              <button
                disabled={busy}
                onClick={async () => {
                  const [dir] = await pickFolders("Dossier de la sauvegarde", false);
                  if (dir) {
                    setRepoDir(dir);
                    setSnaps(null);
                  }
                }}
              >
                Parcourir
              </button>
            </div>
            <label className="field-label" htmlFor="repo-pw">Mot de passe</label>
            <div className="form-row">
              <input id="repo-pw" type="password" value={password} onChange={(e) => setPassword(e.currentTarget.value)} />
              <button className="primary" disabled={busy || !canLoad} onClick={() => loadVersions("disk", "")}>
                Afficher les versions
              </button>
            </div>
          </>
        )}

        {snaps && snaps.length > 0 && (
          <ul className="list versions">
            {snaps.map((s, i) => (
              <li key={s.id}>
                <div className="list-main">
                  <strong>
                    {new Date(s.startTime).toLocaleString("fr-FR", { dateStyle: "full", timeStyle: "short" })}
                    {i === 0 && <span className="pill ok">La plus récente</span>}
                  </strong>
                  <span className="muted small" title={s.source.path}>
                    {s.source.path}
                    {s.source.host ? ` · ${s.source.host}` : ""}
                    {s.stats ? ` · ${s.stats.fileCount.toLocaleString("fr-FR")} fichiers, ${formatSize(s.stats.totalSize)}` : ""}
                  </span>
                </div>
                <div className="list-actions">
                  <button disabled={busy} onClick={() => exportOne(s)}>Récupérer</button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <ExportsList rev={rev} setNotice={setNotice} />
    </>
  );
}
