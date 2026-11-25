// Options de versions d'un plan, à la création comme à la modification.
// Copie : garder ou non l'ancien contenu des fichiers modifiés (désactivé par défaut).
// Sauvegarde sécurisée : une seule question, « jusqu'où revenir en arrière ? », et une
// frise qui montre ce qu'on pourra retrouver. Sans y toucher, le réglage conseillé.

import { CopyVersions, JobKind, Retention, Schedule } from "./lib";

/** Un an : appliqué quand rien n'est enregistré (même règle que `KeepRules::one_year`). */
const DEFAULT_RETENTION: Retention = { latest: 10, daily: 7, weekly: 4, monthly: 12, annual: 0 };
const DEFAULT_DAYS = 90;

const DURATIONS: [string, number | null][] = [
  ["30 jours", 30],
  ["90 jours", 90],
  ["1 an", 365],
  ["Sans limite", null],
];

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
}: {
  kind: JobKind;
  schedule: Schedule["kind"];
  versions: CopyVersions | null;
  retention: Retention | null;
  onVersions: (v: CopyVersions | null) => void;
  onRetention: (r: Retention | null) => void;
  /** Réglages enregistrés, quand on modifie un plan : sert à prévenir avant d'effacer. */
  previous?: { versions?: CopyVersions | null; retention?: Retention | null };
}) {
  if (kind === "simple") {
    const before = previous?.versions;
    const shorter =
      before && versions && versions.days !== null && (before.days === null || versions.days < (before.days ?? 0));
    return (
      <fieldset className="version-options">
        <label className="check">
          <input
            type="checkbox"
            checked={versions !== null}
            onChange={(e) => onVersions(e.currentTarget.checked ? { days: DEFAULT_DAYS } : null)}
          />
          Garder les anciennes versions des fichiers modifiés
        </label>
        {versions && (
          <>
            <label className="inline-fields version-line">
              Pendant
              <select
                value={versions.days ?? ""}
                onChange={(e) => onVersions({ days: e.currentTarget.value ? Number(e.currentTarget.value) : null })}
              >
                {DURATIONS.map(([label, days]) => (
                  <option key={label} value={days ?? ""}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
            <p className="hint">
              Avant de remplacer un fichier, la copie met l'ancien de côté dans « _copie-simple\versions ».
              Cela prend de la place sur la destination{versions.days === null ? ", sans jamais en libérer" : ""}.
            </p>
          </>
        )}
        {shorter && (
          <p className="callout warn">
            À la prochaine copie, les versions plus anciennes que la nouvelle durée seront effacées.
          </p>
        )}
        {before && !versions && (
          <p className="hint">Les versions déjà gardées restent sur la destination.</p>
        )}
      </fieldset>
    );
  }

  // Un réglage enregistré qui ne correspond à aucun choix reste proposé tel quel.
  const saved = previous?.retention ?? null;
  const choices = REACHES.some((c) => sameRetention(c.value, saved))
    ? REACHES
    : [...REACHES, { label: "Actuel", note: "Personnalisé", value: saved }];
  const current = retention ?? DEFAULT_RETENTION;
  const less = previous !== undefined && keepsLess(saved, retention);
  return (
    <fieldset className="version-options">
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
  );
}
