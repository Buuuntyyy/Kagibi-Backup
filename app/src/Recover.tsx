// Récupérer des fichiers d'une sauvegarde sécurisée : choisir une date, ce qu'on reprend,
// puis où le copier. Depuis un de ses plans (le mot de passe est déjà dans le trousseau) ou
// depuis un disque ouvert directement, par exemple sur un nouvel ordinateur. Rien n'est
// modifié sur la sauvegarde ni remplacé sur l'ordinateur ; le mot de passe d'un disque n'est
// gardé que tant que cet écran est ouvert.

import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Job, SetNotice, Snapshot, baseName, exportLabel, formatDate, formatSize, pickFolders, versionDate } from "./lib";
import { Section } from "./parts";
import FilePicker, { Search, VersionEntry } from "./FilePicker";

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

interface PutBack {
  restored: number;
  unchanged: number;
  beside: string[];
  shown: string | null;
}

/** Ce qui s'est passé en remettant des fichiers à leur place, en une phrase par cas. */
function putBackText(r: PutBack): string {
  const s = (n: number) => (n > 1 ? "s" : "");
  const parts: string[] = [];
  if (r.restored) parts.push(r.restored > 1 ? `${r.restored} fichiers remis à leur place.` : "1 fichier remis à sa place.");
  if (r.beside.length === 1) parts.push(`Un élément avait changé : il est gardé, et la version récupérée est à côté, « ${baseName(r.beside[0])} ».`);
  if (r.beside.length > 1) parts.push(`${r.beside.length} éléments avaient changé : ils sont gardés, et les versions récupérées sont à côté.`);
  if (r.unchanged) parts.push(`${r.unchanged} fichier${s(r.unchanged)} identique${s(r.unchanged)} laissé${s(r.unchanged)} tel${s(r.unchanged)} quel${s(r.unchanged)}.`);
  return parts.join(" ") || "Les dossiers sont à leur place.";
}

