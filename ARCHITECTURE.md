# Kagibi Backup — Architecture & roadmap

*English: [ARCHITECTURE.en.md](ARCHITECTURE.en.md). Version de référence : toute modification se reporte dans les deux.*

Objectif : un logiciel de sauvegarde **simple, fluide, hors ligne ou en ligne**, pour Windows et macOS,
destiné d'abord à un cercle restreint de particuliers.

## Décisions prises

| Sujet | Choix | Raison |
|---|---|---|
| Moteur de sauvegarde | **Kopia** (binaire embarqué, licence Apache 2.0) | Déduplication, compression, chiffrement, snapshots, restauration déjà éprouvés. On ne réécrit pas ce qui peut faire perdre des données. |
| Application | **Tauri 2** (cœur Rust + interface React/TypeScript) | Installeur léger, faible RAM, accès natif à l'OS, un seul code pour Windows et Mac. |
| Sauvegarde en ligne | **Compte de l'utilisateur** (B2, S3, SFTP, puis Drive/OneDrive/Dropbox via rclone) | Pas de serveur ni de facturation à gérer en v1. Données chiffrées côté client. |
| « Clone du disque » v1 | **Miroir fichier par fichier** | Lisible sans le logiciel, portable. Le clone bootable est repoussé (voir « Plus tard »). |

## Les trois modes

