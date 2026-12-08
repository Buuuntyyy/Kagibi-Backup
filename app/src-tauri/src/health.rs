//! État des disques de l'ordinateur, **sans droits administrateur** : on ouvre chaque disque
//! sans demander à le lire ni à l'écrire, et on lui pose les questions que Windows laisse
//! poser ainsi.
//!
//! Un SSD NVMe donne son journal de santé complet. Les autres disques disent seulement s'ils
//! annoncent une panne, et beaucoup de boîtiers USB ne disent rien : l'état est alors
//! « inconnu », jamais « bon » par défaut.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Good,
    Unknown,
    Watch,
    Replace,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskHealth {
    /// Numéro du disque pour Windows (`PhysicalDrive<n>`).
    pub number: u32,
    pub model: String,
    /// « nvme », « sata », « usb » ou « other ».
    pub bus: &'static str,
    /// Lecteurs portés par ce disque (« C: »).
    pub letters: Vec<String>,
    pub verdict: Verdict,
    /// Ce qui justifie un verdict autre que « bon ».
    pub reasons: Vec<String>,
    /// En degrés Celsius.
    pub temperature: Option<i32>,
    /// Part de l'endurance prévue déjà consommée, en pour cent (SSD NVMe).
    pub wear: Option<u8>,
    pub hours: Option<u64>,
    /// Octets écrits depuis la mise en service.
    pub written: Option<u64>,
    /// Après une analyse détaillée : a-t-elle appris quelque chose de ce disque ?
    pub analysed: Option<bool>,
}

/// Au-delà, un disque est trop chaud pour durer.
const HOT: i32 = 70;

impl DiskHealth {
    pub(crate) fn raise(&mut self, verdict: Verdict, reason: impl Into<String>) {
        self.verdict = self.verdict.max(verdict);
        self.reasons.push(reason.into());
    }
}

/// Un entier de 128 bits du journal NVMe, ramené à ce qu'on sait afficher.
fn counter(log: &[u8], at: usize) -> u64 {
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&log[at..at + 16]);
    u64::try_from(u128::from_le_bytes(bytes)).unwrap_or(u64::MAX)
}

/// Lit le journal de santé NVMe (page 2, 512 octets, norme NVM Express).
fn judge_nvme(disk: &mut DiskHealth, log: &[u8]) {
    if log.len() < 176 {
        return;
    }
    let (warning, spare, threshold, used) = (log[0], log[3], log[4], log[5]);
    let kelvin = u16::from_le_bytes([log[1], log[2]]);
    disk.temperature = (kelvin > 0).then(|| i32::from(kelvin) - 273);
    disk.wear = Some(used);
    disk.written = Some(counter(log, 48).saturating_mul(512_000));
    disk.hours = Some(counter(log, 128));
    disk.verdict = Verdict::Good;

    if warning & 0b0100 != 0 {
        disk.raise(Verdict::Replace, "Le disque signale que sa fiabilité est dégradée.");
    }
    if warning & 0b1000 != 0 {
        disk.raise(Verdict::Replace, "Le disque n'accepte plus d'écriture.");
    }
    if warning & 0b0001 != 0 {
        disk.raise(Verdict::Replace, "Sa réserve de secours est presque épuisée.");
    } else if threshold > 0 && u16::from(spare) < u16::from(threshold) + 10 {
        disk.raise(Verdict::Watch, format!("Sa réserve de secours baisse ({spare} % restants)."));
    }
    if warning & 0b1_0000 != 0 {
        disk.raise(Verdict::Watch, "Sa protection contre les coupures de courant est en défaut.");
    }
    if used >= 90 {
        disk.raise(Verdict::Watch, format!("Sa santé est faible ({} % restants).", 100u8.saturating_sub(used)));
    }
    let errors = counter(log, 160);
    if errors > 0 {
        disk.raise(Verdict::Watch, format!("Erreurs de lecture ou d'écriture relevées : {errors}."));
    }
    if warning & 0b0010 != 0 || disk.temperature.is_some_and(|t| t >= HOT) {
        disk.raise(Verdict::Watch, "Il chauffe trop.");
    }
}