// Historique des exports. Retirer une ligne ne supprime jamais les fichiers.
function ExportsList({ rev, setNotice }: { rev: number; setNotice: SetNotice }) {
  const [items, setItems] = useState<ExportItem[] | null>(null);

  const load = useCallback(() => {
    invoke<ExportItem[]>("exports_list")
      .then((l) => setItems(l ?? []))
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
    <Section title="Fichiers déjà récupérés">
      {items === null ? (
        <p className="muted empty">Lecture…</p>
      ) : items.length === 0 ? (
        <p className="muted empty">Rien pour le moment. Les versions que tu récupères apparaîtront ici.</p>
      ) : (
        <>
          <ul className="rows">
            {items.map((x) => (
              <li key={x.id} className="open-row">
                <span title={x.target}>
                  {baseName(x.target)}
                  <span className="muted">
                    {x.planName ? `Sauvegarde « ${x.planName} »` : "Disque ouvert"}
                    {x.host ? ` · ${x.host}` : ""} · récupérée le {formatDate(x.createdAt)} ·{" "}
                    {x.files.toLocaleString("fr-FR")} fichiers, {formatSize(x.bytes)}
                  </span>
                  <span className={x.exists ? "muted" : "text-bad"}>
                    {x.exists ? x.target : "Dossier introuvable (déplacé ou supprimé)"}
                  </span>
                </span>
                <span className="row-buttons">
                  <button
                    className="link strong"
                    disabled={!x.exists}
                    onClick={() =>
                      revealItemInDir(x.target).catch((e) =>
                        setNotice({ kind: "error", text: `Impossible d'ouvrir le dossier : ${e}` }),
                      )
                    }
                  >
                    Ouvrir
                  </button>
                  <button className="link" onClick={() => forget(x.id)}>Retirer</button>
                </span>
              </li>
            ))}
          </ul>
          <p className="muted empty">Ces dossiers sont des copies ordinaires, non protégées. « Retirer » n'efface aucun fichier.</p>
        </>
      )}
    </Section>
  );
}

export default function Recover({
  jobs,
  initialJobId,
  initialSnapshotId,
  setNotice,
}: {
  jobs: Job[];
  initialJobId: string | null;
  initialSnapshotId: string | null;
  setNotice: SetNotice;
}) {
  const protectedJobs = jobs.filter((j) => j.kind === "protected");
  const copies = jobs.filter((j) => j.kind === "simple");
  const [mode, setMode] = useState<"plan" | "disk">(protectedJobs.length > 0 ? "plan" : "disk");
  const [jobId, setJobId] = useState(initialJobId ?? "");
  const [repoDir, setRepoDir] = useState("");
  const [password, setPassword] = useState("");
  const [snaps, setSnaps] = useState<Snapshot[] | null>(null);
  const [picked, setPicked] = useState<string | null>(initialSnapshotId);
  const [target, setTarget] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [rev, setRev] = useState(0);
  // Éléments choisis, pour la version où on les a cochés ; aucun : toute la version.
  const [choice, setChoice] = useState<{ id: string; paths: string[] } | null>(null);
  const [picking, setPicking] = useState(false);
  const [inPlace, setInPlace] = useState(false);
  // Seule la dernière lecture demandée compte.
  const request = useRef(0);

  const selectedId = protectedJobs.some((j) => j.id === jobId) ? jobId : protectedJobs[0]?.id ?? "";
  const selected = snaps?.find((s) => s.id === picked) ?? snaps?.[0] ?? null;
  const paths = selected && choice?.id === selected.id ? choice.paths : [];
  // Seulement des éléments choisis, d'une sauvegarde de cet ordinateur : un disque ouvert
  // porte les chemins d'un autre.
  const canPutBack = mode === "plan" && paths.length > 0;
  const putting = canPutBack && inPlace;

  const clear = () => {
    request.current++;
    setSnaps(null);
    setError(null);
    setLoading(false);
  };

  const loadVersions = useCallback(
    async (m: "plan" | "disk", id: string) => {
      const mine = ++request.current;
      setLoading(true);
      setSnaps(null);
      setError(null);
      try {
        const list =
          m === "plan"
            ? await invoke<Snapshot[]>("job_snapshots", { jobId: id })
            : await invoke<Snapshot[]>("library_open", { repoDir, password });
        if (mine === request.current) setSnaps(list ?? []);
      } catch (e) {
        if (mine === request.current) setError(String(e));
      } finally {
        if (mine === request.current) setLoading(false);
      }
    },
    [repoDir, password],
  );

  // Les versions d'un plan s'affichent dès qu'il est choisi.
  useEffect(() => {
    if (mode === "plan" && selectedId) loadVersions("plan", selectedId);
  }, [mode, selectedId]); // eslint-disable-line react-hooks/exhaustive-deps

  // Dossier proposé d'office : Téléchargements.
  useEffect(() => {
    invoke<{ label: string; path: string }[]>("suggested_folders")
      .then((l) => {
        const downloads = l?.find((f) => f.label === "Téléchargements")?.path;
        if (downloads) setTarget((t) => t || downloads);
      })
      .catch(() => {});
  }, []);

  async function chooseTarget() {
    const [dir] = await pickFolders("Où mettre les fichiers récupérés ? Un nouveau dossier y sera créé.", false);
    if (dir) setTarget(dir);
  }

  const browse = useCallback(
    (path: string) =>
      mode === "plan"
        ? invoke<VersionEntry[]>("job_browse", { jobId: selectedId, snapshotId: selected?.id, path })
        : invoke<VersionEntry[]>("library_browse", { repoDir, password, snapshotId: selected?.id, path }),
    [mode, selectedId, selected?.id, repoDir, password],
  );
  const search = (query: string) =>
    mode === "plan"
      ? invoke<Search>("job_search", { jobId: selectedId, snapshotId: selected?.id, query })
      : invoke<Search>("library_search", { repoDir, password, snapshotId: selected?.id, query });
  const closePicker = useCallback(() => setPicking(false), []);

  async function exportSelected() {
    if (!selected || (!putting && !target)) return;
    setBusy(true);
    setNotice({ kind: "info", text: "Récupération en cours (selon la taille, cela peut durer)…" });
    try {
      const label = exportLabel(new Date(selected.startTime));
      if (putting) {
        const report = await invoke<PutBack>("job_put_back", { jobId: selectedId, snapshotId: selected.id, label, paths });
        setNotice({ kind: "ok", text: putBackText(report), path: report.shown ?? undefined });
        return;
      }
      const path =
        mode === "plan"
          ? await invoke<string>("job_export", { jobId: selectedId, snapshotId: selected.id, target, label, paths })
          : await invoke<string>("library_export", { repoDir, password, snapshotId: selected.id, target, label, paths });
      setNotice({ kind: "ok", text: `Fichiers récupérés dans ${path}`, path });
      setRev((r) => r + 1);
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  const severalSources = snaps !== null && new Set(snaps.map((s) => s.source.path)).size > 1;
  const date = selected ? versionDate(selected.startTime) : null;

  return (
    <>
      <header className="page-head">
        <div>
          <h1>Récupérer mes fichiers</h1>
          <p className="sub">Choisis une date, ce que tu veux reprendre, puis où le copier.</p>
        </div>
        {protectedJobs.length > 0 && (
          <button
            disabled={busy}
            onClick={() => {
              clear();
              setPicked(null);
              setMode((m) => (m === "plan" ? "disk" : "plan"));
            }}
          >
            {mode === "plan" ? "Ouvrir un autre disque…" : "Revenir à mes sauvegardes"}
          </button>
        )}
      </header>

      {mode === "disk" && (
        <Section title="Ouvrir un disque de sauvegarde">
          <p className="muted empty">Ancien ordinateur, autre PC : branche le disque, puis indique le dossier et son mot de passe.</p>
          <form
            className="disk-form"
            onSubmit={(e) => {
              e.preventDefault();
              if (repoDir && password) loadVersions("disk", "");
            }}
          >
            <label htmlFor="repo">Dossier de la sauvegarde</label>
            <div className="form-row">
              <input
                id="repo"
                value={repoDir}
                onChange={(e) => {
                  setRepoDir(e.currentTarget.value);
                  clear();
                }}
                placeholder="E:\Sauvegardes\Documents"
              />
              <button
                type="button"
                disabled={busy}
                onClick={async () => {
                  const [dir] = await pickFolders("Dossier de la sauvegarde", false);
                  if (dir) {
                    setRepoDir(dir);
                    clear();
                  }
                }}
              >
                Parcourir
              </button>
            </div>
            <label htmlFor="repo-pw">Mot de passe</label>
            <div className="form-row">
              <input id="repo-pw" type="password" value={password} onChange={(e) => setPassword(e.currentTarget.value)} />
              <button type="submit" disabled={busy || loading || !repoDir || !password}>
                Afficher les versions
              </button>
            </div>
          </form>
        </Section>
      )}

      {(mode === "plan" || loading || error || snaps) && (
        <div className="columns">
          <Section
            title="1. À quelle date ?"
            className="dates"
            action={
              mode === "plan" && protectedJobs.length > 1 ? (
                <select
                  value={selectedId}
                  disabled={busy}
                  aria-label="Sauvegarde"
                  onChange={(e) => {
                    setPicked(null);
                    setJobId(e.currentTarget.value);
                  }}
                >
                  {protectedJobs.map((j) => (
                    <option key={j.id} value={j.id}>Sauvegarde « {j.name} »</option>
                  ))}
                </select>
              ) : mode === "plan" ? (
                <span className="muted">Sauvegarde « {protectedJobs[0]?.name} »</span>
              ) : null
            }
          >
            {loading ? (
              <p className="muted empty">
                <span className="spinner" /> Lecture de la sauvegarde…
              </p>
            ) : error ? (
              <div className="empty">
                <p className="text-bad">{error}</p>
                <button onClick={() => loadVersions(mode, selectedId)}>Réessayer</button>
              </div>
            ) : snaps && snaps.length === 0 ? (
              <p className="muted empty">Cette sauvegarde ne contient encore aucune version.</p>
            ) : (
              <ul className="dates-list">
                {snaps?.map((s) => {
                  const d = versionDate(s.startTime);
                  const on = s.id === selected?.id;
                  return (
                    <li key={s.id}>
                      <button className={on ? "selected" : ""} aria-pressed={on} disabled={busy} onClick={() => setPicked(s.id)}>
                        <span>
                          {d.day}
                          {severalSources && <span className="source"> · {baseName(s.source.path)}</span>}
                        </span>
                        <span className="num">{d.time}</span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </Section>

          <div className="side-column wide">
            <Section title="2. Quels fichiers ?">
              <button className="target" disabled={busy || !selected} onClick={() => setPicking(true)}>
                <span title={paths.join("\n")}>
                  {paths.length === 0
                    ? "Toute la version"
                    : paths.length === 1
                      ? paths[0]
                      : `${paths.length} éléments choisis`}
                </span>
                <strong>{paths.length === 0 ? "Choisir des fichiers" : "Modifier"}</strong>
              </button>
            </Section>
            <Section title="3. Où les copier ?">
              {canPutBack && (
                <div className="options where">
                  <label className={`option ${putting ? "" : "selected"}`}>
                    <input type="radio" name="where" checked={!putting} disabled={busy} onChange={() => setInPlace(false)} />
                    <span>
                      <strong>Dans un nouveau dossier</strong>
                      <span className="muted small">Pour regarder avant de remettre quoi que ce soit.</span>
                    </span>
                  </label>
                  <label className={`option ${putting ? "selected" : ""}`}>
                    <input type="radio" name="where" checked={putting} disabled={busy} onChange={() => setInPlace(true)} />
                    <span>
                      <strong>À leur emplacement d'origine</strong>
                      <span className="muted small">
                        Rien n'est remplacé : à côté d'un fichier qui a changé, la version récupérée porte sa date.
                      </span>
                    </span>
                  </label>
                </div>
              )}
              {!putting && (
                <button className="target" disabled={busy} onClick={chooseTarget}>
                  <span title={target}>{target || "Aucun dossier choisi"}</span>
                  <strong>{target ? "Changer" : "Choisir"}</strong>
                </button>
              )}
              {selected && date && (
                <dl className="facts">
                  <dt>Version</dt>
                  <dd>
                    {date.day}, {date.time}
                    {selected.stats ? `, ${formatSize(selected.stats.totalSize)}, ${selected.stats.fileCount.toLocaleString("fr-FR")} fichiers` : ""}
                  </dd>
                  <dt>Contenu</dt>
                  <dd title={selected.source.path}>
                    {selected.source.path}
                    {selected.source.host ? ` (${selected.source.host})` : ""}
                  </dd>
                  {!putting && (
                    <>
                      <dt>Dossier créé</dt>
                      <dd>
                        {baseName(selected.source.path)} - {exportLabel(new Date(selected.startTime))}
                      </dd>
                    </>
                  )}
                  <dt>Tes fichiers</dt>
                  <dd>{putting ? "Rien n'est remplacé ni effacé" : "Rien n'est modifié ni remplacé"}</dd>
                </dl>
              )}
              <button className="primary" disabled={busy || !selected || (!putting && !target)} onClick={exportSelected}>
                {busy
                  ? "Récupération…"
                  : putting
                    ? paths.length > 1 ? `Remettre ${paths.length} éléments à leur place` : "Remettre 1 élément à sa place"
                    : paths.length === 0
                    ? "Récupérer cette version"
                    : `Récupérer ${paths.length} élément${paths.length > 1 ? "s" : ""}`}
              </button>
            </Section>
            <ExportsList rev={rev} setNotice={setNotice} />
          </div>
        </div>
      )}

      {mode === "disk" && !loading && !error && !snaps && <ExportsList rev={rev} setNotice={setNotice} />}

      {picking && selected && (
        <FilePicker
          rootName={baseName(selected.source.path)}
          initial={paths}
          load={browse}
          search={search}
          onClose={closePicker}
          onDone={(chosen) => {
            setChoice({ id: selected.id, paths: chosen });
            setPicking(false);
          }}
        />
      )}

      {copies.length > 0 && (
        <Section title="Copies de fichiers">
          <p className="muted empty">Elles se récupèrent directement dans leur dossier, avec l'Explorateur.</p>
          <ul className="rows">
            {copies.map((j) => (
              <li key={j.id} className="open-row">
                <span>
                  {j.name}
                  <span className="muted">{j.repoDir}</span>
                </span>
                <button
                  className="link strong"
                  onClick={() => revealItemInDir(j.repoDir).catch((e) => setNotice({ kind: "error", text: `Impossible d'ouvrir le dossier : ${e}` }))}
                >
                  Ouvrir
                </button>
              </li>
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}
