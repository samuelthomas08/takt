//! Packt das fertige Takt in `Takt-Setup.exe`. Dafür muss Takt schon gebaut sein:
//! erst `cargo build --release`, dann `cargo build --release -p takt-setup`.

use std::path::{Path, PathBuf};
use std::{env, fs};

include!("../build/resources.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../build/resources.rs");
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let profile = env::var("PROFILE").unwrap();
    let built = out.ancestors().find(|dir| dir.file_name().is_some_and(|name| name == profile.as_str())).map(Path::to_path_buf);
    for name in ["Takt.exe", "WebView2Loader.dll"] {
        let source = built.as_ref().map(|folder| folder.join(name)).unwrap_or_default();
        println!("cargo:rerun-if-changed={}", source.display());
        // Fehlt Takt noch, entsteht ein leeres Paket. Das Programm sagt dann beim Start, was fehlt.
        let data = fs::read(&source).unwrap_or_default();
        fs::write(out.join(format!("{name}.z")), miniz_oxide::deflate::compress_to_vec(&data, 9)).unwrap();
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg-bins={}", resources(&out, Path::new("../assets/icon.ico"), "Takt einrichten", "Takt-Setup.exe"));
    }
}
