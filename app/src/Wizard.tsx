// Assistant de création, en étapes courtes : type, contenu, destination, fréquence,
// confirmation. Chaque étape a des choix par défaut raisonnables pour aller vite.

import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  CloudFolder,
  DAYS,
  Drive,
  Job,
  JobKind,
  KIND_LABEL,
  Schedule,
  baseName,
  describeSchedule,
  folderSafe,
  formatSize,
  joinPath,
  pickFolders,
} from "./lib";
import {
  IconCheck,
  IconClose,
  IconCloud,
  IconCopy,
  IconDrive,
  IconFolder,
  IconLock,
  IconNetwork,
  IconPlus,
  IconUsb,
} from "./icons";

type When = "once" | "daily" | "weekly";
type Dest = { type: "drive"; root: string } | { type: "cloud"; path: string } | { type: "custom"; path: string };

/** Dossier de l'application dans un dossier synchronisé : à part des fichiers du compte. */
const CLOUD_DIR = "Kagibi Backup";

const STEPS = ["Type", "Contenu", "Destination", "Fréquence", "Confirmation"];

function isInside(child: string, parent: string): boolean {
  const norm = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return norm(child).startsWith(norm(parent) + "/");
}

/** Nom proposé d'après les dossiers, en français pour les dossiers personnels
 *  (« Pictures » s'appelle « Images » dans l'Explorateur). */
function defaultName(sources: string[], suggested: { label: string; path: string }[]): string {
  // Un sous-dossier d'un dossier personnel (« 2025 » dans le Bureau) garde son parent dans
  // le nom : « Bureau - 2025 » est reconnaissable, « 2025 » non.
  if (sources.length === 1) {
    const inside = suggested.find((x) => x.path !== sources[0] && isInside(sources[0], x.path));
    if (inside) return `${inside.label} - ${baseName(sources[0])}`;
  }
  const names = sources.map((s) => suggested.find((x) => x.path === s)?.label ?? baseName(s));
  if (names.length === 0) return "";
  if (names.length === 1) return names[0];
  if (names.length === 2) return `${names[0]} et ${names[1]}`;
  return `${names[0]}, ${names[1]} et ${names.length - 2} autre${names.length > 3 ? "s" : ""}`;
}

function driveTitle(d: Drive): string {
  const letter = d.root.replace(/[\\/]+$/, "");
  if (d.label) return `${d.label} (${letter})`;
  if (d.system) return `Disque de l'ordinateur (${letter})`;
  return d.kind === "network" ? `Lecteur réseau (${letter})` : `Disque (${letter})`;
}

function DriveIcon({ d }: { d: Drive }) {
  if (d.kind === "network") return <IconNetwork size={22} />;
  if (d.kind === "removable") return <IconUsb size={22} />;
  return <IconDrive size={22} />;
}

/** Robustesse indicative : 0 trop court, 1 correct, 2 bon, 3 très bon. */
function strength(pw: string): number {
  if (pw.length < 8) return 0;
  const variety = [/[a-z]/, /[A-Z]/, /\d/, /[^a-zA-Z\d]/].filter((r) => r.test(pw)).length;
  if (pw.length >= 16 || (pw.length >= 12 && variety >= 3)) return 3;
  if (pw.length >= 12 || variety >= 3) return 2;
  return 1;
}
const STRENGTH = ["Trop court", "Correct", "Bon", "Très bon"];