1. **Sélection manuelle** : l'utilisateur coche ses dossiers. Moteur : Kopia.
2. **Sélection intelligente** : l'application analyse le disque et propose ce qui vaut la peine d'être sauvegardé. Moteur : Kopia.
3. **Miroir du disque** : copie complète des fichiers utilisateur vers un autre disque. Moteur : module Rust dédié, **pas** Kopia (le résultat doit rester lisible sans l'application).

## Découpage

```
backup_project/
├─ app/                     Application Tauri
│  ├─ src/                  Interface (React + TypeScript)
│  └─ src-tauri/
│     ├─ src/
│     │  ├─ engine/         Pilotage de Kopia (processus externe, sortie --json)
│     │  ├─ smart/          Sélection intelligente (analyse + règles)
│     │  ├─ mirror/         Miroir de disque
│     │  ├─ destinations/   Disque local, NAS, cloud
│     │  ├─ scheduler/      Planification
│     │  ├─ secrets/        Mots de passe via trousseau de l'OS
│     │  └─ health/         Vérifications et alertes
│     └─ binaries/          Kopia par plateforme (sidecar)
└─ ARCHITECTURE.md
```

### Sauvegarde protégée et fichiers lisibles (décision)
Une sauvegarde Kopia n'est **pas** lisible dans l'Explorateur (blocs dédupliqués, compressés, chiffrés) : sur un autre PC, il faut l'application ou Kopia (gratuit, open source). Pas de mode « sans mot de passe » : Kopia refuse un mot de passe vide et un dépôt non chiffré (vérifié sur 0.23.1), et une clé commune à tous donnerait une fausse impression de protection. À la place, deux familles :
- **Sauvegarde protégée** (Kopia) : versions, mot de passe obligatoire.
- **Fichiers ordinaires** :
  - **Exporter une version** (fait) : extrait une version de la sauvegarde protégée dans un *nouveau* sous-dossier (jamais écrasé, supprimé si l'export échoue), lisible sans logiciel ni mot de passe. Module `export.rs`.
  - **Copie simple planifiée** (fait, voir « mirror ») : copie de fichiers ordinaires, de l'état actuel ou, en option, un dossier daté par version. Sans versions, elle ne protège pas d'un fichier écrasé ou chiffré par un rançongiciel.
- **Onglet « Récupérer mes fichiers »** (fait) : deux sources, « un de mes plans » (mot de passe déjà dans le trousseau) ou « un disque de sauvegarde » (sur un nouveau PC : dossier + mot de passe, toutes les versions avec l'ordinateur d'origine). Aucun plan créé, mot de passe de disque gardé en mémoire le temps de l'écran seulement. Testé en simulant un autre ordinateur (nom d'hôte forcé), pas encore sur une vraie seconde machine. Premier essai : le parcours n'était qu'un petit lien en bas de page et n'a pas été trouvé, d'où l'onglet.
- **Historique « Mes exports »** (fait, `exports.json`) : chaque export réussi (depuis un plan ou un disque) est enregistré avec le dossier créé, la version d'origine, le nombre de fichiers et la taille réels. On peut ouvrir le dossier ou retirer la ligne ; jamais de suppression de fichiers. Un dossier déplacé est signalé.
- Pas encore : restaurer à l'emplacement d'origine, ou choisir des fichiers précis dans une version (aujourd'hui on exporte toute la version).

### Interface (fait)
Refonte du 25/11/2026 (maquettes comparées : « calme » retenue pour le style, « chronologie » pour la structure). L'interface précédente (bannière, compteurs, tuiles, pastilles) répétait les mêmes informations et annonçait « protégé » à côté de dossiers manquants. Principes : encre sur fond presque blanc, listes séparées par des filets plutôt que des cartes, couleur réservée à ce qui demande attention, **un seul bouton plein par écran**. Jetons dans `App.css`, thème sombre compris.
- **Barre latérale** (`App.tsx`) : Vue d'ensemble, Récupérer, la liste des sauvegardes avec leur état en mots, Nouvelle sauvegarde, puis Réglages et Aide.
- **Vue d'ensemble** (`Overview.tsx`) : une seule réponse en titre (problème > dossiers non protégés en continu > rien d'automatique > bientôt > protégé) avec le bouton correspondant ; juste dessous, **trois grandes actions** : « Créer une sauvegarde », « Récupérer des fichiers », « Exporter une sauvegarde » (demandées le 26/11/2026 pour une application « pratique » ; l'une sous l'autre dans une fenêtre étroite) ; les sauvegardes avec les 14 derniers jours ; les dossiers de l'ordinateur ; à droite, les **autres disques** (voir plus bas) et la place libre des autres destinations **physiques** seulement (un dossier synchronisé afficherait celle du disque local sous le nom du service, vu à l'essai). Les « dernières versions » d'une sauvegarde y figuraient : retirées le 27/11/2026, elles faisaient doublon avec « Mes sauvegardes » et la page de chaque sauvegarde.
- **Page d'une sauvegarde** (`JobPage.tsx`) : état et lancement, frise de 30 jours et liste des versions (copie : ses dossiers à ouvrir, ou ses versions datées, commande `copy_versions`), réglages avec « Modifier » à côté de chacun (ouvre l'assistant à l'étape voulue), suppression.
- **Récupérer** (`Recover.tsx`) : la date, puis la destination (Téléchargements proposé) ; « Ouvrir un autre disque… » ; exports déjà faits ; copies à ouvrir.
- Les versions affichées viennent de `job_snapshots` (`useSnapshots.ts`) : lues à l'ouverture puis seulement quand un plan a tourné ou changé, une lecture lançant Kopia. Disque absent : « Historique illisible », avec « Réessayer » sur la page de la sauvegarde.
- **Assistant de création en 5 étapes** (Type, Contenu, Destination, Fréquence, Confirmation) : dossiers personnels proposés en un clic (`suggested_folders`, suit la redirection OneDrive), puis les autres disques de l'ordinateur à sauvegarder entiers (pas celui du système ; un disque choisi est grisé comme destination, 27/11/2026), taille estimée (`sources_size`), **choix d'un disque** plutôt que d'un chemin (`drives.rs` : lettre, nom, espace libre ; externes d'abord, disque système signalé), dossier créé automatiquement (`<disque>\Sauvegardes\<nom>` ou `<disque>\Copies\<nom>`), refus d'une copie trop grosse pour le disque (simple avertissement pour une sauvegarde sécurisée, compressée), indicateur de robustesse du mot de passe et case « j'ai noté ce mot de passe » obligatoire, première exécution lancée tout de suite par défaut.
- **Mot de passe vérifié à la création** (`Kopia::open_for_plan`, aussi quand on change la destination) : la connexion Kopia gardée d'un plan précédent au même endroit est oubliée d'abord, sinon un autre mot de passe était accepté et le plan échouait à chaque passage (corrigé le 25/11/2026). Refus : rien n'est enregistré, l'assistant vide les champs et redemande le mot de passe (`OTHER_PASSWORD`).
- **Plans manuels** (`Schedule::Manual`, « Une seule fois, maintenant ») : pour une copie ou une sauvegarde ponctuelle. Aucune tâche planifiée, aucune surveillance, aucune alerte (l'utilisateur voit le résultat) ; le plan reste dans la liste pour être refait d'un clic ou supprimé.
- Vérifié dans un navigateur avec des données fictives (clair, sombre, fenêtre au minimum de 640 px).
- Vocabulaire : « Sauvegarde sécurisée » (Kopia) et « Copie de fichiers » (miroir) dans l'interface ; `protected`/`simple` dans le code.
- **Barre de titre** (`title_bar.rs`, 30/11/2026) : celle de Windows est gardée (déplacement, dispositions d'ancrage, accessibilité) mais prend les couleurs de l'application (fond `--bg`, texte, bordure, boutons clairs ou sombres) au lieu de la couleur d'accentuation de Windows, et suit le thème clair ou sombre. Windows 11 seulement ; Windows 10 garde sa barre. Une barre dessinée par l'application a été écartée : elle perd les dispositions d'ancrage et une partie de l'accessibilité.
- **Mise en page** : le contenu occupe toute la largeur de la fenêtre (plus de largeur maximale, qui laissait une bande vide à droite sur grand écran, signalé le 27/11/2026) ; seuls les textes longs gardent une largeur de lecture, et les pages de lecture ou de réglages (Aide, Réglages) une colonne de 760 px centrée. Marges plus larges à partir de 1600 px. Vérifié avec des données fictives de 680 à 2560 px de large.
- **Pas de défilement sur du vide** (30/11/2026) : aucune marge fixe en bas de page ni après le dernier élément ; la marge de 32 px n'est ajoutée que si le contenu dépasse déjà la fenêtre (classe `overflowing` posée par `App.tsx`). Avant, la page défilait de 83 px sur du blanc quand le contenu tenait presque.
- **Autres disques** (fait, `coverage::drives`, commande `drives_coverage`) : la colonne de droite de la vue d'ensemble, « Autres disques », liste les disques autres que celui du système (ni le lecteur virtuel de Google Drive, déjà proposé comme service en ligne), avec leur place libre (jauge) et leur état (même calcul que pour un dossier : « En partie » si un de leurs dossiers est sauvegardé). Un disque qui porte la destination d'une sauvegarde est signalé « Reçoit … » et n'est pas proposé. Dans « Mes dossiers », section « Autres disques », chaque disque se déplie comme un dossier. Une sauvegarde d'un disque entier s'appelle d'après son nom (« Données ») ou sa lettre (« Disque D »).
- **Dossiers de l'ordinateur** (fait, `coverage.rs` ; résumé dans la vue d'ensemble, détail « Mes dossiers » dans `Computer.tsx`) : ce qui est sauvegardé ou non, dossier par dossier, plutôt que plan par plan. Une liste, pas un arbre (jugé trop lourd) : les dossiers personnels, puis les autres dossiers déjà choisis dans un plan. Pour chacun, le meilleur niveau de protection : Protégé (sauvegarde sécurisée automatique qui fonctionne) > Copié > Bientôt (pas encore de réussite) > En retard > Copie ponctuelle > En partie (seuls des sous-dossiers ; la ligne se déplie pour les montrer) > Non sauvegardé. Un dossier source parent (tout le profil) couvre les dossiers personnels qu'il contient. Taille de chaque dossier calculée une à une en arrière-plan, gardée pour la session. Téléchargements est listé mais jamais signalé comme manquant (contenu en général re-téléchargeable).
  - **Arbre réel** (`browse.rs`, commande `folder_children`) : chaque ligne se déplie pour montrer ses vrais sous-dossiers, récursivement, chargés à la demande un niveau à la fois (tri sans casse, plafond de 500, dossiers cachés/système, liens et jonctions ignorés, dossier illisible conservé). Chaque sous-dossier a son état, hérité de tout plan qui sauvegarde un dossier parent (`coverage::entry_for`). Un dossier avec des fichiers directement à sa racine le signale : sauvegarder un sous-dossier ne les couvre pas.
  - **Boutons « Sauvegarder » (sécurisée, récurrente) et « Copier » sur chaque dossier non couvert.** Ils ouvrent l'assistant **raccourci** : type et dossier connus, départ à l'étape Destination, disque de la dernière sauvegarde présélectionné (s'il est branché et que ce n'est pas le disque système), fréquence par défaut sautée (tous les jours à 12:00 pour une sauvegarde, une seule fois pour une copie ; lien « Modifier » sur la confirmation). Reste à faire par l'utilisateur : confirmer le disque, puis le mot de passe (obligatoire) pour une sauvegarde sécurisée. Nom proposé « Bureau - Projets » pour un sous-dossier d'un dossier personnel. « Tout ajouter » (plusieurs dossiers) passe par l'assistant complet.
  - Limite connue : deux dossiers de même nom créés au même endroit (deux « Photos ») visent le même dossier de destination ; la création est refusée avec un message, il faut renommer à la confirmation.
- Limite : un dossier jamais sauvegardé hors des dossiers personnels (`C:\Projets`) n'apparaît pas ; ce sera le rôle de la sélection intelligente (« smart »).
- **Aide intégrée** (fait, `Help.tsx`, onglet « Aide », en bas de la barre latérale avec Réglages) : la documentation utilisateur, sous forme de questions dépliables groupées par thème (pour commencer, au quotidien, récupérer, mot de passe et sécurité, ce qui n'est pas sauvegardé, gérer ses sauvegardes), avec une recherche qui ignore accents et casse. **En français et en anglais** (`Help.tsx` et `HelpEnglish.ts`, mêmes questions dans le même ordre, choix de la langue sur la page d'aide, retenu sur cet ordinateur ; langue de Windows par défaut). L'aide anglaise cite les noms des boutons en français suivis de leur sens, l'interface n'étant qu'en français. Pas de documentation séparée : elle vit dans l'application, donc hors ligne et à la bonne version. **Les réponses citent des valeurs du code** : délais d'alerte (2 et 9 jours, `store.rs`), rappel toutes les 20 h (`alerts.rs`), conservation des versions par défaut (10 dernières, 7 jours, 4 semaines, 12 mois, `KeepRules::one_year`), corbeille de 30 jours (`mirror.rs`), exclusions (`exclusions.rs`). Toute modification de ces valeurs doit être reportée dans les deux fichiers d'aide.

### Mots de passe : un seul endroit
Le mot de passe d'un plan n'existe que dans le trousseau de l'OS, sous notre contrôle. Kopia, lui, enregistre par défaut le mot de passe dans le Gestionnaire d'identifiants (constaté lors de tests) : toutes les commandes `repository create|connect` passent donc `--no-persist-credentials`, et un test le garantit. Le mot de passe est fourni à Kopia à chaque appel par variable d'environnement.

### engine : piloter Kopia
- Kopia est lancé comme **processus enfant** avec `--json` et un `--config-file` propre à l'application (jamais la config Kopia de l'utilisateur).
- Un dépôt (repository) Kopia par destination.
- Opérations utilisées : `repository create/connect`, `snapshot create/list/verify`, `ls`, `restore`, `policy set` (exclusions, rétention).
- Plus tard, on peut passer à `kopia server` (API REST) si le pilotage par CLI devient limitant.

