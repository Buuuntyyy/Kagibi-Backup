//! Le chemin complet de l'analyse détaillée **sans élévation** (la demande de Windows ne
//! peut pas être acceptée par un test) : le vrai smartctl, la connexion locale et le jeton.
//! Ignoré (avec un message) si smartctl est introuvable.

use app_lib::smart::{receive, send_report};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;

#[test]
fn the_report_comes_back_with_its_token() {
    let smartctl = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/binaries/smartctl-x86_64-pc-windows-msvc.exe"));
    if !smartctl.is_file() {
        eprintln!("smartctl introuvable : test ignoré");
        return;
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    // Un intrus sans le bon jeton est ignoré.
    {
        use std::io::Write;
        let mut intruder = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        intruder.write_all(b"autre\n[]").unwrap();
    }
    let sender = std::thread::spawn(move || send_report(&smartctl, port, "jeton"));
    let report = receive(&listener, "jeton", &|| true).unwrap();
    sender.join().unwrap().unwrap();
    assert_eq!(report.len(), app_lib::health::list().len());

    // Programme arrêté sans avoir rien envoyé : on n'attend pas le délai complet.
    assert!(receive(&listener, "jeton", &|| false).is_err());
}
