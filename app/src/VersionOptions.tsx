// Options de versions d'un plan, à la création comme à la modification.
// Copie : garder ou non des versions (désactivé par défaut), en « version légère » ou en
// « copie complète ».
// Sauvegarde sécurisée : garder les anciennes versions (activé par défaut) et une seule
// question, « jusqu'où revenir en arrière ? », avec une frise qui montre ce qu'on pourra
// retrouver. Sans y toucher, le réglage conseillé.

import { useRef } from "react";
import { CopyVersionMode, CopyVersions, JobKind, Retention, Schedule, formatSize } from "./lib";

/** Un an : appliqué quand rien n'est enregistré (même règle que `KeepRules::one_year`). */
const DEFAULT_RETENTION: Retention = { latest: 10, daily: 7, weekly: 4, monthly: 12, annual: 0 };
/** Sans anciennes versions : seule la dernière sauvegarde est gardée. */
const NO_HISTORY: Retention = { latest: 1, daily: 0, weekly: 0, monthly: 0, annual: 0 };
const DEFAULT_COPY: CopyVersions = { days: 90, mode: "light" };

export const MODE_LABEL: Record<CopyVersionMode, string> = {
  light: "Version légère",
  full: "Copie complète",
};

const MODES: [CopyVersionMode, string][] = [
  [
    "light",
    "Un fichier inchangé n'est enregistré qu'une fois : chaque version montre tous les fichiers et prend peu de place. Ses fichiers sont en lecture seule.",
  ],
  [
    "full",
    "Chaque version recopie tous les fichiers : les versions sont indépendantes, mais prennent beaucoup plus de place.",
  ],
];

const DURATIONS: [string, number | null][] = [
  ["30 jours", 30],
  ["90 jours", 90],
  ["1 an", 365],
  ["Sans limite", null],
];

/** La durée de conservation des versions d'une copie : « 90 jours », « sans limite ». */
export function durationLabel(days: number | null): string {
  return DURATIONS.find(([, d]) => d === days)?.[0].toLowerCase() ?? `${days} jours`;
}

/** Les choix proposés, du plus court au plus long. */
const REACHES: { label: string; note: string; value: Retention | null }[] = [
  { label: "1 mois", note: "Peu de place", value: { latest: 3, daily: 7, weekly: 4, monthly: 0, annual: 0 } },
  { label: "6 mois", note: "Modéré", value: { latest: 3, daily: 7, weekly: 4, monthly: 6, annual: 0 } },
  { label: "1 an", note: "Conseillé", value: null },
  { label: "3 ans", note: "Long", value: { latest: 10, daily: 7, weekly: 4, monthly: 24, annual: 3 } },
  { label: "10 ans", note: "Très long", value: { latest: 10, daily: 7, weekly: 4, monthly: 24, annual: 10 } },
];

const KEYS: (keyof Retention)[] = ["latest", "daily", "weekly", "monthly", "annual"];

/** Le réglage d'un plan en deux mots : « 1 an », « Personnalisé ». */
export function retentionLabel(r: Retention | null | undefined): string {
  return REACHES.find((c) => sameRetention(c.value, r ?? null))?.label ?? "Personnalisé";
}

/** Faux quand la sauvegarde sécurisée ne garde que sa dernière version. */
export function keepsHistory(r: Retention | null | undefined): boolean {
  return !sameRetention(r ?? null, NO_HISTORY);
}

function sameRetention(a: Retention | null, b: Retention | null): boolean {
  return KEYS.every((k) => (a ?? DEFAULT_RETENTION)[k] === (b ?? DEFAULT_RETENTION)[k]);
}

/** Vrai si le nouveau réglage garde moins de versions sur au moins un point. */
function keepsLess(before: Retention | null, after: Retention | null): boolean {
  return KEYS.some((k) => (after ?? DEFAULT_RETENTION)[k] < (before ?? DEFAULT_RETENTION)[k]);
}

