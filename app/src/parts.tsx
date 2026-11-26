// Petits éléments partagés par les écrans : titre de section, point d'état, frise des
// versions, place disponible.

import type { ReactNode } from "react";
import { Place, Progress, Tone, elapsed, formatSize } from "./lib";

export function Section({
  title,
  action,
  children,
  className = "",
}: {
  title: ReactNode;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={`section ${className}`}>
      <header className="section-head">
        <h2>{title}</h2>
        {action}
      </header>
      {children}
    </section>
  );
}

/** La couleur ne dit rien seule : le texte à côté donne toujours l'état. */
export function Dot({ tone }: { tone: Tone | "warn" }) {
  if (tone === "busy") return <span className="spinner" aria-hidden="true" />;
  return <span className={`dot-state ${tone}`} aria-hidden="true" />;
}

/** Un trait par jour, le plus récent à droite : plein s'il y a une version ce jour-là. */
export function Strip({ days, tall = false }: { days: boolean[]; tall?: boolean }) {
  const count = days.filter(Boolean).length;
  return (
    <div
      className={`strip ${tall ? "tall" : ""}`}
      role="img"
      aria-label={`${count} jour${count > 1 ? "s" : ""} avec une version sur les ${days.length} derniers`}
    >
      {days.map((has, i) => (
        <span key={i} className={has ? "on" : ""} />
      ))}
    </div>
  );
}

/** Ce qu'une exécution en cours a traité, sur ce qu'elle doit traiter, et depuis quand.
 *  Aucun temps restant : il ne serait pas fiable (voir ARCHITECTURE). */
export function Counter({ progress }: { progress: Progress | undefined }) {
  if (!progress) return <span className="counter">Préparation…</span>;
  const since = elapsed(Date.now() / 1000 - progress.startedAt);
  const n = (x: number) => x.toLocaleString("fr-FR");
  if (!progress.detailed) return <span className="counter num">En cours depuis {since}</span>;
  return (
    <span className="counter num">
      {progress.counting ? (
        "Comptage des fichiers…"
      ) : (
        <>
          <span>
            {n(progress.filesDone)} sur {n(progress.filesTotal)} fichier{progress.filesTotal > 1 ? "s" : ""}
          </span>
          <span>
            {formatSize(progress.bytesDone)} sur {formatSize(progress.bytesTotal)}
          </span>
        </>
      )}
      <span>depuis {since}</span>
    </span>
  );
}

/** La place libre d'un disque physique ; rien pour les autres destinations. */
export function Space({ place }: { place: Place }) {
  if (!place.physical) return null;
  if (!place.present) return <p className="muted space-note">Disque non branché.</p>;
  if (place.free === null) return null;
  const used = place.total ? Math.round((1 - place.free / place.total) * 100) : null;
  return (
    <div className="space">
      {used !== null && (
        <div className="meter" role="img" aria-label={`${used} % utilisés`}>
          <span style={{ width: `${used}%` }} />
        </div>
      )}
      <p className="muted space-note">
        {formatSize(place.free)} libres{place.total ? ` sur ${formatSize(place.total)}` : ""}
      </p>
    </div>
  );
}
