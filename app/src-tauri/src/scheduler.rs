//! Planification au niveau du système, pour que les sauvegardes s'exécutent application
//! fermée : le système relance simplement `app --run-job <id>`.
//!
//! - Windows : Planificateur de tâches, via un fichier XML (seul moyen d'activer le
//!   rattrapage « exécuter dès que possible si l'heure prévue a été manquée », utile pour
//!   un portable éteint à 12 h). Pas de mot de passe Windows requis : la tâche s'exécute
//!   dans la session de l'utilisateur, sans privilèges élevés.
//! - macOS : agent launchd dans `~/Library/LaunchAgents`.
//!
//! Le code macOS n'a pas pu être exécuté ici (pas de Mac) : la génération du fichier est
//! testée, pas l'appel à `launchctl`.

use crate::store::{Job, Schedule, APP_ID};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Dossier de tâches dans le Planificateur, pour retrouver facilement les nôtres. Doit
/// rester identique à celui du script de désinstallation (`windows/hooks.nsh`).
pub const TASK_FOLDER: &str = "Kagibi Backup";

pub fn task_name(job_id: &str) -> String {
    format!("{TASK_FOLDER}\\{job_id}")
}

pub fn launchd_label(job_id: &str) -> String {
    format!("{APP_ID}.job.{job_id}")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

const WINDOWS_DAYS: [&str; 7] = [
    "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday",
];

/// Définition de la tâche Windows. L'heure de départ est dans le passé : le déclencheur
/// est récurrent, seule l'heure du jour compte.
pub fn windows_task_xml(exe: &str, job_id: &str, schedule: &Schedule) -> Result<String, String> {
    let (h, m) = schedule.hour_minute()?;
    let recurrence = match schedule {
        Schedule::Daily { .. } => {
            "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_string()
        }
        Schedule::Weekly { day, .. } => format!(
            "<ScheduleByWeek><DaysOfWeek><{}/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>",
            WINDOWS_DAYS[usize::from(*day).min(6)]
        ),
        // Déjà refusé par hour_minute() : un plan manuel n'a pas de tâche.
        Schedule::Manual => unreachable!(),
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Sauvegarde planifiée (plan {id})</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>2024-01-01T{h:02}:{m:02}:00</StartBoundary>
      <Enabled>true</Enabled>
      {recurrence}
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--run-job {id}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        id = xml_escape(job_id),
        exe = xml_escape(exe),
    ))
}

/// Agent launchd. `Weekday` : 0 ou 7 = dimanche, 1 = lundi.
pub fn launchd_plist(exe: &str, job_id: &str, schedule: &Schedule) -> Result<String, String> {
    let (h, m) = schedule.hour_minute()?;
    let weekday = match schedule {
        Schedule::Daily { .. } => String::new(),
        Schedule::Weekly { day, .. } => format!(
            "\n    <key>Weekday</key><integer>{}</integer>",
            (u32::from(*day) + 1) % 7
        ),
        Schedule::Manual => unreachable!("refusé par hour_minute()"),
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>--run-job</string>
    <string>{id}</string>
  </array>
  <key>StartCalendarInterval</key>
  <dict>
    <key>Hour</key><integer>{h}</integer>
    <key>Minute</key><integer>{m}</integer>{weekday}
  </dict>
  <key>RunAtLoad</key><false/>
</dict>
</plist>
"#,
        label = xml_escape(&launchd_label(job_id)),
        exe = xml_escape(exe),
        id = xml_escape(job_id),
    ))
}

fn run_cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("Impossible de lancer {program} : {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "{program} a échoué : {} {}",
            String::from_utf8_lossy(&out.stderr).trim(),
            String::from_utf8_lossy(&out.stdout).trim()
        ))
    }
}

fn launch_agent_path(job_id: &str) -> Result<PathBuf, String> {
    dirs::home_dir()
        .map(|h| {
            h.join("Library")
                .join("LaunchAgents")
                .join(format!("{}.plist", launchd_label(job_id)))
        })
        .ok_or_else(|| "Dossier personnel introuvable".to_string())
}

