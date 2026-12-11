//! Legt `WebView2Loader.dll` neben das Programm und gibt ihm Symbol und Versionsangaben mit.

use std::path::{Path, PathBuf};
use std::{env, fs};

include!("build/resources.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/resources.rs");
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
    println!("cargo:rustc-link-arg-bins={}", resources(&out, Path::new("assets/icon.ico"), "Takt", "Takt.exe"));
}
