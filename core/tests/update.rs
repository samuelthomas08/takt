//! Updates: die Suche und das Laden, gegen ein nachgebautes GitHub

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use serde_json::json;
use sha2::{Digest, Sha256};
use takt_core::update::{download, latest, newer};

const SETUP: &[u8] = b"So tun, als waere das ein Programm.";

/// Beantwortet die Frage nach der neuesten Veröffentlichung und liefert ihr Setup. `digest`: die Prüfsumme, die es nennt.
fn github(tag: &'static str, digest: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let base = api.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or_default().to_string();
            lines.by_ref().take_while(|line| !line.is_empty()).for_each(drop);
            let (status, kind, body) = match path.as_str() {
                "/releases/latest" if tag.is_empty() => ("404 Not Found", "application/json", b"{}".to_vec()),
                "/releases/latest" => {
                    let asset = json!({ "name": "Takt-Setup-9.0.0.exe", "browser_download_url": format!("{base}/laden/Takt-Setup-9.0.0.exe"), "size": SETUP.len(), "digest": digest });
                    let release =
                        json!({ "tag_name": tag, "body": "Neu in dieser Fassung", "html_url": format!("{base}/seite"), "assets": [asset] });
                    ("200 OK", "application/json", release.to_string().into_bytes())
                }
                "/laden/Takt-Setup-9.0.0.exe" => ("200 OK", "application/octet-stream", SETUP.to_vec()),
                _ => ("404 Not Found", "text/plain", Vec::new()),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body));
        }
    });
    api
}

fn sum() -> String {
    let hash: String = Sha256::digest(SETUP).iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hash}")
}

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("takt-test-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[test]
fn findet_die_neueste_veroeffentlichung_und_laedt_ihr_setup() {
    let release = latest(&github("v9.0.0", sum())).unwrap().unwrap();
    assert_eq!((release.version.as_str(), release.notes.as_str()), ("9.0.0", "Neu in dieser Fassung"));
    assert!(newer(&release.version, "2.1.0"));

    let folder = folder("gut");
    let loaded = AtomicU64::new(0);
    let file = download(&release.setup.unwrap(), &folder, &|bytes| loaded.store(bytes, Ordering::Relaxed)).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), SETUP);
    assert_eq!(loaded.load(Ordering::Relaxed), SETUP.len() as u64);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn verwirft_ein_setup_mit_falscher_pruefsumme() {
    let release = latest(&github("v9.0.0", format!("sha256:{}", "0".repeat(64)))).unwrap().unwrap();
    let folder = folder("falsch");
    let problem = download(&release.setup.unwrap(), &folder, &|_| {}).unwrap_err();
    assert!(problem.contains("beschädigt"), "{problem}");
    // Nichts Halbes bleibt liegen.
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn kommt_damit_zurecht_dass_es_noch_nichts_gibt_oder_github_fehlt() {
    assert_eq!(latest(&github("", String::new())).unwrap(), None);
    let problem = latest("http://127.0.0.1:9").unwrap_err();
    assert!(problem.contains("nicht erreichbar"), "{problem}");
}