fn mac_uid() -> Result<String, String> {
    Ok(run_cmd("id", &["-u"])?.trim().to_string())
}

/// Crée ou remplace une tâche du Planificateur Windows à partir de son XML.
fn windows_create_task(id: &str, xml: &str) -> Result<(), String> {
    // Le Planificateur attend de l'UTF-16 avec marque d'ordre des octets.
    let mut bytes = vec![0xFF, 0xFE];
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let tmp = std::env::temp_dir().join(format!("backup-task-{id}.xml"));
    fs::write(&tmp, &bytes).map_err(|e| format!("Écriture de la tâche impossible : {e}"))?;
    let result = run_cmd(
        "schtasks",
        &["/Create", "/TN", &task_name(id), "/XML", &tmp.to_string_lossy(), "/F"],
    );
    let _ = fs::remove_file(&tmp);
    result.map(|_| ())
}

/// Écrit un agent launchd et le (re)charge.
fn mac_load_agent(id: &str, plist: &str) -> Result<(), String> {
    let path = launch_agent_path(id)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Création de {} impossible : {e}", dir.display()))?;
    }
    fs::write(&path, plist).map_err(|e| format!("Écriture de {} impossible : {e}", path.display()))?;
    let domain = format!("gui/{}", mac_uid()?);
    // Recharge proprement si l'agent existait déjà.
    let _ = run_cmd("launchctl", &["bootout", &format!("{domain}/{}", launchd_label(id))]);
    run_cmd("launchctl", &["bootstrap", &domain, &path.to_string_lossy()]).map(|_| ())
}

/// Programme que les tâches planifiées doivent lancer : celui qui tourne. En développement,
/// la version installée quand il y en a une : une tâche ne doit pas pointer vers
/// `target\\debug`, qu'un nettoyage ou une compilation en cours rendrait inutilisable.
pub fn task_exe() -> Result<PathBuf, String> {
    let current = std::env::current_exe()
        .map_err(|e| format!("Chemin de l'application introuvable : {e}"))?;
    Ok(choose_task_exe(current, installed_exe(), cfg!(debug_assertions)))
}

fn choose_task_exe(current: PathBuf, installed: Option<PathBuf>, development: bool) -> PathBuf {
    match installed {
        Some(installed) if development => installed,
        _ => current,
    }
}

/// La version installée sous Windows (installeur par machine, voir `tauri.conf.json`).
fn installed_exe() -> Option<PathBuf> {
    let programs = std::env::var_os("ProgramFiles")?;
    Some(PathBuf::from(programs).join("Kagibi Backup").join("Kagibi Backup.exe"))
        .filter(|p| p.is_file())
}

/// Installe (ou remplace) la planification du plan.
pub fn install(exe: &Path, job: &Job) -> Result<(), String> {
    let exe_str = exe.to_string_lossy();
    if cfg!(windows) {
        windows_create_task(&job.id, &windows_task_xml(&exe_str, &job.id, &job.schedule)?)
    } else if cfg!(target_os = "macos") {
        mac_load_agent(&job.id, &launchd_plist(&exe_str, &job.id, &job.schedule)?)
    } else {
        Err("La planification n'est pas prise en charge sur ce système.".to_string())
    }
}

/// Identifiant réservé de la tâche de surveillance. Les identifiants de plans sont des
/// suites hexadécimales : aucune collision possible.
pub const WATCHDOG_ID: &str = "Watchdog";

/// Heure de la vérification quotidienne.
const WATCHDOG_HOUR: u8 = 11;

/// Tâche de surveillance : lance `app --check-alerts` chaque jour, ou dès que l'ordinateur
/// est rallumé si l'heure a été manquée. C'est elle qui prévient quand des plans ne se
/// lancent plus du tout (tâche supprimée, ordinateur resté éteint…), cas où aucune
/// sauvegarde ne s'exécute donc personne ne peut signaler l'échec.
///
/// Pas de déclencheur « à l'ouverture de session » : un programme qui se fait relancer à
/// chaque connexion est le schéma qu'utilisent les logiciels malveillants pour rester sur
/// une machine, et Windows Defender a supprimé l'application pour cette raison
/// (`Behavior:Win32/Persistence.A!ml`). Le rattrapage du déclencheur quotidien suffit.
pub fn windows_watchdog_xml(exe: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Surveillance des sauvegardes (alertes)</Description>
  </RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>2024-01-01T{WATCHDOG_HOUR:02}:00:00</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT10M</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--check-alerts</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        exe = xml_escape(exe),
    )
}

