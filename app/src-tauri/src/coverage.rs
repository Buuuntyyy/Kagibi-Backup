//! « Qu'est-ce qui est sauvegardé sur cet ordinateur ? » : pour chaque dossier personnel
//! (et chaque dossier déjà choisi dans un plan), le meilleur niveau de protection dont il
//! bénéficie. Fonction pure, testable sans disque ni planificateur.

use crate::store::{path_is_inside, JobKind};
use serde::Serialize;

/// Niveau de protection, du meilleur au pire (l'ordre des variantes sert au tri).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    /// Sauvegarde sécurisée automatique qui fonctionne.
    Protected,
    /// Copie de fichiers automatique qui fonctionne (en clair, avec ou sans versions).
    Copied,
    /// Plan automatique tout juste créé, pas encore de réussite.
    Pending,
    /// Plan automatique en difficulté (retard, échec, planification disparue).
    Late,
    /// Seulement une sauvegarde ou copie faite à la main.
    OneOff,
    /// Seuls des sous-dossiers sont sauvegardés.
    Partial,
    /// Rien.
    None,
}

/// Ce qu'il faut savoir d'un plan pour évaluer la couverture.
#[derive(Debug, Clone)]
pub struct PlanInfo {
    pub id: String,
    pub name: String,
    pub kind: JobKind,
    pub automatic: bool,
    /// Faux en cas de retard, d'échec de la dernière exécution ou de tâche disparue.
    pub healthy: bool,
    pub last_success: Option<u64>,
    pub sources: Vec<String>,
}

