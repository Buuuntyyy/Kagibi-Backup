// Versions des sauvegardes sécurisées, lues sur leur destination pour les frises et les
// listes. Une lecture lance le moteur : on ne la refait que lorsque le plan a tourné ou
// changé, jamais à chaque rafraîchissement.

import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Job, Snapshot } from "./lib";

export type SnapState =
  | { status: "loading" }
  | { status: "ok"; list: Snapshot[] }
  | { status: "error"; message: string };

/** Ce qui, en changeant, rend la liste lue périmée. */
function stamp(job: Job): string {
  return [job.repoDir, job.sources.join("|"), job.lastRun?.at ?? 0].join("\n");
}

export function useSnapshots(jobs: Job[] | null) {
  const [states, setStates] = useState<Record<string, SnapState>>({});
  const read = useRef(new Map<string, string>());
  const [retry, setRetry] = useState(0);
  const wanted = (jobs ?? []).filter((j) => j.kind === "protected");
  const key = wanted.map((j) => `${j.id}\n${stamp(j)}`).join("\n\n");

  useEffect(() => {
    for (const job of wanted) {
      const s = stamp(job);
      if (read.current.get(job.id) === s) continue;
      read.current.set(job.id, s);
      // La liste déjà affichée reste à l'écran pendant la relecture.
      setStates((p) => (p[job.id]?.status === "ok" ? p : { ...p, [job.id]: { status: "loading" } }));
      // Une réponse arrivée après un changement plus récent est ignorée.
      const current = () => read.current.get(job.id) === s;
      invoke<Snapshot[]>("job_snapshots", { jobId: job.id })
        .then((list) => current() && setStates((p) => ({ ...p, [job.id]: { status: "ok", list: list ?? [] } })))
        .catch((e) => current() && setStates((p) => ({ ...p, [job.id]: { status: "error", message: String(e) } })));
    }
  }, [key, retry]); // eslint-disable-line react-hooks/exhaustive-deps

  const reload = useCallback((id: string) => {
    read.current.delete(id);
    setStates((p) => ({ ...p, [id]: { status: "loading" } }));
    setRetry((n) => n + 1);
  }, []);

  return { states, reload };
}
