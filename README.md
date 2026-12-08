# Kagibi Backup

**English** · [Français](README.fr.md)

A simple backup tool for Windows (and macOS, untested), for the general public. Protected
backup with versions and a password (engine: [Kopia](https://github.com/kopia/kopia)), plain
copy as ordinary files, export of versions, scheduling and alerts.

This file is for developers. User documentation lives in the app itself, in the help tab
(« Aide »), in French and English (`app/src/Help.tsx` and `app/src/HelpEnglish.ts`). Design
decisions and the roadmap are in [ARCHITECTURE.en.md](ARCHITECTURE.en.md). The app's screens
are in French only for now.

## Setting up the environment

Requirements: Node.js and Rust.

Kopia is **bundled** with the app (a Tauri "sidecar" program). It is not committed (50 MB):
fetch it **before the first build**, otherwise Tauri refuses to compile.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-kopia.ps1
```

The script downloads the official release pinned in the script, **checks its SHA-256 sum**
(it writes nothing if the sum is wrong), then puts the program in `app\src-tauri\binaries\`.
Option `-ZipPath <archive>` starts from an archive already downloaded, without network. To
change versions: edit the version and the checksum in the script (the checksum is published
in `checksums.txt` of the Kopia release).

`smartctl` (smartmontools, used for the detailed drive analysis) is bundled the same way and
is also needed before the first build on Windows:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-smartctl.ps1
```

This script needs [7-Zip](https://www.7-zip.org). smartmontools only publishes an installer for
Windows: the script **never runs it**, it checks its SHA-256 sum and extracts `smartctl.exe`
alone, whose sum is checked too. Option `-SetupPath <installer>` starts from a file already
downloaded.

## Developing

```powershell
cd app
npm install
npm run tauri dev
```

In development, the app looks for Kopia in this order: the `KOPIA_PATH` variable, Kopia
shipped next to the executable, `binaries\` (fetched by the script), then the `PATH`. An
installed app only uses `KOPIA_PATH` and its own Kopia: never a Kopia picked at random on
the machine.

## Building the Windows installer

```powershell
cd app
npx tauri build
```

(Only the NSIS installer is configured in `tauri.conf.json`. Avoid
`npm run tauri build -- --bundles nsis` in PowerShell: PowerShell drops the `--` and the
option reaches npm instead of Tauri.)

Produces `app\src-tauri\target\release\bundle\nsis\Kagibi Backup_<version>_x64-setup.exe`
(about 14 MB, Kopia included). Installs into **Program Files** (Windows asks for
administrator permission once), in French. The app is not signed: Windows Defender once
removed an earlier build as suspicious software, see "Distribution" in
[ARCHITECTURE.en.md](ARCHITECTURE.en.md). The first build makes Tauri download NSIS (the
tool that assembles the installer) from the official `tauri-apps` repositories.

On uninstall, the app's scheduled tasks are removed (not during an update); backups already
made on drives are never touched.

Not yet: code signing (Windows SmartScreen will show a warning), macOS.

## Publishing an update

Updates go through this repository's **GitHub Releases**: the app reads the `latest.json` of
the latest public Release (`ENDPOINT` in `app/src-tauri/src/updates.rs`), which points to
that Release's signed installer. A plain `git push` publishes nothing: a Release is needed.
The repository must stay **public** and never be renamed or moved, otherwise installed
versions no longer find updates.

As long as `app\src-tauri\updater-key.pub` is empty, updates are disabled. **A version
shipped without a key can never update itself**: whoever has it will need to reinstall by
hand a version built with the key.

**Once: create the signing key.**

```powershell
cd app
npx tauri signer generate -w $env:USERPROFILE\.tauri\kagibi-updater.key
```

The command asks for a password and creates two files. Copy the content of
`kagibi-updater.key.pub` into `app\src-tauri\updater-key.pub` (committed), commit and push.
The private key (`kagibi-updater.key`) stays **outside the project**; keep a safe copy of
it (password manager and offline media): losing it permanently prevents any update of
existing installations, leaking it lets anyone publish one.

For automatic publishing, also add two secrets to the repository (GitHub, Settings >
Secrets and variables > Actions): `TAURI_SIGNING_PRIVATE_KEY` (the **content** of the
`kagibi-updater.key` file) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (its password).

**For each version.**

1. Raise `version` in `app\src-tauri\Cargo.toml` (the only place it is set:
   `tauri.conf.json` has none, a test checks this), commit and push.
2. Publish, either:
   - **automatically**: push a tag with the same number; its message becomes the note
     shown in the app. GitHub builds, signs and publishes the Release
     (`.github/workflows/release.yml`, about fifteen minutes; follow it in the repository's
     "Actions" tab).

     ```powershell
     git tag -a v0.2.0 -m "What changes, in one or two sentences."
     git push origin v0.2.0
     ```

   - **from this PC** (`gh` signed in to the repository's account):

     ```powershell
     $env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\kagibi-updater.key"
     $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host "Key password"
     powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Notes "What changes." -Publish
     ```

   `scripts\release.ps1 -Plan` shows what would be published, without building anything.
   Either way the Release is first created as a draft with its two files, then made public
   at once: an app never sees a half-uploaded Release. A version already published is
   refused.

Installed apps see it the next time they open (then every 6 hours) and through the daily
check at 11:00 (a notification, once per version). There is no rollback: to fix a faulty
version, publish a higher one (do not delete the faulty Release first, otherwise the
"latest" becomes the previous one again, which does no serious harm). Installing an older
version by hand goes through an uninstall outside update mode, which removes the plans'
tasks (the app then offers « Réactiver », Reactivate, for each one; observed on
25/11/2026).
`KAGIBI_UPDATE_URL` points the check to another address, for testing (the signature is
still checked). An `http` address is only accepted by a build made with
`dangerousInsecureTransportProtocol` (testing only).
The app is not code-signed: Windows SmartScreen warns at each installation, and Defender
may block it (see "Distribution" in ARCHITECTURE).

## Tests

```powershell
cd app\src-tauri
cargo test
```

Integration tests use the real Kopia (they are skipped with a message if it cannot be
found). No notification is shown during tests.

Tests that touch the machine (Task Scheduler, credential store, real notification) are
ignored by default and must be run on purpose:

```powershell
cargo test --test system -- --ignored --skip real_toast
cargo test --test system real_toast -- --ignored   # shows a real notification
```

Each test cleans up after itself. Useful variables: `BACKUP_APP_DATA_DIR` (redirects the
app's data) and `BACKUP_APP_NO_NOTIFY` (turns notifications off).

## Documentation in two languages

The help in the app, this README and ARCHITECTURE exist in French and English. A change to
one must be made to the other: French files are `README.fr.md`, `ARCHITECTURE.md` and
`app/src/Help.tsx`; English files are `README.md`, `ARCHITECTURE.en.md` and
`app/src/HelpEnglish.ts`.