/// Un disque sans journal NVMe : seul son propre pronostic, s'il le donne.
fn judge_other(disk: &mut DiskHealth, predicts_failure: Option<bool>) {
    match predicts_failure {
        Some(true) => disk.raise(Verdict::Replace, "Le disque annonce lui-même une panne prochaine."),
        Some(false) => disk.verdict = Verdict::Good,
        None => {}
    }
    if disk.temperature.is_some_and(|t| t >= HOT) {
        disk.raise(Verdict::Watch, "Il chauffe trop.");
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const QUERY_PROPERTY: u32 = 0x002D_1400;
    const PREDICT_FAILURE: u32 = 0x002D_1100;
    const DEVICE_NUMBER: u32 = 0x002D_1080;
    const NVME_HEADER: usize = 48;

    /// Un disque ou un lecteur ouvert sans aucun droit d'accès à son contenu.
    struct Device(HANDLE);

    impl Device {
        fn open(path: &str) -> Option<Device> {
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY : chaîne terminée par zéro ; accès demandé nul.
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            (handle != INVALID_HANDLE_VALUE).then_some(Device(handle))
        }

        /// La réponse à une question, ou `None` si le disque ou son pilote la refuse.
        fn ask(&self, code: u32, question: &[u8], size: usize) -> Option<Vec<u8>> {
            let mut answer = vec![0u8; size];
            let mut got = 0u32;
            // SAFETY : tampons de la taille annoncée, handle ouvert tant que `self` vit.
            let ok = unsafe {
                DeviceIoControl(
                    self.0,
                    code,
                    question.as_ptr().cast(),
                    question.len() as u32,
                    answer.as_mut_ptr().cast(),
                    size as u32,
                    &mut got,
                    std::ptr::null_mut(),
                )
            };
            (ok != 0).then(|| {
                answer.truncate(got as usize);
                answer
            })
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY : handle obtenu par `CreateFileW`, fermé une seule fois.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn word(bytes: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// Texte d'un descripteur : `at` donne sa position, 0 s'il est absent.
    fn text(descriptor: &[u8], at: usize) -> String {
        let start = word(descriptor, at).unwrap_or(0) as usize;
        let bytes = if start == 0 { &[][..] } else { descriptor.get(start..).unwrap_or(&[]) };
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).trim().to_string()
    }

    fn temperature(device: &Device) -> Option<i32> {
        // Propriété « température » (52) : la première sonde commence à l'octet 24.
        let answer = device.ask(QUERY_PROPERTY, &words(&[52, 0, 0]), 512)?;
        let count = u16::from_le_bytes([*answer.get(12)?, *answer.get(13)?]);
        let value = i16::from_le_bytes([*answer.get(26)?, *answer.get(27)?]);
        (count > 0 && value > 0 && value < 120).then(|| i32::from(value))
    }

    fn nvme_log(device: &Device) -> Option<Vec<u8>> {
        // Propriété « protocole » (50) : NVMe (3), page de journal (2), page de santé (2).
        let mut question = words(&[50, 0, 3, 2, 2, 0, 40, 512, 0, 0, 0, 0]);
        question.resize(question.len() + 512, 0);
        let answer = device.ask(QUERY_PROPERTY, &question, NVME_HEADER + 512)?;
        answer.get(NVME_HEADER..NVME_HEADER + 512).map(<[u8]>::to_vec)
    }

    fn disk(number: u32) -> Option<DiskHealth> {
        let device = Device::open(&format!(r"\\.\PhysicalDrive{number}"))?;
        let descriptor = device.ask(QUERY_PROPERTY, &words(&[0, 0, 0]), 1024)?;
        let bus = match word(&descriptor, 28)? {
            17 => "nvme",
            3 | 11 => "sata",
            7 => "usb",
            // Disques virtuels (image montée) : rien à surveiller.
            14 | 15 => return None,
            _ => "other",
        };
        let name = [text(&descriptor, 12), text(&descriptor, 16)].join(" ");
        let mut disk = DiskHealth {
            number,
            model: name.trim().to_string(),
            bus,
            letters: Vec::new(),
            verdict: Verdict::Unknown,
            reasons: Vec::new(),
            temperature: None,
            wear: None,
            hours: None,
            written: None,
            analysed: None,
        };
        match (bus == "nvme").then(|| nvme_log(&device)).flatten() {
            Some(log) => judge_nvme(&mut disk, &log),
            None => {
                disk.temperature = temperature(&device);
                let prediction = device.ask(PREDICT_FAILURE, &[], 516);
                judge_other(&mut disk, prediction.and_then(|a| word(&a, 0)).map(|v| v != 0));
            }
        }
        Some(disk)
    }

    pub fn list() -> Vec<DiskHealth> {
        let mut disks: Vec<DiskHealth> = (0..32).filter_map(disk).collect();
        for drive in crate::drives::list() {
            let letter = drive.root.trim_end_matches('\\');
            let number = Device::open(&format!(r"\\.\{letter}"))
                .and_then(|d| d.ask(DEVICE_NUMBER, &[], 12))
                .and_then(|a| word(&a, 4));
            if let Some(found) = disks.iter_mut().find(|d| Some(d.number) == number && drive.kind != "network") {
                found.letters.push(letter.to_string());
            }
        }
        disks
    }
}

/// Les disques branchés et leur état. Vide sur un système où ce n'est pas proposé.
pub fn list() -> Vec<DiskHealth> {
    #[cfg(windows)]
    return windows::list();
    #[cfg(not(windows))]
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> DiskHealth {
        DiskHealth {
            number: 0,
            model: "Essai".into(),
            bus: "nvme",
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

    fn log(change: impl FnOnce(&mut [u8])) -> DiskHealth {
        let mut log = vec![0u8; 512];
        log[1..3].copy_from_slice(&316u16.to_le_bytes());
        log[3] = 100;
        log[4] = 10;
        log[5] = 1;
        log[48] = 2;
        log[128] = 100;
        change(&mut log);
        let mut disk = disk();
        judge_nvme(&mut disk, &log);
        disk
    }

    #[test]
    fn nvme_health_log() {
        let good = log(|_| {});
        assert_eq!(good.verdict, Verdict::Good);
        assert_eq!((good.temperature, good.wear, good.hours, good.written), (Some(43), Some(1), Some(100), Some(1_024_000)));
        assert!(good.reasons.is_empty());
        assert_eq!(log(|l| l[0] = 0b0100).verdict, Verdict::Replace);
        assert_eq!(log(|l| l[0] = 0b1000).verdict, Verdict::Replace);
        assert_eq!(log(|l| l[0] = 0b0001).verdict, Verdict::Replace);
        assert_eq!(log(|l| l[3] = 15).verdict, Verdict::Watch);
        assert_eq!(log(|l| l[5] = 95).verdict, Verdict::Watch);
        assert_eq!(log(|l| l[160] = 3).verdict, Verdict::Watch);
        assert_eq!(log(|l| l[1..3].copy_from_slice(&348u16.to_le_bytes())).verdict, Verdict::Watch);
        // Le plus grave l'emporte, et tout est dit.
        let worst = log(|l| {
            l[5] = 99;
            l[0] = 0b0100;
        });
        assert_eq!((worst.verdict, worst.reasons.len()), (Verdict::Replace, 2));
    }

    #[test]
    fn a_silent_disk_is_never_called_good() {
        let mut silent = disk();
        judge_other(&mut silent, None);
        assert_eq!(silent.verdict, Verdict::Unknown);
        let mut hot = disk();
        hot.temperature = Some(80);
        judge_other(&mut hot, None);
        assert_eq!(hot.verdict, Verdict::Watch);
        let mut failing = disk();
        judge_other(&mut failing, Some(true));
        assert_eq!(failing.verdict, Verdict::Replace);
        let mut fine = disk();
        judge_other(&mut fine, Some(false));
        assert_eq!(fine.verdict, Verdict::Good);
    }

    /// Sur la vraie machine, en lecture seule : le disque du système est trouvé.
    #[test]
    #[cfg(windows)]
    fn the_system_disk_is_found() {
        let disks = list();
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        // Une machine virtuelle d'intégration peut n'exposer qu'un disque virtuel.
        if !disks.is_empty() {
            assert!(
                disks.iter().any(|d| d.letters.iter().any(|l| l.eq_ignore_ascii_case(&system)))
                    || disks.iter().all(|d| d.bus == "other"),
                "{disks:?}"
            );
        }
    }
}
