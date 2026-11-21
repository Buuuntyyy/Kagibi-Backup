import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import "./App.css";

// Interface de la phase 1 (plans de sauvegarde planifiés). Version de travail : elle
// valide le fonctionnement, le design final viendra ensuite.

type Schedule =
  | { kind: "daily"; time: string }
  | { kind: "weekly"; day: number; time: string };

interface RunStatus {
  at: number;
  ok: boolean;
  message: string;
  lastSuccess?: number | null;
}

interface Job {
  id: string;
  kind: "protected" | "simple";
  name: string;
  repoDir: string;
  sources: string[];
  schedule: Schedule;
  createdAt: number;
  lastRun?: RunStatus | null;
  overdue?: string | null;
  scheduled: boolean;
}

interface Snapshot {
  id: string;
  source: { path: string; host?: string; userName?: string };
  startTime: string;
  stats?: { totalSize: number; fileCount: number; errorCount: number };
}

const DAYS = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];

function describeSchedule(s: Schedule): string {
  return s.kind === "daily"
    ? `Tous les jours à ${s.time}`
    : `Chaque ${DAYS[s.day]} à ${s.time}`;
}

function formatDate(secs: number): string {
  return new Date(secs * 1000).toLocaleString("fr-FR", {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

function formatSize(bytes: number): string {
  const units = ["o", "Ko", "Mo", "Go", "To"];
  let value = bytes;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i++;
  }
  return `${value.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

async function pickFolders(title: string, multiple: boolean): Promise<string[]> {
  const chosen = await open({ directory: true, multiple, title });
  if (!chosen) return [];
  return Array.isArray(chosen) ? chosen : [chosen];
}

type Notice = { kind: "info" | "ok" | "error"; text: string; path?: string };

// Libellé de date en heure locale, utilisé dans le nom du dossier exporté.
function exportLabel(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}h${p(d.getMinutes())}`;
}

function NewPlanForm({
  onCreated,
  onCancel,
  setNotice,
}: {
  onCreated: () => void;
  onCancel?: () => void;
  setNotice: (n: Notice | null) => void;
}) {
  const [name, setName] = useState("");
  const [sources, setSources] = useState<string[]>([]);
  const [repoDir, setRepoDir] = useState("");
  const [password, setPassword] = useState("");
  const [password2, setPassword2] = useState("");
  const [kind, setKind] = useState<"daily" | "weekly">("daily");
  const [day, setDay] = useState(0);
  const [time, setTime] = useState("12:00");
  const [busy, setBusy] = useState(false);
  const [planKind, setPlanKind] = useState<"protected" | "simple">("protected");
  const [preview, setPreview] = useState<{ files: number; bytes: number } | null>(null);

  const isSimple = planKind === "simple";
  const mismatch = password2.length > 0 && password !== password2;
  const passwordOk = isSimple || (password.length > 0 && password === password2);
  const canCreate = name.trim() && sources.length > 0 && repoDir && passwordOk && !busy;

  // Pour une copie simple : combien de fichiers et d'espace la première copie représente.
  useEffect(() => {
    setPreview(null);
    if (!isSimple || sources.length === 0) return;
    let cancelled = false;
    invoke<{ files: number; bytes: number }>("simple_preview", { sources })
      .then((p) => !cancelled && setPreview(p))
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [isSimple, sources]);

  async function create() {
    setBusy(true);
    setNotice({ kind: "info", text: "Création du plan…" });
    try {
      const schedule: Schedule =
        kind === "daily" ? { kind, time } : { kind, day, time };
      await invoke("job_create", {
        new: {
          kind: planKind,
          name,
          repoDir,
          sources,
          schedule,
          password: isSimple ? "" : password,
        },
      });
      setNotice({ kind: "ok", text: `Plan « ${name.trim()} » créé et planifié.` });
      onCreated();
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="card">
      <h2>Nouvelle sauvegarde</h2>

      <div className="choices">
        <button
          type="button"
          className={`choice ${!isSimple ? "selected" : ""}`}
          onClick={() => setPlanKind("protected")}
        >
          <strong>Sauvegarde protégée</strong>
          <span>Versions anciennes, mot de passe. Illisible sans l'application.</span>
        </button>
        <button
          type="button"
          className={`choice ${isSimple ? "selected" : ""}`}
          onClick={() => setPlanKind("simple")}
        >
          <strong>Copie simple</strong>
          <span>Tes fichiers tels quels, lisibles partout. Pas de versions.</span>
        </button>
      </div>
      {isSimple && (
        <p className="hint">
          Les fichiers sont copiés en clair, sans mot de passe : n'importe qui ayant accès au disque
          peut les lire. Si tu modifies ou abîmes un fichier (ou qu'un virus le chiffre), la copie
          suivante reproduit le changement. Les fichiers que tu supprimes sont gardés 30 jours dans
          le dossier « _copie-simple » de la destination. Pour être protégé d'une erreur ou d'un
          virus, utilise aussi une sauvegarde protégée.
        </p>
      )}

      <label>Nom</label>
      <input value={name} onChange={(e) => setName(e.currentTarget.value)} placeholder="Mes documents" />

      <label>Dossiers à sauvegarder</label>
      {sources.map((s) => (
        <div className="row listed" key={s}>
          <span title={s}>{s}</span>
          <button className="link" onClick={() => setSources(sources.filter((x) => x !== s))}>
            Retirer
          </button>
        </div>
      ))}
      <button
        disabled={busy}
        onClick={async () => {
          const picked = await pickFolders("Dossiers à sauvegarder", true);
          setSources([...new Set([...sources, ...picked])]);
        }}
      >
        Ajouter des dossiers
      </button>
      {isSimple && sources.length > 0 && (
        <p className="hint">
          {preview
            ? `La première copie représente environ ${preview.files.toLocaleString("fr-FR")} fichier(s), soit ${formatSize(preview.bytes)}. Vérifie que la destination a la place.`
            : "Calcul de la taille…"}
        </p>
      )}

      <label>
        Destination (disque externe, NAS ou dossier{isSimple ? " — de préférence vide" : ""})
      </label>
      <div className="row">
        <input value={repoDir} onChange={(e) => setRepoDir(e.currentTarget.value)} placeholder="D:\Sauvegardes" />
        <button
          disabled={busy}
          onClick={async () => {
            const [dir] = await pickFolders("Destination de la sauvegarde", false);
            if (dir) setRepoDir(dir);
          }}
        >
          Parcourir
        </button>
      </div>

      {!isSimple && (
        <>
          <label>Mot de passe (8 caractères minimum)</label>
          <input type="password" value={password} onChange={(e) => setPassword(e.currentTarget.value)} />
          <label>Confirmer le mot de passe</label>
          <input type="password" value={password2} onChange={(e) => setPassword2(e.currentTarget.value)} />
          {mismatch && <p className="hint bad">Les mots de passe ne correspondent pas.</p>}
          <p className="hint">
            Il chiffre tes sauvegardes. S'il est perdu, elles sont irrécupérables : personne ne peut
            le retrouver. Il est gardé dans le trousseau de cet ordinateur pour les sauvegardes
            automatiques.
          </p>
        </>
      )}

      <label>Quand ?</label>
      <div className="row">
        <select value={kind} onChange={(e) => setKind(e.currentTarget.value as "daily" | "weekly")}>
          <option value="daily">Tous les jours</option>
          <option value="weekly">Toutes les semaines</option>
        </select>
        {kind === "weekly" && (
          <select value={day} onChange={(e) => setDay(Number(e.currentTarget.value))}>
            {DAYS.map((d, i) => (
              <option key={d} value={i}>
                {d}
              </option>
            ))}
          </select>
        )}
        <input type="time" value={time} onChange={(e) => setTime(e.currentTarget.value)} />
      </div>
      <p className="hint">
        Si l'ordinateur est éteint à l'heure prévue, la sauvegarde se lance dès son rallumage.
      </p>

      <div className="row actions">
        <button className="primary" disabled={!canCreate} onClick={create}>
          Créer et planifier
        </button>
        {onCancel && (
          <button disabled={busy} onClick={onCancel}>
            Annuler
          </button>
        )}
      </div>
    </section>
  );
}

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

// Historique des exports : où sont les fichiers récupérés, d'où ils viennent. Retirer une
// ligne ne supprime jamais les fichiers.
function ExportsList({ rev, setNotice }: { rev: number; setNotice: (n: Notice | null) => void }) {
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
    <section className="card">
      <h2>Mes exports</h2>
      {items === null ? (
        <p className="hint">Chargement…</p>
      ) : items.length === 0 ? (
        <p className="hint">Aucun export pour le moment. Ceux que tu feras apparaîtront ici.</p>
      ) : (
        <>
          <p className="hint">
            Ces dossiers contiennent des copies ordinaires, non protégées. « Retirer de la liste »
            n'efface aucun fichier.
          </p>
          <table>
            <thead>
              <tr>
                <th>Exporté le</th>
                <th>Origine</th>
                <th>Version</th>
                <th>Contenu</th>
                <th>Dossier</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {items.map((x) => (
                <tr key={x.id}>
                  <td>{formatDate(x.createdAt)}</td>
                  <td title={x.sourcePath}>
                    {x.planName ?? "Disque ouvert"}
                    {x.host ? ` (${x.host})` : ""}
                  </td>
                  <td>{new Date(x.versionTime).toLocaleString("fr-FR")}</td>
                  <td>
                    {x.files.toLocaleString("fr-FR")} fichier(s), {formatSize(x.bytes)}
                  </td>
                  <td title={x.target} className={x.exists ? "" : "bad"}>
                    {x.exists ? x.target : "Dossier introuvable (déplacé ou supprimé)"}
                  </td>
                  <td>
                    <button
                      disabled={!x.exists}
                      onClick={() =>
                        revealItemInDir(x.target).catch((e) =>
                          setNotice({ kind: "error", text: `Impossible d'ouvrir le dossier : ${e}` }),
                        )
                      }
                    >
                      Ouvrir
                    </button>{" "}
                    <button className="link" onClick={() => forget(x.id)}>
                      Retirer de la liste
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </section>
  );
}

// Récupérer des fichiers d'une sauvegarde protégée : depuis un de ses plans (le mot de
// passe est déjà dans le trousseau) ou depuis un disque ouvert directement, par exemple sur
// un nouvel ordinateur. Rien n'est modifié sur la sauvegarde ; le mot de passe d'un disque
// n'est gardé que tant que cet écran est ouvert.
function RecoverView({
  jobs,
  setNotice,
}: {
  jobs: Job[];
  setNotice: (n: Notice | null) => void;
}) {
  const protectedJobs = jobs.filter((j) => j.kind === "protected");
  const [mode, setMode] = useState<"plan" | "disk">(protectedJobs.length > 0 ? "plan" : "disk");
  const [jobId, setJobId] = useState("");
  const [repoDir, setRepoDir] = useState("");
  const [password, setPassword] = useState("");
  const [snaps, setSnaps] = useState<Snapshot[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [rev, setRev] = useState(0);

  const selectedId = protectedJobs.some((j) => j.id === jobId) ? jobId : protectedJobs[0]?.id ?? "";
  const canLoad = mode === "plan" ? Boolean(selectedId) : Boolean(repoDir && password);

  async function loadVersions() {
    setBusy(true);
    setSnaps(null);
    setNotice({ kind: "info", text: "Lecture de la sauvegarde…" });
    try {
      const list =
        mode === "plan"
          ? await invoke<Snapshot[]>("job_snapshots", { jobId: selectedId })
          : await invoke<Snapshot[]>("library_open", { repoDir, password });
      setSnaps(list);
      setNotice(
        list.length === 0
          ? { kind: "info", text: "Cette sauvegarde ne contient aucune version." }
          : null,
      );
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  async function exportOne(s: Snapshot) {
    const [target] = await pickFolders(
      "Où exporter cette version ? Un nouveau dossier y sera créé.",
      false,
    );
    if (!target) return;
    setBusy(true);
    setNotice({ kind: "info", text: "Export en cours (selon la taille, cela peut durer)…" });
    try {
      const label = exportLabel(new Date(s.startTime));
      const path =
        mode === "plan"
          ? await invoke<string>("job_export", {
              jobId: selectedId,
              snapshotId: s.id,
              target,
              label,
            })
          : await invoke<string>("library_export", {
              repoDir,
              password,
              snapshotId: s.id,
              target,
              label,
            });
      setNotice({ kind: "ok", text: `Version exportée dans ${path}`, path });
      setRev((r) => r + 1);
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <section className="card">
        <h2>Récupérer mes fichiers</h2>
        <p className="hint">
          Choisis une version de ta sauvegarde protégée, puis « Exporter » : tes fichiers sont copiés
          dans un nouveau dossier, lisibles directement dans l'Explorateur, sans l'application ni
          mot de passe. Rien n'est modifié sur la sauvegarde.
        </p>

        <div className="choices">
          <button
            type="button"
            className={`choice ${mode === "plan" ? "selected" : ""}`}
            disabled={busy || protectedJobs.length === 0}
            onClick={() => {
              setMode("plan");
              setSnaps(null);
            }}
          >
            <strong>Un de mes plans</strong>
            <span>
              {protectedJobs.length === 0
                ? "Aucune sauvegarde protégée sur cet ordinateur."
                : "Sauvegardes faites depuis cet ordinateur."}
            </span>
          </button>
          <button
            type="button"
            className={`choice ${mode === "disk" ? "selected" : ""}`}
            disabled={busy}
            onClick={() => {
              setMode("disk");
              setSnaps(null);
            }}
          >
            <strong>Un disque de sauvegarde</strong>
            <span>Ancien PC, autre ordinateur : branche le disque et indique le mot de passe.</span>
          </button>
        </div>

        {mode === "plan" ? (
          <>
            <label>Plan</label>
            <select
              value={selectedId}
              disabled={busy}
              onChange={(e) => {
                setJobId(e.currentTarget.value);
                setSnaps(null);
              }}
            >
              {protectedJobs.map((j) => (
                <option key={j.id} value={j.id}>
                  {j.name} — {j.repoDir}
                </option>
              ))}
            </select>
          </>
        ) : (
          <>
            <label>Dossier de la sauvegarde</label>
            <div className="row">
              <input
                value={repoDir}
                onChange={(e) => {
                  setRepoDir(e.currentTarget.value);
                  setSnaps(null);
                }}
                placeholder="E:\Sauvegardes"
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
            <label>Mot de passe</label>
            <input
              type="password"
              value={password}
              onChange={(e) => setPassword(e.currentTarget.value)}
            />
          </>
        )}

        <div className="row actions">
          <button className="primary" disabled={busy || !canLoad} onClick={loadVersions}>
            Afficher les versions
          </button>
        </div>

        {snaps && snaps.length > 0 && (
          <table>
            <thead>
              <tr>
                <th>Date</th>
                <th>Dossier d'origine</th>
                <th>Ordinateur</th>
                <th>Taille</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {snaps.map((s) => (
                <tr key={s.id}>
                  <td>{new Date(s.startTime).toLocaleString("fr-FR")}</td>
                  <td title={s.source.path}>{s.source.path}</td>
                  <td title={s.source.userName}>{s.source.host || "—"}</td>
                  <td>{s.stats ? formatSize(s.stats.totalSize) : "—"}</td>
                  <td>
                    <button disabled={busy} onClick={() => exportOne(s)}>
                      Exporter
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>

      <ExportsList rev={rev} setNotice={setNotice} />
    </>
  );
}

function JobCard({
  job,
  busy,
  versions,
  onRun,
  onToggleVersions,
  onExport,
  onDelete,
}: {
  job: Job;
  busy: boolean;
  versions?: Snapshot[];
  onRun: () => void;
  onToggleVersions: () => void;
  onExport: (s: Snapshot) => void;
  onDelete: () => void;
}) {
  const last = job.lastRun;
  return (
    <section className={`card ${job.overdue ? "alert" : ""}`}>
      <div className="row between">
        <h2>
          {job.name}{" "}
          <span className="badge">{job.kind === "simple" ? "Copie simple" : "Protégée"}</span>
        </h2>
        <button className="link bad" disabled={busy} onClick={onDelete}>
          Supprimer
        </button>
      </div>
      <p className="meta">
        {describeSchedule(job.schedule)} → <code>{job.repoDir}</code>
      </p>
      <p className="meta" title={job.sources.join("\n")}>
        {job.sources.length} dossier(s) : {job.sources.join(", ")}
      </p>

      {job.overdue && <p className="banner">⚠ {job.overdue}</p>}
      {!job.scheduled && (
        <p className="banner">
          ⚠ La planification a disparu du système : ce plan ne se lance plus tout seul.
        </p>
      )}

      {last ? (
        <p className={`status ${last.ok ? "ok" : "bad"}`}>
          {last.ok ? "✓" : "✗"} {formatDate(last.at)} — {last.message}
          {!last.ok && last.lastSuccess
            ? ` (dernière réussite : ${formatDate(last.lastSuccess)})`
            : ""}
        </p>
      ) : (
        <p className="status">Pas encore exécutée.</p>
      )}

      <div className="row actions">
        <button className="primary" disabled={busy} onClick={onRun}>
          Sauvegarder maintenant
        </button>
        {job.kind === "simple" ? (
          <button disabled={busy} onClick={() => revealItemInDir(job.repoDir).catch(() => {})}>
            Ouvrir la copie
          </button>
        ) : (
          <button disabled={busy} onClick={onToggleVersions}>
            {versions ? "Masquer les versions" : "Voir les versions"}
          </button>
        )}
      </div>

      {versions && (
        <>
          {versions.length === 0 ? (
            <p className="hint">Aucune version pour le moment.</p>
          ) : (
            <>
            <p className="hint">
              « Exporter » crée une copie ordinaire de la version choisie, dans un nouveau dossier :
              des fichiers lisibles directement dans l'Explorateur, sur n'importe quel ordinateur,
              sans mot de passe. Cette copie n'est pas protégée : garde-la sur un support de
              confiance.
            </p>
            <table>
              <thead>
                <tr>
                  <th>Date</th>
                  <th>Dossier</th>
                  <th>Fichiers</th>
                  <th>Taille</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {versions.map((s) => (
                  <tr key={s.id}>
                    <td>{new Date(s.startTime).toLocaleString("fr-FR")}</td>
                    <td title={s.source.path}>{s.source.path}</td>
                    <td>{s.stats?.fileCount ?? "—"}</td>
                    <td>{s.stats ? formatSize(s.stats.totalSize) : "—"}</td>
                    <td>
                      <button disabled={busy} onClick={() => onExport(s)}>
                        Exporter
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            </>
          )}
        </>
      )}
    </section>
  );
}

function App() {
  const [kopia, setKopia] = useState<string | null>(null);
  const [kopiaError, setKopiaError] = useState<string | null>(null);
  const [jobs, setJobs] = useState<Job[] | null>(null);
  const [showForm, setShowForm] = useState(false);
  const [view, setView] = useState<"plans" | "recover">("plans");
  const [notifications, setNotifications] = useState<boolean | null>(null);
  const [versions, setVersions] = useState<Record<string, Snapshot[]>>({});
  const [busyIds, setBusyIds] = useState<string[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);

  const loadJobs = useCallback(async () => {
    try {
      setJobs(await invoke<Job[]>("jobs_list"));
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
      setJobs([]);
    }
  }, []);

  useEffect(() => {
    invoke<string>("kopia_status")
      .then(setKopia)
      .catch((e) => setKopiaError(String(e)));
    invoke<{ notifications: boolean }>("settings_get")
      .then((s) => setNotifications(s.notifications))
      .catch(() => setNotifications(true));
    loadJobs();
    // Les sauvegardes planifiées tournent sans la fenêtre : on rafraîchit les statuts.
    const t = setInterval(loadJobs, 30_000);
    return () => clearInterval(t);
  }, [loadJobs]);

  async function withBusy(
    id: string,
    label: string,
    action: () => Promise<string | { text: string; path: string } | void>,
  ) {
    setBusyIds((b) => [...b, id]);
    setNotice({ kind: "info", text: `${label}…` });
    try {
      const done = await action();
      if (!done) setNotice(null);
      else if (typeof done === "string") setNotice({ kind: "ok", text: done });
      else setNotice({ kind: "ok", text: done.text, path: done.path });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    } finally {
      setBusyIds((b) => b.filter((x) => x !== id));
    }
  }

  async function loadVersions(id: string) {
    const list = await invoke<Snapshot[]>("job_snapshots", { jobId: id });
    setVersions((v) => ({ ...v, [id]: list }));
  }

  const runNow = (job: Job) =>
    withBusy(job.id, `Sauvegarde de « ${job.name} » en cours`, async () => {
      const status = await invoke<RunStatus>("job_run_now", { jobId: job.id });
      await loadJobs();
      if (versions[job.id]) await loadVersions(job.id);
      if (!status.ok) throw new Error(status.message);
      return status.message;
    });

  const toggleVersions = (job: Job) => {
    if (versions[job.id]) {
      setVersions(({ [job.id]: _removed, ...rest }) => rest);
      return Promise.resolve();
    }
    return withBusy(job.id, "Lecture des versions", async () => {
      await loadVersions(job.id);
    });
  };

  const exportVersion = (job: Job, snap: Snapshot) =>
    withBusy(job.id, "Export en cours (selon la taille, cela peut durer)", async () => {
      const [target] = await pickFolders(
        "Où exporter cette version ? Un nouveau dossier y sera créé.",
        false,
      );
      if (!target) return "Export annulé.";
      const path = await invoke<string>("job_export", {
        jobId: job.id,
        snapshotId: snap.id,
        target,
        label: exportLabel(new Date(snap.startTime)),
      });
      return { text: `Version exportée dans ${path}`, path };
    });

  const remove = async (job: Job) => {
    const yes = await ask(
      `Supprimer le plan « ${job.name} » ?\n\nLes sauvegardes ou copies déjà faites sur la destination ne sont pas effacées. Le plan ne se lancera simplement plus.`,
      { title: "Supprimer le plan", kind: "warning", okLabel: "Supprimer", cancelLabel: "Annuler" },
    );
    if (!yes) return;
    await withBusy(job.id, "Suppression", async () => {
      await invoke("job_delete", { jobId: job.id });
      await loadJobs();
      return `Plan « ${job.name} » supprimé.`;
    });
  };

  async function toggleNotifications(enabled: boolean) {
    setNotifications(enabled);
    try {
      await invoke("settings_set_notifications", { enabled });
    } catch (e) {
      setNotifications(!enabled);
      setNotice({ kind: "error", text: String(e) });
    }
  }

  async function testNotification() {
    try {
      await invoke("notification_test");
      setNotice({
        kind: "ok",
        text: "Notification d'essai envoyée. Si tu ne la vois pas, vérifie les notifications de Windows (mode « Ne pas déranger », notifications désactivées).",
      });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
  }

  const overdueJobs = (jobs ?? []).filter((j) => j.overdue);

  return (
    <main className="container">
      <h1>Sauvegarde</h1>
      <p className="engine">
        Moteur Kopia :{" "}
        {kopiaError ? <span className="bad">{kopiaError}</span> : <code>{kopia ?? "…"}</code>}
      </p>

      <nav className="tabs">
        <button
          className={`tab ${view === "plans" ? "selected" : ""}`}
          onClick={() => setView("plans")}
        >
          Mes sauvegardes
        </button>
        <button
          className={`tab ${view === "recover" ? "selected" : ""}`}
          onClick={() => setView("recover")}
        >
          Récupérer mes fichiers
        </button>
      </nav>

      {overdueJobs.length > 0 && (
        <div className="banner big">
          <strong>Tes données ne sont plus protégées</strong>
          {overdueJobs.map((j) => (
            <div key={j.id}>
              « {j.name} » : {j.overdue}
            </div>
          ))}
        </div>
      )}

      {notice && (
        <p className={`notice ${notice.kind}`}>
          {notice.text}
          {notice.path && (
            <>
              {" "}
              <button
                className="link"
                onClick={() =>
                  revealItemInDir(notice.path!).catch((e) =>
                    setNotice({ kind: "error", text: `Impossible d'ouvrir le dossier : ${e}` }),
                  )
                }
              >
                Afficher le dossier
              </button>
            </>
          )}
        </p>
      )}

      {view === "plans" && notifications !== null && (
        <div className="settings">
          <label className="inline">
            <input
              type="checkbox"
              checked={notifications}
              onChange={(e) => toggleNotifications(e.currentTarget.checked)}
            />
            Me prévenir par une notification si une sauvegarde échoue ou n'a plus lieu
          </label>
          <button className="link" onClick={testNotification}>
            Envoyer une notification d'essai
          </button>
        </div>
      )}

      {jobs === null && <p>Chargement…</p>}

      {view === "recover" && jobs && <RecoverView jobs={jobs} setNotice={setNotice} />}

      {view === "plans" && jobs?.map((job) => (
        <JobCard
          key={job.id}
          job={job}
          busy={busyIds.includes(job.id)}
          versions={versions[job.id]}
          onRun={() => runNow(job)}
          onToggleVersions={() => toggleVersions(job)}
          onExport={(s) => exportVersion(job, s)}
          onDelete={() => remove(job)}
        />
      ))}

      {view === "plans" && jobs && (showForm || jobs.length === 0) ? (
        <NewPlanForm
          setNotice={setNotice}
          onCancel={jobs.length > 0 ? () => setShowForm(false) : undefined}
          onCreated={() => {
            setShowForm(false);
            loadJobs();
          }}
        />
      ) : (
        view === "plans" &&
        jobs && <button onClick={() => setShowForm(true)}>+ Nouvelle sauvegarde</button>
      )}

      {view === "plans" && jobs && (
        <p className="hint">
          Tu as déjà une sauvegarde sur un disque (ancien PC, autre ordinateur) ?{" "}
          <button className="link" onClick={() => setView("recover")}>
            Récupérer mes fichiers
          </button>
        </p>
      )}
    </main>
  );
}

export default App;
