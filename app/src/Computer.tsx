// « Mon ordinateur » : ce qui est sauvegardé ou non, dossier par dossier. Une liste
// plutôt qu'un arbre ; seul un dossier sauvegardé en partie se déplie, pour montrer
// quels sous-dossiers le sont.

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Cover,
  CoverageEntry,
  LEVEL_LABEL,
  LEVEL_TONE,
  OPTIONAL_FOLDERS,
  ago,
  baseName,
  formatSize,
  isCovered,
} from "./lib";
import { IconChevron, IconFolder, IconPlus } from "./icons";

// Tailles déjà calculées pendant cette session : compter 40 Go de vidéos prend du temps,
// on ne le refait pas à chaque visite.
const sizeCache = new Map<string, number>();

function useSizes(paths: string[]): Record<string, number> {
  const [sizes, setSizes] = useState<Record<string, number>>(() =>
    Object.fromEntries(paths.filter((p) => sizeCache.has(p)).map((p) => [p, sizeCache.get(p)!])),
  );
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

function coverText(c: Cover): string {
  const when = c.lastSuccess ? ` · ${c.level === "oneOff" ? "faite" : "réussie"} ${ago(c.lastSuccess)}` : "";
  return `${c.planName}${when}`;
}

function Row({
  entry,
  size,
  onAdd,
}: {
  entry: CoverageEntry;
  size?: number;
  onAdd: (paths: string[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const optional = entry.personal && OPTIONAL_FOLDERS.includes(entry.label ?? "");
  const level = entry.level === "none" && optional ? "neutral" : LEVEL_TONE[entry.level];
  const canExpand = entry.partial.length > 0;
  const by = entry.full.length > 0 ? entry.full.map(coverText).join(" · ") : null;

  return (
    <li className="cov-row">
      <div className="cov-main">
        <button
          className={`cov-toggle ${open ? "open" : ""}`}
          onClick={() => setOpen((o) => !o)}
          disabled={!canExpand}
          aria-expanded={canExpand ? open : undefined}
          aria-label={canExpand ? `Détails de ${entry.label ?? entry.path}` : undefined}
        >
          {canExpand ? <IconChevron size={16} /> : <span className="cov-spacer" />}
        </button>
        <span className="cov-icon"><IconFolder size={20} /></span>
        <div className="cov-text">
          <strong title={entry.path}>{entry.label ?? baseName(entry.path)}</strong>
          <span className="muted small" title={entry.path}>
            {by ??
              (entry.level === "partial"
                ? `${entry.partial.length} sous-dossier${entry.partial.length > 1 ? "s" : ""} sauvegardé${entry.partial.length > 1 ? "s" : ""}, pas le reste`
                : optional
                  ? "Son contenu se retélécharge souvent : à toi de voir"
                  : entry.path)}
          </span>
        </div>
        <span className="cov-size muted small">{size !== undefined ? formatSize(size) : <span className="spinner" />}</span>
        <span className={`pill ${level}`}>{LEVEL_LABEL[entry.level]}</span>
        <span className="cov-action">
          {!isCovered(entry) && (
            <button className="small-btn" onClick={() => onAdd([entry.path])}>
              <IconPlus size={14} /> Ajouter
            </button>
          )}
        </span>
      </div>
      {open && (
        <ul className="cov-sub">
          {entry.partial.map((c) => (
            <li key={`${c.planId}-${c.subfolder}`}>
              <span title={c.subfolder ?? ""}>{c.subfolder ? baseName(c.subfolder) : ""}</span>
              <span className="muted small">{coverText(c)}</span>
              <span className={`pill ${LEVEL_TONE[c.level]}`}>{LEVEL_LABEL[c.level]}</span>
            </li>
          ))}
          <li>
            <span>Le reste du dossier</span>
            <span className="muted small">Aucune sauvegarde</span>
            <span className="pill bad">{LEVEL_LABEL.none}</span>
          </li>
        </ul>
      )}
    </li>
  );
}

export default function Computer({
  coverage,
  onAdd,
}: {
  coverage: CoverageEntry[] | null;
  onAdd: (paths: string[]) => void;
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
              « Protégé » : sauvegarde sécurisée automatique, avec les anciennes versions. « Copié » :
              copie automatique, sans anciennes versions. « Copie ponctuelle » : faite une fois, pas mise à jour.
            </p>
          </div>
          {missing.length > 1 && (
            <button className="primary" onClick={() => onAdd(missing.map((e) => e.path))}>
              <IconPlus size={16} /> Tout ajouter
            </button>
          )}
        </div>
        <ul className="cov-list">
          {personal.map((e) => (
            <Row key={e.path} entry={e} size={sizes[e.path]} onAdd={onAdd} />
          ))}
        </ul>
      </section>

      {others.length > 0 && (
        <section className="panel">
          <h3>Autres dossiers sauvegardés</h3>
          <ul className="cov-list">
            {others.map((e) => (
              <Row key={e.path} entry={e} size={sizes[e.path]} onAdd={onAdd} />
            ))}
          </ul>
        </section>
      )}

      <p className="hint">
        Seuls tes dossiers personnels et ceux déjà choisis dans une sauvegarde apparaissent ici. Un
        dossier jamais sauvegardé ailleurs sur le disque (par exemple <code>C:\Projets</code>) n'est
        pas listé.
      </p>
    </>
  );
}
