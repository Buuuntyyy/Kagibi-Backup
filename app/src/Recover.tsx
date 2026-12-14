// Récupérer des fichiers d'une sauvegarde sécurisée : choisir une date, ce qu'on reprend,
// puis où le copier. Depuis un de ses plans (le mot de passe est déjà dans le trousseau) ou
// depuis un disque ouvert directement, par exemple sur un nouvel ordinateur. Rien n'est
// modifié sur la sauvegarde ni remplacé sur l'ordinateur ; le mot de passe d'un disque n'est
// gardé que tant que cet écran est ouvert.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Job, SetNotice, Snapshot, ago, baseName, exportLabel, formatDate, formatSize, pickFolders, versionDate } from "./lib";
import { IconCheck } from "./icons";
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
  replaced: number;
  beside: string[];
  shown: string | null;
}

/** Ce qui s'est passé en remettant des fichiers à leur place, en une phrase par cas. */
function putBackText(r: PutBack): string {
  const s = (n: number) => (n > 1 ? "s" : "");
  const parts: string[] = [];
  if (r.restored) parts.push(r.restored > 1 ? `${r.restored} fichiers remis à leur place.` : "1 fichier remis à sa place.");
  if (r.replaced) {
    parts.push(
      r.replaced > 1
        ? `${r.replaced} fichiers remplacés. Leur version précédente est dans la Corbeille.`
        : "1 fichier remplacé. Sa version précédente est dans la Corbeille.",
    );
  }
  if (r.beside.length === 1) parts.push(`Un élément avait changé : il est gardé, et la version récupérée est à côté, « ${baseName(r.beside[0])} ».`);
  if (r.beside.length > 1) parts.push(`${r.beside.length} éléments avaient changé : ils sont gardés, et les versions récupérées sont à côté.`);
  if (r.unchanged) parts.push(`${r.unchanged} fichier${s(r.unchanged)} identique${s(r.unchanged)} laissé${s(r.unchanged)} tel${s(r.unchanged)} quel${s(r.unchanged)}.`);
  return parts.join(" ") || "Les dossiers sont à leur place.";
}

