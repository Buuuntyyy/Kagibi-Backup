// « Mes dossiers » : ce qui est sauvegardé ou non, dossier par dossier. Chaque ligne se
// déplie pour montrer ses vrais sous-dossiers (chargés à la demande, un niveau à la fois),
// et un dossier non sauvegardé se sauvegarde ou se copie d'un clic.

import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  CoverageEntry,
  DriveCover,
  JobKind,
  LEVEL_LABEL,
  LEVEL_TONE,
  OPTIONAL_FOLDERS,
  ago,
  baseName,
  driveTitle,
  formatSize,
  isCovered,
} from "./lib";
import { IconChevron, IconCopy, IconDrive, IconFolder, IconLock } from "./icons";

interface ChildFolder {
  name: string;
  path: string;
  hasChildren: boolean;
  entry: CoverageEntry;
}

interface ChildFolders {
  folders: ChildFolder[];
  looseFiles: number;
  truncated: boolean;
}

/** `kind` absent : plusieurs dossiers à la fois, l'assistant demande le type. */
export type AddFn = (paths: string[], kind?: JobKind) => void;

// Tailles déjà calculées pendant cette session : compter 40 Go de vidéos prend du temps,
// on ne le refait pas à chaque visite.
const sizeCache = new Map<string, number>();