function span(months: number): string {
  if (months % 12 !== 0) return `${months} mois`;
  return months === 12 ? "1 an" : `${months / 12} ans`;
}

/** La frise : pour chaque période, à quelle précision on peut revenir. */
function timeline(r: Retention, schedule: Schedule["kind"]): [string, string][] {
  const steps: [string, string][] = [];
  // Une sauvegarde hebdomadaire n'a pas de version « jour par jour » à offrir.
  if (r.daily > 0 && schedule !== "weekly") {
    steps.push([r.daily === 7 ? "La dernière semaine" : `Les ${r.daily} derniers jours`, "jour par jour"]);
  }
  if (r.weekly > 0) {
    steps.push([r.weekly === 4 ? "Jusqu'à 1 mois" : `Jusqu'à ${r.weekly} semaines`, "semaine par semaine"]);
  }
  if (r.monthly > 0) steps.push([`Jusqu'à ${span(r.monthly)}`, "mois par mois"]);
  if (r.annual > 0) steps.push([`Jusqu'à ${span(r.annual * 12)}`, "année par année"]);
  return steps;
}

export default function VersionOptions({
  kind,
  schedule,
  versions,
  retention,
  onVersions,
  onRetention,
  previous,
  moved = false,
  bytes,
  cloudName,
}: {
  kind: JobKind;
  schedule: Schedule["kind"];
  versions: CopyVersions | null;
  retention: Retention | null;
  onVersions: (v: CopyVersions | null) => void;
  onRetention: (r: Retention | null) => void;
  /** Réglages enregistrés, quand on modifie un plan : sert à prévenir avant d'effacer. */
  previous?: { versions?: CopyVersions | null; retention?: Retention | null };
  /** La destination change : rien de déjà enregistré n'y est concerné. */
  moved?: boolean;
  /** Taille de ce que le plan sauvegarde, si elle est connue. */
  bytes?: number;
  /** Service en ligne qui synchronise la destination, le cas échéant. */
  cloudName?: string;
}) {
  // Le réglage d'avant avoir décoché la case, retrouvé si on la recoche.
  const unchecked = useRef<{ copy: CopyVersions; reach: Retention | null }>({
    copy: previous?.versions ?? DEFAULT_COPY,
    reach: keepsHistory(previous?.retention) ? previous?.retention ?? null : null,
  });
  /** Ce que le plan a déjà enregistré à cet endroit. */
  const here = moved ? undefined : previous;

  if (kind === "simple") {
    const before = here?.versions;
    const shorter =
      before && versions && versions.days !== null && (before.days === null || versions.days < before.days);
    return (
      <div className="version-options">
        <label className="check">
          <input
            type="checkbox"
            checked={versions !== null}
            onChange={(e) => {
              if (e.currentTarget.checked) {
                onVersions(unchecked.current.copy);
              } else {
                if (versions) unchecked.current.copy = versions;
                onVersions(null);
              }
            }}
          />
          Garder les anciennes versions
        </label>
        {versions && (
          <>
            <div className="options modes" role="radiogroup" aria-label="Forme des versions">
              {MODES.map(([mode, note]) => (
                <label key={mode} className={`option ${versions.mode === mode ? "selected" : ""}`}>
                  <input
                    type="radio"
                    name="copy-mode"
                    checked={versions.mode === mode}
                    onChange={() => onVersions({ ...versions, mode })}
                  />
                  <span>
                    <strong>{MODE_LABEL[mode]}</strong>
                    <span className="muted small">{note}</span>
                  </span>
                </label>
              ))}
            </div>
            <label className="inline-fields version-line">
              Pouvoir revenir en arrière sur
              <select
                value={versions.days ?? ""}
                onChange={(e) =>
                  onVersions({ ...versions, days: e.currentTarget.value ? Number(e.currentTarget.value) : null })
                }
              >
                {DURATIONS.map(([label, days]) => (
                  <option key={label} value={days ?? ""}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
            <p className="hint">
              Chaque version est un dossier daté dans la destination, créé seulement si quelque chose a changé.
              {versions.mode === "full" && bytes ? ` Compte environ ${formatSize(bytes)} par version.` : ""}
              {versions.mode === "light" &&
                " Sur un disque ou une clé au format FAT ou exFAT, et sur certains NAS, tout est recopié à chaque fois."}
              {versions.days === null && " Sans limite, aucune place n'est jamais libérée."}
            </p>
            {versions.mode === "light" && cloudName && (
              <p className="callout warn">
                {cloudName} envoie probablement chaque version en entier : en ligne, la version légère risque de
                ne pas économiser de place.
              </p>
            )}
          </>
        )}
        {shorter && (
          <p className="callout warn">
            À la prochaine copie, les versions remplacées depuis plus longtemps que cette durée seront effacées.
          </p>
        )}
        {here && !before && versions && (
          <p className="callout">La copie actuelle deviendra la première version, « Avant les versions ».</p>
        )}
        {before && !versions && (
          <p className="callout">
            Les versions déjà gardées restent sur la destination. La copie reprendra à part, dans un dossier au
            nom de chaque dossier copié.
          </p>
        )}
      </div>
    );
  }

  const history = keepsHistory(retention);
  // Un réglage enregistré qui ne correspond à aucun choix reste proposé tel quel.
  const saved = previous?.retention ?? null;
  const choices =
    !keepsHistory(saved) || REACHES.some((c) => sameRetention(c.value, saved))
      ? REACHES
      : [...REACHES, { label: "Actuel", note: "Personnalisé", value: saved }];
  const current = retention ?? DEFAULT_RETENTION;
  const less = here !== undefined && keepsLess(saved, retention);
  return (
    <div className="version-options">
      <label className="check">
        <input
          type="checkbox"
          checked={history}
          onChange={(e) => {
            if (e.currentTarget.checked) {
              onRetention(unchecked.current.reach);
            } else {
              unchecked.current.reach = retention;
              onRetention(NO_HISTORY);
            }
          }}
        />
        Garder les anciennes versions
      </label>
      {history ? (
        <fieldset>
          <legend>Jusqu'où veux-tu pouvoir revenir en arrière ?</legend>
          <div className="reach">
            {choices.map((c) => {
              const on = sameRetention(c.value, retention);
              return (
                <label key={c.label} className={on ? "selected" : ""}>
                  <input type="radio" name="reach" checked={on} onChange={() => onRetention(c.value)} />
                  <strong>{c.label}</strong>
                  <span className="small muted">{c.note}</span>
                </label>
              );
            })}
          </div>
          <p className="small timeline-title">Tu pourras retrouver tes fichiers tels qu'ils étaient :</p>
          <ul className="timeline">
            {timeline(current, schedule).map(([period, precision]) => (
              <li key={period}>
                <span>{period}</span>
                <strong>{precision}</strong>
              </li>
            ))}
            <li className="gone">
              <span>Au-delà</span>
              <strong>effacé pour libérer de la place</strong>
            </li>
          </ul>
          <p className="hint">
            Les {current.latest} dernières versions sont toujours gardées, même anciennes.
          </p>
          {less && (
            <p className="callout warn">
              Tu gardes moins qu'avant : à la prochaine sauvegarde, les versions en trop seront effacées pour de bon.
            </p>
          )}
        </fieldset>
      ) : (
        <p className="callout warn">
          Seule la dernière sauvegarde sera gardée : un fichier supprimé, abîmé ou chiffré par un rançongiciel ne
          se retrouvera plus après la sauvegarde suivante.
          {here && keepsHistory(saved) &&
            " Les versions déjà enregistrées seront effacées pour de bon à la prochaine sauvegarde ; la place se libère plus tard."}
        </p>
      )}
    </div>
  );
}
