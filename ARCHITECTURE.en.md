# Kagibi Backup — Architecture & roadmap

*Français : [ARCHITECTURE.md](ARCHITECTURE.md). This English version follows the French one, which is the reference: any change must be made to both.*

Goal: backup software that is **simple, smooth, offline or online**, for Windows and macOS,
aimed first at a small circle of home users.

The app's screens are in French. Their labels are quoted in French below (« … »), with their
meaning where useful.

## Decisions made

| Topic | Choice | Reason |
|---|---|---|
| Backup engine | **Kopia** (bundled binary, Apache 2.0 licence) | Deduplication, compression, encryption, snapshots and restore already proven. We do not rewrite what can lose data. |
| App | **Tauri 2** (Rust core + React/TypeScript interface) | Light installer, low RAM, native OS access, one codebase for Windows and Mac. |
| Online backup | **The user's own account** (B2, S3, SFTP, then Drive/OneDrive/Dropbox through rclone) | No server or billing to run in v1. Data encrypted on the client side. |
| "Disk clone" v1 | **File-by-file mirror** | Readable without the software, portable. The bootable clone is postponed (see "Later"). |

## The three modes

1. **Manual selection**: the user ticks their folders. Engine: Kopia.
2. **Smart selection**: the app scans the drive and suggests what is worth backing up. Engine: Kopia.
3. **Disk mirror**: full copy of the user's files to another drive. Engine: a dedicated Rust module, **not** Kopia (the result must stay readable without the app).

## Layout

```
backup_project/
├─ app/                     Tauri app
│  ├─ src/                  Interface (React + TypeScript)
│  └─ src-tauri/
│     ├─ src/
│     │  ├─ engine/         Driving Kopia (child process, --json output)
│     │  ├─ smart/          Smart selection (scan + rules)
│     │  ├─ mirror/         Disk mirror
│     │  ├─ destinations/   Local drive, NAS, cloud
│     │  ├─ scheduler/      Scheduling
│     │  ├─ secrets/        Passwords through the OS keychain
│     │  └─ health/         Checks and alerts
│     └─ binaries/          Kopia per platform (sidecar)
└─ ARCHITECTURE.md
```

### Protected backup and readable files (decision)
A Kopia backup is **not** readable in File Explorer (deduplicated, compressed, encrypted blocks): on another PC you need the app or Kopia (free, open source). No "passwordless" mode: Kopia refuses an empty password and an unencrypted repository (checked on 0.23.1), and a key shared by everyone would give a false sense of protection. Instead, two families:
- **Protected backup** (Kopia): versions, password required.
- **Ordinary files**:
  - **Export a version** (done): extracts a version of the protected backup into a *new* subfolder (never overwritten, deleted if the export fails), readable without software or password. Module `export.rs`.
  - **Scheduled plain copy** (done, see "mirror"): a copy as ordinary files, of the current state or, as an option, one dated folder per version. Without versions, it does not protect against a file overwritten or encrypted by ransomware.
