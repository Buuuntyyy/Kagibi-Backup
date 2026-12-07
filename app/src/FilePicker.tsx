// Parcourir une version d'une sauvegarde et cocher ce qu'on veut récupérer. Un dossier
// coché est pris en entier ; les chemins sont relatifs à la racine de la version.

import { useCallback, useEffect, useRef, useState } from "react";
import { formatSize } from "./lib";
import { IconClose, IconFolder } from "./icons";

export interface VersionEntry {
  name: string;
  folder: boolean;
  size: number;
  files: number | null;
  modified: string;
}

export interface Search {
  entries: { path: string; name: string; folder: boolean; size: number; modified: string }[];
  total: number;
}

const join = (folder: string, name: string) => (folder ? `${folder}/${name}` : name);

/** Vrai si un dossier parent de `path` est coché. */
function inside(path: string, chosen: Set<string>): boolean {
  const parts = path.split("/");
  return parts.slice(0, -1).some((_, i) => chosen.has(parts.slice(0, i + 1).join("/")));
}

export default function FilePicker({
  rootName,
  initial,
  load,
  search,
  onDone,
  onClose,
}: {
  rootName: string;
  initial: string[];
  load: (path: string) => Promise<VersionEntry[]>;
  search: (query: string) => Promise<Search>;
  onDone: (paths: string[]) => void;
  onClose: () => void;
}) {
  const [folder, setFolder] = useState("");
  const [entries, setEntries] = useState<VersionEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [chosen, setChosen] = useState(() => new Set(initial));
  const [query, setQuery] = useState("");
  // Résultats affichés à la place du dossier ; `"busy"` pendant la recherche.
  const [results, setResults] = useState<Search | "busy" | null>(null);
  // Un dossier déjà lu s'affiche aussitôt quand on y revient.
  const read = useRef(new Map<string, VersionEntry[]>());
  // Seule la dernière lecture demandée compte.
  const request = useRef(0);

  const open = useCallback(
    async (path: string) => {
      const mine = ++request.current;
      setFolder(path);
      setResults(null);
      setError(null);
      const known = read.current.get(path);
      setEntries(known ?? null);
      if (known) return;
      try {
        const list = await load(path);
        read.current.set(path, list);
        if (mine === request.current) setEntries(list);
      } catch (e) {
        if (mine === request.current) setError(String(e));
      }
    },
    [load],
  );

  async function find() {
    if (!query.trim()) return open(folder);
    const mine = ++request.current;
    setError(null);
    setResults("busy");
    try {
      const found = await search(query);
      if (mine === request.current) setResults(found);
    } catch (e) {
      if (mine === request.current) {
        setResults(null);
        setError(String(e));
      }
    }
  }

  useEffect(() => {
    open("");
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    // Dans le champ rempli, Échap efface d'abord la recherche.
    const escape = (e: KeyboardEvent) =>
      e.key === "Escape" && !(e.target instanceof HTMLInputElement && e.target.type === "search" && e.target.value) && onClose();
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [onClose]);

  function toggle(path: string) {
    setChosen((before) => {
      const next = new Set(before);
      if (!next.delete(path)) {
        // Le dossier comprend ce qu'on y avait coché.
        for (const p of before) if (p.startsWith(`${path}/`)) next.delete(p);
        next.add(path);
      }
      return next;
    });
  }

  const crumbs = folder ? folder.split("/") : [];
  const count = chosen.size;

  /** Une ligne cochable : dans un dossier, ou parmi les résultats d'une recherche (qui
   *  disent alors où se trouve chacun). */
  function row(entry: Omit<VersionEntry, "files"> & { files?: number | null }, path: string, where?: string) {
    const included = inside(path, chosen);
    const partly = !chosen.has(path) && [...chosen].some((p) => p.startsWith(`${path}/`));
    const place = where !== undefined && (
      <button className="entry-where link" onClick={() => open(where)} title="Ouvrir ce dossier">
        {where ? `${rootName}/${where}` : rootName}
      </button>
    );
    return (
      <li key={path}>
        <input
          type="checkbox"
          checked={included || chosen.has(path)}
          disabled={included}
          ref={(box) => {
            if (box) box.indeterminate = partly;
          }}
          onChange={() => toggle(path)}
          aria-label={`Récupérer ${entry.name}`}
          title={included ? "Compris dans le dossier coché" : undefined}
        />
        <span className="entry-main">
          {entry.folder ? (
            <button className="entry-name link" onClick={() => open(path)} title={`Ouvrir ${entry.name}`}>
              <IconFolder size={16} />
              <span>{entry.name}</span>
            </button>
          ) : (
            <span className="entry-name file" title={entry.name}>
              <span>{entry.name}</span>
            </span>
          )}
          {place}
        </span>
        <span className="muted num">
          {entry.folder && entry.files != null
            ? `${entry.files.toLocaleString("fr-FR")} fichier${entry.files > 1 ? "s" : ""}`
            : new Date(entry.modified).toLocaleDateString("fr-FR")}
        </span>
        <span className="muted num">{formatSize(entry.size)}</span>
      </li>
    );
  }

  return (
    <div className="overlay" role="dialog" aria-modal="true" aria-labelledby="picker-title">
      <div className="wizard picker">
        <header className="wizard-head">
          <h2 id="picker-title">Quels fichiers récupérer ?</h2>
          <button className="icon-btn" onClick={onClose} aria-label="Fermer">
            <IconClose />
          </button>
        </header>

        <form
          className="picker-search"
          role="search"
          onSubmit={(e) => {
            e.preventDefault();
            find();
          }}
        >
          <input
            type="search"
            value={query}
            onChange={(e) => {
              setQuery(e.currentTarget.value);
              // Champ vidé (touche Échap ou croix) : retour au dossier.
              if (!e.currentTarget.value && results !== null) open(folder);
            }}
            placeholder="Chercher un fichier par son nom"
            aria-label="Chercher un fichier par son nom"
            autoFocus
          />
          <button type="submit" disabled={!query.trim() || results === "busy"}>Chercher</button>
        </form>

        {results === null ? (
          <nav className="crumbs" aria-label="Dossier affiché">
            {[rootName, ...crumbs].map((name, i) => (
              <span key={i}>
                {i < crumbs.length ? (
                  <button className="link" onClick={() => open(crumbs.slice(0, i).join("/"))}>{name}</button>
                ) : (
                  <strong>{name}</strong>
                )}
              </span>
            ))}
          </nav>
        ) : (
          <div className="crumbs found">
            <strong>
              {results === "busy"
                ? "Recherche dans cette version…"
                : results.total > results.entries.length
                  ? `Les ${results.entries.length} premiers résultats sur ${results.total.toLocaleString("fr-FR")} : précise ta recherche`
                  : `${results.total} résultat${results.total > 1 ? "s" : ""}`}
            </strong>
            <button className="link" onClick={() => open(folder)}>Revenir aux dossiers</button>
          </div>
        )}

        <div className="wizard-body">
          {error ? (
            <div className="empty">
              <p className="text-bad">{error}</p>
              <button onClick={() => (query.trim() ? find() : open(folder))}>Réessayer</button>
            </div>
          ) : results === "busy" ? (
            <p className="muted"><span className="spinner" /> Recherche…</p>
          ) : results ? (
            results.total === 0 ? (
              <p className="muted">
                Aucun nom ne correspond dans cette version. Un fichier supprimé se retrouve en choisissant une date
                plus ancienne.
              </p>
            ) : (
              <ul className="entries">
                {results.entries.map((e) => row(e, e.path, e.path.slice(0, -e.name.length - 1)))}
              </ul>
            )
          ) : entries === null ? (
            <p className="muted"><span className="spinner" /> Lecture…</p>
          ) : entries.length === 0 ? (
            <p className="muted">Ce dossier est vide.</p>
          ) : (
            <ul className="entries">{entries.map((e) => row(e, join(folder, e.name)))}</ul>
          )}
        </div>

        <footer className="wizard-foot">
          <span className="picker-count">
            {count === 0 ? "Rien de coché" : `${count} élément${count > 1 ? "s" : ""} coché${count > 1 ? "s" : ""}`}
            {count > 0 && <button className="link" onClick={() => setChosen(new Set())}>Tout décocher</button>}
          </span>
          <button className="primary" onClick={() => onDone([...chosen])}>
            {count === 0 ? "Garder toute la version" : "Valider"}
          </button>
        </footer>
      </div>
    </div>
  );
}
