// English version of the built-in help (`Help.tsx`). Same questions, in the same order:
// any change to one language must be made in the other.
//
// The app's screens are in French for now, so button and screen names are quoted in
// French, followed by their meaning.

import type { Section } from "./Help";

export const ENGLISH: Section[] = [
  {
    title: "Getting started",
    items: [
      {
        q: "Secure backup or file copy: which one should I choose?",
        a: [
          "The secure backup (“Sauvegarde sécurisée”) is the right choice in almost every case:",
          "- it keeps the old versions of your files (unless you turn this off): you can go back in time after a mistake, a deletion or a virus;",
          "- it is encrypted with your password: someone who finds the drive cannot read your files;",
          "- it takes little space: data is compressed, and an unchanged file is never stored twice.",
          "The file copy (“Copie de fichiers”) reproduces your folders as they are, readable on any computer without the app. Handy to carry photos around or give them to someone, but without old versions (unless you turn the option on): a damaged file replaces the good one in the copy.",
        ],
      },
      {
        q: "Where should I store my backups?",
        a: [
          "On something other than the computer itself: an external hard drive, a large USB stick, a network drive (NAS) or an online service (OneDrive, Google Drive, Dropbox, Nextcloud, iCloud Drive).",
          "Avoid another partition of the same drive: if the computer's drive fails, the backup goes with it.",
          "For precious files, ideally keep two backups in two different places, for example a drive at home and an online folder.",
        ],
      },
      {
        q: "Which folder is created at the destination?",
        a: [
          "Each backup has its own folder, named after it:",
          "- on a drive: “Sauvegardes\\Name” (secure backup) or “Copies\\Name” (file copy);",
          "- in an online service: the same, inside the “Kagibi Backup” folder;",
          "- with “Choisir un dossier précis…” (Choose a specific folder…): a folder named after the backup is created inside the one you choose. If you choose the Desktop for a backup called “Photos”, it goes into “Desktop\\Photos”.",
          "Exception: if the chosen folder already holds a backup, it is used as it is. The folder that will be used is shown below the list of destinations.",
          "Renaming a backup does not rename its folder.",
        ],
      },
      {
        q: "Backing up to OneDrive, Google Drive, Dropbox…",
        a: [
          "If the service's app is installed on the computer, its synced folder appears in the wizard, under “En ligne” (Online). The backup is written to a “Kagibi Backup” folder inside it, then the service's app uploads it. There is no account to connect in Kagibi Backup.",
          "- A secure backup reaches the service already encrypted: the service cannot read your files. A file copy arrives unencrypted.",
          "- Keep the service's app open and signed in: until it has finished uploading, the backup only exists on this computer.",
          "- The backup also takes space on the computer's drive (except Google Drive in “streaming” mode, where your account's space counts).",
          "- For a secure backup, do not set the “Kagibi Backup” folder to “online only”: later backups would be much slower.",
          "A service does not show up? Check that its app is installed and signed in, then click “Actualiser” (Refresh). You can also pick its folder with “Choisir un dossier précis…” (Choose a specific folder…).",
        ],
      },
      {
        q: "How do I create my first backup?",
        a: [
          "Click “Créer une sauvegarde” (Create a backup) at the top of the “Vue d'ensemble” (Overview), or “Nouvelle sauvegarde” (New backup) in the left bar, then follow the steps: the type, the folders, the destination, how often and, for a secure backup, the password.",
          "At the folders step, your personal folders are offered in one click, then the computer's other drives (internal drive, external drive, USB stick, network drive) to back them up whole. “Autre dossier…” (Other folder…) lets you pick any folder, on any drive. A chosen drive cannot receive its own backup: it is greyed out at the destination step.",
          "If the chosen folder already holds a backup protected by another password, nothing is created: type that backup's password again, or choose another folder.",
          "You can also start from the “Vue d'ensemble” (Overview): click “Ajouter” (Add) next to a folder, or “Voir les sous-dossiers” (Show subfolders) to protect only part of it with “Sauvegarder” (Back up) or “Copier” (Copy).",
        ],
      },
    ],
  },
  {
    title: "Day to day",
    items: [
      {
        q: "Do I have to keep the app open?",
        a: [
          "No. Automatic backups are handed to the Windows Task Scheduler: they start at the planned time even when the app is closed, without opening a window.",
          "The computer only needs to be on and your Windows session open. If the planned time was missed (computer off or asleep), Windows starts the backup again by itself, but not always right away.",
          "To catch up without waiting, open the app: while it is open, it starts the late backups, one after the other. You can then close it, they carry on. After a failure it tries again an hour later; if the destination drive is not plugged in, it waits until it is.",
          "One backup a day is enough: if it has already succeeded during the day, as a catch-up or with the button, the planned one does not run again.",
          "To have this done as soon as the computer starts, turn on “Lancer au démarrage de Windows” (Start with Windows) in “Réglages” (Settings): the app opens minimized in the taskbar. Leave it minimized, because waking from sleep does not start it again.",
        ],
      },
      {
        q: "How far along is my running backup?",
        a: [
          "While a backup or a copy runs, even an automatic one, the app shows how many files and how much data have been processed out of the total counted at the start, and the time elapsed. Unchanged files count: they are checked.",
          "The time left is not shown: the same job can take ten times longer from one run to the next (antivirus scanning new files, drive, network), so an estimate would be misleading.",
          "While a very large file is being copied, the counter only moves once that file is done.",
          "Counting the files can make backups and copies longer, especially with many files on a slow drive or a network. You can turn the counter off in “Réglages” (Settings), “Afficher le compteur d'avancement” (Show the progress counter): only the elapsed time is shown then.",
        ],
      },
      {
        q: "What do the folder states mean?",
        a: [
          "- “Protégé” (Protected): a regular secure backup covers this folder;",
          "- “Copié” (Copied): a regular file copy covers it (unencrypted, no password);",
          "- “Bientôt sauvegardé” (Backed up soon): the backup exists, its first run has not happened yet;",
          "- “En retard” (Late): the last successful backup is too old, see the “Vue d'ensemble” (Overview);",
          "- “Copie ponctuelle” (One-off copy): copied once, on demand, never updated since;",
          "- “En partie” (Partly): only some subfolders are backed up;",
          "- “Non sauvegardé” (Not backed up): nothing protects this folder.",
          "The “Vue d'ensemble” (Overview), in the “Autres disques” (Other drives) column, also lists the computer's other drives (internal drive, external drive, USB stick, network drive), with the same indication. A drive that already receives your backups is flagged (“Reçoit …”, Receives…, “Destination”) and is not offered for backup. In “Mes dossiers” (My folders), each drive expands so you can pick only some of its folders.",
        ],
      },
      {
        q: "When am I told about a problem?",
        a: [
          "A Windows notification appears, even with the app closed, when an automatic backup fails or has not succeeded for too long: more than 2 days for a daily backup, more than 9 days for a weekly one. One day with the computer off therefore does not trigger an alert.",
          "As long as the problem lasts, the notification comes back at most once every 20 hours. Backups that only run on demand never trigger an alert.",
          "You are also warned when the check of a backup finds a problem (see “Are my backups checked?”).",
          "You can turn these notifications off and send a test one in “Réglages” (Settings).",
        ],
      },
      {
        q: "Are my backups checked?",
        a: [
          "Yes. A backup can be there but damaged: a wearing drive, a truncated file. To find out before you need it, the app checks every automatic backup at most once a day, at the end of a successful scheduled backup.",
          "For a protected backup, it checks that everything the versions announce is present, then reads 20 % of the files back in full, picked at random, and compares them with their hash. The pick changes every time: after 5 runs, about two thirds of the content has been read back, and nearly 90 % after 10. For a file copy, it compares the copy with the original files and reads 20 % of the files back in full, in turn: every file is read back within 5 runs.",
          "Nothing is written to your drive and nothing in the backup is changed. The result is on the backup's page, under “Vérification” (Check), where you can also run it on demand, or turn the automatic check off. It can take a long time on a large backup; you can keep using the computer.",
          "If a problem is found, a notification appears and the backup's page lists the files concerned. Nothing is repaired automatically. For a copy, run a new copy: the files concerned are replaced. For a protected backup, damaged data cannot be repaired: also back up to another drive, and look at the drive's state in “Mes disques” (My drives).",
        ],
      },
      {
        q: "My drive was unplugged when the backup was due",
        a: [
          "The backup fails and the “Vue d'ensemble” (Overview) says so. Nothing is written anywhere else: the app never creates a folder in place of a missing drive.",
          "Plug the drive back in, then click “Sauvegarder” (Back up) or “Copier” (Copy) next to the backup, or wait for the next planned run.",
        ],
      },
      {
        q: "My computer went to sleep during a backup",
        a: [
          "While a backup runs, the app asks Windows not to fall asleep on its own. This is not always enough: closing the lid, pressing the power button or a battery running too low still put the computer to sleep, and on battery Windows may override the request.",
          "A run put to sleep resumes where it was when the computer wakes, sometimes days later: until then, the next runs of that backup do not start. A run cut by a shutdown or restart is interrupted: the backup is then reported as failed, with the date of the run, and you can start it again.",
          "On a laptop, plug it in at the planned time, or choose a time when you use it.",
        ],
      },
      {
        q: "“La planification a disparu du système” (the schedule is gone from the system): what should I do?",
        a: [
          "The task that starts this backup automatically was removed from the Windows Task Scheduler, by hand or by an antivirus. The backup no longer starts on its own, but nothing is lost.",
          "Click “Réactiver” (Reactivate) next to the backup: the task is created again with the same schedule.",
        ],
      },
    ],
  },
  {
    title: "My drives",
    items: [
      {
        q: "What does the “Mes disques” (My drives) page say?",
        a: [
          "It shows what each connected drive says about its condition: “Bon” (Good), “À surveiller” (Keep an eye on it), “À remplacer” (Replace it) or “État non disponible” (Condition not available). A recent internal SSD also gives its temperature, health and running hours.",
          "Many external drives report nothing to Windows. The page then shows “Condition not available”.",
          "If a drive announces a failure, you get a notification.",
          "“Comprendre ces informations” (Understand this information), at the top of the page, explains each condition, reading and warning.",
        ],
      },
      {
        q: "What is the “Analyse détaillée” (Detailed analysis) for?",
        a: [
          "The “Analyser les disques” (Analyse the drives) button queries each drive more closely, including most external ones, and reports bad sectors, for example.",
          "Windows asks for your permission every time, because only administrators may read this. The analysis only runs when you ask for it.",
          "Some external enclosures do not answer, even to this analysis.",
        ],
      },
    ],
  },
  {
    title: "Getting my files back",
    items: [
      {
        q: "How do I find a lost file or an old version?",
        a: [
          "Click “Récupérer des fichiers” (Recover files) at the top of the “Vue d'ensemble” (Overview), or open the backup itself, which shows its timeline of versions. Choose the date before the problem, the folder to copy the files to (Downloads is suggested), then “Récupérer tous les fichiers” (Recover all files). The page goes step by step with “Continuer” (Continue); “Modifier” (Change) goes back to a choice.",
          "To take back only one file or a few folders, choose “Seulement certains fichiers” (Only some files): open the folders of that version, tick what you want (a ticked folder is taken whole), then confirm.",
          "Don't remember where it was? In the same window, type part of its name and press Enter, without minding accents or capitals. The search covers the version of the chosen date: a deleted file is found in an older version.",
          "What you recover is copied into a new folder, where you said, readable in File Explorer. The chosen files keep their folders there. Your current files and the backup are not changed.",
          "For one of your backups (all files or only some), you can also ask for “À leur emplacement d'origine” (To their original location). Whatever was missing goes back, and an identical file is not touched. If a file has changed since, it is kept and the old version is placed beside it, with its date in the name. If you tick “Remplacer les fichiers modifiés” (Replace changed files), the old version takes its place and the current one goes to the Recycle Bin. On a removable or network drive, which has no Recycle Bin, both versions are kept.",
        ],
      },
      {
        q: "How long are old versions kept?",
        a: [
          "One year with the default setting, spaced out more and more over time:",
          "- the last 10 versions, whatever their dates;",
          "- one per day over the last week;",
          "- one per week over the last month;",
          "- one per month over the last year.",
          "Older versions are deleted automatically to free up space.",
          "You can change this for each backup, when you create it or by editing it: at the question “Jusqu'où veux-tu pouvoir revenir en arrière ?” (How far back do you want to be able to go?), choose 1 month, 6 months, 1 year (recommended), 3 years or 10 years. The timeline below shows what you will be able to get back. The further back you go, the more space the backup takes. If you choose shorter than before, the extra versions are permanently deleted at the next backup.",
        ],
      },
      {
        q: "Can I keep no old versions at all?",
        a: [
          "Yes: when creating the backup or editing it, untick “Garder les anciennes versions” (Keep old versions). Only the latest backup is then kept, and it stays encrypted with your password.",
          "Careful: a file that is deleted, damaged or encrypted by a virus can no longer be recovered after the next backup. If you untick the box on an existing backup, the versions already stored are permanently deleted at the next backup; the space is freed later, not right away.",
        ],
      },
      {
        q: "And with a file copy?",
        a: [
          "The files are right there in the destination folder: open it with File Explorer (“Ouvrir”, Open, on the copy's page or in “Récupérer”, Recover). No software or password is needed.",
          "Without old versions, a modified file is replaced. A file deleted from your computer is not removed from the copy right away: it is set aside for 30 days in the “_copie-simple\\supprimés” folder.",
          "With old versions, see the next question.",
        ],
      },
      {
        q: "Versions of a file copy",
        a: [
          "Tick “Garder les anciennes versions” (Keep old versions) when creating the copy or by editing it. The destination then holds one dated folder per version, and each folder shows all your files as they were. The copy's page lists them, with “Ouvrir” (Open) next to each.",
          "- A version is only created if something changed since the previous one.",
          "- You choose how far back you can go: 30 days, 90 days, 1 year or no limit. A version is deleted once it has been replaced for longer than that; the latest always stays.",
          "- If a folder cannot be found or a file is open during the copy, the version takes what the previous one had.",
          "- When you turn the option on for an existing copy, its content is moved into a first version, “Avant les versions” (Before versions).",
          "- When you turn it off, the versions already made stay in place and are no longer deleted; the copy starts again separately, in a folder named after each copied folder.",
        ],
      },
      {
        q: "Light version or full copy?",
        a: [
          "- “Version légère” (Light version): a file that did not change is stored only once, even if it appears in every version. This takes little space. The files are read-only: if you changed one directly inside a version, every version sharing it would change.",
          "- “Copie complète” (Full copy): each version copies everything again. Versions are independent, but ten versions of 50 GB take 500 GB.",
          "Either way, you can copy a version folder to another drive or another computer: you get all its files, complete. After a light version, they stay read-only (folder properties, untick “Read-only”). Copying several versions at once elsewhere copies each file as many times.",
          "The light version needs a drive that can share files (NTFS, the usual format on Windows). On a drive or stick formatted FAT or exFAT, and on some NAS, everything is copied again: the copy's result says so. In a synced folder, the service probably uploads each version in full.",
        ],
      },
      {
        q: "My computer broke down or I got a new one",
        a: [
          "Install Kagibi Backup on the new computer, plug in the backup drive, then open “Récupérer” (Recover). On a computer without backups, opening a drive is offered straight away; otherwise choose “Un autre disque de sauvegarde” (Another backup drive) at the first step. Point to the backup folder and type its password: all versions are listed, whichever computer made them.",
        ],
      },
    ],
  },
  {
    title: "Password and security",
    items: [
      {
        q: "I forgot my backup's password",
        a: [
          "It cannot be recovered or bypassed, by anyone: that is what makes the backup unreadable for a thief. Write it down somewhere safe (password manager, paper kept at home).",
          "On the computer that makes the backup, it is kept in the Windows Credential Manager so that automatic backups work without you. As long as that computer works, backups and recoveries carry on. You will only be asked for it to open the backup from another computer.",
        ],
      },
      {
        q: "Am I protected against viruses and ransomware?",
        a: [
          "With a secure backup that keeps old versions, largely yes: if your files are damaged or encrypted by a virus, the earlier versions can still be recovered.",
          "A virus can however attack any drive plugged into the computer. For serious protection, unplug the backup drive between backups, or keep a second backup elsewhere.",
          "A file copy without old versions does not protect you: a file encrypted by a virus replaces the good one at the next copy. With old versions, the good file stays in the earlier versions, but these are ordinary files that a virus can reach on a plugged-in drive.",
        ],
      },
    ],
  },
  {
    title: "What is not backed up",
    items: [
      {
        q: "Are some folders left out?",
        a: [
          "Yes, the ones programming tools recreate on their own: node_modules, __pycache__, .venv, .next and a few others, as well as any folder marked as a cache (CACHEDIR.TAG file). They can hold hundreds of thousands of files with nothing worth restoring.",
          "The files of your projects themselves are backed up.",
          "When backing up a whole drive, the Windows items at its root are also left out: the recycle bin, “System Volume Information” and the paging and hibernation files (pagefile.sys, hiberfil.sys…).",
        ],
      },
      {
        q: "Some files were skipped by a copy",
        a: [
          "A file copy does not fail the whole backup because of a few files:",
          "- a file open in another program is tried again at the next copy;",
          "- a OneDrive file that is “online only” is never downloaded to be copied;",
          "- shortcuts and links are not followed.",
          "When you start the copy yourself, the message shown at the end says how many files were skipped.",
        ],
      },
    ],
  },
  {
    title: "Managing my backups",
    items: [
      {
        q: "How do I change a backup (time, destination, folders)?",
        a: [
          "Click the backup in the left bar, then “Modifier” (Edit) next to what you want to change, and “Enregistrer” (Save). The name, folders, destination, schedule and versions can be changed. The type and the password cannot: for that, create a new backup.",
          "Changing the destination starts from scratch in the new folder. The old one is neither moved nor deleted: the old versions of a secure backup can be found through “Récupérer” (Recover), then “Un autre disque de sauvegarde” (Another backup drive).",
          "A folder you remove is no longer updated, but what was already stored stays at the destination.",
        ],
      },
      {
        q: "Exporting a backup (to carry it or keep a spare)",
        a: [
          "Click “Exporter une sauvegarde” (Export a backup) at the top of the “Vue d'ensemble” (Overview), or “Exporter cette sauvegarde” (Export this backup) on its page, choose the backup then the place: another drive, a USB stick or a folder. A new folder named after it is created there; nothing is replaced.",
          "- A secure backup is copied whole, still encrypted, with all its old versions. On another computer, install Kagibi Backup, then “Récupérer” (Recover), “Un autre disque de sauvegarde” (Another backup drive), with the same password.",
          "- A file copy is copied as it is today (its latest version if it has any), as ordinary files readable anywhere, without the old versions.",
          "The export is a spare taken at one moment: it is not updated on its own. Export again to refresh it. During the export, the backup does not run; do not unplug the drive.",
        ],
      },
      {
        q: "Does deleting a backup erase my files?",
        a: [
          "No. What was already stored at the destination stays there: delete the folder yourself if you want to free the space.",
          "But for a secure backup, the app also forgets its password. To recover these files later (“Récupérer”, Recover, then “Un autre disque de sauvegarde”, Another backup drive), you will have to type it: make sure you wrote it down before deleting.",
        ],
      },
      {
        q: "What happens if I uninstall the app?",
        a: [
          "Automatic backups are removed from the Task Scheduler. Backups and copies already made on your drives are never touched: you can recover them after reinstalling the app.",
        ],
      },
      {
        q: "How do I update the app?",
        a: [
          "The app looks for new versions on its own. When there is one, a banner at the top of the window says so, and a Windows notification tells you even if you do not open the app (once per version).",
          "Click “Installer la mise à jour” (Install the update): the app closes, installs, then opens again on its own. Windows may ask for your permission. Your backups, their settings and their schedules are kept.",
          "The update waits until no backup is running. You can also check yourself in “Réglages” (Settings), “Rechercher une mise à jour” (Check for updates).",
        ],
      },
    ],
  },
];
