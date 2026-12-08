//! Analyse détaillée des disques avec `smartctl` (smartmontools), **à la demande**.
//!
//! La plupart des disques SATA et USB ne répondent qu'à un programme lancé en
//! administrateur. L'application ne l'est pas : au clic, elle demande à Windows de relancer
//! son propre programme avec ces droits, sans fenêtre (`--smart-report`). Celui-ci lance le
//! `smartctl` livré à côté de lui, renvoie les réponses par une connexion locale, puis
//! s'arrête. Rien n'est écrit sur le disque avec les droits élevés, rien ne tourne en
//! arrière-plan, et le programme élevé ne reçoit ni chemin ni commande à exécuter.

use crate::health::{self, DiskHealth, Verdict};
use serde_json::Value;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Argument du programme relancé en administrateur : port puis jeton.
pub const REPORT_ARG: &str = "--smart-report";

/// Temps laissé pour accepter la demande de Windows puis analyser les disques.
const DEADLINE: Duration = Duration::from_secs(180);

/// Une réponse plus grosse n'en est pas une.
const MAX_REPORT: u64 = 4 * 1024 * 1024;

/// Le `smartctl` livré avec l'application, à côté de son exécutable. Jamais un autre : il
/// sera lancé avec les droits administrateur.
pub fn bundled() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.parent()?.join("smartctl.exe");
    if beside.is_file() {
        return Some(beside);
    }
    #[cfg(debug_assertions)]
    {
        let dev = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/binaries/smartctl-x86_64-pc-windows-msvc.exe"));
        if dev.is_file() {
            return Some(dev);
        }
    }
    None
}

/// Ce que `smartctl` dit d'un disque ; `None` s'il n'en tire rien.
fn ask(smartctl: &Path, number: u32) -> Option<Value> {
    let device = format!("/dev/pd{number}");
    // Certains boîtiers USB ne sont pas reconnus tout seuls : second essai en les traitant
    // comme un disque SATA derrière un adaptateur.
    [&[][..], &["-d", "sat"][..]].iter().find_map(|extra| {
        let mut command = Command::new(smartctl);
        command.args(["--json", "-a"]).args(*extra).arg(&device);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // sans fenêtre
        }
        // Le code de sortie signale aussi des défauts du disque : seule la réponse compte.
        let output = command.output().ok()?;
        let report: Value = serde_json::from_slice(&output.stdout).ok()?;
        report.get("smart_status").is_some().then_some(report)
    })
}

/// Envoie à `port` le jeton puis, pour chaque disque, ce que `smartctl` en dit.
pub fn send_report(smartctl: &Path, port: u16, token: &str) -> Result<(), String> {
    let report: Vec<(u32, Option<Value>)> = health::list()
        .iter()
        .map(|d| (d.number, ask(smartctl, d.number)))
        .collect();
    let body = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|e| e.to_string())?;
    stream
        .write_all(format!("{token}\n").as_bytes())
        .and_then(|()| stream.write_all(&body))
        .map_err(|e| e.to_string())
}

/// Point d'entrée de `app --smart-report <port> <jeton>`.
pub fn run_cli(args: &[String]) -> i32 {
    let (Some(port), Some(token)) = (args.first().and_then(|p| p.parse().ok()), args.get(1)) else {
        return 2;
    };
    match bundled().ok_or_else(|| "smartctl introuvable".to_string()).and_then(|s| send_report(&s, port, token)) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// Attend la réponse. `running` : faux quand le programme lancé s'est arrêté.
pub fn receive(
    listener: &TcpListener,
    token: &str,
    running: &dyn Fn() -> bool,
) -> Result<Vec<(u32, Option<Value>)>, String> {
    let failed = || "L'analyse n'a pas abouti.".to_string();
    listener.set_nonblocking(true).map_err(|_| failed())?;
    let start = Instant::now();
    let mut ended = false;
    while start.elapsed() < DEADLINE {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).map_err(|_| failed())?;
                stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(|_| failed())?;
                let mut text = String::new();
                if stream.take(MAX_REPORT).read_to_string(&mut text).is_ok()
                    && let Some((_, body)) = text.split_once('\n').filter(|(first, _)| *first == token)
                {
                    return serde_json::from_str(body).map_err(|_| failed());
                }
                // Une autre connexion que la nôtre : on continue d'attendre.
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                // Arrêté : un dernier tour, la réponse peut être déjà dans la file.
                if ended {
                    return Err(failed());
                }
                ended = !running();
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return Err(failed()),
        }
    }
    Err("L'analyse a pris trop de temps.".to_string())
}

