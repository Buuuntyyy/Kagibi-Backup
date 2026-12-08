// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Lancé par la tâche planifiée du système : exécute un plan sans ouvrir de fenêtre.
    let args: Vec<String> = std::env::args().collect();
    // Relancé en administrateur par la fenêtre : analyse des disques, puis s'arrête.
    if let Some(i) = args.iter().position(|a| a == app_lib::smart::REPORT_ARG) {
        std::process::exit(app_lib::smart::run_cli(&args[i + 1..]));
    }
    // Lancé par la tâche de surveillance : prévient si des plans ont un problème.
    if args.iter().any(|a| a == "--check-alerts") {
        std::process::exit(app_lib::alerts::run_check_cli());
    }
    // Lancé par la fenêtre : rattrape les sauvegardes en retard.
    if args.iter().any(|a| a == "--catch-up") {
        std::process::exit(app_lib::catchup::run_cli());
    }
    if let Some(i) = args.iter().position(|a| a == "--run-job") {
        match args.get(i + 1) {
            Some(id) => std::process::exit(app_lib::runner::run_job_cli(id)),
            None => {
                eprintln!("--run-job nécessite un identifiant de plan");
                std::process::exit(2);
            }
        }
    }
    app_lib::run()
}