export function useSizes(paths: string[]): Record<string, number> {
  const [sizes, setSizes] = useState<Record<string, number>>({});
  const key = paths.join("\n");
  useEffect(() => {
    let cancelled = false;
    (async () => {
      // Un dossier à la fois, pour ne pas saturer le disque.
      for (const p of paths) {
        if (cancelled) return;
        if (!sizeCache.has(p)) {
          try {
            const s = await invoke<{ files: number; bytes: number }>("sources_size", { sources: [p] });
            sizeCache.set(p, s.bytes);
          } catch {
            continue;
          }
        }
        if (!cancelled) setSizes((prev) => ({ ...prev, [p]: sizeCache.get(p)! }));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return sizes;
}

function coverText(c: CoverageEntry["full"][number]): string {
  const when = c.lastSuccess ? ` · ${c.level === "oneOff" ? "faite" : "réussie"} ${ago(c.lastSuccess)}` : "";
  return `${c.planName}${when}`;
}

function Actions({ entry, onAdd }: { entry: CoverageEntry; onAdd: AddFn }) {
  if (isCovered(entry)) return <span className="cov-action" />;
  return (
    <span className="cov-action">
      <button
        className="small-btn"
        onClick={() => onAdd([entry.path], "protected")}
        title="Sauvegarde sécurisée récurrente : anciennes versions, mot de passe"
      >
        <IconLock size={14} /> Sauvegarder
      </button>
      <button
        className="small-btn"
        onClick={() => onAdd([entry.path], "simple")}
        title="Copie de fichiers lisibles partout, une fois ou régulièrement"
      >
        <IconCopy size={14} /> Copier
      </button>
    </span>
  );
}

function Row({
  entry,
  name,
  size,
  depth,
  expandable,
  onAdd,
  drive = false,
  receives = [],
}: {
  entry: CoverageEntry;
  name: string;
  size?: number;
  depth: number;
  expandable: boolean;
  onAdd: AddFn;
  /** Ligne d'un disque entier : icône de disque, taille occupée. */
  drive?: boolean;
  /** Sauvegardes enregistrées sur ce disque : il n'est pas proposé à la sauvegarde. */
  receives?: string[];
}) {
  const [open, setOpen] = useState(false);
  const optional = depth === 0 && entry.personal && OPTIONAL_FOLDERS.includes(entry.label ?? "");
  const tone = entry.level === "none" && optional ? "neutral" : LEVEL_TONE[entry.level];
  const by = entry.full.length > 0 ? entry.full.map(coverText).join(" · ") : null;
  const destination = receives.length > 0 && !isCovered(entry);
  const subtitle =
    (destination ? `Reçoit ${receives.map((r) => `« ${r} »`).join(", ")}` : null) ??
    by ??
    (entry.level === "partial"
      ? `${entry.partial.length} sous-dossier${entry.partial.length > 1 ? "s" : ""} sauvegardé${entry.partial.length > 1 ? "s" : ""}, pas le reste`
      : optional
        ? "Son contenu se retélécharge souvent : à toi de voir"
        : depth === 0
          ? entry.path
          : null);

  return (
    <li className="cov-row">
      <div className="cov-main" style={{ paddingLeft: depth * 24 }}>
        <button
          className={`cov-toggle ${open ? "open" : ""}`}
          onClick={() => setOpen((o) => !o)}
          disabled={!expandable}
          aria-expanded={expandable ? open : undefined}
          aria-label={expandable ? `Sous-dossiers de ${name}` : undefined}
        >
          {expandable ? <IconChevron size={16} /> : <span className="cov-spacer" />}
        </button>
        <span className="cov-icon">{drive ? <IconDrive size={20} /> : <IconFolder size={20} />}</span>
        <div className="cov-text">
          <strong title={entry.path}>{name}</strong>
          {subtitle && <span className="muted small" title={entry.path}>{subtitle}</span>}
        </div>
        <span className="cov-size muted small">
          {size !== undefined ? formatSize(size) : <span className="spinner" />}
        </span>
        <span className={`pill ${destination ? "neutral" : tone}`}>{destination ? "Destination" : LEVEL_LABEL[entry.level]}</span>
        {destination ? <span className="cov-action" /> : <Actions entry={entry} onAdd={onAdd} />}
      </div>
      {open && <Children parent={entry} depth={depth + 1} onAdd={onAdd} />}
    </li>
  );
}

// Sous-dossiers d'une ligne dépliée, chargés à l'ouverture.
function Children({ parent, depth, onAdd }: { parent: CoverageEntry; depth: number; onAdd: AddFn }) {
  const [data, setData] = useState<ChildFolders | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    setError(null);
    invoke<ChildFolders>("folder_children", { path: parent.path })
      .then(setData)
      .catch((e) => setError(String(e)));
  }, [parent.path]);
  useEffect(load, [load]);

  const sizes = useSizes((data?.folders ?? []).map((f) => f.path));
  const indent = { paddingLeft: depth * 24 + 36 };

  if (error) {
    return (
      <p className="cov-note bad" style={indent}>
        {error} <button className="link" onClick={load}>Réessayer</button>
      </p>
    );
  }
  if (!data) {
    return (
      <p className="cov-note muted" style={indent}>
        <span className="spinner" /> Lecture du dossier…
      </p>
    );
  }
  return (
    <>
      {data.folders.length > 0 ? (
        <ul className="cov-list">
          {data.folders.map((f) => (
            <Row
              key={f.path}
              entry={f.entry}
              name={f.name}
              size={sizes[f.path]}
              depth={depth}
              expandable={f.hasChildren}
              onAdd={onAdd}
            />
          ))}
        </ul>
      ) : (
        <p className="cov-note muted" style={indent}>Aucun sous-dossier.</p>
      )}
      {data.truncated && (
        <p className="cov-note muted" style={indent}>Seuls les {data.folders.length} premiers dossiers sont affichés.</p>
      )}
      {data.looseFiles > 0 && !isCovered(parent) && (
        <p className="cov-note muted" style={indent}>
          + {data.looseFiles} fichier{data.looseFiles > 1 ? "s" : ""} directement dans « {baseName(parent.path)} » :
          sauvegarder un sous-dossier ne les inclut pas, sauvegarde le dossier entier pour les garder.
        </p>
      )}
    </>
  );
}

export default function Computer({
  coverage,
  disks,
  onAdd,
}: {
  coverage: CoverageEntry[] | null;
  disks: DriveCover[] | null;
  onAdd: AddFn;
}) {
  const entries = coverage ?? [];
  const sizes = useSizes(entries.map((e) => e.path));
  if (coverage === null) return <p className="muted">Chargement…</p>;

  const personal = entries.filter((e) => e.personal);
  const others = entries.filter((e) => !e.personal);
  const counted = personal.filter((e) => !OPTIONAL_FOLDERS.includes(e.label ?? ""));
  const covered = counted.filter(isCovered).length;
  const missing = counted.filter((e) => !isCovered(e));

  return (
    <>
      <section className="panel">
        <div className="cov-head">
          <div>
            <h3>
              {covered === counted.length
                ? "Tous tes dossiers personnels sont sauvegardés"
                : `${covered} dossier${covered > 1 ? "s" : ""} personnel${covered > 1 ? "s" : ""} sur ${counted.length} sauvegardé${covered > 1 ? "s" : ""}`}
            </h3>
            <p className="muted small">
              Déplie un dossier pour voir ses sous-dossiers et sauvegarder seulement ce que tu veux.
              « Sauvegarder » crée une sauvegarde sécurisée (anciennes versions, mot de passe) ;
              « Copier » une copie de fichiers lisibles partout.
            </p>
          </div>
          {missing.length > 1 && (
            <button className="primary" onClick={() => onAdd(missing.map((e) => e.path))}>
              Tout ajouter
            </button>
          )}
        </div>
        <ul className="cov-list">
          {personal.map((e) => (
            <Row key={e.path} entry={e} name={e.label ?? baseName(e.path)} size={sizes[e.path]} depth={0} expandable onAdd={onAdd} />
          ))}
        </ul>
      </section>

      {others.length > 0 && (
        <section className="panel">
          <h3>Autres dossiers sauvegardés</h3>
          <ul className="cov-list">
            {others.map((e) => (
              <Row key={e.path} entry={e} name={baseName(e.path)} size={sizes[e.path]} depth={0} expandable onAdd={onAdd} />
            ))}
          </ul>
        </section>
      )}

      {disks && disks.length > 0 && (
        <section className="panel">
          <h3>Autres disques</h3>
          <ul className="cov-list">
            {disks.map((d) => (
              <Row
                key={d.root}
                entry={d.entry}
                name={driveTitle(d)}
                size={d.total != null && d.free != null ? d.total - d.free : undefined}
                depth={0}
                expandable
                onAdd={onAdd}
                drive
                receives={d.destinationOf}
              />
            ))}
          </ul>
        </section>
      )}

      <p className="hint">
        Tes dossiers personnels, les autres disques et les dossiers déjà choisis dans une sauvegarde sont
        listés au départ. Un dossier du disque de l'ordinateur hors de tes dossiers personnels (par exemple{" "}
        <code>C:\Projets</code>) se sauvegarde avec « Créer une sauvegarde ».
      </p>
    </>
  );
}