/// Ajoute à un disque ce que l'analyse détaillée en a appris.
pub fn apply(disk: &mut DiskHealth, report: Option<&Value>) {
    disk.analysed = Some(report.is_some());
    let Some(report) = report else { return };
    let number = |pointer: &str| report.pointer(pointer).and_then(Value::as_u64);
    if let Some(t) = number("/temperature/current").filter(|&t| t > 0 && t < 120) {
        disk.temperature = disk.temperature.or(Some(t as i32));
    }
    disk.hours = disk.hours.or(number("/power_on_time/hours"));
    match report.pointer("/smart_status/passed").and_then(Value::as_bool) {
        Some(false) => disk.raise(Verdict::Replace, "L'analyse détaillée indique que le disque est en train de lâcher."),
        Some(true) if disk.verdict == Verdict::Unknown => disk.verdict = Verdict::Good,
        _ => {}
    }
    let attributes = report.pointer("/ata_smart_attributes/table").and_then(Value::as_array);
    for attribute in attributes.into_iter().flatten() {
        let what = match attribute.get("id").and_then(Value::as_u64) {
            Some(5) => "Secteurs défectueux déjà remplacés",
            Some(197) => "Secteurs en attente de remplacement",
            Some(198) => "Secteurs devenus illisibles",
            _ => continue,
        };
        // La valeur brute des fabricants peut porter d'autres données dans ses bits hauts.
        let count = attribute.pointer("/raw/value").and_then(Value::as_u64).unwrap_or(0) & 0xFFFF_FFFF;
        if count > 0 {
            disk.raise(Verdict::Watch, format!("{what} : {count}."));
        }
    }
}

#[cfg(windows)]
mod elevate {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HANDLE, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    pub struct Process(HANDLE);

    impl Process {
        pub fn running(&self) -> bool {
            // SAFETY : handle valide tant que `self` vit.
            unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY : handle reçu de `ShellExecuteExW`, fermé une seule fois.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Relance ce programme avec les droits administrateur : Windows demande l'autorisation.
    pub fn restart_self(arguments: &str) -> Result<Process, String> {
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let (verb, file, arguments) = (wide("runas"), wide(&exe.to_string_lossy()), wide(arguments));
        // SAFETY : structure remise à zéro, chaînes terminées par zéro vivantes pendant l'appel.
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = arguments.as_ptr();
        info.nShow = SW_HIDE;
        // SAFETY : `info` est entièrement initialisée ci-dessus.
        if unsafe { ShellExecuteExW(&mut info) } == 0 || info.hProcess.is_null() {
            // SAFETY : lu juste après l'échec.
            return Err(if unsafe { GetLastError() } == ERROR_CANCELLED {
                "Analyse annulée : l'autorisation n'a pas été donnée.".to_string()
            } else {
                "Windows n'a pas pu lancer l'analyse.".to_string()
            });
        }
        Ok(Process(info.hProcess))
    }
}

/// L'analyse détaillée de tous les disques. Windows demande l'autorisation à chaque fois.
#[cfg(windows)]
pub fn analyse() -> Result<Vec<DiskHealth>, String> {
    if bundled().is_none() {
        return Err("L'outil d'analyse est absent : réinstalle l'application.".to_string());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = crate::store::new_job_id();
    let process = elevate::restart_self(&format!("{REPORT_ARG} {port} {token}"))?;
    let report = receive(&listener, &token, &|| process.running())?;
    let mut disks = health::list();
    for disk in &mut disks {
        let found = report.iter().find(|(n, _)| *n == disk.number).and_then(|(_, r)| r.as_ref());
        apply(disk, found);
    }
    Ok(disks)
}

#[cfg(not(windows))]
pub fn analyse() -> Result<Vec<DiskHealth>, String> {
    Err("L'analyse détaillée n'est proposée que sous Windows.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn disk() -> DiskHealth {
        DiskHealth {
            number: 1,
            model: "Essai".into(),
            bus: "usb",
            letters: vec![],
            verdict: Verdict::Unknown,
            reasons: vec![],
            temperature: None,
            wear: None,
            hours: None,
            written: None,
            analysed: None,
        }
    }

    #[test]
    fn what_the_detailed_analysis_adds() {
        let mut silent = disk();
        apply(&mut silent, None);
        assert_eq!((silent.verdict, silent.analysed), (Verdict::Unknown, Some(false)));

        let attribute = |id: u64, value: u64| json!({ "id": id, "raw": { "value": value } });
        let mut fine = disk();
        apply(&mut fine, Some(&json!({
            "smart_status": { "passed": true }, "temperature": { "current": 31 }, "power_on_time": { "hours": 900 },
            "ata_smart_attributes": { "table": [attribute(5, 0), attribute(9, 900), attribute(197, 0)] }
        })));
        assert_eq!((fine.verdict, fine.temperature, fine.hours), (Verdict::Good, Some(31), Some(900)));

        let mut worn = disk();
        apply(&mut worn, Some(&json!({
            "smart_status": { "passed": true },
            "ata_smart_attributes": { "table": [attribute(5, 8), attribute(198, 2)] }
        })));
        assert_eq!((worn.verdict, worn.reasons.len()), (Verdict::Watch, 2));

        let mut dying = disk();
        apply(&mut dying, Some(&json!({ "smart_status": { "passed": false } })));
        assert_eq!(dying.verdict, Verdict::Replace);
    }
}