// Une seule étape est ouverte à la fois, pour que la page tienne dans la fenêtre. Une étape
// terminée se replie sur le choix fait ; une étape pas encore atteinte n'a que son titre.
function Step({
  number,
  title,
  hint,
  summary,
  open,
  reached,
  disabled,
  onOpen,
  children,
}: {
  number: number;
  title: string;
  hint?: string;
  summary?: string;
  open: boolean;
  reached: boolean;
  disabled: boolean;
  onOpen: () => void;
  children: ReactNode;
}) {
  const done = reached && !open;
  return (
    <section className={`rstep ${open ? "open" : done ? "done" : "later"}`} aria-labelledby={`rstep-${number}`}>
      <span className="rstep-number" aria-hidden="true">{done ? <IconCheck /> : number}</span>
      <div className="rstep-body">
        <div className="rstep-head">
          <h2 id={`rstep-${number}`}>{title}</h2>
          {done && (
            <>
              <span className="rstep-summary" title={summary}>{summary}</span>
              <button disabled={disabled} onClick={onOpen} aria-label={`Modifier : ${title}`}>Modifier</button>
            </>
          )}
        </div>
        {open && (
          <>
            {hint && <p className="muted">{hint}</p>}
            {children}
          </>
        )}
      </div>
    </section>
  );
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
    <details className="recover-more">
      <summary>Fichiers déjà récupérés{items?.length ? ` (${items.length})` : ""}</summary>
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
    </details>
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
  // Jamais coché d'office.
  const [replace, setReplace] = useState(false);
  // L'étape ouverte et la plus avancée déjà vue. On arrive plus loin depuis la page d'une
  // sauvegarde, qui a déjà fait les premiers choix.
  const first = initialSnapshotId ? 3 : initialJobId ? 2 : 1;
  const [step, setStep] = useState(first);
  const [reached, setReached] = useState(first);
  const go = (n: number) => {
    setStep(n);
    setReached((r) => Math.max(r, n));
  };
  // Seule la dernière lecture demandée compte.
  const request = useRef(0);

  const selectedId = protectedJobs.some((j) => j.id === jobId) ? jobId : protectedJobs[0]?.id ?? "";
  const selected = snaps?.find((s) => s.id === picked) ?? snaps?.[0] ?? null;
  const paths = selected && choice?.id === selected.id ? choice.paths : [];
  // Seulement pour une sauvegarde de cet ordinateur : un disque ouvert porte les chemins
  // d'un autre.
  const canPutBack = mode === "plan";
  const putting = canPutBack && inPlace;

  const clear = () => {
    request.current++;
    setSnaps(null);
    setError(null);
    setLoading(false);
    setReached(1);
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
        if (mine !== request.current) return;
        setSnaps(list ?? []);
        // Un disque ouvert avec son mot de passe : on passe directement à la date.
        if (m === "disk" && list?.length) go(2);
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
    if (putting && replace) {
      const agreed = await ask(
        "Les fichiers modifiés depuis cette version seront remplacés. Leur version actuelle ira dans la Corbeille.",
        { title: "Remplacer les fichiers", kind: "warning", okLabel: "Remplacer", cancelLabel: "Annuler" },
      );
      if (!agreed) return;
    }
    setBusy(true);
    setNotice({ kind: "info", text: "Récupération en cours (selon la taille, cela peut durer)…" });
    try {
      const label = exportLabel(new Date(selected.startTime));
      if (putting) {
        const report = await invoke<PutBack>("job_put_back", { jobId: selectedId, snapshotId: selected.id, label, paths, replace });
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
  const stepProps = (n: number) => ({ number: n, open: step === n, reached: n <= reached, disabled: busy, onOpen: () => go(n) });
  const chosenText = paths.length === 0 ? "Tous les fichiers" : paths.length === 1 ? paths[0] : `${paths.length} éléments choisis`;
  const jobName = protectedJobs.find((j) => j.id === selectedId)?.name;

  return (
    <>
      <header className="page-head">
        <div>
          <h1>Récupérer mes fichiers</h1>
          <p className="sub">Retrouve un fichier perdu ou reviens à une version d'avant, en quatre étapes.</p>
        </div>
      </header>

      <div className="recover">
        <Step {...stepProps(1)} title="Quelle sauvegarde ?" summary={mode === "plan" ? jobName : repoDir}>
          <div className="options">
            {protectedJobs.map((j) => {
              const on = mode === "plan" && j.id === selectedId;
              const last = j.lastRun?.lastSuccess;
              return (
                <label key={j.id} className={`option ${on ? "selected" : ""}`}>
                  <input
                    type="radio"
                    name="backup"
                    checked={on}
                    disabled={busy}
                    onChange={() => {
                      if (mode === "disk") clear();
                      setPicked(null);
                      setMode("plan");
                      setJobId(j.id);
                      setReached(1);
                    }}
                  />
                  <span>
                    <strong>{j.name}</strong>
                    <span className="muted" title={j.sources.join("\n")}>
                      {j.sources.map(baseName).join(", ")}
                      {last ? ` · dernière sauvegarde ${ago(last)}` : ""}
                    </span>
                  </span>
                </label>
              );
            })}
            {protectedJobs.length > 0 && (
              <label className={`option ${mode === "disk" ? "selected" : ""}`}>
                <input
                  type="radio"
                  name="backup"
                  checked={mode === "disk"}
                  disabled={busy}
                  onChange={() => {
                    clear();
                    setPicked(null);
                    setMode("disk");
                  }}
                />
                <span>
                  <strong>Un autre disque de sauvegarde</strong>
                  <span className="muted">Ancien ordinateur ou autre PC.</span>
                </span>
              </label>
            )}
          </div>
          {mode === "disk" && (
            <form
              className="disk-form"
              onSubmit={(e) => {
                e.preventDefault();
                if (repoDir && password) loadVersions("disk", "");
              }}
            >
              <p className="muted">Branche le disque, puis indique le dossier de la sauvegarde et son mot de passe.</p>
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
          )}
          {mode === "disk" && loading && (
            <p className="muted empty">
              <span className="spinner" /> Lecture de la sauvegarde…
            </p>
          )}
          {mode === "disk" && error && <p className="text-bad empty">{error}</p>}
          {mode === "disk" && snaps?.length === 0 && <p className="muted empty">Cette sauvegarde ne contient encore aucune version.</p>}
          {(mode === "plan" || !!snaps?.length) && (
            <button className="primary rstep-next" disabled={busy} onClick={() => go(2)}>Continuer</button>
          )}
        </Step>

        <Step
          {...stepProps(2)}
          title="De quelle date ?"
          hint="Choisis un jour où tes fichiers étaient comme tu les veux."
          summary={date ? `${date.day}, ${date.time}` : ""}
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
              <>
                <ul className="dates-list">
                  {snaps?.map((s, i) => {
                    const d = versionDate(s.startTime);
                    const on = s.id === selected?.id;
                    return (
                      <li key={s.id}>
                        <button className={on ? "selected" : ""} aria-pressed={on} disabled={busy} onClick={() => setPicked(s.id)}>
                          <span className="mark">{on && <IconCheck />}</span>
                          <span className="day">
                            {d.day}
                            {severalSources && <span className="source"> · {baseName(s.source.path)}</span>}
                          </span>
                          {i === 0 && <span className="latest">La plus récente</span>}
                          <span className="num">{d.time}</span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
                {selected && (
                  <p className="muted recover-content">
                    Contient {selected.source.path}
                    {selected.source.host ? ` (${selected.source.host})` : ""}
                    {selected.stats ? ` · ${selected.stats.fileCount.toLocaleString("fr-FR")} fichiers, ${formatSize(selected.stats.totalSize)}` : ""}
                  </p>
                )}
              </>
            )}
          <button className="primary rstep-next" disabled={busy || !selected} onClick={() => go(3)}>Continuer</button>
        </Step>

        <Step {...stepProps(3)} title="Quels fichiers ?" summary={chosenText}>
            <div className="options">
              <label className={`option ${paths.length === 0 ? "selected" : ""}`}>
                <input
                  type="radio"
                  name="what"
                  checked={paths.length === 0}
                  disabled={busy || !selected}
                  onChange={() => setChoice(null)}
                />
                <span>
                  <strong>Tous les fichiers</strong>
                  <span className="muted">Tout ce que contenait la sauvegarde à cette date.</span>
                </span>
              </label>
              <label className={`option ${paths.length > 0 ? "selected" : ""}`}>
                <input
                  type="radio"
                  name="what"
                  checked={paths.length > 0}
                  disabled={busy || !selected}
                  onChange={() => setPicking(true)}
                />
                <span>
                  <strong>Seulement certains fichiers</strong>
                  <span className="muted" title={paths.join("\n")}>
                    {paths.length === 0
                      ? "Chercher par nom ou parcourir les dossiers."
                      : paths.length === 1
                        ? paths[0]
                        : `${paths.length} éléments choisis`}
                  </span>
                </span>
                {paths.length > 0 && (
                  <button type="button" disabled={busy} onClick={() => setPicking(true)}>Modifier</button>
                )}
              </label>
            </div>
          <button className="primary rstep-next" disabled={busy || !selected} onClick={() => go(4)}>Continuer</button>
        </Step>

        <Step {...stepProps(4)} title="Où les mettre ?" summary={putting ? "À leur emplacement d'origine" : target}>
            {canPutBack && (
              <div className="options where">
                <label className={`option ${putting ? "" : "selected"}`}>
                  <input type="radio" name="where" checked={!putting} disabled={busy} onChange={() => setInPlace(false)} />
                  <span>
                    <strong>Dans un nouveau dossier</strong>
                    <span className="muted">Pour regarder avant de remettre quoi que ce soit.</span>
                  </span>
                </label>
                <label className={`option ${putting ? "selected" : ""}`}>
                  <input type="radio" name="where" checked={putting} disabled={busy} onChange={() => setInPlace(true)} />
                  <span>
                    <strong>À leur emplacement d'origine</strong>
                    <span className="muted">Les fichiers manquants reviennent à leur place.</span>
                  </span>
                </label>
              </div>
            )}
            {putting && (
              <label className="replace-choice">
                <input type="checkbox" checked={replace} disabled={busy} onChange={(e) => setReplace(e.currentTarget.checked)} />
                <span>
                  <strong>Remplacer les fichiers modifiés</strong>
                  <span className="muted">
                    {replace
                      ? "Leur version actuelle ira dans la Corbeille."
                      : "Sinon les deux versions sont gardées, l'ancienne avec sa date dans le nom."}
                  </span>
                </span>
              </label>
            )}
            {!putting && (
              <>
                <button className="target" disabled={busy} onClick={chooseTarget}>
                  <span title={target}>{target || "Aucun dossier choisi"}</span>
                  <strong>{target ? "Changer de dossier" : "Choisir un dossier"}</strong>
                </button>
                {selected && (
                  <p className="muted recover-content">
                    Un dossier « {baseName(selected.source.path)} - {exportLabel(new Date(selected.startTime))} » y sera créé.
                  </p>
                )}
              </>
            )}
          <div className="recover-go">
            <button className="primary" disabled={busy || !selected || (!putting && !target)} onClick={exportSelected}>
              {busy
                ? "Récupération…"
                : putting
                  ? paths.length === 0
                  ? "Remettre tous les fichiers à leur place"
                  : paths.length > 1 ? `Remettre ${paths.length} éléments à leur place` : "Remettre 1 élément à sa place"
                  : paths.length === 0
                    ? "Récupérer tous les fichiers"
                    : `Récupérer ${paths.length} élément${paths.length > 1 ? "s" : ""}`}
            </button>
            <p className="safe">
              <IconCheck />
              {!putting
                ? "Tes fichiers actuels ne sont pas modifiés."
                : replace
                  ? "Les fichiers remplacés restent récupérables dans la Corbeille."
                  : "Aucun fichier n'est remplacé ni effacé."}
            </p>
          </div>
        </Step>
      </div>

      {/* L'historique et les copies à l'accueil seulement : ensuite, la place est aux étapes. */}
      {step === 1 && <ExportsList rev={rev} setNotice={setNotice} />}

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

      {step === 1 && copies.length > 0 && (
        <details className="recover-more">
          <summary>Copies de fichiers</summary>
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
        </details>
      )}
    </>
  );
}
