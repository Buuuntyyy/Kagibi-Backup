# Kagibi Backup

*English: [README.en.md](README.en.md)*

Outil de sauvegarde simple pour Windows (et macOS, non testé), grand public. Sauvegarde
protégée avec versions et mot de passe (moteur [Kopia](https://github.com/kopia/kopia)),
copie simple en fichiers ordinaires, export de versions, planification et alertes.

Ce fichier s'adresse aux développeurs. La documentation pour les utilisateurs est dans
l'application elle-même, onglet « Aide », en français et en anglais (`app/src/Help.tsx` et
`app/src/HelpEnglish.ts`). Le détail des choix et la feuille de route sont dans
[ARCHITECTURE.md](ARCHITECTURE.md).

## Première installation de l'environnement

Prérequis : Node.js et Rust.

Kopia est **embarqué** dans l'application (programme « sidecar » de Tauri). Il n'est pas
versionné (50 Mo) : il faut le récupérer **avant la première compilation**, sinon Tauri
refuse de compiler.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-kopia.ps1
```

Le script télécharge la version officielle fixée dans le script, **vérifie sa somme SHA-256**
(il n'écrit rien si elle est mauvaise), puis place le programme dans
`app\src-tauri\binaries\`. Option `-ZipPath <archive>` pour partir d'une archive déjà
téléchargée, sans réseau. Pour changer de version : modifier la version et la somme de
contrôle dans le script (la somme est publiée dans `checksums.txt` de la version Kopia).

## Développer

```powershell
cd app
npm install
npm run tauri dev
```

En développement, l'application trouve Kopia dans cet ordre : variable `KOPIA_PATH`, Kopia
livré à côté de l'exécutable, `binaries\` (récupéré par le script), puis le `PATH`. Une
application installée n'utilise que `KOPIA_PATH` et son propre Kopia : jamais un Kopia pris au
hasard sur la machine.

## Construire l'installeur Windows

```powershell
cd app
npx tauri build
```

(Seul l'installeur NSIS est configuré dans `tauri.conf.json`. Éviter
`npm run tauri build -- --bundles nsis` dans PowerShell : PowerShell retire le `--` et
l'option arrive à npm au lieu de Tauri.)

Produit `app\src-tauri\target\release\bundle\nsis\Kagibi Backup_<version>_x64-setup.exe`
(environ 14 Mo, Kopia compris). Installation dans **Program Files** (Windows demande une
autorisation administrateur une fois), en français. Application non signée : Windows
Defender a déjà supprimé une version précédente comme logiciel suspect, voir
« Distribution » dans [ARCHITECTURE.md](ARCHITECTURE.md). La première construction fait télécharger NSIS (l'outil qui
assemble l'installeur) par Tauri, depuis les dépôts officiels `tauri-apps`.

À la désinstallation, les tâches planifiées de l'application sont retirées (pas lors d'une
mise à jour) ; les sauvegardes déjà faites sur les disques ne sont jamais touchées.

Pas encore : signature de code (Windows SmartScreen affichera un avertissement), macOS.

## Publier une mise à jour

Fonctionnement côté application : voir `app/src-tauri/src/updates.rs`. Tant que
`app\src-tauri\updater-key.pub` est vide, les mises à jour sont désactivées. **Une version
diffusée sans clé ne pourra jamais se mettre à jour seule** : la clé et l'adresse
(`ENDPOINT` dans `updates.rs`, provisoire) doivent être fixées avant la première diffusion,
et ne plus changer ensuite.

**Une seule fois : créer la clé de signature.**

```powershell
cd app
npx tauri signer generate -w $env:USERPROFILE\.tauri\kagibi-updater.key
```

La commande demande un mot de passe et crée deux fichiers. Copier le contenu de
`kagibi-updater.key.pub` dans `app\src-tauri\updater-key.pub` (versionné). La clé privée
(`kagibi-updater.key`) reste **hors du projet** ; en garder une copie sûre (gestionnaire de
mots de passe et support hors ligne) : la perdre empêche définitivement toute mise à jour
des installations existantes, la laisser fuiter permet à n'importe qui d'en publier.

**À chaque version.**

1. Augmenter `version` dans `app\src-tauri\Cargo.toml` (seul endroit où elle est fixée :
   `tauri.conf.json` n'en a pas, un test le vérifie).
2. Construire l'installeur signé et `latest.json` :

   ```powershell
   $env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\kagibi-updater.key"
   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host "Mot de passe de la clé"
   powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "Ce qui change, en une ou deux phrases."
   ```

3. Mettre en ligne le contenu de `release\<version>\` : d'abord l'installeur dans
   `<dossier>/<version>/`, **ensuite** `latest.json` à la place du précédent.

Les applications installées le voient à leur prochaine ouverture (puis toutes les 6 heures)
et par la surveillance quotidienne de 11 h (notification, une fois par version).
Pas de retour en arrière : pour corriger une version défectueuse, publier une version
supérieure. Installer à la main une version plus ancienne passe par une désinstallation
hors mode mise à jour, qui retire les tâches des plans (l'application propose ensuite
« Réactiver » pour chacun ; constaté le 25/11/2026).
`KAGIBI_UPDATE_URL` redirige la recherche vers une autre adresse, pour les essais (la
signature reste vérifiée). Une adresse en `http` n'est acceptée que par une version
construite avec `dangerousInsecureTransportProtocol` (essais uniquement).

## Tests

```powershell
cd app\src-tauri
cargo test
```

Les tests d'intégration utilisent le vrai Kopia (ils sont ignorés avec un message s'il est
introuvable). Aucune notification n'est affichée pendant les tests.

Tests qui touchent à la machine (Planificateur de tâches, trousseau, notification réelle),
ignorés par défaut, à lancer volontairement :

```powershell
cargo test --test system -- --ignored --skip real_toast
cargo test --test system real_toast -- --ignored   # affiche une vraie notification
```

Chaque test nettoie derrière lui. Variables utiles : `BACKUP_APP_DATA_DIR` (redirige les
données de l'application) et `BACKUP_APP_NO_NOTIFY` (désactive les notifications).

## Documentation en deux langues

L'aide de l'application, ce README et ARCHITECTURE existent en français et en anglais. Une
modification de l'un se reporte dans l'autre : en français `README.md`, `ARCHITECTURE.md` et
`app/src/Help.tsx` ; en anglais `README.en.md`, `ARCHITECTURE.en.md` et
`app/src/HelpEnglish.ts`.
