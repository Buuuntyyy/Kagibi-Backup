// Aide intégrée : questions courantes, en langage simple, groupées par thème.
//
// Chaque réponse décrit le comportement réel de l'application : en cas de changement
// (délais d'alerte, durée de conservation, exclusions…), mettre ce texte à jour aussi.
// Dans une réponse, une ligne qui commence par « - » devient un élément de liste.

import { useMemo, useState } from "react";

type Item = { q: string; a: string[] };
type Section = { title: string; items: Item[] };

const SECTIONS: Section[] = [
  {
    title: "Pour commencer",
    items: [
      {
        q: "Sauvegarde sécurisée ou copie de fichiers : laquelle choisir ?",
        a: [
          "La sauvegarde sécurisée est le bon choix dans presque tous les cas :",
          "- elle garde les anciennes versions de tes fichiers : tu peux revenir en arrière après une erreur, une suppression ou un virus ;",
          "- elle est chiffrée par ton mot de passe : quelqu'un qui trouve le disque ne peut pas lire tes fichiers ;",
          "- elle prend peu de place : les données sont compressées, et un fichier inchangé n'est jamais enregistré deux fois.",
          "La copie de fichiers reproduit tes dossiers tels quels, lisibles sur n'importe quel ordinateur sans l'application. Pratique pour emporter des photos ou les donner à quelqu'un, mais sans anciennes versions (sauf si tu actives l'option) : un fichier abîmé remplace le bon dans la copie.",
        ],
      },
      {
        q: "Où enregistrer mes sauvegardes ?",
        a: [
          "Sur un autre support que l'ordinateur : un disque dur externe, une clé USB de grande capacité, un disque réseau (NAS) ou un service en ligne (OneDrive, Google Drive, Dropbox, Nextcloud, iCloud Drive).",
          "Évite une autre partition du même disque : si le disque de l'ordinateur tombe en panne, la sauvegarde disparaît avec lui.",
          "Pour les fichiers précieux, l'idéal est d'en avoir deux sauvegardes à deux endroits différents, par exemple un disque à la maison et un dossier en ligne.",
        ],
      },
      {
        q: "Sauvegarder dans OneDrive, Google Drive, Dropbox…",
        a: [
          "Si le logiciel du service est installé sur l'ordinateur, son dossier synchronisé apparaît dans l'assistant, rubrique « En ligne ». La sauvegarde est écrite dans un dossier « Kagibi Backup » de ce dossier, puis le logiciel du service l'envoie en ligne. Aucun compte n'est à connecter dans Kagibi Backup.",
          "- Une sauvegarde sécurisée arrive chez le service déjà chiffrée : il ne peut pas lire tes fichiers. Une copie de fichiers, elle, y arrive en clair.",
          "- Laisse le logiciel du service ouvert et connecté : tant qu'il n'a pas fini l'envoi, la sauvegarde n'est que sur cet ordinateur.",
          "- La sauvegarde occupe aussi de la place sur le disque de l'ordinateur (sauf Google Drive en mode « diffusion », où compte la place du compte).",
          "- Pour une sauvegarde sécurisée, ne mets pas le dossier « Kagibi Backup » en « disponible en ligne seulement » : les sauvegardes suivantes seraient bien plus lentes.",
          "Un service n'apparaît pas ? Vérifie que son logiciel est installé et connecté à ton compte, puis clique sur « Actualiser ». Tu peux aussi choisir son dossier avec « Choisir un dossier précis… ».",
        ],
      },
      {
        q: "Comment créer ma première sauvegarde ?",
        a: [
          "Clique sur « Nouvelle sauvegarde » dans la barre de gauche, puis laisse-toi guider : le type, les dossiers, la destination, la fréquence et, pour une sauvegarde sécurisée, le mot de passe.",
          "Tu peux aussi partir de la « Vue d'ensemble » : clique sur « Ajouter » à côté d'un dossier, ou sur « Voir les sous-dossiers » pour n'en protéger qu'une partie avec « Sauvegarder » ou « Copier ».",
        ],
      },
    ],
  },
  {
    title: "Au quotidien",
    items: [
      {
        q: "Faut-il laisser l'application ouverte ?",
        a: [
          "Non. Les sauvegardes automatiques sont confiées au Planificateur de tâches de Windows : elles se lancent à l'heure prévue même si l'application est fermée, sans ouvrir de fenêtre.",
          "Il faut seulement que l'ordinateur soit allumé et ta session Windows ouverte. Si l'ordinateur était éteint à l'heure prévue, la sauvegarde se lance dès que tu ouvres ta session.",
        ],
      },
      {
        q: "Que veulent dire les états des dossiers ?",
        a: [
          "- Protégé : une sauvegarde sécurisée régulière couvre ce dossier ;",
          "- Copié, sans versions : une copie régulière le couvre, sans anciennes versions ;",
          "- Bientôt sauvegardé : le plan existe, sa première sauvegarde n'a pas encore eu lieu ;",
          "- En retard : la dernière sauvegarde réussie est trop ancienne, voir la « Vue d'ensemble » ;",
          "- Copie ponctuelle : copié une fois, à la demande, jamais mis à jour depuis ;",
          "- En partie : seuls certains sous-dossiers sont sauvegardés ;",
          "- Non sauvegardé : rien ne protège ce dossier.",
        ],
      },
      {
        q: "Quand suis-je prévenu d'un problème ?",
        a: [
          "Une notification Windows s'affiche, même application fermée, quand une sauvegarde automatique échoue ou n'a pas réussi depuis trop longtemps : plus de 2 jours pour une sauvegarde quotidienne, plus de 9 jours pour une hebdomadaire. Une journée d'ordinateur éteint ne déclenche donc pas d'alerte.",
          "Tant que le problème dure, la notification revient au plus une fois toutes les 20 heures. Les sauvegardes lancées seulement à la demande ne déclenchent jamais d'alerte.",
          "Tu peux couper ces notifications et en envoyer une d'essai dans « Réglages ».",
        ],
      },
      {
        q: "Mon disque était débranché au moment de la sauvegarde",
        a: [
          "La sauvegarde échoue et la « Vue d'ensemble » l'indique. Rien n'est écrit ailleurs : l'application ne crée jamais de dossier à la place d'un disque absent.",
          "Rebranche le disque puis clique sur « Sauvegarder » ou « Copier » à côté de la sauvegarde, ou attends la prochaine prévue.",
        ],
      },
      {
        q: "« La planification a disparu du système » : que faire ?",
        a: [
          "La tâche qui lance cette sauvegarde automatiquement a été retirée du Planificateur de tâches de Windows, à la main ou par un antivirus. La sauvegarde ne se lance plus toute seule, mais rien n'est perdu.",
          "Clique sur « Réactiver » à côté de la sauvegarde : la tâche est recréée avec la même fréquence.",
        ],
      },
    ],
  },
  {
    title: "Récupérer mes fichiers",
    items: [
      {
        q: "Comment retrouver un fichier perdu ou une ancienne version ?",
        a: [
          "Ouvre « Récupérer » (ou la sauvegarde elle-même, qui montre sa frise des versions). Choisis la date d'avant le problème, le dossier où copier les fichiers (Téléchargements est proposé), puis « Récupérer cette version ».",
          "Les fichiers de cette version sont copiés dans un nouveau dossier, à l'endroit que tu indiques, lisibles dans l'Explorateur. Tu y prends ce dont tu as besoin. Tes fichiers actuels et la sauvegarde ne sont pas modifiés.",
        ],
      },
      {
        q: "Combien de temps les anciennes versions sont-elles gardées ?",
        a: [
          "Un an avec le réglage par défaut, de moins en moins serrées avec le temps :",
          "- les 10 dernières versions, quelles que soient leurs dates ;",
          "- une par jour sur la dernière semaine ;",
          "- une par semaine sur le dernier mois ;",
          "- une par mois sur la dernière année.",
          "Les versions plus anciennes sont effacées automatiquement pour libérer de la place.",
          "Tu peux changer cela pour chaque sauvegarde, à sa création ou en la modifiant : à la question « Jusqu'où veux-tu pouvoir revenir en arrière ? », choisis 1 mois, 6 mois, 1 an (conseillé), 3 ans ou 10 ans. La frise en dessous montre ce que tu pourras retrouver. Plus tu remontes loin, plus la sauvegarde prend de place. Si tu choisis plus court qu'avant, les versions en trop sont effacées pour de bon à la sauvegarde suivante.",
        ],
      },
      {
        q: "Et avec une copie de fichiers ?",
        a: [
          "Les fichiers sont directement dans le dossier de destination : ouvre-le avec l'Explorateur (« Ouvrir » sur la page de la copie ou dans « Récupérer »), aucun logiciel ni mot de passe n'est nécessaire.",
          "Un fichier supprimé de ton ordinateur n'est pas effacé de la copie tout de suite : il est mis de côté pendant 30 jours dans le dossier « _copie-simple\\supprimés ».",
          "Un fichier modifié, lui, est remplacé, sauf si tu as coché « Garder les anciennes versions des fichiers modifiés » (à la création ou en modifiant la copie). L'ancien contenu est alors rangé par date dans « _copie-simple\\versions » (« Ouvrir » à côté d'« Anciennes versions » sur la page de la copie), pendant la durée choisie : 30 jours, 90 jours, 1 an ou sans limite. Désactiver l'option n'efface pas les versions déjà gardées.",
        ],
      },
      {
        q: "Mon ordinateur est en panne ou j'en ai changé",
        a: [
          "Installe Kagibi Backup sur le nouvel ordinateur, branche le disque de sauvegarde, puis ouvre « Récupérer » (sur un ordinateur sans sauvegarde, l'ouverture d'un disque est proposée d'emblée, sinon clique sur « Ouvrir un autre disque… »). Indique le dossier de la sauvegarde et son mot de passe : toutes les versions s'affichent, quel que soit l'ordinateur qui les a faites.",
        ],
      },
    ],
  },
  {
    title: "Mot de passe et sécurité",
    items: [
      {
        q: "J'ai oublié le mot de passe de ma sauvegarde",
        a: [
          "Il est impossible de le retrouver ou de le contourner, pour personne : c'est ce qui rend la sauvegarde illisible pour un voleur. Note-le en lieu sûr (gestionnaire de mots de passe, papier rangé chez toi).",
          "Sur l'ordinateur qui fait la sauvegarde, il est gardé dans le Gestionnaire d'identifiants de Windows pour que les sauvegardes automatiques fonctionnent sans toi. Tant que cet ordinateur marche, sauvegardes et récupérations continuent. Il ne te sera demandé que pour ouvrir la sauvegarde depuis un autre ordinateur.",
        ],
      },
      {
        q: "Suis-je protégé contre les virus et les rançongiciels ?",
        a: [
          "Avec une sauvegarde sécurisée, oui en grande partie : si tes fichiers sont abîmés ou chiffrés par un virus, les versions d'avant restent récupérables.",
          "Un virus peut cependant s'attaquer à tout disque branché à l'ordinateur. Pour une protection sérieuse, débranche le disque de sauvegarde entre deux sauvegardes, ou garde une deuxième sauvegarde ailleurs.",
          "Une copie de fichiers ne protège pas : un fichier chiffré par un virus remplace le bon dans la copie à la copie suivante.",
        ],
      },
    ],
  },
  {
    title: "Ce qui n'est pas sauvegardé",
    items: [
      {
        q: "Certains dossiers sont-ils laissés de côté ?",
        a: [
          "Oui, ceux que les logiciels de programmation recréent tout seuls : node_modules, __pycache__, .venv, .next et quelques autres, ainsi que tout dossier marqué comme cache (fichier CACHEDIR.TAG). Ils peuvent contenir des centaines de milliers de fichiers sans valeur à restaurer.",
          "Les fichiers de tes projets, eux, sont bien sauvegardés.",
        ],
      },
      {
        q: "Des fichiers ont été ignorés par une copie",
        a: [
          "La copie de fichiers ne fait pas échouer tout le plan pour quelques fichiers :",
          "- un fichier ouvert dans un autre programme est réessayé à la copie suivante ;",
          "- un fichier OneDrive « disponible en ligne seulement » n'est jamais téléchargé pour être copié ;",
          "- les raccourcis et liens ne sont pas suivis.",
          "Quand tu lances la copie toi-même, le message affiché à la fin indique combien de fichiers ont été ignorés.",
        ],
      },
    ],
  },
  {
    title: "Gérer mes sauvegardes",
    items: [
      {
        q: "Comment modifier une sauvegarde (heure, destination, dossiers) ?",
        a: [
          "Clique sur la sauvegarde dans la barre de gauche, puis sur « Modifier » à côté de ce que tu veux changer, et sur « Enregistrer ». Le nom, les dossiers, la destination, la fréquence et les versions sont modifiables. Le type et le mot de passe ne le sont pas : pour cela, crée une nouvelle sauvegarde.",
          "Changer de destination repart de zéro dans le nouveau dossier. L'ancien n'est ni déplacé ni effacé : les anciennes versions d'une sauvegarde sécurisée se retrouvent par « Récupérer », puis « Ouvrir un autre disque… ».",
          "Un dossier retiré n'est plus mis à jour, mais ce qui a déjà été enregistré reste sur la destination.",
        ],
      },
      {
        q: "Supprimer une sauvegarde efface-t-il mes fichiers ?",
        a: [
          "Non. Ce qui a déjà été enregistré sur la destination reste en place : supprime le dossier toi-même si tu veux libérer la place.",
          "Mais pour une sauvegarde sécurisée, l'application oublie aussi son mot de passe. Pour récupérer ces fichiers plus tard (« Récupérer », puis « Ouvrir un autre disque… »), il faudra le taper : vérifie que tu l'as bien noté avant de supprimer.",
        ],
      },
      {
        q: "Que se passe-t-il si je désinstalle l'application ?",
        a: [
          "Les sauvegardes automatiques sont retirées du Planificateur de tâches. Les sauvegardes et copies déjà faites sur tes disques ne sont jamais touchées : tu pourras les récupérer après avoir réinstallé l'application.",
        ],
      },
      {
        q: "Comment mettre l'application à jour ?",
        a: [
          "L'application cherche toute seule les nouvelles versions. Quand il y en a une, un bandeau l'annonce en haut de la fenêtre, et une notification Windows te prévient même si tu ne l'ouvres pas (une seule fois par version).",
          "Clique sur « Installer la mise à jour » : l'application se ferme, s'installe, puis se rouvre toute seule. Windows peut demander ton autorisation. Tes sauvegardes, leurs réglages et leur planification sont conservés.",
          "La mise à jour attend qu'aucune sauvegarde ne soit en cours. Tu peux aussi vérifier toi-même dans « Réglages », « Rechercher une mise à jour ».",
        ],
      },
    ],
  },
];

