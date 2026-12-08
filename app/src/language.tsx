// Langue des pages d'explication (aide, état des disques). Le reste de l'application est en
// français ; le choix est le même d'une page à l'autre.

import { useState } from "react";

export type Lang = "fr" | "en";

const LANG_KEY = "help-language";

/** La langue choisie la dernière fois, sinon celle de Windows (français par défaut). */
function initialLang(): Lang {
  try {
    const saved = localStorage.getItem(LANG_KEY);
    if (saved === "fr" || saved === "en") return saved;
  } catch {
    // Stockage indisponible : la langue du système.
  }
  return navigator.language && !navigator.language.toLowerCase().startsWith("fr") ? "en" : "fr";
}

export function useLanguage(): [Lang, (next: Lang) => void] {
  const [lang, setLang] = useState<Lang>(initialLang);
  function choose(next: Lang) {
    setLang(next);
    try {
      localStorage.setItem(LANG_KEY, next);
    } catch {
      // Choix valable pour cette ouverture seulement.
    }
  }
  return [lang, choose];
}

export function LanguageSwitch({ lang, choose, label }: { lang: Lang; choose: (next: Lang) => void; label: string }) {
  return (
    <div className="segmented" role="group" aria-label={label}>
      {(["fr", "en"] as Lang[]).map((l) => (
        <button key={l} lang={l} aria-pressed={lang === l} onClick={() => choose(l)}>
          {l === "fr" ? "Français" : "English"}
        </button>
      ))}
    </div>
  );
}