### smart : sélection intelligente
Principe : **proposer, jamais imposer**. L'utilisateur voit des catégories avec la taille estimée et décoche ce qu'il veut.

- **Inclus par défaut** : Documents, Bureau, Images, Vidéos personnelles, Musique, Téléchargements (optionnel), courriers locaux, profils de navigateur (favoris), notes, dossiers de projets.
- **Exclus d'office** : système, programmes installés, caches, fichiers temporaires, corbeille, `node_modules`, `.cache`, dossiers de build, fichiers de synchronisation cloud déjà sauvegardés ailleurs.
- **Signaux** : emplacement connu, type de fichier créé par l'utilisateur, date de modification récente, non reproductible (un document ne se retélécharge pas, un exécutable oui).
- Analyse en parallèle (liste de fichiers sans lire leur contenu), avec estimation de taille et de durée affichée avant de lancer.

**Fait : dépendances et caches exclus d'office (`exclusions.rs`).** Constat sur un vrai Bureau de développeur : 237 000 fichiers, dont 177 000 dans des `node_modules`. La première sauvegarde faisait tourner Windows Defender à plein, car il analyse chaque fichier lu par Kopia puis chaque bloc écrit. Règles, les mêmes pour les deux modes :
- dossiers portant un nom propre à un outil (`node_modules`, `__pycache__`, `.venv`, `.next`…), à toute profondeur, casse comprise. Jamais de nom générique (`build`, `dist`, `target`, `cache`) : un dossier de l'utilisateur pourrait s'appeler ainsi. Jamais un dossier qui mêle caches et réglages : `.gradle` a été retiré, car celui du dossier utilisateur contient `gradle.properties` (clés de signature, identifiants) ; la règle est enlevée des dépôts où une version précédente l'avait posée (`OBSOLETE_DIR_NAMES`) ;
- dossiers contenant un `CACHEDIR.TAG` valide (`target` de Cargo, entre autres). Kopia le fait déjà par défaut, la copie simple aussi désormais.