export default function Wizard({
  initialKind,
  initialSources,
  quick = false,
  lastRepoDir,
  onClose,
  onCreated,
}: {
  initialKind: JobKind | null;
  /** Dossiers déjà cochés (depuis « Mon ordinateur » : « Ajouter »). */
  initialSources?: string[];
  /** Assistant raccourci : type et dossiers connus, on part de la destination et on saute
   *  la fréquence (valeur par défaut, modifiable sur la page de confirmation). */
  quick?: boolean;
  /** Destination de la dernière sauvegarde : son dossier synchronisé, ou à défaut son
   *  disque, est sélectionné d'office en mode raccourci. */
  lastRepoDir?: string;
  onClose: () => void;
  onCreated: (job: Job, runNow: boolean) => void;
}) {
  const shortcut = quick && initialKind !== null && (initialSources?.length ?? 0) > 0;
  const [step, setStep] = useState(shortcut ? 2 : initialKind ? 1 : 0);
  const [editingFrequency, setEditingFrequency] = useState(false);
  const [kind, setKind] = useState<JobKind | null>(initialKind);
  const [sources, setSources] = useState<string[]>(initialSources ?? []);
  const [suggested, setSuggested] = useState<{ label: string; path: string }[]>([]);
  const [size, setSize] = useState<{ files: number; bytes: number } | null>(null);
  const [drives, setDrives] = useState<Drive[] | null>(null);
  const [clouds, setClouds] = useState<CloudFolder[] | null>(null);
  const [dest, setDest] = useState<Dest | null>(null);
  const [when, setWhen] = useState<When>(initialKind === "simple" ? "once" : "daily");
  const [day, setDay] = useState(0);
  const [time, setTime] = useState("12:00");
  const [name, setName] = useState("");
  const [nameTouched, setNameTouched] = useState(false);
  const [password, setPassword] = useState("");
  const [password2, setPassword2] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [noted, setNoted] = useState(false);
  const [runNow, setRunNow] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isSimple = kind === "simple";

  useEffect(() => {
    invoke<{ label: string; path: string }[]>("suggested_folders").then(setSuggested).catch(() => {});
  }, []);

  // Taille de la première sauvegarde : rien n'est copié, les fichiers sont seulement comptés.
  useEffect(() => {
    setSize(null);
    if (sources.length === 0) return;
    let cancelled = false;
    invoke<{ files: number; bytes: number }>("sources_size", { sources })
      .then((s) => !cancelled && setSize(s))
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [sources]);

  const loadDrives = () => {
    setDrives(null);
    setClouds(null);
    // Disques externes d'abord (le bon choix pour une sauvegarde), celui du système en dernier.
    const rank = (d: Drive) => (d.system ? 3 : d.kind === "removable" ? 0 : d.kind === "network" ? 1 : 2);
    invoke<Drive[]>("drives_list")
      .then((list) => setDrives([...list].sort((a, b) => rank(a) - rank(b) || a.root.localeCompare(b.root))))
      .catch(() => setDrives([]));
    invoke<CloudFolder[]>("cloud_folders")
      .then(setClouds)
      .catch(() => setClouds([]));
  };
  useEffect(() => {
    if (step === 2 && drives === null) loadDrives();
  }, [step]); // eslint-disable-line react-hooks/exhaustive-deps

  // Un lecteur virtuel de Google Drive est proposé comme service en ligne, pas comme disque.
  const plainDrives = drives?.filter(
    (d) => !clouds?.some((c) => c.driveRoot && c.driveRoot.toLowerCase() === d.root.toLowerCase()),
  );

  // Mode raccourci : la destination de la dernière sauvegarde est déjà choisie. Son dossier
  // synchronisé s'il y en a un, sinon son disque, s'il est branché et que ce n'est pas
  // celui de l'ordinateur.
  useEffect(() => {
    if (!shortcut || !lastRepoDir || dest || !drives || !clouds) return;
    const cloud = clouds.find((c) => isInside(lastRepoDir, c.path));
    if (cloud) {
      setDest({ type: "cloud", path: cloud.path });
      return;
    }
    const root = /^[A-Za-z]:[\\/]/.exec(lastRepoDir)?.[0].replace("/", "\\").toLowerCase();
    const same = drives.find((d) => !d.system && d.root.toLowerCase() === root);
    if (same) setDest({ type: "drive", root: same.root });
  }, [drives, clouds]); // eslint-disable-line react-hooks/exhaustive-deps

  // En mode raccourci, la fréquence garde sa valeur par défaut sauf si on la modifie.
  const skipFrequency = shortcut && !editingFrequency;
  const goNext = () => setStep(step === 2 && skipFrequency ? 4 : step + 1);
  const goBack = () => setStep(step === 4 && skipFrequency ? 2 : step - 1);

  const finalName = (nameTouched ? name : defaultName(sources, suggested)).trim();
  const repoDir = useMemo(() => {
    if (!dest) return "";
    if (dest.type === "custom") return dest.path;
    const leaf = [isSimple ? "Copies" : "Sauvegardes", folderSafe(finalName || "Sauvegarde")];
    if (dest.type === "cloud") return joinPath(dest.path, CLOUD_DIR, ...leaf);
    return joinPath(dest.root, ...leaf);
  }, [dest, isSimple, finalName]);

  const schedule: Schedule =
    when === "once" ? { kind: "manual" } : when === "daily" ? { kind: "daily", time } : { kind: "weekly", day, time };

  const chosenDrive =
    dest?.type === "drive" ? drives?.find((d) => d.root === dest.root) ?? null : null;
  const chosenCloud =
    dest?.type === "cloud" ? clouds?.find((c) => c.path === dest.path) ?? null : null;
  // Un dossier synchronisé reçoit d'abord la sauvegarde sur le disque de l'ordinateur.
  const chosenFree = chosenDrive?.free ?? chosenCloud?.free ?? null;
  const tooBig = Boolean(chosenFree != null && size && size.bytes > chosenFree);

  const pwStrength = strength(password);
  const pwMismatch = password2.length > 0 && password !== password2;

  const stepValid = [
    kind !== null,
    sources.length > 0,
    // Une copie occupe toute sa taille : sur un disque trop petit, elle échouerait à coup sûr.
    // Une sauvegarde sécurisée est compressée : simple avertissement.
    repoDir !== "" && !(isSimple && tooBig),
    when === "once" || /^\d{2}:\d{2}$/.test(time),
    finalName !== "" && (isSimple || (password.length >= 8 && password === password2 && noted)),
  ];

  function toggleSource(path: string) {
    setSources((s) => (s.includes(path) ? s.filter((x) => x !== path) : [...s, path]));
  }

  function chooseKind(k: JobKind) {
    setKind(k);
    setWhen(k === "simple" ? "once" : "daily");
    setStep(1);
  }

  async function create() {
    if (!kind) return;
    setBusy(true);
    setError(null);
    try {
      const job = await invoke<Job>("job_create", {
        new: { kind, name: finalName, repoDir, sources, schedule, password: isSimple ? "" : password },
      });
      onCreated(job, when === "once" || runNow);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }

  const otherSources = sources.filter((s) => !suggested.some((x) => x.path === s));
  const last = step === STEPS.length - 1;
  const createLabel =
    when === "once" ? (isSimple ? "Créer et copier maintenant" : "Créer et sauvegarder maintenant") : "Créer";

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-labelledby="wizard-title">
      <div className="wizard">
        <header className="wizard-head">
          <h2 id="wizard-title">
            {kind ? `Nouvelle ${KIND_LABEL[kind].toLowerCase()}` : "Nouvelle sauvegarde"}
          </h2>
          <button className="icon-btn" onClick={onClose} disabled={busy} aria-label="Fermer">
            <IconClose />
          </button>
        </header>

        <ol className="stepper">
          {STEPS.map((label, i) => (
            <li key={label} className={i === step ? "current" : i < step ? "done" : ""}>
              <span className="dot">{i < step ? <IconCheck size={14} /> : i + 1}</span>
              <span className="step-label">{label}</span>
            </li>
          ))}
        </ol>

        <div className="wizard-body">
          {step === 0 && (
            <>
              <p className="lead">Que veux-tu faire ?</p>
              <div className="big-choices">
                <button className={`big-choice ${kind === "protected" ? "selected" : ""}`} onClick={() => chooseKind("protected")}>
                  <span className="big-icon protected"><IconLock size={26} /></span>
                  <strong>Sauvegarde sécurisée</strong>
                  <ul>
                    <li>Garde les anciennes versions de tes fichiers</li>
                    <li>Chiffrée par un mot de passe</li>
                    <li>Protège d'une erreur, d'une panne ou d'un virus</li>
                  </ul>
                  <span className="tag">Recommandé</span>
                </button>
                <button className={`big-choice ${kind === "simple" ? "selected" : ""}`} onClick={() => chooseKind("simple")}>
                  <span className="big-icon simple"><IconCopy size={26} /></span>
                  <strong>Copie de fichiers</strong>
                  <ul>
                    <li>Tes fichiers tels quels, lisibles partout</li>
                    <li>Une seule fois ou régulièrement</li>
                    <li>Sans mot de passe ni anciennes versions</li>
                  </ul>
                  <span className="tag muted">Pour transporter ou partager</span>
                </button>
              </div>
            </>
          )}

          {step === 1 && (
            <>
              <p className="lead">Quels dossiers {isSimple ? "copier" : "sauvegarder"} ?</p>
              <div className="chips">
                {suggested.map((s) => {
                  const on = sources.includes(s.path);
                  return (
                    <button key={s.path} className={`chip ${on ? "on" : ""}`} onClick={() => toggleSource(s.path)} title={s.path} aria-pressed={on}>
                      {on ? <IconCheck size={16} /> : <IconFolder size={16} />}
                      {s.label}
                    </button>
                  );
                })}
                <button
                  className="chip add"
                  onClick={async () => {
                    const picked = await pickFolders("Dossiers à sauvegarder", true);
                    setSources((s) => [...new Set([...s, ...picked])]);
                  }}
                >
                  <IconPlus size={16} /> Autre dossier…
                </button>
              </div>

              {otherSources.length > 0 && (
                <ul className="picked">
                  {otherSources.map((s) => (
                    <li key={s}>
                      <IconFolder size={16} />
                      <span title={s}>{s}</span>
                      <button className="link" onClick={() => toggleSource(s)}>Retirer</button>
                    </li>
                  ))}
                </ul>
              )}

              <div className="summary-line">
                {sources.length === 0
                  ? "Choisis au moins un dossier."
                  : size
                    ? `${sources.length} dossier${sources.length > 1 ? "s" : ""} · ${size.files.toLocaleString("fr-FR")} fichiers · ${formatSize(size.bytes)}`
                    : `${sources.length} dossier${sources.length > 1 ? "s" : ""} · calcul de la taille…`}
              </div>
              {sources.length > 0 && (
                <p className="hint">
                  Les dossiers que les logiciels de programmation recréent tout seuls
                  (node_modules, caches…) ne sont pas {isSimple ? "copiés" : "sauvegardés"}.
                </p>
              )}
            </>
          )}

          {step === 2 && (
            <>
              <p className="lead">Où {isSimple ? "copier les fichiers" : "ranger la sauvegarde"} ?</p>
              <p className="hint">Branche ton disque externe s'il ne s'affiche pas, puis clique sur « Actualiser ».</p>

              <div className="drives">
                {drives === null && <p className="hint">Recherche des disques…</p>}
                {clouds && clouds.length > 0 && plainDrives && plainDrives.length > 0 && (
                  <p className="drives-group first">Disques</p>
                )}
                {plainDrives?.map((d) => {
                  const on = dest?.type === "drive" && dest.root === d.root;
                  const used = d.total && d.free != null ? 1 - d.free / d.total : null;
                  return (
                    <button key={d.root} className={`drive ${on ? "selected" : ""}`} onClick={() => setDest({ type: "drive", root: d.root })}>
                      <span className="drive-icon"><DriveIcon d={d} /></span>
                      <span className="drive-main">
                        <strong>
                          {driveTitle(d)}
                          {d.system && <span className="pill warn">Cet ordinateur</span>}
                          {!d.system && d.kind === "removable" && <span className="pill ok">Externe</span>}
                        </strong>
                        {d.free != null && (
                          <>
                            <span className="meter"><span style={{ width: `${Math.round((used ?? 0) * 100)}%` }} /></span>
                            <span className="muted small">{formatSize(d.free)} libres{d.total ? ` sur ${formatSize(d.total)}` : ""}</span>
                          </>
                        )}
                      </span>
                      {on && <IconCheck />}
                    </button>
                  );
                })}
                {clouds && clouds.length > 0 && (
                  <p className="drives-group">En ligne, par un dossier synchronisé</p>
                )}
                {clouds?.map((c) => {
                  const on = dest?.type === "cloud" && dest.path === c.path;
                  return (
                    <button key={c.path} className={`drive ${on ? "selected" : ""}`} onClick={() => setDest({ type: "cloud", path: c.path })}>
                      <span className="drive-icon"><IconCloud size={22} /></span>
                      <span className="drive-main">
                        <strong>
                          {c.name}
                          <span className="pill info">En ligne</span>
                        </strong>
                        <span className="muted small" title={c.path}>{c.path}</span>
                      </span>
                      {on && <IconCheck />}
                    </button>
                  );
                })}
                <button
                  className={`drive ${dest?.type === "custom" ? "selected" : ""}`}
                  onClick={async () => {
                    const [dir] = await pickFolders("Destination", false);
                    if (dir) setDest({ type: "custom", path: dir });
                  }}
                >
                  <span className="drive-icon"><IconFolder size={22} /></span>
                  <span className="drive-main">
                    <strong>Choisir un dossier précis…</strong>
                    <span className="muted small">
                      {dest?.type === "custom" ? dest.path : "NAS, dossier partagé, autre emplacement"}
                    </span>
                  </span>
                  {dest?.type === "custom" && <IconCheck />}
                </button>
              </div>
              <div className="row-end">
                <button className="link" onClick={loadDrives}>Actualiser</button>
              </div>

              {chosenDrive?.system && (
                <p className="callout warn">
                  C'est le disque de cet ordinateur : en cas de panne, de vol ou de virus, la
                  sauvegarde disparaît avec lui. Préfère un disque externe.
                </p>
              )}
              {chosenCloud && (
                <div className="callout">
                  <p>
                    {isSimple
                      ? `Les fichiers sont copiés dans ton dossier ${chosenCloud.name} sur cet ordinateur, puis ${chosenCloud.name} les envoie en ligne tels quels : le service peut les lire. Pour des documents sensibles, préfère une sauvegarde sécurisée.`
                      : `La sauvegarde est écrite dans ton dossier ${chosenCloud.name} sur cet ordinateur, déjà chiffrée, puis ${chosenCloud.name} l'envoie en ligne : le service ne peut pas lire tes fichiers.`}
                  </p>
                  <p>
                    Laisse {chosenCloud.name} ouvert et connecté : tant que l'envoi n'est pas
                    terminé, {isSimple ? "la copie" : "la sauvegarde"} n'existe que sur cet
                    ordinateur.
                    {chosenCloud.free != null &&
                      (chosenCloud.driveRoot
                        ? ` Place libre sur ton compte ${chosenCloud.name} : ${formatSize(chosenCloud.free)}.`
                        : ` Elle occupe aussi de la place sur le disque de cet ordinateur (${formatSize(chosenCloud.free)} libres).`)}
                  </p>
                  {/* Kopia relit une partie de ses fichiers (entretien du dépôt) ; la copie ne
                      relit jamais ce qu'elle a déjà copié. */}
                  {!isSimple && !chosenCloud.driveRoot && (
                    <p>
                      Ne mets pas le dossier « {CLOUD_DIR} » en « disponible en ligne seulement » :
                      les sauvegardes suivantes devraient retélécharger une partie des fichiers et
                      seraient bien plus lentes.
                    </p>
                  )}
                </div>
              )}
              {tooBig && (
                <p className="callout bad">
                  {chosenCloud
                    ? chosenCloud.driveRoot
                      ? `Ton compte ${chosenCloud.name}`
                      : "Le disque de cet ordinateur, qui porte ce dossier synchronisé,"
                    : "Ce disque"}{" "}
                  n'a pas assez de place ({formatSize(chosenFree!)} libres pour environ {formatSize(size!.bytes)}).
                  {isSimple
                    ? " Choisis un autre emplacement ou retire des dossiers."
                    : " La sauvegarde est compressée et peut tenir, mais ce sera juste."}
                </p>
              )}
              {repoDir && (
                <p className="hint">
                  Dossier : <code>{repoDir}</code>
                </p>
              )}
            </>
          )}

          {step === 3 && (
            <>
              <p className="lead">Quand ?</p>
              <div className="options">
                <label className={`option ${when === "once" ? "selected" : ""}`}>
                  <input type="radio" name="when" checked={when === "once"} onChange={() => setWhen("once")} />
                  <span>
                    <strong>Une seule fois, maintenant</strong>
                    <span className="muted small">Tu pourras la refaire quand tu veux depuis le tableau de bord.</span>
                  </span>
                </label>
                <label className={`option ${when === "daily" ? "selected" : ""}`}>
                  <input type="radio" name="when" checked={when === "daily"} onChange={() => setWhen("daily")} />
                  <span>
                    <strong>Tous les jours</strong>
                    <span className="muted small">Automatiquement, sans y penser.</span>
                  </span>
                  {when === "daily" && (
                    <input type="time" value={time} onChange={(e) => setTime(e.currentTarget.value)} aria-label="Heure" />
                  )}
                </label>
                <label className={`option ${when === "weekly" ? "selected" : ""}`}>
                  <input type="radio" name="when" checked={when === "weekly"} onChange={() => setWhen("weekly")} />
                  <span>
                    <strong>Chaque semaine</strong>
                    <span className="muted small">Pour un disque que tu ne branches pas tous les jours.</span>
                  </span>
                  {when === "weekly" && (
                    <span className="inline-fields">
                      <select value={day} onChange={(e) => setDay(Number(e.currentTarget.value))} aria-label="Jour">
                        {DAYS.map((d, i) => (
                          <option key={d} value={i}>{d}</option>
                        ))}
                      </select>
                      <input type="time" value={time} onChange={(e) => setTime(e.currentTarget.value)} aria-label="Heure" />
                    </span>
                  )}
                </label>
              </div>
              {when !== "once" && (
                <p className="hint">Si l'ordinateur est éteint à l'heure prévue, la sauvegarde se lance dès son rallumage.</p>
              )}
            </>
          )}

          {step === 4 && (
            <>
              <label className="field-label" htmlFor="plan-name">Nom</label>
              <input
                id="plan-name"
                value={nameTouched ? name : defaultName(sources, suggested)}
                onChange={(e) => {
                  setNameTouched(true);
                  setName(e.currentTarget.value);
                }}
                placeholder="Mes documents"
              />

              {!isSimple && (
                <>
                  <label className="field-label" htmlFor="pw1">Mot de passe (8 caractères minimum)</label>
                  <div className="pw-row">
                    <input id="pw1" type={showPassword ? "text" : "password"} value={password} onChange={(e) => setPassword(e.currentTarget.value)} autoComplete="new-password" />
                    <button className="link" onClick={() => setShowPassword((v) => !v)}>
                      {showPassword ? "Masquer" : "Afficher"}
                    </button>
                  </div>
                  {password.length > 0 && (
                    <div className={`strength s${pwStrength}`}>
                      <span className="bars"><span /><span /><span /></span>
                      {STRENGTH[pwStrength]}
                    </div>
                  )}
                  <label className="field-label" htmlFor="pw2">Confirmer le mot de passe</label>
                  <input id="pw2" type={showPassword ? "text" : "password"} value={password2} onChange={(e) => setPassword2(e.currentTarget.value)} autoComplete="new-password" />
                  {pwMismatch && <p className="hint bad">Les mots de passe ne correspondent pas.</p>}
                  <label className="check">
                    <input type="checkbox" checked={noted} onChange={(e) => setNoted(e.currentTarget.checked)} />
                    J'ai noté ce mot de passe en lieu sûr. Sans lui, personne ne pourra récupérer mes fichiers.
                  </label>
                </>
              )}

              <dl className="recap">
                <dt>Type</dt>
                <dd>{kind && KIND_LABEL[kind]}</dd>
                <dt>Contenu</dt>
                <dd title={sources.join("\n")}>
                  {sources.map((s) => suggested.find((x) => x.path === s)?.label ?? baseName(s)).join(", ")}
                  {size ? ` · ${formatSize(size.bytes)}` : ""}
                </dd>
                <dt>Destination</dt>
                <dd title={repoDir}>{repoDir}</dd>
                <dt>Fréquence</dt>
                <dd>
                  {when === "once" ? "Une seule fois" : describeSchedule(schedule)}
                  {skipFrequency && (
                    <>
                      {" "}
                      <button
                        className="link"
                        onClick={() => {
                          setEditingFrequency(true);
                          setStep(3);
                        }}
                      >
                        Modifier
                      </button>
                    </>
                  )}
                </dd>
              </dl>

              {isSimple && (
                <p className="callout">
                  Les fichiers sont copiés en clair : quiconque a accès au disque peut les lire. Si
                  la copie est refaite, elle reproduit tes modifications ; les fichiers que tu
                  supprimes sont gardés 30 jours dans le dossier « _copie-simple ».
                </p>
              )}

              {when !== "once" && (
                <label className="check">
                  <input type="checkbox" checked={runNow} onChange={(e) => setRunNow(e.currentTarget.checked)} />
                  Faire la première {isSimple ? "copie" : "sauvegarde"} tout de suite
                </label>
              )}

              {error && <p className="callout bad">{error}</p>}
            </>
          )}
        </div>

        <footer className="wizard-foot">
          {step > 0 && !(shortcut && step === 2) ? (
            <button onClick={goBack} disabled={busy}>Retour</button>
          ) : (
            <span />
          )}
          {step > 0 &&
            (last ? (
              <button className="primary" disabled={!stepValid[step] || busy} onClick={create}>
                {busy ? "Création…" : createLabel}
              </button>
            ) : (
              <button className="primary" disabled={!stepValid[step]} onClick={goNext}>
                Continuer
              </button>
            ))}
        </footer>
      </div>
    </div>
  );
}