- **« Récupérer mes fichiers » tab** (Recover my files, done): two sources, "one of my plans" (password already in the keychain) or "a backup drive" (on a new PC: folder + password, all versions with their original computer). No plan is created, the drive's password is kept in memory only while the screen is open. Tested by simulating another computer (forced host name), not yet on a real second machine. First trial: the path was only a small link at the bottom of the page and was not found, hence the tab.
- **« Mes exports » history** (My exports, done, `exports.json`): each successful export (from a plan or a drive) is recorded with the folder created, the source version, and the real number of files and size. The folder can be opened or the line removed; files are never deleted. A moved folder is flagged.
- **Browsing a version** (07/12/2026, `FilePicker.tsx`, `export.rs`): tick files or folders and only those are exported, at their place in the tree. A folder is read with `kopia show <root>/<path>`, an item extracted with `kopia restore <root>/<path>` (checked with Kopia 0.23.1); paths that would leave the export folder are refused.
- **Search by name** (07/12/2026, `engine.rs`): `kopia ls --recursive --long <root>` read line by line, on demand, with no index (1.2 s for 30,000 files on the development PC). Ignores case and accents, matches the name only, within the chosen version; 200 results shown at most. **Not checked**: the time on a network drive or a synced folder.
- **Putting back in the original location** (07/12/2026, `putback.rs`): for a whole version of a plan or chosen items (not an opened drive, whose paths are another computer's). A whole version is first extracted in full beside the files: the matching free space is needed. By default an item that has changed is kept and the recovered version put next to it ("name (version du …).ext"), an identical file left alone. **Replacing** (08/12/2026, supersedes the first decision "no replace option"): a box never ticked in advance, a confirmation, and the current file goes to the Recycle Bin (`SHFileOperationW`); only on a fixed drive, otherwise both versions are kept; a folder is never replaced by a file, nor the reverse. The real Recycle Bin is checked by a test run by hand. Extracted first into `.kagibi-recuperation` inside the original folder, then filed with hard links (a copy onto a new file otherwise); never through a link or junction. The plan is locked while writing. A missing original folder is recreated, a missing drive is not. **Not checked**: an exFAT drive, a folder synced by OneDrive; after an abrupt stop the temporary folder stays (to delete by hand).
- Not yet: searching all versions at once.

### Interface (done)
Redesign of 25/11/2026 (mock-ups compared: "calm" chosen for the style, "timeline" for the structure). The previous interface (banner, counters, tiles, badges) repeated the same information and said "protected" next to missing folders. Principles: ink on an almost white background, lists separated by rules rather than cards, colour kept for what needs attention, **one filled button per screen**. Tokens in `App.css`, dark theme included.
- **Sidebar** (`App.tsx`): « Vue d'ensemble » (Overview), « Récupérer » (Recover), the list of backups with their state in words, « Nouvelle sauvegarde » (New backup), then « Réglages » (Settings) and « Aide » (Help).
- **Overview** (`Overview.tsx`): a single answer as the title (problem > folders not continuously protected > nothing automatic > soon > protected) with the matching button; right below, **three large actions**: « Créer une sauvegarde » (Create a backup), « Récupérer des fichiers » (Recover files), « Exporter une sauvegarde » (Export a backup) (requested on 26/11/2026 for a "practical" app; stacked in a narrow window); the backups with the last 14 days; the computer's folders; on the right, the **other drives** (see below) and the free space of the other **physical** destinations only (a synced folder would show the local drive's space under the service's name, seen in testing). A backup's "latest versions" used to be there: removed on 27/11/2026, they duplicated « Mes sauvegardes » (My backups) and each backup's page.
- **Backup page** (`JobPage.tsx`): state and run button, 30-day strip and list of versions (copy: its folders to open, or its dated versions, command `copy_versions`), settings with « Modifier » (Edit) next to each (opens the wizard at the right step), deletion.
- **Recover** (`Recover.tsx`): four numbered steps, one open at a time (backup, or « Un autre disque de sauvegarde » (Another backup drive); date; files; destination, Downloads suggested); exports already made; copies to open.
- The versions shown come from `job_snapshots` (`useSnapshots.ts`): read on opening, then only when a plan has run or changed, since a read starts Kopia. Missing drive: "history unreadable", with « Réessayer » (Retry) on the backup's page.
- **5-step creation wizard** (Type, Content, Destination, Frequency, Confirmation): personal folders offered in one click (`suggested_folders`, follows the OneDrive redirection), then the computer's other drives to back up whole (not the system one; a chosen drive is greyed out as a destination, 27/11/2026), estimated size (`sources_size`), **choice of a drive** rather than a path (`drives.rs`: letter, name, free space; external drives first, system drive flagged), folder created automatically (`<drive>\Sauvegardes\<name>` or `<drive>\Copies\<name>`), refusal of a copy too big for the drive (only a warning for a secure backup, which is compressed), password strength indicator and a mandatory "I wrote this password down" box, first run started right away by default.
- **Password checked at creation** (`Kopia::open_for_plan`, also when the destination changes): the Kopia connection kept from an earlier plan at the same place is forgotten first, otherwise another password was accepted and the plan failed at every run (fixed on 25/11/2026). Refusal: nothing is saved, the wizard clears the fields and asks for the password again (`OTHER_PASSWORD`).
- **Manual plans** (`Schedule::Manual`, « Une seule fois, maintenant », Just once, now): for a one-off copy or backup. No scheduled task, no monitoring, no alert (the user sees the result); the plan stays in the list to be run again in one click or deleted.
- Checked in a browser with fake data (light, dark, window at the 640 px minimum).
- Vocabulary: « Sauvegarde sécurisée » (secure backup, Kopia) and « Copie de fichiers » (file copy, mirror) in the interface; `protected`/`simple` in the code.
- **Title bar** (`title_bar.rs`, 30/11/2026): Windows' own bar is kept (moving, snap layouts, accessibility) but takes the app's colours (`--bg` background, text, border, light or dark buttons) instead of Windows' accent colour, and follows the light or dark theme. Windows 11 only; Windows 10 keeps its bar. A bar drawn by the app was ruled out: it loses snap layouts and part of the accessibility.
- **Layout**: content takes the full width of the window (no more maximum width, which left an empty band on the right on large screens, reported on 27/11/2026); only long texts keep a reading width, and reading or settings pages (Help, Settings) a centred 760 px column. Wider margins from 1600 px. Checked with fake data from 680 to 2560 px wide.
- **No scrolling over blank space** (30/11/2026): no fixed margin at the bottom of the page nor after the last element; the 32 px margin is only added if the content already overflows the window (`overflowing` class set by `App.tsx`). Before, the page scrolled 83 px over blank space when the content almost fit.
- **Other drives** (done, `coverage::drives`, command `drives_coverage`): the overview's right-hand column, « Autres disques » (Other drives), lists the drives other than the system one (nor Google Drive's virtual drive, already offered as an online service), with their free space (gauge) and their state (same computation as for a folder: "Partly" if one of their folders is backed up). A drive holding a backup's destination is flagged « Reçoit … » (Receives…) and is not offered. In « Mes dossiers » (My folders), section « Autres disques » (Other drives), each drive expands like a folder. A backup of a whole drive is named after its label ("Données") or its letter ("Disque D").
- **The computer's folders** (done, `coverage.rs`; summary in the overview, detail in « Mes dossiers », My folders, `Computer.tsx`): what is backed up or not, folder by folder, rather than plan by plan. A list, not a tree (judged too heavy): personal folders, then other folders already chosen in a plan. For each, the best protection level: Protected (working automatic secure backup) > Copied > Soon (no success yet) > Late > One-off copy > Partly (only subfolders; the row expands to show them) > Not backed up. A parent source folder (the whole profile) covers the personal folders it contains. Each folder's size is computed one at a time in the background, kept for the session. Downloads is listed but never flagged as missing (its content can usually be downloaded again).
  - **Real tree** (`browse.rs`, command `folder_children`): each row expands to show its real subfolders, recursively, loaded on demand one level at a time (case-insensitive sort, cap of 500, hidden/system folders, links and junctions ignored, unreadable folder kept). Each subfolder has its state, inherited from any plan backing up a parent folder (`coverage::entry_for`). A folder with files directly at its root says so: backing up a subfolder does not cover them.
  - **« Sauvegarder » (Back up: secure, recurring) and « Copier » (Copy) buttons on each uncovered folder.** They open the **shortcut** wizard: type and folder known, start at the Destination step, drive of the last backup preselected (if plugged in and not the system drive), default frequency skipped (every day at 12:00 for a backup, once for a copy; « Modifier » link on the confirmation). Left for the user: confirm the drive, then the password (required) for a secure backup. Suggested name "Bureau - Projets" for a subfolder of a personal folder. « Tout ajouter » (Add all, several folders) goes through the full wizard.
  - Known limit: two folders with the same name created at the same place (two "Photos") target the same destination folder; creation is refused with a message, the user must rename at the confirmation.