**Disque entier** (04/12/2026) : à la racine seulement, les éléments système de Windows (`System Volume Information`, `$RECYCLE.BIN`, `pagefile.sys`, `swapfile.sys`, `hiberfil.sys`, `DumpStack.log.tmp`) sont écartés ; sans cela chaque passage échouait sur le dossier illisible. Copie : `exclusions::is_drive_root`. Kopia : règles ancrées (`/…`) dans le réglage **global**, car des règles posées sur un dossier **remplacent** les règles globales au lieu de s'y ajouter (constaté avec Kopia 0.23.1, la première correction désactivait les autres exclusions). Pour une sauvegarde protégée, ces noms sont donc aussi écartés à la racine d'un dossier ordinaire. Vérifié sur un lecteur virtuel (`subst`), copie, versions et Kopia ; pas sur un vrai disque avec un dossier système interdit.

Sauvegarde protégée : règles ajoutées à la politique globale du dépôt avant chaque sauvegarde, seulement celles qui manquent (pas d'écriture inutile dans le dépôt). Un échec n'empêche pas la sauvegarde mais est ajouté à son message de résultat, seul endroit visible pour une sauvegarde planifiée. Le `CACHEDIR.TAG` n'est ouvert que s'il figure dans la liste du dossier déjà lue (pas d'ouverture à l'aveugle par dossier, coûteuse sur un disque réseau). Les versions faites avant la règle gardent ces dossiers jusqu'à leur expiration. Copie simple : un dossier exclu compte comme présent, donc une copie faite avant la règle reste en place au lieu de partir à la corbeille. L'estimation de taille de l'assistant applique les mêmes règles. Pas encore : exclusions choisies par l'utilisateur.

Compression (même politique globale, même moment) : `zstd-fastest`, activée seulement si le dépôt n'en a aucune, ce qui est le réglage de Kopia à la création ; un autre choix fait sur le dépôt est respecté. Elle ne vaut que pour les données enregistrées ensuite, sans rien réenregistrer. Jusqu'au 25/11/2026 les sauvegardes n'étaient pas compressées, alors que l'interface l'annonçait.

### mirror : copie simple (fait, `mirror.rs`)
Plan de type `simple` : pas de Kopia, pas de mot de passe, pas de trousseau. Même planification, mêmes statuts et même alerte que les plans protégés.
- **Un dossier par plan** (`Wizard.tsx`) : `<disque>/Sauvegardes|Copies/<nom>`, `<service>/Kagibi Backup/…`, et pour un dossier choisi à la main `<dossier>/<nom>`, sauf s'il porte déjà une sauvegarde (`is_backup_folder` : dépôt Kopia ou `_copie-simple`), alors utilisé tel quel pour ne pas imbriquer.
- Destination sans versions : un dossier par source (`Documents/`, `Photos/`…) + `_copie-simple/` (marque d'appartenance au plan, corbeille). Les noms de dossiers viennent de la marque (correspondance chemin source → nom), jamais recalculés : ajouter ou retirer un dossier ne renomme rien, un dossier rajouté retrouve le sien. Un nom réservé par un autre plan au même endroit est refusé, même avant sa première copie.
- Incrémental : taille + date de modification (tolérance 2 s pour FAT), date conservée. Copie sous nom temporaire puis renommage : un disque débranché en plein milieu ne laisse jamais un fichier tronqué.
- **Jamais de suppression directe** : ce qui disparaît de la source est déplacé dans `_copie-simple/supprimés/<date>/`, purgé après 30 jours.
- Garde-fous : refus d'un dossier de destination déjà rempli, d'une destination qui n'est pas celle du plan (disque remplacé), d'une source illisible ou vidée alors que la copie contient des fichiers. Jamais de corbeille sous un dossier source qu'on n'a pas pu lire entièrement. Destination absente = échec, jamais de création.
- Ignorés sans faire échouer le plan : fichiers ouverts ailleurs (réessayés au passage suivant), fichiers OneDrive « en ligne seulement » (jamais téléchargés), raccourcis/liens. Disque plein : arrêt immédiat.
- Limite assumée sans versions : un fichier modifié est **remplacé**, donc un fichier chiffré par un rançongiciel finit dans la copie. D'où l'avertissement dans l'interface et le conseil de la doubler d'une sauvegarde protégée.
- Estimation de la taille de la première copie et comparaison à l'espace libre du disque choisi à la création. Pas encore : chemins très longs non testés.

#### Versions d'une copie (`mirror/versions.rs`, option désactivée par défaut, `Job::versions`)
Un dossier daté par version à la racine de la destination, chacun montrant tous les fichiers. L'ancienne forme (anciens contenus dans `_copie-simple/versions/`) a été remplacée le 26/11/2026, avant d'avoir servi à un plan.
- **Au choix** (`VersionMode`) : *version légère* (défaut) : un fichier inchangé (taille + date) est un **lien physique** vers la version précédente, mis en lecture seule car modifier un fichier partagé le changerait partout ; repli sur une recopie, signalée, si le disque ne sait pas lier (FAT, exFAT, certains NAS) ou à la limite NTFS de 1023 liens. *Copie complète* : tout est recopié depuis la source.
- Le passage dresse d'abord la liste de ce que la version contiendra, sans rien écrire : rien de changé = pas de version. Source ou dossier illisible, source vidée, fichier ouvert ou « en ligne seulement » : repris de la version précédente (et l'échec est signalé quand c'en est un).
- Seules les versions inscrites dans la marque (`versions`) sont listées, réutilisées et effacées ; celle en cours d'écriture est notée (`building`) et effacée au passage suivant si elle est restée inachevée. Écrite directement à son nom définitif : un renommage de dossier échoue facilement sous Windows quand un antivirus y lit des fichiers.
- Purge seulement après un passage sans erreur, jamais la dernière ; la durée compte à partir du **remplacement** d'une version, pour pouvoir revenir à tout moment de la période. Une version expirée ou inachevée **sort de la liste avant d'être effacée** (`discard` dans la marque) : un fichier ouvert ne laisse jamais une version à moitié vide listée, et ne bloque aucun passage ; l'effacement est retenté à chaque passage. Fichiers en lecture seule : chemin rapide de Rust sur NTFS ; sinon (FAT, exFAT, NAS) protection levée puis remise par un accès ouvert sur le fichier, pour que les autres versions qui le partagent restent protégées. **Ce repli n'a pas pu être exercé sur un vrai disque FAT** (NTFS accepte le chemin rapide).
- Reprise d'un rangement « Avant les versions » interrompu : seulement dans la version notée (`adopting`), jamais deviné d'après les noms de dossiers (revue du 26/11/2026).
- Activation sur une copie existante : ses dossiers sont déplacés dans « Avant les versions ». Désactivation : la copie reprend à la racine, refusée si ces dossiers contiennent déjà quelque chose ; les versions restent.
- Vérifié le 26/11/2026 sur le disque NTFS du PC de développement avec le programme compilé (5 001 fichiers, 260 Mo) : version légère suivante +3 Mo, version complète +267 Mo, une version copiée ailleurs est complète et indépendante. **Non vérifié** : exFAT, NAS, dossier synchronisé en ligne.
- La place des versions n'est pas comptée dans l'estimation à la création (l'interface donne la taille par version complète).

### carry : exporter une sauvegarde (fait, `carry.rs`, `Carry.tsx`)
« Exporter » = copier la sauvegarde **entière** ailleurs (autre disque, clé), pour l'emporter ou en garder un double ; à ne pas confondre avec l'export d'une version en fichiers lisibles, qui est « Récupérer ». Décidé le 26/11/2026.
- Sauvegarde sécurisée : `kopia repository sync-to filesystem` vers un dossier neuf (`--times`, `--parallel=4`) : un second dépôt identique, chiffré, toutes versions comprises, qui s'ouvre par « Ouvrir un autre disque… » avec le même mot de passe (testé avec une autre configuration Kopia, et refusé avec un autre mot de passe).
- Copie de fichiers : son contenu du moment (`mirror::current_folders` : la racine, ou la dernière version), en fichiers indépendants (lecture seule levée, dates gardées). Pas les anciennes versions : en version légère chacune serait recopiée en entier.
- Toujours un nouveau dossier au nom du plan (« (2) » s'il existe), effacé si l'export échoue ; refusé à l'intérieur de la sauvegarde, sans la place nécessaire (marge de 50 Mo), et pendant que le plan tourne : son verrou est pris pendant tout l'export, une sauvegarde planifiée qui tomberait à ce moment ne se fait pas (« déjà en train de tourner »).
- Fenêtre en une page : quelle sauvegarde (taille), où (disques, ou un dossier), avertissement si c'est le disque de la sauvegarde ; pendant l'export, temps écoulé (pas de compteur) ; à la fin, le dossier et comment s'en servir. Aussi depuis la page d'une sauvegarde, « Exporter cette sauvegarde ».
- Limites : pas de compteur d'avancement ; l'export n'est pas tenu à jour (il faut le refaire) ; non essayé sur une vraie clé USB.

### edit : modifier un plan (fait, `edit.rs`)
Nom, dossiers, destination, fréquence et versions ; ni le type ni le mot de passe. L'interface rouvre l'assistant sur son résumé.
- Refusé pendant que le plan tourne (même verrou que l'exécution). Ordre : planification, destination, enregistrement ; un échec remet l'ancienne planification.
- Seuls les dossiers **ajoutés** doivent exister : changer l'heure ne demande pas de brancher le disque.
- Destination changée : préparée comme à la création (copie : dossiers vides, ou marque du même plan reprise ; protégée : dépôt ouvert avec le mot de passe du plan, ou créé). Rien n'est déplacé ni effacé dans l'ancienne.
- Destination changée ou dossier ajouté : le dernier résultat est oublié (il ne vaut pas pour eux). Toute modification hors nom et versions relance le délai d'alerte (`Job::changed_at`).
- Versions d'une sauvegarde protégée (option, `Job::retention` ; « Garder les anciennes versions » décoché = 1 dernière version et aucune autre règle, les précédentes effacées au passage suivant) : politique Kopia **par dossier source**, vérifiée avant chaque sauvegarde (`Kopia::ensure_retention`, sans option : un an, soit les valeurs globales de Kopia avec 12 versions mensuelles et aucune annuelle). Si elle ne peut pas être appliquée, le dossier n'est pas sauvegardé, pour ne rien effacer à tort. Pas de règle horaire quand l'utilisateur choisit. L'interface ne propose qu'une question, « jusqu'où revenir en arrière ? » (1 mois, 6 mois, 1 an conseillé = réglage absent, 3 ans, 10 ans ; valeurs dans `VersionOptions.tsx`) avec une frise de ce qui sera retrouvable ; cinq champs chiffrés ont été essayés puis abandonnés, trop difficiles à comprendre. Deux plans protégés au même endroit sur un même dossier doivent avoir le même réglage.

### avancement (fait, `progress.rs`)
Compteur exact, sans temps restant. **Décision** (25/11/2026) : une barre avec une durée annoncée à ±10 % a été demandée, puis écartée après mesures sur le PC de développement : la même sauvegarde de 12 000 petits fichiers neufs prend environ 11 s au premier passage et 1 s ensuite, y compris cache de fichiers de Windows vidé (coût de la première ouverture, très probablement l'antivirus), et ce coût varie lui-même.
- Comptage préalable sans lecture (`mirror::scan_backed_up`), puis : copie, un appel par fichier traité (`mirror::run_with_progress`) ; sauvegarde, lignes de progression de Kopia (`--progress`, « N hashed » + « M cached », tailles arrondies à 0,1 Mo).
- Écrit dans `running/<id>.progress.json`, effacé à la fin ; la fenêtre le lit chaque seconde (`jobs_progress`), ce qui montre aussi les passages de la tâche planifiée. Un plan n'est « en cours » que si son verrou est pris ; `run_job` réessaie le verrou quelques instants pour ne pas confondre ce coup d'œil avec une autre exécution.
- Limite : dans une copie, un gros fichier ne compte qu'une fois terminé.
- **Désactivable** (réglage `progress`, activé par défaut, avec l'avertissement qu'il peut allonger les passages) : ni comptage préalable, ni progression demandée à Kopia ; le fichier n'est écrit qu'au début (`detailed: false`) pour que la fenêtre montre quand même « En cours depuis … ». Mesuré le 25/11/2026 sur 20 000 fichiers déjà en mémoire : moins de 0,2 s d'écart ; non mesuré sur disque lent, réseau ou liste de fichiers non mise en cache.

### destinations

**Fait : services en ligne par leur dossier synchronisé (`cloud.rs`).** L'assistant propose, rubrique « En ligne », les dossiers de OneDrive, Google Drive, Dropbox, Nextcloud et iCloud Drive ; la sauvegarde va dans `<dossier>\Kagibi Backup\Sauvegardes|Copies\<nom>` et le logiciel du service l'envoie. Aucun compte, aucun jeton, aucune API : rien à inscrire chez les fournisseurs. Une sauvegarde sécurisée y arrive chiffrée par Kopia (compatible avec la promesse « zéro connaissance »).
- Détection par ce que le logiciel du service écrit, jamais par la seule présence d'un dossier (un `OneDrive` reste souvent après déconnexion du compte, c'est le cas sur la machine de développement) : comptes OneDrive du registre (`HKCU\Software\Microsoft\OneDrive\Accounts\Personal|Business1-9\UserFolder`), `info.json` de Dropbox, `localPath` de `nextcloud.cfg` (avec ou sans fichiers virtuels), lecteur virtuel « Google Drive » (mode diffusion, masqué de la liste des disques pour ne pas apparaître deux fois) ou `Mon Drive`/`My Drive` du profil (mode miroir), `%USERPROFILE%\iCloudDrive`. macOS : `~/Library/CloudStorage` et iCloud, non testé.
- Mises en garde affichées au choix : copie en clair chez le service ; tant que l'envoi n'est pas fini, la sauvegarde n'est que sur l'ordinateur ; place prise sur le disque local (ou sur le compte, Google Drive en diffusion), comparée à la taille estimée ; pour une sauvegarde sécurisée, ne pas passer le dossier en « en ligne seulement » (Kopia relit une partie de ses fichiers pour l'entretien du dépôt ; la copie, elle, ne relit jamais ce qu'elle a copié).
- L'assistant raccourci reprend le dossier synchronisé de la dernière sauvegarde, à défaut son disque.
- Limites : l'application ne sait pas si l'envoi est terminé (le tableau de bord dit « réussie » dès l'écriture locale) ; un service connecté mais en pause n'est pas détecté. Plus tard : connexion directe sans logiciel du service, par rclone (géré par Kopia, `repository create rclone`) ou par S3/WebDAV pour Kagibi Drive.

- **Hors ligne** : disque externe, clé USB, NAS (chemin ou partage réseau). Détection de branchement du disque.
- **En ligne** : Backblaze B2 / S3 / SFTP en premier ; Google Drive, OneDrive, Dropbox via rclone ensuite.
- Le point le plus difficile côté expérience : connecter un compte cloud sans que l'utilisateur voie un seul mot technique.

### secrets
- Mot de passe du dépôt stocké dans le trousseau de l'OS (Gestionnaire d'identifiants Windows, Trousseau macOS).
- **Clé de récupération** à imprimer ou enregistrer à la création. Mot de passe perdu = données perdues : l'interface doit le dire clairement.

### scheduler et health
- Une sauvegarde doit s'exécuter application fermée : tâche planifiée Windows / launchd sur Mac, en plus d'une icône dans la barre système.
- Alerte si aucune sauvegarde réussie depuis N jours (le point faible de la plupart des outils). **Fait**, à deux niveaux :
  - Dans la fenêtre : bannière rouge (2 jours pour un plan quotidien, 9 pour un hebdomadaire).
  - **Hors de la fenêtre** (`alerts.rs`, `notify.rs`) : notification du système. Deux déclencheurs : la fin de chaque exécution planifiée (échec signalé tout de suite), et une tâche de surveillance commune (`Kagibi Backup\Watchdog` : `app --check-alerts` chaque jour à 11 h, rattrapé au rallumage si l'heure a été manquée ; plus de déclencheur à l'ouverture de session depuis l'incident Defender, voir « Distribution » ; sur macOS l'agent garde `RunAtLoad`) pour les cas où plus rien ne s'exécute (tâche supprimée, PC éteint depuis des jours, disque jamais rebranché). Une alerte par plan (la plus grave : retard > échec > planification disparue), jamais répétée avant 20 h, regroupée en une seule notification au-delà de 3, rappelée dès qu'un problème résolu revient. Réglage on/off et bouton d'essai dans l'interface. La surveillance est recréée au lancement si elle manque ou est obsolète, et retirée quand le dernier plan automatique disparaît.
  - Identité : une fois l'application installée, la notification est émise au nom de l'application (le raccourci du menu Démarrer créé par l'installeur porte l'identifiant `cloud.kagibi.backup`) ; sinon (développement, version portable) sous l'identité « Windows PowerShell », la seule que Windows accepte alors. **Vérifié dans le script de l'installeur, pas encore par une installation réelle.**
  - Limites : cliquer sur la notification n'ouvre pas l'application ; macOS (`osascript`, launchd) non testé.
- **Veille** (04/12/2026, `awake.rs`) : pendant un passage ou un export, demande d'alimentation Windows « système requis » + « exécution requise » (la seconde évite la suspension en veille moderne). Cause constatée sur le PC de développement : le portable, en veille sur batterie, se réveillait quelques secondes pour passer en veille prolongée (« Standby Battery Budget Exceeded ») ; le rattrapage démarrait à ce moment et restait figé jusqu'à trois jours, sans autre passage entre-temps. La demande ne peut rien contre le capot fermé ou ce budget de batterie : **non vérifié** sur un tel cas réel.
- **Passage interrompu** : un compteur resté sans verrou (`running/<id>.progress.json`) est noté comme un échec (`Store::record_interrupted`, lu par la fenêtre et la surveillance), sauf si un résultat a été enregistré depuis son démarrage.
- Un seul passage à la fois par plan (`Store::lock_run`, verrou de fichier dans `running/`) : la tâche planifiée et le bouton de la fenêtre ne peuvent pas lancer le même plan en même temps. Le second passage répond « déjà en train de tourner » et n'enregistre rien. Le verrou disparaît avec le processus, même en cas d'arrêt brutal. Si le verrou ne peut pas être posé, la sauvegarde se fait quand même.
- Une seule fenêtre (`tauri-plugin-single-instance`) : rouvrir l'application ramène la fenêtre déjà ouverte. Les lancements sans fenêtre (`--run-job`, `--check-alerts`) ne sont pas concernés.
- Vérification automatique périodique : restauration d'un échantillon de fichiers dans un dossier temporaire et comparaison.

## Distribution (Windows : installeur fait, premier essai bloqué par Defender)
- Kopia est un programme embarqué (sidecar Tauri) posé à côté de l'application (`kopia.exe`), version et somme SHA-256 fixées dans `scripts/fetch-kopia.ps1`. Licence Apache 2.0 livrée avec l'application (`licenses/`). L'application installée n'utilise jamais un Kopia pris sur le PATH.
- Installeur NSIS, en français, ~14 Mo, **dans Program Files** (autorisation administrateur demandée une fois ; l'application est ensuite lancée sans privilèges, et ses tâches s'exécutent sans privilèges). Désinstallation : retire les tâches planifiées `Kagibi Backup\` (sauf en cas de mise à jour) ; ne touche ni aux sauvegardes, ni aux mots de passe du trousseau. Attention : la page de désinstallation de Tauri propose une case « supprimer les données de l'application » (décochée par défaut) qui effacerait la liste des plans.
- **Incident Windows Defender (22/11/2026)** : premier essai de l'installeur (alors « par utilisateur », dans `AppData\Local`). 30 s après l'installation, détection `Behavior:Win32/Persistence.A!ml` (détection comportementale par apprentissage automatique, pas une signature de virus) : Defender a supprimé l'application, son raccourci, l'entrée de désinstallation et les 3 tâches planifiées. Cause probable : un exécutable non signé, inconnu, installé dans `AppData`, qui réécrit dès son premier lancement des tâches planifiées pour se relancer lui-même, dont une à chaque ouverture de session. Mesures prises :
  - plus de réécriture systématique des tâches au lancement : une tâche n'est réécrite que si elle lance une autre copie de l'application (`scheduler::task_state`, lecture du XML enregistré) ;
  - surveillance sans déclencheur d'ouverture de session (rattrapage du déclencheur quotidien à la place) ; l'ancienne définition est remplacée une fois ;
  - installation dans Program Files ;
  - bouton « Réactiver » pour recréer, à la demande de l'utilisateur, une tâche disparue (jamais en silence).
  Rien ne garantit que cela suffise : seule la **signature de code** (et la réputation qu'elle accumule) règle durablement le problème. À faire avant toute diffusion, avec un envoi à Microsoft comme faux positif si besoin.
- **Développement** (04/12/2026) : `npm run tauri dev` partage les données de la version installée. Il ne réécrit jamais les tâches au démarrage, et une tâche créée ou modifiée depuis le développement désigne la version installée (`scheduler::task_exe`) : sans cela les vraies sauvegardes planifiées se mettaient à lancer `target\debug\app.exe` (constaté sur le PC de développement).
- Une tâche de plan supprimée n'est volontairement pas recréée automatiquement (sa disparition doit rester visible).
- Limite connue : `Kagibi Backup\Watchdog` porte le même nom pour tous les comptes d'un même PC ; deux utilisateurs de l'application sur un PC se remplaceraient leur surveillance. La désinstallation (en administrateur) retire les tâches `Kagibi Backup\` de tous les comptes.
- **Nom et identifiant (décidés)** : produit « **Kagibi Backup** » (gamme Kagibi, avec « Kagibi Drive » ; accroche prévue : « Tes fichiers, à l'abri »), identifiant `cloud.kagibi.backup` (domaine `kagibi.cloud` à l'envers ; il ne change pas si le nom affiché évolue). Ils portent : le dossier de données (`%APPDATA%\cloud.kagibi.backup`), le service du trousseau, le raccourci du menu Démarrer et l'identité des notifications, le dossier de tâches `Kagibi Backup\` du Planificateur et les agents launchd. Le changement (depuis `com.backup.app` / « Sauvegarde », 22/11/2026) a laissé orphelines les données de test de l'ancien dossier : aucune donnée d'utilisateur n'existait encore. À vérifier avant toute diffusion : disponibilité de la marque (INPI, classes 9 et 42). L'exécutable installé s'appelle `Kagibi Backup.exe` (`mainBinaryName` dans `tauri.conf.json`) ; en développement il reste `app.exe` (nom du paquet Cargo). Changer ce nom est sans danger pour les plans existants : au démarrage, une tâche qui pointe vers un autre programme est jugée périmée et réécrite vers le nouveau.
- **Mises à jour automatiques** (`updates.rs`, module `tauri-plugin-updater`) : l'application lit le `latest.json` de la dernière Release publique du dépôt GitHub (`updates::ENDPOINT`, …/releases/latest/download/latest.json, choisi le 27/11/2026 : rien à héberger ; le dépôt doit rester public et ne jamais être renommé), et compare avec sa version (celle de `Cargo.toml`, seule source). Recherche à l'ouverture de la fenêtre puis toutes les 6 h (bandeau, « Plus tard » ne vaut que pour la session), et dans la surveillance quotidienne `--check-alerts` (notification, une fois par version, `update.json`), qui lit le fichier avec reqwest puisqu'elle tourne sans Tauri. Installation seulement sur clic, refusée pendant une sauvegarde (verrous de tous les plans pris jusqu'à la fermeture) ; le module vérifie la signature (clé publique `updater-key.pub`, intégrée au programme), lance l'installeur en mode passif avec `/UPDATE` (tâches conservées, `hooks.nsh`), qui relance l'application. Installation pour toute la machine : Windows demande l'autorisation à chaque mise à jour. Publication : une Release par version, créée en brouillon puis rendue publique d'un coup, par `scripts/release.ps1 -Publish` ou automatiquement quand on pousse une étiquette `v<version>` (`.github/workflows/release.yml`, secrets de signature dans le dépôt), voir README. Clé vide : tout est désactivé. Limite : une sauvegarde planifiée qui démarrerait pendant les quelques secondes de l'installation serait arrêtée par l'installeur (Kopia reprend proprement au passage suivant).
- Pas encore : signature de code, clé des mises à jour (à créer par le propriétaire du dépôt), publication automatique jamais exécutée, inventaire complet des licences des dépendances, icône définitive, macOS.

## Points techniques à ne pas sous-estimer
- **Fichiers verrouillés** (Outlook, bases de données) sous Windows : prévoir le service VSS. À vérifier si Kopia le gère directement avant de l'implémenter nous-mêmes.
- **macOS** : autorisation « Accès complet au disque », signature et notarisation (compte Apple Developer payant).
- **Windows** : signature de code, sinon l'avertissement SmartScreen effraie les utilisateurs.
- **Chemins très longs**, noms de fichiers non conformes, liens symboliques, fichiers cloud « à la demande » (OneDrive) qui ne doivent pas être téléchargés tous d'un coup.
- Un **Mac physique** est nécessaire pour tester sérieusement l'expérience macOS (la CI peut compiler, pas valider l'usage).

## Roadmap

| Phase | Contenu | Critère de réussite |
|---|---|---|
| 0. Prototype | Tauri + Kopia sidecar : créer un dépôt, sauvegarder un dossier, lister, restaurer | Cycle complet sauvegarde → restauration prouvé sur Windows |
| 1. MVP | Sélection manuelle → disque externe, planification, parcours des versions, restauration, alerte de sauvegarde manquante | Un proche l'utilise sans aide |
| 2. Sélection intelligente | Analyse du disque, catégories, estimation | Proposition pertinente sans réglage manuel |
| 3. En ligne | B2 / S3 / SFTP, puis rclone (Drive, OneDrive, Dropbox) | Sauvegarde cloud sans terme technique |
| 4. Miroir | Aperçu, copie incrémentale, dossier `_supprimés` | Disque cible lisible sans l'application |
| 5. macOS | Build, permissions, notarisation, tests réels | Parité avec Windows |
| 6. Cercle restreint | Installeur signé, mises à jour automatiques, retours utilisateurs | 5 à 10 personnes en usage réel |

## Plus tard
- Sauvegarde système permettant de redémarrer la machine (image de disque, VSS, snapshots APFS, média de secours).
- Offre hébergée (compte, stockage, facturation).
- Chiffrement de bout en bout avec partage entre appareils.