/** Minuscules sans accents, pour une recherche qui pardonne les fautes de frappe courantes. */
function normalize(s: string): string {
  return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

function Answer({ lines }: { lines: string[] }) {
  // Regroupe les lignes « - » consécutives en une seule liste.
  const blocks: (string | string[])[] = [];
  for (const line of lines) {
    if (line.startsWith("- ")) {
      const last = blocks[blocks.length - 1];
      if (Array.isArray(last)) last.push(line.slice(2));
      else blocks.push([line.slice(2)]);
    } else {
      blocks.push(line);
    }
  }
  return (
    <div className="faq-answer">
      {blocks.map((b, i) =>
        Array.isArray(b) ? (
          <ul key={i}>
            {b.map((li, j) => (
              <li key={j}>{li}</li>
            ))}
          </ul>
        ) : (
          <p key={i}>{b}</p>
        ),
      )}
    </div>
  );
}

export default function Help() {
  const [query, setQuery] = useState("");
  // Questions ouvertes à la main : retrouvées telles quelles quand la recherche est effacée.
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const words = normalize(query).split(/\s+/).filter(Boolean);

  const sections = useMemo(() => {
    if (words.length === 0) return SECTIONS;
    return SECTIONS.map((s) => ({
      ...s,
      items: s.items.filter((it) => {
        const text = normalize([it.q, ...it.a].join(" "));
        return words.every((w) => text.includes(w));
      }),
    })).filter((s) => s.items.length > 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query]);

  const searching = words.length > 0;

  return (
    <>
      <div className="help-search">
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.currentTarget.value)}
          placeholder="Rechercher dans l'aide (mot de passe, disque, alerte…)"
          aria-label="Rechercher dans l'aide"
        />
      </div>

      {sections.length === 0 && (
        <p className="muted">Aucune réponse ne contient « {query.trim()} ». Essaie un autre mot.</p>
      )}

      {sections.map((s) => (
        <section className="panel help-section" key={s.title}>
          <h3>{s.title}</h3>
          {s.items.map((it) => (
            // Ouvertes d'office pendant une recherche : on voit tout de suite la réponse.
            <details
              className="faq"
              key={it.q}
              open={searching || opened.has(it.q)}
              onToggle={(e) => {
                if (searching) return;
                const isOpen = e.currentTarget.open;
                setOpened((prev) => {
                  if (prev.has(it.q) === isOpen) return prev;
                  const next = new Set(prev);
                  if (isOpen) next.add(it.q);
                  else next.delete(it.q);
                  return next;
                });
              }}
            >
              <summary>{it.q}</summary>
              <Answer lines={it.a} />
            </details>
          ))}
        </section>
      ))}
    </>
  );
}
