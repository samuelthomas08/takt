//! Takt: zeigt, was heute dran ist, und hält fest, was gemacht wurde.

// Im fertigen Programm öffnet sich kein Konsolenfenster.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Bausteine der Oberfläche heißen wie in HTML groß: `Button`, `Side`.
#![allow(non_snake_case)]

mod badge;
mod files;
mod setup;
mod store;
mod system;
mod ui;
mod window;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// Aus `assets/tailwind.css` erzeugt, siehe README
const STYLE: &str = include_str!("../assets/app.css");
const SCRIPT: &str = include_str!("../assets/page.js");
const LATIN: &[u8] = include_bytes!("../assets/fonts/geist-latin.woff2");
const LATIN_EXT: &[u8] = include_bytes!("../assets/fonts/geist-latin-ext.woff2");
const LATIN_RANGE: &str = "U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD";
const LATIN_EXT_RANGE: &str = "U+0100-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+0304,U+0308,U+0329,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2020,U+20A0-20AB,U+20AD-20C0,U+2113,U+2C60-2C7F,U+A720-A7FF";

/// Die Schrift reist im Programm mit, damit Takt überall gleich aussieht.
fn font(file: &[u8], range: &str) -> String {
    let data = STANDARD.encode(file);
    format!(
        "@font-face{{font-family:'Geist Variable';font-weight:100 900;font-display:block;\
         src:url(data:font/woff2;base64,{data}) format('woff2-variations');unicode-range:{range}}}"
    )
}

/// Die eine Seite, in der die Oberfläche lebt. `lang` sorgt für deutsche Silbentrennung.
fn page() -> String {
    let fonts = font(LATIN, LATIN_RANGE) + &font(LATIN_EXT, LATIN_EXT_RANGE);
    let scheme = system::theme().scheme();
    format!(
        "<!doctype html><html lang=\"de\" style=\"color-scheme:{scheme}\"><head><meta charset=\"utf-8\"><title>Takt</title>\
         <style>{fonts}{STYLE}</style></head><body><div id=\"main\"></div><script>{SCRIPT}</script></body></html>"
    )
}

fn main() {
    // Vor dem ersten Bild, damit es gleich in den richtigen Farben kommt
    system::set_theme(files::load_state().unwrap_or_default().settings.theme);
    // Mit `--einrichten` oder `--entfernen` zeigt sich statt der App das Fenster zum Einrichten.
    if setup::from_args().is_some() {
        dioxus::LaunchBuilder::desktop().with_cfg(window::setup_config(page())).launch(ui::setup::Setup);
    } else if system::first_instance() {
        dioxus::LaunchBuilder::desktop().with_cfg(window::config(page())).launch(ui::App);
    }
}