- Limit: a never-backed-up folder outside the personal folders (`C:\Projets`) does not appear; that will be the job of smart selection.
- **Built-in help** (done, « Aide » tab, at the bottom of the sidebar with Settings): the user documentation, as expandable questions grouped by theme (getting started, day to day, recovering, password and security, what is not backed up, managing backups), with a search that ignores accents and case. **In French and English** (`Help.tsx` and `HelpEnglish.ts`, same questions in the same order, language switch on the help page, remembered on that computer; Windows' language by default). The English help quotes the French button names followed by their meaning, since the screens are French only. No separate documentation: it lives in the app, so offline and matching the version. **The answers quote values from the code**: alert delays (2 and 9 days, `store.rs`), reminder every 20 h (`alerts.rs`), default version retention (last 10, 7 days, 4 weeks, 12 months, `KeepRules::one_year`), 30-day bin (`mirror.rs`), exclusions (`exclusions.rs`). Any change to these values must be carried over into both help files.

### Passwords: a single place
A plan's password only exists in the OS keychain, under our control. Kopia, by default, saves the password in the Credential Manager (seen during tests): all `repository create|connect` commands therefore pass `--no-persist-credentials`, and a test guarantees it. The password is given to Kopia at each call through an environment variable.

### engine: driving Kopia
- Kopia is started as a **child process** with `--json` and a `--config-file` of the app's own (never the user's Kopia config).
- One Kopia repository per destination.
- Operations used: `repository create/connect`, `snapshot create/list/verify`, `ls`, `restore`, `policy set` (exclusions, retention).
- Later, we can move to `kopia server` (REST API) if driving the CLI becomes limiting.

### smart: smart selection
Principle: **suggest, never impose**. The user sees categories with their estimated size and unticks what they want.

- **Included by default**: Documents, Desktop, Pictures, personal Videos, Music, Downloads (optional), local mail, browser profiles (bookmarks), notes, project folders.
- **Always excluded**: system, installed programs, caches, temporary files, recycle bin, `node_modules`, `.cache`, build folders, cloud-sync files already backed up elsewhere.
- **Signals**: known location, file type created by the user, recent modification date, not reproducible (a document cannot be downloaded again, an executable can).
- Parallel scan (file listing without reading content), with estimated size and duration shown before starting.