pub fn launchd_watchdog_plist(exe: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>--check-alerts</string>
  </array>
  <key>StartCalendarInterval</key>
  <dict>
    <key>Hour</key><integer>{WATCHDOG_HOUR}</integer>
    <key>Minute</key><integer>0</integer>
  </dict>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
        label = xml_escape(&launchd_label(WATCHDOG_ID)),
        exe = xml_escape(exe),
    )
}

/// Installe (ou remplace) la tâche de surveillance.
pub fn install_watchdog(exe: &Path) -> Result<(), String> {
    let exe_str = exe.to_string_lossy();
    if cfg!(windows) {
        windows_create_task(WATCHDOG_ID, &windows_watchdog_xml(&exe_str))
    } else if cfg!(target_os = "macos") {
        mac_load_agent(WATCHDOG_ID, &launchd_watchdog_plist(&exe_str))
    } else {
        Err("La surveillance n'est pas prise en charge sur ce système.".to_string())
    }
}

pub fn watchdog_installed() -> bool {
    is_installed(WATCHDOG_ID)
}

/// Une tâche enregistrée, comparée à l'application qui tourne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    /// Absente du système.
    Missing,
    /// Lance bien cette application, avec la définition actuelle.
    Current,
    /// Lance une autre copie de l'application (déplacée, réinstallée) ou une ancienne
    /// définition : à réécrire.
    Outdated,
}

/// Définition enregistrée : XML de la tâche (Windows) ou fichier de l'agent (macOS).
fn installed_definition(id: &str) -> Option<String> {
    if cfg!(windows) {
        run_cmd("schtasks", &["/Query", "/TN", &task_name(id), "/XML"]).ok()
    } else if cfg!(target_os = "macos") {
        launch_agent_path(id).ok().and_then(|p| fs::read_to_string(p).ok())
    } else {
        None
    }
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = s.find(open)? + open.len();
    let len = s[start..].find(close)?;
    Some(&s[start..start + len])
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Programme lancé par une définition de tâche (XML Windows) ou d'agent (plist macOS).
pub fn program_in_definition(definition: &str) -> Option<String> {
    let raw = match between(definition, "<Command>", "</Command>") {
        Some(cmd) => cmd,
        None => {
            let args = definition.split_once("<key>ProgramArguments</key>")?.1;
            between(args, "<string>", "</string>")?
        }
    };
    Some(xml_unescape(raw.trim().trim_matches('"')))
}

/// Même programme ? Windows ignore la casse et accepte les deux séparateurs.
fn same_program(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        let norm = |s: &str| s.replace('/', "\\").to_lowercase();
        norm(a) == norm(b)
    } else {
        a == b
    }
}

/// État d'une définition par rapport à `exe`. `obsolete` : signe d'une ancienne version
/// de la définition, qui doit être réécrite même si le programme est le bon.
fn definition_state(definition: Option<&str>, exe: &Path, obsolete: &[&str]) -> TaskState {
    let Some(def) = definition else { return TaskState::Missing };
    let points_here = program_in_definition(def)
        .is_some_and(|p| same_program(&p, &exe.to_string_lossy()));
    if points_here && !obsolete.iter().any(|marker| def.contains(marker)) {
        TaskState::Current
    } else {
        TaskState::Outdated
    }
}

pub fn task_state(job_id: &str, exe: &Path) -> TaskState {
    definition_state(installed_definition(job_id).as_deref(), exe, &[])
}

/// L'ancienne surveillance se lançait aussi à l'ouverture de session : à remplacer.
pub fn watchdog_state(exe: &Path) -> TaskState {
    definition_state(installed_definition(WATCHDOG_ID).as_deref(), exe, &["<LogonTrigger>"])
}

