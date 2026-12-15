// Aide intégrée : questions courantes, en langage simple, groupées par thème, en français
// et en anglais (`HelpEnglish.ts`, mêmes questions dans le même ordre).
//
// Chaque réponse décrit le comportement réel de l'application : en cas de changement
// (délais d'alerte, durée de conservation, exclusions…), mettre ce texte à jour aussi,
// **dans les deux langues**.
// Dans une réponse, une ligne qui commence par « - » devient un élément de liste.

import { useMemo, useState } from "react";
import { ENGLISH } from "./HelpEnglish";
import { LanguageSwitch, useLanguage, type Lang } from "./language";

type Item = { q: string; a: string[] };
export type Section = { title: string; items: Item[] };
const WORDS = {
  fr: {
    title: "Aide",
    search: "Rechercher dans l'aide (mot de passe, disque, alerte…)",
    searchLabel: "Rechercher dans l'aide",
    none: (q: string) => `Aucune réponse ne contient « ${q} ». Essaie un autre mot.`,
    language: "Langue de l'aide",
    note: null,
  },
  en: {
    title: "Help",
    search: "Search the help (password, drive, alert…)",
    searchLabel: "Search the help",
    none: (q: string) => `No answer contains “${q}”. Try another word.`,
    language: "Help language",
    note: "The app's screens are in French for now. Button and screen names are quoted in French, followed by their meaning in English.",
  },
};

