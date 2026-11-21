# Sauvegarde (nom de travail)

Outil de sauvegarde simple pour Windows (et macOS, non testé), grand public. Sauvegarde
protégée avec versions et mot de passe (moteur [Kopia](https://github.com/kopia/kopia)),
copie simple en fichiers ordinaires, export de versions, planification et alertes.

Le détail des choix et la feuille de route sont dans [ARCHITECTURE.md](ARCHITECTURE.md).

## Développer

Prérequis : Node.js, Rust, et le binaire Kopia (voir ci-dessous).

```powershell
cd app
npm install
npm run tauri dev
```

### Kopia en développement

Le binaire n'est pas versionné. En développement, l'application le cherche dans cet ordre :
variable `KOPIA_PATH`, puis `tools/kopia/kopia-0.23.1-windows-x64/kopia.exe`, puis le `PATH`.

Pour le récupérer : télécharger `kopia-0.23.1-windows-x64.zip` depuis
<https://github.com/kopia/kopia/releases/tag/v0.23.1>, vérifier sa somme SHA-256, puis
l'extraire dans `tools/kopia/` :

```
f0369d9657dbe47a1b8b6ff4e308c5958a4813b405d4e32ae9d81b3f2b3d8251  kopia-0.23.1-windows-x64.zip
```

(Cette étape disparaîtra quand Kopia sera embarqué dans l'application.)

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