pub fn uninstall_watchdog() -> Result<(), String> {
    uninstall(WATCHDOG_ID)
}

pub fn is_installed(job_id: &str) -> bool {
    if cfg!(windows) {
        run_cmd("schtasks", &["/Query", "/TN", &task_name(job_id)]).is_ok()
    } else if cfg!(target_os = "macos") {
        launch_agent_path(job_id).map(|p| p.is_file()).unwrap_or(false)
    } else {
        false
    }
}

/// Retire la planification. Une planification déjà absente n'est pas une erreur.
pub fn uninstall(job_id: &str) -> Result<(), String> {
    if !is_installed(job_id) {
        return Ok(());
    }
    if cfg!(windows) {
        run_cmd("schtasks", &["/Delete", "/TN", &task_name(job_id), "/F"]).map(|_| ())
    } else if cfg!(target_os = "macos") {
        let path = launch_agent_path(job_id)?;
        let domain = format!("gui/{}", mac_uid()?);
        let _ = run_cmd("launchctl", &["bootout", &format!("{domain}/{}", launchd_label(job_id))]);
        fs::remove_file(&path).map_err(|e| format!("Suppression de {} impossible : {e}", path.display()))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_never_points_tasks_at_itself_when_installed() {
        let (dev, installed) = (PathBuf::from("target/debug/app.exe"), PathBuf::from("installed.exe"));
        let pick = |i: Option<&PathBuf>, d: bool| choose_task_exe(dev.clone(), i.cloned(), d);
        assert_eq!(pick(Some(&installed), true), installed);
        assert_eq!(pick(None, true), dev);
        assert_eq!(pick(Some(&installed), false), dev, "une version publiée se désigne elle-même");
    }

    #[test]
    fn windows_xml_daily() {
        let xml = windows_task_xml(
            "C:\\Program Files\\Backup & Co\\app.exe",
            "abc123",
            &Schedule::Daily { time: "07:05".into() },
        )
        .unwrap();
        assert!(xml.contains("<StartBoundary>2024-01-01T07:05:00</StartBoundary>"));
        assert!(xml.contains("<DaysInterval>1</DaysInterval>"));
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        // Le « & » du chemin doit être échappé, sinon le XML est invalide.
        assert!(xml.contains("Backup &amp; Co"));
        assert!(xml.contains("<Arguments>--run-job abc123</Arguments>"));
    }

    #[test]
    fn windows_xml_weekly() {
        let xml = windows_task_xml("app.exe", "x", &Schedule::Weekly { day: 6, time: "23:30".into() }).unwrap();
        assert!(xml.contains("<Sunday/>"));
        assert!(xml.contains("T23:30:00"));
        let xml = windows_task_xml("app.exe", "x", &Schedule::Weekly { day: 0, time: "00:00".into() }).unwrap();
        assert!(xml.contains("<Monday/>"));
    }

    #[test]
    fn watchdog_task_runs_daily_with_catch_up_but_not_at_logon() {
        let xml = windows_watchdog_xml("C:\\Apps\\Backup & Co\\app.exe");
        // Se faire relancer à chaque ouverture de session ressemble à un logiciel malveillant.
        assert!(!xml.contains("LogonTrigger"));
        assert!(xml.contains("<CalendarTrigger>"));
        assert!(xml.contains("T11:00:00"));
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        assert!(xml.contains("<Arguments>--check-alerts</Arguments>"));
        assert!(xml.contains("Backup &amp; Co"));
        // Le nom réservé ne peut pas être celui d'un plan (identifiants hexadécimaux).
        assert_eq!(task_name(WATCHDOG_ID), "Kagibi Backup\\Watchdog");
    }

    #[test]
    fn program_is_read_back_from_both_formats() {
        let exe = "C:\\Program Files\\Backup & Co\\app.exe";
        let xml = windows_task_xml(exe, "x", &Schedule::Daily { time: "12:00".into() }).unwrap();
        assert_eq!(program_in_definition(&xml).as_deref(), Some(exe));
        let plist = launchd_plist("/Applications/B & C.app/Contents/MacOS/app", "x", &Schedule::Daily { time: "12:00".into() }).unwrap();
        assert_eq!(program_in_definition(&plist).as_deref(), Some("/Applications/B & C.app/Contents/MacOS/app"));
        // Forme rendue par le Planificateur : guillemets possibles autour du chemin.
        assert_eq!(program_in_definition("<Exec><Command>\"C:\\a b\\app.exe\"</Command>").as_deref(), Some("C:\\a b\\app.exe"));
        assert_eq!(program_in_definition("<Task/>"), None);
    }

    /// Le point qui a déclenché Windows Defender : réécrire les tâches à chaque lancement.
    /// Une tâche qui lance déjà cette application n'est plus touchée.
    #[test]
    fn tasks_are_rewritten_only_when_needed() {
        let exe = Path::new("C:\\Program Files\\Kagibi Backup\\app.exe");
        let current = windows_task_xml(&exe.to_string_lossy(), "x", &Schedule::Daily { time: "12:00".into() }).unwrap();
        assert_eq!(definition_state(Some(&current), exe, &[]), TaskState::Current);
        assert_eq!(definition_state(None, exe, &[]), TaskState::Missing);
        let elsewhere = windows_task_xml("C:\\Users\\moi\\AppData\\Local\\Kagibi Backup\\app.exe", "x", &Schedule::Daily { time: "12:00".into() }).unwrap();
        assert_eq!(definition_state(Some(&elsewhere), exe, &[]), TaskState::Outdated);
        if cfg!(windows) {
            let other_case = current.replace("Program Files", "PROGRAM FILES");
            assert_eq!(definition_state(Some(&other_case), exe, &[]), TaskState::Current);
        }
        // Ancienne surveillance (déclencheur d'ouverture de session) : remplacée.
        let watchdog = windows_watchdog_xml(&exe.to_string_lossy());
        assert_eq!(definition_state(Some(&watchdog), exe, &["<LogonTrigger>"]), TaskState::Current);
        let old = watchdog.replace("<Triggers>", "<Triggers><LogonTrigger></LogonTrigger>");
        assert_eq!(definition_state(Some(&old), exe, &["<LogonTrigger>"]), TaskState::Outdated);
    }

    #[test]
    fn watchdog_agent_runs_at_load_and_daily() {
        let plist = launchd_watchdog_plist("/Applications/Backup.app/Contents/MacOS/app");
        assert!(plist.contains("<string>--check-alerts</string>"));
        assert!(plist.contains("<key>RunAtLoad</key><true/>"));
        assert!(plist.contains("<key>Hour</key><integer>11</integer>"));
        assert!(!plist.contains("Weekday"));
    }

    #[test]
    fn invalid_time_is_rejected() {
        assert!(windows_task_xml("a", "x", &Schedule::Daily { time: "25:00".into() }).is_err());
        assert!(windows_task_xml("a", "x", &Schedule::Manual).is_err(), "pas de tâche pour un plan manuel");
        assert!(launchd_plist("a", "x", &Schedule::Manual).is_err());
        assert!(launchd_plist("a", "x", &Schedule::Daily { time: "bad".into() }).is_err());
    }

    #[test]
    fn launchd_weekday_mapping() {
        // Notre lundi (0) = 1 pour launchd ; notre dimanche (6) = 0.
        let monday = launchd_plist("/Applications/app", "x", &Schedule::Weekly { day: 0, time: "08:00".into() }).unwrap();
        assert!(monday.contains("<key>Weekday</key><integer>1</integer>"));
        let sunday = launchd_plist("/Applications/app", "x", &Schedule::Weekly { day: 6, time: "08:00".into() }).unwrap();
        assert!(sunday.contains("<key>Weekday</key><integer>0</integer>"));
        let daily = launchd_plist("/Applications/app", "x", &Schedule::Daily { time: "08:00".into() }).unwrap();
        assert!(!daily.contains("Weekday"));
        assert!(daily.contains("<key>Hour</key><integer>8</integer>"));
        assert!(daily.contains("<string>--run-job</string>"));
    }
}
