// État des disques branchés, tel que Windows le donne sans droits particuliers, et à la
// demande l'analyse détaillée (autorisation de Windows). Un disque qui ne répond pas est
// « inconnu », jamais « bon ».

import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatSize } from "./lib";
import { Dot, Section } from "./parts";

interface DiskHealth {
  number: number;
  model: string;
  bus: "nvme" | "sata" | "usb" | "other";
  letters: string[];
  verdict: "good" | "unknown" | "watch" | "replace";
  reasons: string[];
  temperature: number | null;
  wear: number | null;
  hours: number | null;
  written: number | null;
  analysed: boolean | null;
}

const VERDICT = {
  good: { text: "Bon", tone: "ok" },
  unknown: { text: "État non disponible", tone: "idle" },
  watch: { text: "À surveiller", tone: "warn" },
  replace: { text: "À remplacer", tone: "bad" },
} as const;

const BUS = { nvme: "SSD interne (NVMe)", sata: "Disque interne (SATA)", usb: "Disque USB", other: "Autre disque" };

function facts(d: DiskHealth): string {
  return [
    d.temperature !== null && `${d.temperature} °C`,
    d.wear !== null && `usure ${d.wear} %`,
    d.hours !== null && `${d.hours.toLocaleString("fr-FR")} heures de fonctionnement`,
    d.written !== null && `${formatSize(d.written)} écrits`,
  ]
    .filter(Boolean)
    .join(" · ");
}

export default function Disks() {
  const [disks, setDisks] = useState<DiskHealth[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [analysing, setAnalysing] = useState(false);
  // Refus de l'autorisation ou échec : la liste déjà lue reste affichée.
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(() => {
    setDisks(null);
    setError(null);
    setProblem(null);
    invoke<DiskHealth[]>("disks_health")
      .then((l) => setDisks(l ?? []))
      .catch((e) => {
        setDisks([]);
        setError(String(e));
      });
  }, []);

  useEffect(load, [load]);

  async function analyse() {
    setAnalysing(true);
    setProblem(null);
    try {
      setDisks(await invoke<DiskHealth[]>("disks_analyse"));
    } catch (e) {
      setProblem(String(e));
    } finally {
      setAnalysing(false);
    }
  }

  const analysed = disks?.some((d) => d.analysed !== null) ?? false;

  return (
    <>
      <header className="page-head">
        <div>
          <h1>Mes disques</h1>
          <p className="sub">Ce que chaque disque dit de son état. Un disque « Bon » peut quand même tomber en panne.</p>
        </div>
        <button onClick={load} disabled={disks === null || analysing}>Actualiser</button>
      </header>

      <Section title="Disques branchés">
        {disks === null ? (
          <p className="muted empty">Lecture…</p>
        ) : error ? (
          <p className="text-bad empty">{error}</p>
        ) : disks.length === 0 ? (
          <p className="muted empty">Aucun disque dont l'état puisse être lu.</p>
        ) : (
          <ul className="rows">
            {disks.map((d) => (
              <li key={d.number} className="health-row">
                <div className="health-head">
                  <span>
                    <strong>{d.model || `Disque ${d.number}`}</strong>
                    <span className="muted">
                      {BUS[d.bus]}
                      {d.letters.length > 0 && ` · ${d.letters.join(", ")}`}
                    </span>
                  </span>
                  <span className="health-verdict">
                    <Dot tone={VERDICT[d.verdict].tone} />
                    {VERDICT[d.verdict].text}
                  </span>
                </div>
                {facts(d) && <p className="muted num">{facts(d)}</p>}
                {d.reasons.map((r) => (
                  <p key={r} className={d.verdict === "replace" ? "text-bad" : "text-warn"}>{r}</p>
                ))}
                {d.verdict === "unknown" && (
                  <p className="muted">
                    {d.analysed === false
                      ? "Même l'analyse détaillée n'obtient rien de ce disque ou de son boîtier."
                      : "Ce disque ne communique pas son état à Windows. C'est fréquent avec les boîtiers USB."}
                  </p>
                )}
              </li>
            ))}
          </ul>
        )}
      </Section>

      {disks !== null && disks.length > 0 && (
        <Section title="Analyse détaillée">
          <p className="muted empty">
            Interroge chaque disque de plus près, y compris la plupart des disques externes. Windows te demande
            l'autorisation à chaque fois ; l'analyse ne modifie rien et ne tourne jamais toute seule.
          </p>
          <p className="empty">
            <button onClick={analyse} disabled={analysing}>
              {analysing ? "Analyse en cours…" : analysed ? "Analyser de nouveau" : "Analyser les disques"}
            </button>
          </p>
          {problem && <p className="text-bad empty">{problem}</p>}
        </Section>
      )}
    </>
  );
}