impl PlanInfo {
    /// Protection apportée par ce plan à un dossier qu'il couvre entièrement. `None` : un
    /// plan manuel jamais lancé n'a encore rien copié.
    fn level(&self) -> Option<Level> {
        Some(match (self.automatic, self.healthy, self.last_success.is_some()) {
            (true, false, _) => Level::Late,
            (true, true, false) => Level::Pending,
            (true, true, true) if self.kind == JobKind::Protected => Level::Protected,
            (true, true, true) => Level::Copied,
            (false, _, true) => Level::OneOff,
            (false, _, false) => return None,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cover {
    pub plan_id: String,
    pub plan_name: String,
    pub level: Level,
    pub last_success: Option<u64>,
    /// Sous-dossier sauvegardé, quand le plan ne couvre qu'une partie du dossier.
    pub subfolder: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Nom affiché pour un dossier personnel (« Documents »), absent sinon.
    pub label: Option<String>,
    pub path: String,
    pub personal: bool,
    pub level: Level,
    /// Plans qui couvrent tout le dossier, du meilleur au moins bon.
    pub full: Vec<Cover>,
    /// Plans qui n'en couvrent que des sous-dossiers.
    pub partial: Vec<Cover>,
}

fn same(a: &str, b: &str) -> bool {
    path_is_inside(a, b) && path_is_inside(b, a)
}

/// Couverture d'un dossier précis (par exemple un sous-dossier du Bureau) : il hérite de la
/// protection de tout plan qui sauvegarde l'un de ses dossiers parents.
pub fn entry_for(label: Option<String>, path: &str, personal: bool, plans: &[PlanInfo]) -> Entry {
    let mut full = vec![];
    let mut partial = vec![];
    for plan in plans {
        let Some(level) = plan.level() else { continue };
        let cover = |subfolder: Option<String>| Cover {
            plan_id: plan.id.clone(),
            plan_name: plan.name.clone(),
            level,
            last_success: plan.last_success,
            subfolder,
        };
        // Un dossier source égal au dossier, ou qui le contient : couverture complète.
        if plan.sources.iter().any(|s| path_is_inside(path, s)) {
            full.push(cover(None));
        } else {
            for s in plan.sources.iter().filter(|s| path_is_inside(s, path)) {
                partial.push(cover(Some(s.clone())));
            }
        }
    }
    full.sort_by_key(|c| c.level);
    partial.sort_by_key(|c| c.level);
    let level = match full.first() {
        Some(best) => best.level,
        None if !partial.is_empty() => Level::Partial,
        None => Level::None,
    };
    Entry { label, path: path.to_string(), personal, level, full, partial }
}

/// Un disque de l'ordinateur autre que celui du système, avec ce qui en est sauvegardé.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveCover {
    #[serde(flatten)]
    pub drive: crate::drives::Drive,
    pub entry: Entry,
    /// Sauvegardes dont la destination est sur ce disque.
    pub destination_of: Vec<String>,
}

/// Les disques autres que celui du système (`skip` : racines à ne pas proposer, comme le
/// lecteur virtuel de Google Drive, déjà proposé comme service en ligne). `destinations` :
/// nom et destination de chaque sauvegarde.
pub fn drives(
    drives: Vec<crate::drives::Drive>,
    skip: &[String],
    destinations: &[(String, String)],
    plans: &[PlanInfo],
) -> Vec<DriveCover> {
    drives
        .into_iter()
        .filter(|d| !d.system && !skip.iter().any(|s| same(s, &d.root)))
        .map(|drive| DriveCover {
            entry: entry_for(None, &drive.root, false, plans),
            destination_of: destinations
                .iter()
                .filter(|(_, dir)| path_is_inside(dir, &drive.root))
                .map(|(name, _)| name.clone())
                .collect(),
            drive,
        })
        .collect()
}

/// Dossiers personnels d'abord (dans l'ordre donné), puis les autres dossiers déjà
/// sauvegardés qui ne sont dans aucun dossier personnel (« D:\Photos »).
pub fn evaluate(personal: &[(String, String)], plans: &[PlanInfo]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = personal
        .iter()
        .map(|(label, path)| entry_for(Some(label.clone()), path, true, plans))
        .collect();

    let mut others: Vec<String> = vec![];
    for source in plans.iter().filter(|p| p.level().is_some()).flat_map(|p| &p.sources) {
        let in_personal = personal.iter().any(|(_, p)| path_is_inside(source, p));
        let already = others.iter().any(|o| same(o, source));
        if !in_personal && !already {
            others.push(source.clone());
        }
    }
    // Un dossier contenu dans un autre de la liste y est déjà compté.
    let others: Vec<String> = others
        .iter()
        .filter(|o| !others.iter().any(|p| !same(p, o) && path_is_inside(o, p)))
        .cloned()
        .collect();
    entries.extend(others.iter().map(|o| entry_for(None, o, false, plans)));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_drives_show_what_is_backed_up_and_what_they_receive() {
        let drive = |root: &str, system: bool| crate::drives::Drive {
            root: root.into(),
            label: String::new(),
            kind: "fixed",
            system,
            free: None,
            total: None,
        };
        let plan = PlanInfo {
            id: "p".into(),
            name: "Photos".into(),
            kind: JobKind::Protected,
            automatic: true,
            healthy: true,
            last_success: Some(1),
            sources: vec!["D:\\Photos".into()],
        };
        let list = drives(
            vec![drive("C:\\", true), drive("D:\\", false), drive("E:\\", false), drive("G:\\", false)],
            &["G:\\".into()],
            &[("Photos".into(), "E:\\Sauvegardes\\Photos".into())],
            &[plan],
        );
        let roots: Vec<&str> = list.iter().map(|d| d.drive.root.as_str()).collect();
        assert_eq!(roots, ["D:\\", "E:\\"], "ni le disque du système ni un lecteur virtuel");
        assert_eq!(list[0].entry.level, Level::Partial);
        assert!(list[0].destination_of.is_empty());
        assert_eq!(list[1].entry.level, Level::None);
        assert_eq!(list[1].destination_of, ["Photos"]);
    }

    fn plan(id: &str, kind: JobKind, automatic: bool, healthy: bool, ok: bool, sources: &[&str]) -> PlanInfo {
        PlanInfo {
            id: id.into(),
            name: format!("Plan {id}"),
            kind,
            automatic,
            healthy,
            last_success: ok.then_some(100),
            sources: sources.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn personal() -> Vec<(String, String)> {
        [("Documents", "C:\\U\\moi\\Documents"), ("Images", "C:\\U\\moi\\Pictures"), ("Bureau", "C:\\U\\moi\\Desktop")]
            .iter()
            .map(|(l, p)| (l.to_string(), p.to_string()))
            .collect()
    }

    fn level_of<'a>(entries: &'a [Entry], path: &str) -> &'a Entry {
        entries.iter().find(|e| e.path == path).unwrap()
    }

    #[test]
    fn the_best_protection_wins_and_all_plans_are_listed() {
        let plans = vec![
            plan("copie", JobKind::Simple, true, true, true, &["C:\\U\\moi\\Documents"]),
            plan("secu", JobKind::Protected, true, true, true, &["c:/u/moi/documents/"]),
        ];
        let e = evaluate(&personal(), &plans);
        let docs = level_of(&e, "C:\\U\\moi\\Documents");
        assert_eq!(docs.level, Level::Protected);
        assert_eq!(docs.full.iter().map(|c| c.plan_id.as_str()).collect::<Vec<_>>(), ["secu", "copie"]);
        assert_eq!(level_of(&e, "C:\\U\\moi\\Desktop").level, Level::None);
    }

    #[test]
    fn levels_follow_plan_kind_schedule_and_health() {
        let cases = [
            (plan("a", JobKind::Protected, true, true, true, &["C:\\U\\moi\\Pictures"]), Level::Protected),
            (plan("a", JobKind::Simple, true, true, true, &["C:\\U\\moi\\Pictures"]), Level::Copied),
            (plan("a", JobKind::Protected, true, true, false, &["C:\\U\\moi\\Pictures"]), Level::Pending),
            (plan("a", JobKind::Protected, true, false, true, &["C:\\U\\moi\\Pictures"]), Level::Late),
            (plan("a", JobKind::Simple, false, true, true, &["C:\\U\\moi\\Pictures"]), Level::OneOff),
            // Copie unique jamais lancée : rien n'a été copié.
            (plan("a", JobKind::Simple, false, true, false, &["C:\\U\\moi\\Pictures"]), Level::None),
        ];
        for (p, expected) in cases {
            let e = evaluate(&personal(), &[p.clone()]);
            assert_eq!(level_of(&e, "C:\\U\\moi\\Pictures").level, expected, "{p:?}");
        }
    }

    #[test]
    fn a_parent_folder_covers_everything_inside_and_subfolders_are_partial() {
        let plans = vec![
            plan("profil", JobKind::Protected, true, true, true, &["C:\\U\\moi"]),
            plan("factures", JobKind::Simple, true, true, true, &["D:\\Archives", "C:\\U\\moi\\Desktop\\Factures"]),
        ];
        let only_factures = evaluate(&personal(), &plans[1..]);
        let desk = level_of(&only_factures, "C:\\U\\moi\\Desktop");
        assert_eq!(desk.level, Level::Partial);
        assert_eq!(desk.partial[0].subfolder.as_deref(), Some("C:\\U\\moi\\Desktop\\Factures"));

        let e = evaluate(&personal(), &plans);
        // Tout le profil est sauvegardé : chaque dossier personnel est protégé.
        assert!(e.iter().filter(|x| x.personal).all(|x| x.level == Level::Protected));
        // Le profil et D:\Archives apparaissent comme « autres dossiers », pas Factures
        // (déjà dans le Bureau).
        let others: Vec<&str> = e.iter().filter(|x| !x.personal).map(|x| x.path.as_str()).collect();
        assert_eq!(others, ["C:\\U\\moi", "D:\\Archives"]);
    }

    #[test]
    fn a_subfolder_inherits_the_protection_of_its_parents() {
        let plans = vec![plan("secu", JobKind::Protected, true, true, true, &["C:\\U\\moi\\Desktop"])];
        let sub = entry_for(None, "C:\\U\\moi\\Desktop\\Projets\\2025", false, &plans);
        assert_eq!(sub.level, Level::Protected);
        assert_eq!(sub.full[0].plan_id, "secu");
        // Un dossier voisin au nom proche n'est pas couvert.
        assert_eq!(entry_for(None, "C:\\U\\moi\\Desktop-old", false, &plans).level, Level::None);
        // Le parent d'un dossier sauvegardé n'est couvert qu'en partie.
        let parent = entry_for(None, "C:\\U\\moi", false, &plans);
        assert_eq!(parent.level, Level::Partial);
    }

    #[test]
    fn other_folders_are_deduplicated_and_nested_ones_merged() {
        let plans = vec![
            plan("a", JobKind::Protected, true, true, true, &["D:\\Photos"]),
            plan("b", JobKind::Simple, false, true, true, &["d:\\photos\\", "D:\\Photos\\2024"]),
            plan("jamais", JobKind::Simple, false, true, false, &["E:\\Rien"]),
        ];
        let e = evaluate(&personal(), &plans);
        let others: Vec<&Entry> = e.iter().filter(|x| !x.personal).collect();
        assert_eq!(others.len(), 1, "{others:?}");
        assert_eq!(others[0].level, Level::Protected);
        assert_eq!(others[0].full.len(), 2);
        assert_eq!(others[0].partial.len(), 0, "D:\\Photos\\2024 est déjà couvert par le plan b");
    }
}
