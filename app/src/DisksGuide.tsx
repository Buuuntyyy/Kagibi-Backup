// Référence pour lire la page « Mes disques » : les états, les mesures et les alertes.
// Les seuils sont ceux de `health.rs` et `smart.rs` : les changer ensemble.

import { useEffect } from "react";
import { IconClose } from "./icons";
import { LanguageSwitch, useLanguage, type Lang } from "./language";
import { Dot, Section } from "./parts";

type Verdict = "good" | "watch" | "replace" | "unknown";

const TONE = { good: "ok", watch: "warn", replace: "bad", unknown: "idle" } as const;

interface Guide {
  title: string;
  close: string;
  language: string;
  intro: string;
  verdicts: Record<Verdict, string>;
  statesTitle: string;
  states: [Verdict, string, string][];
  measuresTitle: string;
  measures: [string, string][];
  alertsTitle: string;
  alertsIntro: string;
  alerts: [string, Verdict, string][];
  sourcesTitle: string;
  sources: [string, string][];
}

const GUIDE: Record<Lang, Guide> = {
  fr: {
    title: "Comprendre l'état des disques",
    close: "Fermer",
    language: "Langue de la page",
    intro:
      "Ces informations sont fournies par chaque disque.",
    verdicts: { good: "Bon", watch: "À surveiller", replace: "À remplacer", unknown: "État non disponible" },
    statesTitle: "Les états",
    states: [
      ["good", "Le disque ne signale aucun problème.", "Continue tes sauvegardes habituelles."],
      ["watch", "Le disque fonctionne, mais un signe mérite attention.", "Vérifie que tes fichiers sont sauvegardés sur un autre disque, puis regarde de temps en temps si le signe s'aggrave."],
      ["replace", "Le disque annonce un défaut grave et peut cesser de fonctionner à tout moment.", "Sauvegarde tes fichiers sur un autre disque sans attendre, puis remplace-le. Une notification Windows t'avertit aussi."],
      ["unknown", "Le disque ou son boîtier ne communique pas son état.", "Lance l'analyse détaillée pour essayer d'obtenir une réponse."],
    ],
    measuresTitle: "Les mesures",
    measures: [
      ["Température", "En degrés Celsius, au moment de la lecture. Elle monte pendant les gros transferts. À partir de 70 °C, le disque passe « À surveiller » : vérifie l'aération de l'ordinateur."],
      ["Santé", "Durée de vie restante estimée par le SSD (NVMe). La méthode de calcul varie selon le fabricant. 100 % correspond à un disque neuf. À 10 % ou moins, le disque passe « À surveiller ». À 0 %, l'endurance prévue est consommée, mais le disque peut encore fonctionner."],
      ["Heures de fonctionnement", "Temps passé sous tension depuis la mise en service. Ce chiffre indique l'âge du disque. Il n'a pas de seuil d'alerte."],
      ["Données écrites", "Total écrit sur le disque depuis sa mise en service. Les SSD s'usent à l'écriture : la fiche du fabricant indique souvent l'endurance prévue (« TBW »)."],
    ],
    alertsTitle: "Les alertes",
    alertsIntro: "Quand un disque n'est pas « Bon », la raison est écrite sous son nom. Voici ce que chacune signifie.",
    alerts: [
      ["Le disque signale que sa fiabilité est dégradée.", "replace", "Il a relevé des erreurs internes importantes."],
      ["Le disque n'accepte plus d'écriture.", "replace", "Il s'est mis en lecture seule pour protéger ce qu'il contient. Copie tes fichiers ailleurs."],
      ["Sa réserve de secours est presque épuisée.", "replace", "Un SSD garde des cellules en réserve pour remplacer celles qui lâchent. Il n'en reste presque plus."],
      ["Le disque annonce lui-même une panne prochaine.", "replace", "Son auto-diagnostic a dépassé un seuil fixé par le fabricant."],
      ["L'analyse détaillée indique que le disque est en train de lâcher.", "replace", "Même signal, lu par l'analyse détaillée."],
      ["Sa réserve de secours baisse.", "watch", "Elle approche du seuil minimal fixé par le fabricant."],
      ["Sa protection contre les coupures de courant est en défaut.", "watch", "Une coupure pendant une écriture pourrait faire perdre des données."],
      ["Sa santé est faible.", "watch", "Il reste 10 % ou moins de la durée de vie prévue. Prévois son remplacement."],
      ["Erreurs de lecture ou d'écriture relevées.", "watch", "Des données n'ont pas pu être relues correctement. Un chiffre qui augmente est inquiétant."],
      ["Il chauffe trop.", "watch", "Température de 70 °C ou plus, ou signalée excessive par le disque."],
      ["Secteurs défectueux déjà remplacés.", "watch", "Des zones abîmées ont été remplacées par des zones de réserve. Un petit nombre stable est moins grave qu'un nombre qui augmente."],
      ["Secteurs en attente de remplacement.", "watch", "Des zones n'ont pas pu être lues et attendent d'être vérifiées."],
      ["Secteurs devenus illisibles.", "watch", "Ce qu'ils contenaient n'a pas pu être récupéré par le disque."],
    ],
    sourcesTitle: "Ce que chaque type de disque communique",
    sources: [
      ["SSD interne (NVMe)", "Tout, sans analyse détaillée : température, santé, heures, données écrites et alertes."],
      ["Disque interne (SATA)", "Sans analyse : au mieux s'il annonce une panne, et parfois sa température. L'analyse détaillée ajoute les heures et les secteurs défectueux."],
      ["Disque USB", "Souvent rien sans analyse. L'analyse détaillée obtient une réponse de la plupart des boîtiers, pas de tous."],
    ],
  },
  en: {
    title: "Understanding drive health",
    close: "Close",
    language: "Page language",
    intro: "This information is provided by each drive.",
    verdicts: { good: "Bon (Good)", watch: "À surveiller (Watch)", replace: "À remplacer (Replace)", unknown: "État non disponible (Not available)" },
    statesTitle: "Conditions",
    states: [
      ["good", "The drive reports no problem.", "Keep backing up as usual."],
      ["watch", "The drive works, but one sign deserves attention.", "Check that your files are backed up on another drive, then look now and then whether the sign gets worse."],
      ["replace", "The drive announces a serious fault and may stop working at any time.", "Back up your files to another drive without waiting, then replace it. A Windows notification warns you too."],
      ["unknown", "The drive or its enclosure does not report its condition.", "Run the detailed analysis to try to get an answer."],
    ],
    measuresTitle: "Readings",
    measures: [
      ["Temperature", "In degrees Celsius, when read. It rises during large transfers. From 70 °C, the drive is marked “watch”: check the computer's airflow."],
      ["Health (“santé”)", "Remaining lifetime estimated by the SSD (NVMe). Each manufacturer calculates it its own way. 100% is a new drive. At 10% or less, the drive is marked “watch”. At 0%, the planned endurance is used up, but the drive may still work."],
      ["Running hours", "Time powered on since first use. It tells the drive's age and has no warning threshold."],
      ["Data written", "Total written to the drive since first use. SSDs wear through writing: the manufacturer's sheet often gives the planned endurance (“TBW”)."],
    ],
    alertsTitle: "Warnings",
    alertsIntro: "When a drive is not “Good”, the reason is written under its name, in French. Here is what each one means.",
    alerts: [
      ["Le disque signale que sa fiabilité est dégradée.", "replace", "Reliability degraded: it recorded significant internal errors."],
      ["Le disque n'accepte plus d'écriture.", "replace", "No more writing: it switched to read-only to protect its content. Copy your files elsewhere."],
      ["Sa réserve de secours est presque épuisée.", "replace", "Spare capacity almost gone: an SSD keeps spare cells to replace failing ones."],
      ["Le disque annonce lui-même une panne prochaine.", "replace", "Failure predicted: its self-diagnosis passed a threshold set by the manufacturer."],
      ["L'analyse détaillée indique que le disque est en train de lâcher.", "replace", "Same signal, read by the detailed analysis."],
      ["Sa réserve de secours baisse.", "watch", "Spare capacity dropping: close to the manufacturer's minimum."],
      ["Sa protection contre les coupures de courant est en défaut.", "watch", "Power-loss protection faulty: a power cut during a write could lose data."],
      ["Sa santé est faible.", "watch", "Low health: 10% or less of the planned lifetime is left. Plan its replacement."],
      ["Erreurs de lecture ou d'écriture relevées.", "watch", "Read or write errors: some data could not be read back. A rising number is worrying."],
      ["Il chauffe trop.", "watch", "Overheating: 70 °C or more, or reported as excessive by the drive."],
      ["Secteurs défectueux déjà remplacés.", "watch", "Bad sectors replaced by spare ones. A small stable number is less serious than a rising one."],
      ["Secteurs en attente de remplacement.", "watch", "Sectors waiting for replacement: they could not be read and await checking."],
      ["Secteurs devenus illisibles.", "watch", "Unreadable sectors: the drive could not recover what they held."],
    ],
    sourcesTitle: "What each kind of drive reports",
    sources: [
      ["Internal SSD (NVMe)", "Everything, without detailed analysis: temperature, health, hours, data written and warnings."],
      ["Internal drive (SATA)", "Without analysis: at best whether it predicts a failure, and sometimes its temperature. The detailed analysis adds hours and bad sectors."],
      ["USB drive", "Often nothing without analysis. The detailed analysis gets an answer from most enclosures, not all."],
    ],
  },
};

