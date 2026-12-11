//! `Takt-Setup.exe`: eine einzelne Datei zum Weitergeben. Sie packt Takt in einen Ordner auf Zeit aus und startet es
//! mit `--einrichten`. Das Fenster zum Einrichten gehört zu Takt selbst und sieht deshalb aus wie die App.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::Command;
use std::time::Duration;
use std::{env, fs, thread};

const PARTS: [(&str, &[u8]); 2] = [
    ("WebView2Loader.dll", include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll.z"))),
    ("Takt.exe", include_bytes!(concat!(env!("OUT_DIR"), "/Takt.exe.z"))),
];

fn unpack(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|error| format!("Der Ordner {} ließ sich nicht anlegen ({error}).", folder.display()))?;
    for (name, packed) in PARTS {
        let data = miniz_oxide::inflate::decompress_to_vec(packed).unwrap_or_default();
        if data.is_empty() {
            return Err("Diese Datei ist unvollständig gebaut: Takt fehlt darin.".into());
        }
        fs::write(folder.join(name), data).map_err(|error| format!("{name} ließ sich nicht auspacken ({error})."))?;
    }
    Ok(())
}

/// Startet das Einrichten und wartet, bis es zu ist. Was dieser Datei mitgegeben wurde, etwa `--aktualisieren`, reicht sie weiter.
fn run(folder: &Path) -> Result<(), String> {
    let mut setup = Command::new(folder.join("Takt.exe"));
    setup.arg("--einrichten").args(env::args_os().skip(1)).current_dir(folder);
    setup.status().map(drop).map_err(|error| format!("Das Einrichten ließ sich nicht starten ({error})."))
}

fn tell(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: Beide Texte sind nullterminiert und leben bis zum Ende des Aufrufs.
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Takt einrichten").as_ptr(), MB_OK | MB_ICONERROR) };
}

fn main() {
    let folder = env::temp_dir().join(format!("Takt-Setup-{}", std::process::id()));
    let result = unpack(&folder).and_then(|()| run(&folder));
    // Die Browseransicht des Einrichtens gibt ihre Dateien erst einen Moment nach dem Schließen frei.
    for _ in 0..20 {
        if fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
    if let Err(text) = result {
        tell(&text);
        std::process::exit(1);
    }
}
