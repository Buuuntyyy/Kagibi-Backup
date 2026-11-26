// Réglages : alertes, compteur d'avancement, version et mises à jour.

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SetNotice } from "./lib";
import { Section } from "./parts";

interface AppInfo {
  version: string;
  updatesEnabled: boolean;
}

export default function Settings({
  kopia,
  kopiaError,
  setNotice,
  onCheckUpdate,
}: {
  kopia: string | null;
  kopiaError: string | null;
  setNotice: SetNotice;
  onCheckUpdate: () => Promise<void>;
}) {
  const [notifications, setNotifications] = useState<boolean | null>(null);
  const [counter, setCounter] = useState<boolean | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [checking, setChecking] = useState(false);

  useEffect(() => {
    invoke<{ notifications: boolean; progress: boolean }>("settings_get")
      .then((s) => {
        setNotifications(s.notifications);
        setCounter(s.progress);
      })
      .catch(() => {
        setNotifications(true);
        setCounter(true);
      });
    invoke<AppInfo>("app_info").then(setInfo).catch(() => {});
  }, []);

  async function check() {
    setChecking(true);
    try {
      await onCheckUpdate();
    } finally {
      setChecking(false);
    }
  }

  async function toggle(enabled: boolean) {
    setNotifications(enabled);
    try {
      await invoke("settings_set_notifications", { enabled });
    } catch (e) {
      setNotifications(!enabled);
      setNotice({ kind: "error", text: String(e) });
    }
  }

  async function toggleCounter(enabled: boolean) {
    setCounter(enabled);
    try {
      await invoke("settings_set_progress", { enabled });
    } catch (e) {
      setCounter(!enabled);
      setNotice({ kind: "error", text: String(e) });
    }
  }

  async function test() {
    try {
      await invoke("notification_test");
      setNotice({
        kind: "ok",
        text: "Notification d'essai envoyée. Si tu ne la vois pas, vérifie les notifications de Windows (mode « Ne pas déranger »).",
      });
    } catch (e) {
      setNotice({ kind: "error", text: String(e) });
    }
  }

  return (
    <div className="narrow">
      <header className="page-head">
        <h1>Réglages</h1>
      </header>
      <Section title="Alertes">
        <ul className="rows">
          {notifications !== null && (
            <li>
              <label className="switch-row">
                <span>
                  Me prévenir si une sauvegarde échoue ou n'a plus lieu
                  <span className="muted">Une notification Windows, même quand l'application est fermée.</span>
                </span>
                <input type="checkbox" className="switch" checked={notifications} onChange={(e) => toggle(e.currentTarget.checked)} />
              </label>
            </li>
          )}
          <li className="open-row">
            <span>
              Notification d'essai
              <span className="muted">Pour vérifier qu'elles t'arrivent bien.</span>
            </span>
            <button className="link strong" onClick={test}>Envoyer</button>
          </li>
        </ul>
      </Section>
      <Section title="Pendant une sauvegarde ou une copie">
        <ul className="rows">
          {counter !== null && (
            <li>
              <label className="switch-row">
                <span>
                  Afficher le compteur d'avancement
                  <span className="muted">
                    Fichiers et taille déjà traités. Ce compteur peut allonger les sauvegardes et les copies, surtout
                    avec beaucoup de fichiers sur un disque lent ou un réseau. Désactivé, seul le temps écoulé
                    s'affiche. S'applique à partir du prochain passage.
                  </span>
                </span>
                <input type="checkbox" className="switch" checked={counter} onChange={(e) => toggleCounter(e.currentTarget.checked)} />
              </label>
            </li>
          )}
        </ul>
      </Section>
      <Section title="À propos">
        <ul className="rows">
          {info && (
            <li className="open-row">
              <span>
                Kagibi Backup, version {info.version}
                {!info.updatesEnabled && <span className="muted">Mises à jour automatiques non activées dans cette version.</span>}
              </span>
              {info.updatesEnabled && (
                <button className="link strong" disabled={checking} onClick={check}>
                  {checking ? "Recherche…" : "Rechercher une mise à jour"}
                </button>
              )}
            </li>
          )}
          <li className="open-row">
            <span>
              Moteur de sauvegarde (Kopia)
              <span className={kopiaError ? "text-bad" : "muted"}>{kopiaError ?? kopia ?? "…"}</span>
            </span>
          </li>
        </ul>
      </Section>
    </div>
  );
}
