//! Legt `WebView2Loader.dll` neben das Programm und gibt ihm Symbol und Versionsangaben mit.
//! Die Ressourcendatei entsteht hier von Hand, weil es ohne Visual Studio keinen Ressourcen-Compiler gibt.

use std::path::{Path, PathBuf};
use std::{env, fs};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
/// Unter dieser Nummer lädt das Fenster sein Symbol.
const ICON_ID: u16 = 1;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=vendor/WebView2Loader.dll");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    // Ohne die DLL im selben Ordner startet das Programm nicht.
    let profile = env::var("PROFILE").unwrap();
    if let Some(folder) = out.ancestors().find(|dir| dir.file_name().is_some_and(|name| name == profile.as_str())) {
        fs::copy("vendor/WebView2Loader.dll", folder.join("WebView2Loader.dll")).expect("WebView2Loader.dll kopieren");
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut res = Vec::new();
    entry(&mut res, 0, 0, &[]);
    icons(&mut res, &fs::read("assets/icon.ico").expect("assets/icon.ico lesen"));
    entry(&mut res, RT_VERSION, 1, &version_info(&version));
    let file = out.join("takt.res");
    fs::write(&file, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", unix(&file));
}

fn unix(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Ein Eintrag einer `.res`-Datei: Kopf mit Art und Nummer, dann die Daten, auf vier Byte aufgefüllt.
fn entry(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for word in [0xFFFF, kind, 0xFFFF, id] {
        res.extend(word.to_le_bytes());
    }
    res.extend([0u8; 16]);
    res.extend(data);
    pad(res);
}

fn pad(bytes: &mut Vec<u8>) {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
}

/// Zerlegt die `.ico`-Datei: jedes Bild wird ein eigener Eintrag, dazu kommt das Verzeichnis.
fn icons(res: &mut Vec<u8>, ico: &[u8]) {
    let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let long = |at: usize| u32::from_le_bytes([ico[at], ico[at + 1], ico[at + 2], ico[at + 3]]) as usize;
    let count = word(4);
    let mut group = Vec::new();
    for value in [0, 1, count] {
        group.extend(value.to_le_bytes());
    }
    for index in 0..count {
        let at = 6 + 16 * index as usize;
        let (size, offset) = (long(at + 8), long(at + 12));
        entry(res, RT_ICON, index + 1, &ico[offset..offset + size]);
        group.extend(&ico[at..at + 12]);
        group.extend((index + 1).to_le_bytes());
    }
    entry(res, RT_GROUP_ICON, ICON_ID, &group);
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Ein Knoten der Versionsangaben: Länge, Länge des Werts, Art, Name, Wert, Kinder.
fn node(key: &str, value: &[u8], value_len: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0u8; 6];
    out.extend(wide(key));
    pad(&mut out);
    out.extend(value);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let head = [out.len() as u16, value_len as u16, u16::from(text)];
    for (i, word) in head.into_iter().enumerate() {
        out[i * 2..i * 2 + 2].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn version_info(version: &str) -> Vec<u8> {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    // Kennung, Aufbau 1.0, zweimal die Version, Maske, Merker, Windows NT, Anwendung, Unterart, Datum
    let fixed: Vec<u8> =
        [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();

    let text = |key: &str, value: &str| node(key, &wide(value), value.encode_utf16().count() + 1, true, &[]);
    let strings = [
        text("FileDescription", "Takt"),
        text("FileVersion", version),
        text("InternalName", "Takt"),
        text("OriginalFilename", "Takt.exe"),
        text("ProductName", "Takt"),
        text("ProductVersion", version),
    ];
    // 0407 = Deutsch, 04B0 = Unicode
    let table = node("040704B0", &[], 0, true, &strings);
    let translation = node("Translation", &[0x07, 0x04, 0xB0, 0x04], 4, false, &[]);
    let children = [node("StringFileInfo", &[], 0, true, &[table]), node("VarFileInfo", &[], 0, true, &[translation])];
    node("VS_VERSION_INFO", &fixed, fixed.len(), false, &children)
}