function State({ verdict, text }: { verdict: Verdict; text: string }) {
  return (
    <span className="health-verdict">
      <Dot tone={TONE[verdict]} />
      {text}
    </span>
  );
}

function Terms({ items }: { items: [string, string][] }) {
  return (
    <ul className="rows">
      {items.map(([term, text]) => (
        <li key={term} className="health-row">
          <strong>{term}</strong>
          <p className="muted">{text}</p>
        </li>
      ))}
    </ul>
  );
}

export default function DisksGuide({ onClose }: { onClose: () => void }) {
  const [lang, choose] = useLanguage();
  const g = GUIDE[lang];

  useEffect(() => {
    const escape = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [onClose]);

  return (
    // Un clic à côté ferme aussi : il n'y a rien à perdre.
    <div className="overlay" onClick={(e) => e.target === e.currentTarget && onClose()}>
      <div className="wizard guide" role="dialog" aria-modal="true" aria-labelledby="guide-title" lang={lang}>
        <header className="wizard-head">
          <h2 id="guide-title">{g.title}</h2>
          <button className="icon-btn" onClick={onClose} aria-label={g.close} autoFocus>
            <IconClose />
          </button>
        </header>

        <div className="wizard-body">
          <p className="muted guide-intro">{g.intro}</p>
          <LanguageSwitch lang={lang} choose={choose} label={g.language} />

          <Section title={g.statesTitle}>
            <ul className="rows">
              {g.states.map(([verdict, meaning, todo]) => (
                <li key={verdict} className="health-row">
                  <strong><State verdict={verdict} text={g.verdicts[verdict]} /></strong>
                  <p>{meaning}</p>
                  <p className="muted">{todo}</p>
                </li>
              ))}
            </ul>
          </Section>

          <Section title={g.measuresTitle}>
            <Terms items={g.measures} />
          </Section>

          <Section title={g.alertsTitle}>
            <p className="muted empty">{g.alertsIntro}</p>
            <ul className="rows">
              {g.alerts.map(([message, verdict, meaning]) => (
                <li key={message} className="health-row">
                  <div className="health-head">
                    <strong lang="fr">{message}</strong>
                    <State verdict={verdict} text={g.verdicts[verdict]} />
                  </div>
                  <p className="muted">{meaning}</p>
                </li>
              ))}
            </ul>
          </Section>

          <Section title={g.sourcesTitle}>
            <Terms items={g.sources} />
          </Section>
        </div>
      </div>
    </div>
  );
}