**Done: dependencies and caches always excluded (`exclusions.rs`).** Observed on a real developer Desktop: 237,000 files, 177,000 of them in `node_modules`. The first backup kept Windows Defender at full load, as it scans every file read by Kopia and then every block written. Rules, the same for both modes:
- folders with a name specific to a tool (`node_modules`, `__pycache__`, `.venv`, `.next`…), at any depth, any case. Never a generic name (`build`, `dist`, `target`, `cache`): a user's folder could be called that. Never a folder mixing caches and settings: `.gradle` was removed, because the one in the user folder holds `gradle.properties` (signing keys, credentials); the rule is removed from repositories where an earlier version had set it (`OBSOLETE_DIR_NAMES`);
- folders holding a valid `CACHEDIR.TAG` (Cargo's `target`, among others). Kopia already does this by default, and now the plain copy does too.

**Whole drive** (04/12/2026): at the root only, Windows system items (`System Volume Information`, `$RECYCLE.BIN`, `pagefile.sys`, `swapfile.sys`, `hiberfil.sys`, `DumpStack.log.tmp`) are skipped; without this every run failed on the unreadable folder. Copy: `exclusions::is_drive_root`. Kopia: anchored rules (`/…`) in the **global** policy, because rules set on a folder **replace** the global rules instead of adding to them (observed with Kopia 0.23.1, the first fix turned the other exclusions off). For a protected backup these names are therefore also skipped at the root of an ordinary folder. Checked on a virtual drive (`subst`), copy, versions and Kopia; not on a real drive with a forbidden system folder.

Protected backup: rules added to the repository's global policy before each backup, only the missing ones (no needless write to the repository). A failure does not stop the backup but is added to its result message, the only visible place for a scheduled backup. The `CACHEDIR.TAG` is only opened if it appears in the folder listing already read (no blind open per folder, costly on a network drive). Versions made before the rule keep these folders until they expire. Plain copy: an excluded folder counts as present, so a copy made before the rule stays in place instead of going to the bin. The wizard's size estimate applies the same rules. Not yet: exclusions chosen by the user.

Compression (same global policy, same moment): `zstd-fastest`, turned on only if the repository has none, which is Kopia's setting at creation; another choice made on the repository is respected. It only applies to data stored afterwards, nothing is stored again. Until 25/11/2026 backups were not compressed, although the interface said they were.

### mirror: plain copy (done, `mirror.rs`)
Plan of type `simple`: no Kopia, no password, no keychain. Same scheduling, same statuses and same alert as protected plans.
- **One folder per plan** (`Wizard.tsx`): `<drive>/Sauvegardes|Copies/<name>`, `<service>/Kagibi Backup/…`, and for a hand-picked folder `<folder>/<name>`, unless it already holds a backup (`is_backup_folder`: Kopia repository or `_copie-simple`), in which case it is used as is to avoid nesting.
- Destination without versions: one folder per source (`Documents/`, `Photos/`…) + `_copie-simple/` (marker that the folders belong to the plan, bin). Folder names come from the marker (source path → name mapping), never recomputed: adding or removing a folder renames nothing, a folder added back gets its own again. A name reserved by another plan at the same place is refused, even before its first copy.
- Incremental: size + modification date (2 s tolerance for FAT), date preserved. Copy under a temporary name then rename: a drive unplugged midway never leaves a truncated file.
- **Never a direct deletion**: what disappears from the source is moved to `_copie-simple/supprimés/<date>/`, purged after 30 days.
- Safeguards: refusal of a destination folder already filled, of a destination that is not the plan's (drive replaced), of a source unreadable or emptied while the copy holds files. Never any bin move under a source folder that could not be read fully. Missing destination = failure, never created.
- Skipped without failing the plan: files open elsewhere (tried again at the next run), OneDrive "online only" files (never downloaded), shortcuts/links. Disk full: immediate stop.
- Accepted limit without versions: a modified file is **replaced**, so a file encrypted by ransomware ends up in the copy. Hence the warning in the interface and the advice to pair it with a protected backup.
- Estimate of the first copy's size compared with the free space of the drive chosen at creation. Not yet: very long paths not tested.

#### Versions of a copy (`mirror/versions.rs`, option off by default, `Job::versions`)
One dated folder per version at the root of the destination, each showing all the files. The earlier form (old contents in `_copie-simple/versions/`) was replaced on 26/11/2026, before any plan used it.
- **User's choice** (`VersionMode`): *light version* (default): an unchanged file (size + date) is a **hard link** to the previous version, set read-only since changing a shared file would change it everywhere; falls back to a copy, reported, if the drive cannot link (FAT, exFAT, some NAS) or at the NTFS limit of 1023 links. *Full copy*: everything is copied again from the source.
- A run first lists what the version will contain, without writing anything: nothing changed = no version. Unreadable source or folder, emptied source, open or "online only" file: taken from the previous version (and the failure is reported when it is one).
- Only the versions recorded in the marker (`versions`) are listed, reused and deleted; the one being written is recorded (`building`) and deleted at the next run if it was left unfinished. Written straight under its final name: renaming a folder easily fails on Windows when an antivirus is reading files in it.
- Purge only after a run without errors, never the latest; the duration counts from when a version was **replaced**, so any moment of the period can be gone back to. An expired or unfinished version **leaves the list before being deleted** (`discard` in the marker): an open file never leaves a half-empty version listed, and blocks no run; deletion is retried at each run. Read-only files: Rust's fast path on NTFS; otherwise (FAT, exFAT, NAS) protection lifted then restored through a handle open on the file, so the other versions sharing it stay protected. **This fallback could not be exercised on a real FAT drive** (NTFS accepts the fast path).
- Resuming an interrupted « Avant les versions » (Before versions) move: only into the recorded version (`adopting`), never guessed from folder names (review of 26/11/2026).
- Turning it on for an existing copy: its folders are moved into « Avant les versions ». Turning it off: the copy starts again at the root, refused if those folders already hold something; the versions stay.
- Checked on 26/11/2026 on the development PC's NTFS drive with the built program (5,001 files, 260 MB): next light version +3 MB, full version +267 MB, a version copied elsewhere is complete and independent. **Not checked**: exFAT, NAS, online synced folder.
- The versions' space is not counted in the estimate at creation (the interface gives the size per full version).

### carry: exporting a backup (done, `carry.rs`, `Carry.tsx`)
"Export" = copying the **whole** backup elsewhere (another drive, a stick), to carry it or keep a spare; not to be confused with exporting one version as readable files, which is "Recover". Decided on 26/11/2026.
- Secure backup: `kopia repository sync-to filesystem` into a new folder (`--times`, `--parallel=4`): a second, identical, encrypted repository with all versions, which opens through « Un autre disque de sauvegarde » (Another backup drive) with the same password (tested with another Kopia configuration, and refused with another password).
- File copy: its current content (`mirror::current_folders`: the root, or the latest version), as independent files (read-only removed, dates kept). Not the old versions: in light mode each would be copied in full.
- Always a new folder named after the plan (" (2)" if it exists), deleted if the export fails; refused inside the backup itself, without the needed space (50 MB margin), and while the plan runs: its lock is held for the whole export, a scheduled backup falling at that moment does not run ("already running").
- One-page dialog: which backup (size), where (drives, or a folder), warning if it is the backup's own drive; during the export, elapsed time (no counter); at the end, the folder and how to use it. Also from a backup's page, « Exporter cette sauvegarde » (Export this backup).
- Limits: no progress counter; the export is not kept up to date (it must be redone); not tried on a real USB stick.

### edit: changing a plan (done, `edit.rs`)
Name, folders, destination, frequency and versions; neither the type nor the password. The interface reopens the wizard on its summary.
- Refused while the plan runs (same lock as the run). Order: schedule, destination, save; a failure restores the previous schedule.
- Only **added** folders must exist: changing the time does not require plugging the drive in.
- Destination changed: prepared as at creation (copy: empty folders, or the same plan's marker taken over; protected: repository opened with the plan's password, or created). Nothing is moved or deleted in the old one.
- Destination changed or folder added: the last result is forgotten (it does not apply to them). Any change other than the name and versions restarts the alert delay (`Job::changed_at`).
- Versions of a protected backup (option, `Job::retention`; « Garder les anciennes versions », Keep old versions, unticked = last version only and no other rule, the earlier ones deleted at the next run): Kopia policy **per source folder**, checked before each backup (`Kopia::ensure_retention`, no option: one year, i.e. Kopia's global values with 12 monthly versions and no annual one). If it cannot be applied, the folder is not backed up, so nothing is deleted by mistake. No hourly rule when the user chooses. The interface only asks one question, "how far back do you want to be able to go?" (1 month, 6 months, 1 year recommended = no setting, 3 years, 10 years; values in `VersionOptions.tsx`) with a timeline of what can be recovered; five numeric fields were tried and dropped, too hard to understand. Two protected plans at the same place on the same folder must have the same setting.

### progress (done, `progress.rs`)
Exact counter, no time left. **Decision** (25/11/2026): a bar with a duration announced within ±10 % was requested, then dropped after measurements on the development PC: the same backup of 12,000 new small files takes about 11 s on the first run and 1 s afterwards, including with the Windows file cache emptied (the cost of the first open, most likely the antivirus), and that cost itself varies.
- Counting first without reading (`mirror::scan_backed_up`), then: copy, one call per file processed (`mirror::run_with_progress`); backup, Kopia's progress lines (`--progress`, "N hashed" + "M cached", sizes rounded to 0.1 MB).
- Written to `running/<id>.progress.json`, deleted at the end; the window reads it every second (`jobs_progress`), which also shows the scheduled task's runs. A plan is only "running" if its lock is held; `run_job` retries the lock for a moment so as not to mistake that peek for another run.
- Limit: in a copy, a large file only counts once finished.
- **Can be turned off** (setting `progress`, on by default, with the warning that it can make runs longer): no counting first, no progress asked of Kopia; the file is only written at the start (`detailed: false`) so the window still shows "running since …". Measured on 25/11/2026 on 20,000 files already in memory: less than 0.2 s difference; not measured on a slow drive, network or uncached file listing.

### verify: checking backups (done, `verify.rs`)
Knowing you can restore before you need to. **Protected backup**: `kopia snapshot verify --sources=… --verify-files-percent=20`: everything the latest versions announce exists, and 20 % of the files, picked at random, are read back in full and compared with their hash. Kopia's pick is random: after 5 runs, 1 − 0.8⁵ ≈ 67 % of the content has been read back, and ≈ 89 % after 10, with no guarantee for the rest. **File copy**: no hash is kept, so the copy is compared with the original folders (presence, size, date), then 20 % of the files are read back in full (20 GB at most per run), **in rotation** (`fnv1a(path) mod 5 = day mod 5`): every file is read back once every 5 runs, none missed; what changed since the last backup (within 2 minutes) is not held against the copy.
- **Finding (15/12/2026)**: Kopia keeps a cache of the data it writes or reads, and `snapshot verify` reads from that cache: a repository block damaged by hand passed the check. The read-back therefore goes through a throwaway connection with an empty cache (`Kopia::verify_fresh`, in `running/<id>.verify`, deleted afterwards). `kopia cache clear` does not do (it failed on Windows).
- When: on demand ("Vérifier maintenant" button), and at most once a day (20 h apart, so a run that falls a few minutes earlier is not skipped) for automatic plans, at the end of a successful scheduled run (`--run-job`); a weekly plan is therefore checked once a week, at its own pace; tried again the next day, or after a new backup, if it found a problem. **Decision**: not in the monitoring task, which is limited to 10 minutes. Can be turned off per plan (`verify`, on by default).
- Same lock as the backup: never both at once. The counter carries `verifying`: an abrupt stop is not recorded as a backup failure. Result in `status/<id>.verify.json`, deleted if the destination changes. No result (drive missing, password refused, plan running): nothing recorded. An unreadable repository is a result: a failure.
- A problem found: `verify` alert (see `alerts`), plan not "protected" in the coverage. **Decision**: no automatic repair; the message says what to do (a new copy for a copy; another drive for a protected backup, which does not re-upload content it believes it already has).

### destinations

**Done: online services through their synced folder (`cloud.rs`).** The wizard offers, under « En ligne » (Online), the folders of OneDrive, Google Drive, Dropbox, Nextcloud and iCloud Drive; the backup goes into `<folder>\Kagibi Backup\Sauvegardes|Copies\<name>` and the service's app uploads it. No account, no token, no API: nothing to register with the providers. A secure backup arrives there encrypted by Kopia (consistent with the "zero knowledge" promise).
- Detection from what the service's app writes, never from a folder's mere presence (a `OneDrive` folder often remains after the account is signed out, as on the development machine): OneDrive accounts in the registry (`HKCU\Software\Microsoft\OneDrive\Accounts\Personal|Business1-9\UserFolder`), Dropbox's `info.json`, `localPath` in `nextcloud.cfg` (with or without virtual files), the "Google Drive" virtual drive (streaming mode, hidden from the drive list so it does not appear twice) or the profile's `Mon Drive`/`My Drive` (mirror mode), `%USERPROFILE%\iCloudDrive`. macOS: `~/Library/CloudStorage` and iCloud, untested.
- Warnings shown when chosen: unencrypted copy at the service; until upload is finished, the backup only exists on the computer; space taken on the local drive (or on the account, Google Drive streaming), compared with the estimated size; for a secure backup, do not set the folder to "online only" (Kopia reads back part of its files for repository maintenance; the copy never reads back what it copied).
- The shortcut wizard reuses the last backup's synced folder, or else its drive.
- Limits: the app cannot tell whether upload is finished (the overview says "succeeded" as soon as the local write is done); a service signed in but paused is not detected. Later: direct connection without the service's app, through rclone (handled by Kopia, `repository create rclone`) or through S3/WebDAV for Kagibi Drive.

- **Offline**: external drive, USB stick, NAS (path or network share). Detection of the drive being plugged in.
- **Online**: Backblaze B2 / S3 / SFTP first; Google Drive, OneDrive, Dropbox through rclone next.
- The hardest point for the experience: connecting a cloud account without the user seeing a single technical word.

### health: drive condition (done, `health.rs`, `Disks.tsx`)

- **No administrator rights** (07/12/2026): each drive is opened without access to its content, then queried (`IOCTL_STORAGE_QUERY_PROPERTY`, `IOCTL_STORAGE_PREDICT_FAILURE`). An NVMe drive gives its full health log; others, only their own prediction and sometimes their temperature. No answer: "unknown", never "good".
- The “Comprendre ces informations” dialog (`DisksGuide.tsx`, French and English) repeats the thresholds of `health.rs` and `smart.rs`: change them together.
- A notification (daily watch and end of backups) only for "replace".
- Checked on the development PC's internal NVMe SSD. **Not checked**: a SATA drive, a USB drive, a drive that is actually failing (alert cases are tested on made-up logs).
- **Detailed analysis on demand** (08/12/2026, `smart.rs`): the app restarts its own program as administrator (`--smart-report`, Windows permission each time, never in the background). That process runs only the `smartctl` shipped beside it and sends the answers back over a local connection protected by a token; it writes no file and receives no path or command.
- `smartctl` 7.5 (GPL, a separate program) is fetched by `scripts/fetch-smartctl.ps1`, checksums verified. It is **not signed**: an antivirus may distrust it. Bundling CrystalDiskInfo was ruled out: administrator rights, and a windowed application.
- **Not checked** for the analysis: the real permission prompt (tested without elevation) and the release installer that contains `smartctl`.

### secrets
- Repository password stored in the OS keychain (Windows Credential Manager, macOS Keychain).
- **Recovery key** to print or save at creation. Lost password = lost data: the interface must say so clearly.

### scheduler and health
- A backup must run with the app closed: Windows scheduled task / launchd on Mac, plus an icon in the system tray.
- Alert if no successful backup for N days (the weak point of most tools). **Done**, on two levels:
  - In the window: red banner (2 days for a daily plan, 9 for a weekly one).
  - **Outside the window** (`alerts.rs`, `notify.rs`): system notification. Two triggers: the end of each scheduled run (failure reported right away), and a shared monitoring task (`Kagibi Backup\Watchdog`: `app --check-alerts` every day at 11:00, caught up at power-on if the time was missed; no more logon trigger since the Defender incident, see "Distribution"; on macOS the agent keeps `RunAtLoad`) for cases where nothing runs anymore (task deleted, PC off for days, drive never plugged back in). One alert per plan (the most serious: late > failure > schedule gone), never repeated within 20 h, grouped into a single notification beyond 3, raised again as soon as a solved problem comes back. On/off setting and test button in the interface. The monitoring task is recreated at launch if it is missing or outdated, and removed when the last automatic plan disappears.
  - Identity: once the app is installed, the notification is sent under the app's name (the Start menu shortcut created by the installer carries the identifier `cloud.kagibi.backup`); otherwise (development, portable build) under the "Windows PowerShell" identity, the only one Windows accepts then. **Checked in the installer script, not yet through a real installation.**
  - Limits: clicking the notification does not open the app; macOS (`osascript`, launchd) untested.
- **Sleep** (04/12/2026, `awake.rs`): during a run or an export, a Windows power request "system required" + "execution required" (the latter avoids suspension in Modern Standby). Cause observed on the development PC: the laptop, asleep on battery, woke for a few seconds to go into hibernation ("Standby Battery Budget Exceeded"); the catch-up run started at that moment and stayed frozen for up to three days, with no other run in between. The request cannot help against a closed lid or that battery budget: **not checked** on such a real case.
- **Interrupted run**: a counter left with no lock (`running/<id>.progress.json`) is recorded as a failure (`Store::record_interrupted`, read by the window and the monitoring), unless a result was saved since it started.
- **Catch-up** (07/12/2026, `catchup.rs`): observed on the development PC, 24 minutes after waking from sleep the Task Scheduler had restarted none of the missed tasks despite `StartWhenAvailable`. The open window therefore looks every minute and starts `app --catch-up` (windowless, it outlives the window), which runs the late plans one after the other: last planned time passed by 5 minutes, with no success since. A failure is retried after an hour; a missing destination is not attempted. A success on the same day (since the plan was last changed) stands for that day's run: the system task (`--run-job`) does not run again, otherwise a morning catch-up would be followed by a second backup at the planned time. **Decision**: no trigger at logon or on wake (Defender incident, see "Distribution"); with the app closed, only the Task Scheduler acts. Disabled in development.
- **Start with Windows** (07/12/2026, `autostart.rs`): a setting, **off by default**. Writes the `Kagibi Backup` value of the user's `Run` key with `--minimized`; it shows up in Windows' startup list, and the checkbox reflects it being switched off there (`StartupApproved`). Never rewritten without a click; removed on uninstall (`windows/hooks.nsh`). **Not checked**: how Windows Defender reacts on the installed version, and the line added to the uninstaller.
- A single run at a time per plan (`Store::lock_run`, a file lock in `running/`): the scheduled task and the window's button cannot start the same plan at once. The second run answers "already running" and records nothing. The lock goes away with the process, even after a crash. If the lock cannot be taken, the backup runs anyway.
- A single window (`tauri-plugin-single-instance`): reopening the app brings back the window already open. Windowless starts (`--run-job`, `--catch-up`, `--check-alerts`) are not affected.
- Periodic automatic check: restore a sample of files into a temporary folder and compare.

## Distribution (Windows: installer done, first trial blocked by Defender)
- Kopia is a bundled program (Tauri sidecar) placed next to the app (`kopia.exe`), version and SHA-256 sum pinned in `scripts/fetch-kopia.ps1`. Apache 2.0 licence shipped with the app (`licenses/`). The installed app never uses a Kopia taken from the PATH.
- NSIS installer, in French, ~14 MB, **in Program Files** (administrator permission asked once; the app then runs without privileges, and so do its tasks). Uninstall: removes the `Kagibi Backup\` scheduled tasks (except during an update); touches neither the backups nor the passwords in the keychain. Careful: Tauri's uninstall page offers a "delete the app's data" box (unticked by default) that would erase the list of plans.
- **Windows Defender incident (22/11/2026)**: first trial of the installer (then "per user", in `AppData\Local`). 30 s after installation, detection `Behavior:Win32/Persistence.A!ml` (machine-learning behavioural detection, not a virus signature): Defender removed the app, its shortcut, the uninstall entry and the 3 scheduled tasks. Likely cause: an unsigned, unknown executable installed in `AppData` that, on its first launch, rewrites scheduled tasks to restart itself, one of them at every logon. Measures taken:
  - no more systematic rewrite of tasks at launch: a task is only rewritten if it starts another copy of the app (`scheduler::task_state`, reading the saved XML);
  - monitoring without a logon trigger (catch-up of the daily trigger instead); the old definition is replaced once;
  - installation in Program Files;
  - a « Réactiver » (Reactivate) button to recreate, at the user's request, a task that disappeared (never silently).
  Nothing guarantees this is enough: only **code signing** (and the reputation it builds) solves the problem for good. To do before any release, with a false-positive submission to Microsoft if needed.
- **Development** (04/12/2026): `npm run tauri dev` shares the installed version's data. It never rewrites tasks at start-up, and a task created or changed from development points to the installed version (`scheduler::task_exe`): without this, the real scheduled backups started running `target\debug\app.exe` (observed on the development PC).
- A deleted plan task is deliberately not recreated automatically (its disappearance must stay visible).
- Known limit: `Kagibi Backup\Watchdog` has the same name for all accounts on a PC; two users of the app on one PC would replace each other's monitoring. Uninstalling (as administrator) removes the `Kagibi Backup\` tasks of all accounts.
- **Name and identifier (decided)**: product "**Kagibi Backup**" (Kagibi range, with "Kagibi Drive"; planned tagline: « Tes fichiers, à l'abri », Your files, safe), identifier `cloud.kagibi.backup` (the `kagibi.cloud` domain reversed; it does not change if the displayed name evolves). They are used for: the data folder (`%APPDATA%\cloud.kagibi.backup`), the keychain service, the Start menu shortcut and the notifications' identity, the `Kagibi Backup\` folder of the Task Scheduler and the launchd agents. The change (from `com.backup.app` / « Sauvegarde », 22/11/2026) left the old folder's test data orphaned: no user data existed yet. To check before any release: trademark availability (INPI, classes 9 and 42). The installed executable is called `Kagibi Backup.exe` (`mainBinaryName` in `tauri.conf.json`); in development it stays `app.exe` (Cargo package name). Changing this name is safe for existing plans: at start-up, a task pointing to another program is judged outdated and rewritten to the new one.
- **Automatic updates** (`updates.rs`, `tauri-plugin-updater` module): the app reads the `latest.json` of the GitHub repository's latest public Release (`updates::ENDPOINT`, …/releases/latest/download/latest.json, chosen on 27/11/2026: nothing to host; the repository must stay public and never be renamed), and compares with its version (the one in `Cargo.toml`, the single source). Check when the window opens then every 6 h (banner, « Plus tard », Later, only lasts for the session), and in the daily `--check-alerts` monitoring (notification, once per version, `update.json`), which reads the file with reqwest since it runs without Tauri. Installation only on click, refused during a backup (locks of all plans held until closing); the module checks the signature (public key `updater-key.pub`, built into the program), starts the installer in passive mode with `/UPDATE` (tasks kept, `hooks.nsh`), which restarts the app. Machine-wide installation: Windows asks for permission at each update. Publishing: one Release per version, created as a draft then made public at once, by `scripts/release.ps1 -Publish` or automatically when a `v<version>` tag is pushed (`.github/workflows/release.yml`, signing secrets in the repository), see README. Empty key: everything is disabled. Limit: a scheduled backup starting during the few seconds of installation would be stopped by the installer (Kopia resumes cleanly at the next run).
- Not yet: code signing, update key (to be created by the repository owner), automatic publishing never run yet, full inventory of the dependencies' licences, final icon, macOS.

## Technical points not to underestimate
- **Locked files** (Outlook, databases) on Windows: plan for the VSS service. Check whether Kopia handles it directly before implementing it ourselves.
- **macOS**: "Full Disk Access" permission, signing and notarisation (paid Apple Developer account).
- **Windows**: code signing, otherwise the SmartScreen warning scares users.
- **Very long paths**, non-compliant file names, symbolic links, "on demand" cloud files (OneDrive) that must not all be downloaded at once.
- A **physical Mac** is needed to test the macOS experience seriously (CI can build, not validate use).

## Roadmap

| Phase | Content | Success criterion |
|---|---|---|
| 0. Prototype | Tauri + Kopia sidecar: create a repository, back up a folder, list, restore | Full backup → restore cycle proven on Windows |
| 1. MVP | Manual selection → external drive, scheduling, browsing versions, restore, missing-backup alert | A relative uses it without help |
| 2. Smart selection | Drive scan, categories, estimate | Relevant suggestion with no manual setting |
| 3. Online | B2 / S3 / SFTP, then rclone (Drive, OneDrive, Dropbox) | Cloud backup without a technical word |
| 4. Mirror | Preview, incremental copy, `_supprimés` folder | Target drive readable without the app |
| 5. macOS | Build, permissions, notarisation, real tests | Parity with Windows |
| 6. Small circle | Signed installer, automatic updates, user feedback | 5 to 10 people in real use |

## Later
- System backup able to restart the machine (disk image, VSS, APFS snapshots, rescue media).
- Hosted offer (account, storage, billing).
- End-to-end encryption with sharing between devices.