const FRENCH: Section[] = [
  {
    title: "Pour commencer",
    items: [
      {
        q: "Sauvegarde sécurisée ou copie de fichiers : laquelle choisir ?",
        a: [
          "La sauvegarde sécurisée est le bon choix dans presque tous les cas :",
          "- elle garde les anciennes versions de tes fichiers (sauf si tu désactives l'option) : tu peux revenir en arrière après une erreur, une suppression ou un virus ;",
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
        q: "Quel dossier est créé dans la destination ?",
        a: [
          "Chaque sauvegarde a son propre dossier, à son nom :",
          "- sur un disque : « Sauvegardes\\Nom » (sauvegarde sécurisée) ou « Copies\\Nom » (copie de fichiers) ;",
          "- dans un service en ligne : la même chose, à l'intérieur du dossier « Kagibi Backup » ;",
          "- avec « Choisir un dossier précis… » : un dossier au nom de la sauvegarde est créé dans celui que tu choisis. Si tu choisis le Bureau pour une sauvegarde « Photos », elle va dans « Bureau\\Photos ».",
          "Exception : si le dossier choisi contient déjà une sauvegarde, il est utilisé tel quel. Le dossier retenu est affiché sous la liste des destinations.",
          "Renommer une sauvegarde ne renomme pas son dossier.",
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
          "Clique sur « Créer une sauvegarde » en haut de la « Vue d'ensemble » (ou sur « Nouvelle sauvegarde » dans la barre de gauche), puis laisse-toi guider : le type, les dossiers, la destination, la fréquence et, pour une sauvegarde sécurisée, le mot de passe.",
          "À l'étape des dossiers, tes dossiers personnels sont proposés en un clic, puis les autres disques de l'ordinateur (disque interne, disque externe, clé USB, lecteur réseau) pour les sauvegarder entiers. « Autre dossier… » permet de choisir n'importe quel dossier, sur n'importe quel disque. Un disque choisi ne peut pas recevoir sa propre sauvegarde : il est grisé à l'étape de la destination.",
          "Si le dossier choisi contient déjà une sauvegarde protégée par un autre mot de passe, rien n'est créé : retape le mot de passe de cette sauvegarde, ou choisis un autre dossier.",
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
          "Il faut seulement que l'ordinateur soit allumé et ta session Windows ouverte. Si l'heure prévue a été manquée (ordinateur éteint ou en veille), Windows relance la sauvegarde de lui-même, mais pas toujours tout de suite.",
          "Pour rattraper sans attendre, ouvre l'application : tant qu'elle est ouverte, elle lance les sauvegardes en retard, l'une après l'autre. Tu peux ensuite la refermer, elles continuent. Après un échec, elle réessaie au bout d'une heure ; si le disque de destination n'est pas branché, elle attend qu'il le soit.",
          "Une sauvegarde par jour suffit : si elle a déjà réussi dans la journée, par rattrapage ou avec le bouton, celle de l'heure prévue n'est pas relancée.",
          "Pour que ce soit fait dès l'allumage, active « Lancer au démarrage de Windows » dans « Réglages » : l'application s'ouvre réduite dans la barre des tâches. Laisse-la réduite, car une sortie de veille ne la relance pas.",
        ],
      },
      {
        q: "Où en est ma sauvegarde en cours ?",
        a: [
          "Pendant qu'une sauvegarde ou une copie tourne, même lancée automatiquement, l'application affiche le nombre de fichiers et la taille déjà traités sur le total compté au départ, et le temps écoulé. Les fichiers inchangés comptent : ils sont vérifiés.",
          "Le temps restant n'est pas affiché : le même travail peut prendre dix fois plus de temps d'une fois sur l'autre (antivirus sur les fichiers nouveaux, disque, réseau), une estimation serait trompeuse.",
          "Pendant la copie d'un très gros fichier, le compteur n'avance qu'une fois ce fichier terminé.",
          "Compter les fichiers peut allonger les sauvegardes et les copies, surtout avec beaucoup de fichiers sur un disque lent ou un réseau. Tu peux désactiver le compteur dans « Réglages » : seul le temps écoulé s'affiche alors.",
        ],
      },
      {
        q: "Que veulent dire les états des dossiers ?",
        a: [
          "- Protégé : une sauvegarde sécurisée régulière couvre ce dossier ;",
          "- Copié : une copie de fichiers régulière le couvre (en clair, sans mot de passe) ;",
          "- Bientôt sauvegardé : le plan existe, sa première sauvegarde n'a pas encore eu lieu ;",
          "- En retard : la dernière sauvegarde réussie est trop ancienne, voir la « Vue d'ensemble » ;",
          "- Copie ponctuelle : copié une fois, à la demande, jamais mis à jour depuis ;",
          "- En partie : seuls certains sous-dossiers sont sauvegardés ;",
          "- Non sauvegardé : rien ne protège ce dossier.",
          "La « Vue d'ensemble », colonne « Autres disques », liste aussi les autres disques de l'ordinateur (disque interne, disque externe, clé USB, lecteur réseau), avec la même indication. Un disque qui reçoit déjà tes sauvegardes est signalé (« Reçoit … », « Destination ») et n'est pas proposé à la sauvegarde. Dans « Mes dossiers », chaque disque se déplie pour ne choisir qu'une partie de ses dossiers.",
        ],
      },
      {
        q: "Quand suis-je prévenu d'un problème ?",
        a: [
          "Une notification Windows s'affiche, même application fermée, quand une sauvegarde automatique échoue ou n'a pas réussi depuis trop longtemps : plus de 2 jours pour une sauvegarde quotidienne, plus de 9 jours pour une hebdomadaire. Une journée d'ordinateur éteint ne déclenche donc pas d'alerte.",
          "Tant que le problème dure, la notification revient au plus une fois toutes les 20 heures. Les sauvegardes lancées seulement à la demande ne déclenchent jamais d'alerte.",
          "Tu es aussi prévenu quand la vérification d'une sauvegarde y trouve un problème (voir « Mes sauvegardes sont-elles vérifiées ? »).",
          "Tu peux couper ces notifications et en envoyer une d'essai dans « Réglages ».",
        ],
      },
      {
        q: "Mes sauvegardes sont-elles vérifiées ?",
        a: [
          "Oui. Une sauvegarde peut être présente mais abîmée : disque qui s'use, fichier tronqué. Pour le savoir avant d'en avoir besoin, l'application vérifie chaque sauvegarde automatique au plus une fois par jour, à la fin d'une sauvegarde planifiée réussie.",
          "Pour une sauvegarde sécurisée, elle contrôle que tout ce que les versions annoncent est bien présent, puis relit en entier 20 % des fichiers, pris au hasard, et les compare à leur empreinte. Le choix change à chaque passage : après 5 passages, les deux tiers environ du contenu ont été relus, et près de 90 % après 10. Pour une copie de fichiers, elle compare la copie aux fichiers d'origine et relit en entier 20 % des fichiers, à tour de rôle : tous les fichiers sont relus en 5 passages.",
          "Rien n'est écrit sur ton disque ni modifié dans la sauvegarde. Le résultat est sur la page de la sauvegarde, dans « Vérification », où tu peux aussi la lancer à la demande, ou couper la vérification automatique. Elle peut durer longtemps sur une grosse sauvegarde ; tu peux continuer à utiliser l'ordinateur.",
          "Si un problème est trouvé, une notification s'affiche et la page de la sauvegarde liste les fichiers concernés. Rien n'est réparé automatiquement. Pour une copie, lance une nouvelle copie : les fichiers concernés sont remplacés. Pour une sauvegarde sécurisée, les données abîmées ne peuvent pas être réparées : fais aussi une sauvegarde sur un autre disque, et regarde l'état du disque dans « Mes disques ».",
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
        q: "Mon ordinateur s'est mis en veille pendant une sauvegarde",
        a: [
          "Tant qu'une sauvegarde tourne, l'application demande à Windows de ne pas s'endormir tout seul. Cela ne suffit pas toujours : fermer le capot, appuyer sur le bouton marche/arrêt ou une batterie trop faible endorment quand même l'ordinateur, et sur batterie Windows peut passer outre.",
          "Mis en veille, un passage reprend là où il en était au réveil, parfois des jours plus tard : jusque-là, les passages suivants de cette sauvegarde ne se lancent pas. Éteint ou redémarré, il est interrompu : la sauvegarde est alors signalée en échec, avec la date du passage, et tu peux la relancer.",
          "Sur un portable, mieux vaut le brancher à l'heure prévue, ou choisir une heure à laquelle tu t'en sers.",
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
    title: "Mes disques",
    items: [
      {
        q: "Que dit la page « Mes disques » ?",
        a: [
          "Elle montre ce que chaque disque branché dit de son état : « Bon », « À surveiller », « À remplacer » ou « État non disponible ». Un SSD interne récent donne aussi sa température, sa santé et ses heures de fonctionnement.",
          "Beaucoup de disques externes ne communiquent rien à Windows. La page affiche alors « État non disponible ».",
          "Si un disque annonce une panne, tu reçois une notification.",
          "« Comprendre ces informations », en haut de la page, explique chaque état, chaque mesure et chaque alerte.",
        ],
      },
      {
        q: "À quoi sert l'« Analyse détaillée » ?",
        a: [
          "Le bouton « Analyser les disques » interroge chaque disque de plus près, y compris la plupart des disques externes, et signale par exemple les secteurs défectueux.",
          "Windows te demande une autorisation à chaque fois, car cette lecture est réservée aux administrateurs. L'analyse se lance uniquement à ta demande.",
          "Certains boîtiers externes ne répondent pas, même à cette analyse.",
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
          "Clique sur « Récupérer des fichiers » en haut de la « Vue d'ensemble » (ou ouvre la sauvegarde elle-même, qui montre sa frise des versions). Choisis la date d'avant le problème, le dossier où copier les fichiers (Téléchargements est proposé), puis « Récupérer tous les fichiers ». La page avance étape par étape avec « Continuer » ; « Modifier » revient sur un choix.",
          "Pour ne reprendre qu'un fichier ou quelques dossiers, choisis « Seulement certains fichiers » : ouvre les dossiers de cette version, coche ce que tu veux (un dossier coché est pris en entier), puis valide.",
          "Tu ne sais plus où il était ? Dans la même fenêtre, tape une partie de son nom et appuie sur Entrée, sans te soucier des accents ni des majuscules. La recherche porte sur la version de la date choisie : un fichier supprimé se retrouve dans une version plus ancienne.",
          "Ce que tu récupères est copié dans un nouveau dossier, à l'endroit que tu indiques, lisible dans l'Explorateur. Les fichiers choisis y gardent leurs dossiers. Tes fichiers actuels et la sauvegarde ne sont pas modifiés.",
          "Pour une de tes sauvegardes (tous les fichiers ou seulement certains), tu peux aussi demander « À leur emplacement d'origine ». Ce qui manquait revient à sa place et un fichier identique n'est pas touché. Si un fichier a changé depuis, il est gardé et l'ancienne version est posée à côté, avec sa date dans le nom. En cochant « Remplacer les fichiers modifiés », l'ancienne version prend sa place et la version actuelle va dans la Corbeille. Sur un disque amovible ou réseau, qui n'a pas de Corbeille, les deux versions sont gardées.",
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
        q: "Puis-je ne garder aucune ancienne version ?",
        a: [
          "Oui : à la création ou en modifiant la sauvegarde, décoche « Garder les anciennes versions ». Seule la dernière sauvegarde est alors gardée, et la sauvegarde reste chiffrée par ton mot de passe.",
          "Attention : un fichier supprimé, abîmé ou chiffré par un virus ne se retrouve plus dès la sauvegarde suivante. Si tu décoches la case sur une sauvegarde existante, les versions déjà enregistrées sont effacées pour de bon à la prochaine sauvegarde ; la place se libère plus tard, pas immédiatement.",
        ],
      },
      {
        q: "Et avec une copie de fichiers ?",
        a: [
          "Les fichiers sont directement dans le dossier de destination : ouvre-le avec l'Explorateur (« Ouvrir » sur la page de la copie ou dans « Récupérer »), aucun logiciel ni mot de passe n'est nécessaire.",
          "Sans anciennes versions, un fichier modifié est remplacé. Un fichier supprimé de ton ordinateur n'est pas effacé de la copie tout de suite : il est mis de côté pendant 30 jours dans le dossier « _copie-simple\\supprimés ».",
          "Avec les anciennes versions, voir la question suivante.",
        ],
      },
      {
        q: "Les versions d'une copie de fichiers",
        a: [
          "Coche « Garder les anciennes versions », à la création ou en modifiant la copie. La destination contient alors un dossier daté par version, et chaque dossier montre tous tes fichiers tels qu'ils étaient. La page de la copie les liste, avec « Ouvrir » à côté de chacun.",
          "- Une version n'est créée que si quelque chose a changé depuis la précédente.",
          "- Tu choisis sur quelle durée pouvoir revenir en arrière : 30 jours, 90 jours, 1 an ou sans limite. Une version est effacée quand elle a été remplacée depuis plus longtemps ; la dernière reste toujours.",
          "- Si un dossier est introuvable ou un fichier ouvert au moment de la copie, la version reprend ce qu'avait la précédente.",
          "- En activant l'option sur une copie existante, ce qu'elle contient est rangé dans une première version, « Avant les versions ».",
          "- En la désactivant, les versions déjà faites restent en place et ne sont plus effacées ; la copie reprend à part, dans un dossier au nom de chaque dossier copié.",
        ],
      },
      {
        q: "Version légère ou copie complète ?",
        a: [
          "- Version légère : un fichier qui n'a pas changé n'est enregistré qu'une fois, même s'il apparaît dans toutes les versions. Cela prend peu de place. Les fichiers sont en lecture seule : si tu en modifiais un directement dans une version, toutes celles qui le partagent changeraient.",
          "- Copie complète : chaque version recopie tout. Les versions sont indépendantes, mais dix versions de 50 Go prennent 500 Go.",
          "Dans les deux cas, tu peux copier un dossier de version sur un autre disque ou un autre ordinateur : tu y obtiens tous ses fichiers, complets. Après une version légère, ils restent en lecture seule (propriétés du dossier, case « Lecture seule » à décocher). Copier plusieurs versions à la fois ailleurs recopie chaque fichier autant de fois.",
          "La version légère demande un disque qui sait partager les fichiers (NTFS, le format habituel sous Windows). Sur un disque ou une clé en FAT ou exFAT, et sur certains NAS, tout est recopié : le résultat de la copie le signale. Dans un dossier synchronisé, le service envoie probablement chaque version en entier.",
        ],
      },
      {
        q: "Mon ordinateur est en panne ou j'en ai changé",
        a: [
          "Installe Kagibi Backup sur le nouvel ordinateur, branche le disque de sauvegarde, puis ouvre « Récupérer » (sur un ordinateur sans sauvegarde, l'ouverture d'un disque est proposée d'emblée, sinon choisis « Un autre disque de sauvegarde » à la première étape). Indique le dossier de la sauvegarde et son mot de passe : toutes les versions s'affichent, quel que soit l'ordinateur qui les a faites.",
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
          "Avec une sauvegarde sécurisée qui garde les anciennes versions, oui en grande partie : si tes fichiers sont abîmés ou chiffrés par un virus, les versions d'avant restent récupérables.",
          "Un virus peut cependant s'attaquer à tout disque branché à l'ordinateur. Pour une protection sérieuse, débranche le disque de sauvegarde entre deux sauvegardes, ou garde une deuxième sauvegarde ailleurs.",
          "Une copie de fichiers sans anciennes versions ne protège pas : un fichier chiffré par un virus remplace le bon à la copie suivante. Avec les anciennes versions, le bon fichier reste dans les versions d'avant, mais ce sont des fichiers ordinaires qu'un virus peut atteindre sur un disque branché.",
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
          "En sauvegardant un disque entier, les éléments de Windows à sa racine sont aussi laissés de côté : la corbeille, « System Volume Information » et les fichiers d'échange et de veille (pagefile.sys, hiberfil.sys…).",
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
          "Changer de destination repart de zéro dans le nouveau dossier. L'ancien n'est ni déplacé ni effacé : les anciennes versions d'une sauvegarde sécurisée se retrouvent par « Récupérer », puis « Un autre disque de sauvegarde ».",
          "Un dossier retiré n'est plus mis à jour, mais ce qui a déjà été enregistré reste sur la destination.",
        ],
      },
      {
        q: "Exporter une sauvegarde (l'emporter ou en garder un double)",
        a: [
          "Clique sur « Exporter une sauvegarde » en haut de la « Vue d'ensemble » (ou sur « Exporter cette sauvegarde » sur sa page), choisis la sauvegarde puis l'endroit : un autre disque, une clé USB ou un dossier. Un nouveau dossier à son nom y est créé ; rien n'est remplacé.",
          "- Une sauvegarde sécurisée est copiée entière, toujours chiffrée, avec toutes ses anciennes versions. Sur un autre ordinateur, installe Kagibi Backup, puis « Récupérer », « Un autre disque de sauvegarde », avec le même mot de passe.",
          "- Une copie de fichiers est copiée telle qu'elle est aujourd'hui (sa dernière version s'il y en a), en fichiers ordinaires lisibles partout, sans les anciennes versions.",
          "L'export est un double à un moment donné : il n'est pas mis à jour tout seul. Exporte de nouveau pour le rafraîchir. Pendant l'export, la sauvegarde ne se lance pas ; ne débranche pas le disque.",
        ],
      },
      {
        q: "Supprimer une sauvegarde efface-t-il mes fichiers ?",
        a: [
          "Non. Ce qui a déjà été enregistré sur la destination reste en place : supprime le dossier toi-même si tu veux libérer la place.",
          "Mais pour une sauvegarde sécurisée, l'application oublie aussi son mot de passe. Pour récupérer ces fichiers plus tard (« Récupérer », puis « Un autre disque de sauvegarde »), il faudra le taper : vérifie que tu l'as bien noté avant de supprimer.",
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
  const [lang, setLang] = useLanguage();
  const [query, setQuery] = useState("");
  // Questions ouvertes à la main : retrouvées telles quelles quand la recherche est effacée.
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const words = normalize(query).split(/\s+/).filter(Boolean);

  const all = lang === "fr" ? FRENCH : ENGLISH;
  const t = WORDS[lang];

  const sections = useMemo(() => {
    if (words.length === 0) return all;
    return all.map((s) => ({
      ...s,
      items: s.items.filter((it) => {
        const text = normalize([it.q, ...it.a].join(" "));
        return words.every((w) => text.includes(w));
      }),
    })).filter((s) => s.items.length > 0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query, lang]);

  function choose(next: Lang) {
    setLang(next);
    setOpened(new Set());
  }

  const searching = words.length > 0;

  return (
    <div lang={lang}>
      <header className="page-head">
        <h1>{t.title}</h1>
        <LanguageSwitch lang={lang} choose={choose} label={t.language} />
      </header>
      {t.note && <p className="muted help-note">{t.note}</p>}
      <div className="help-search">
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.currentTarget.value)}
          placeholder={t.search}
          aria-label={t.searchLabel}
        />
      </div>

      {sections.length === 0 && <p className="muted">{t.none(query.trim())}</p>}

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
    </div>
  );
}
