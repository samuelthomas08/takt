//! Was Takt von Windows braucht: Uhrzeit, Ordner, Autostart, helles oder dunkles Fenster.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use chrono::{DateTime, Local, NaiveDateTime, TimeDelta};
use takt_core::types::Theme;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

/// Name des Fensters bei Windows. Daran findet ein zweiter Start das erste Fenster.
pub const WINDOW_CLASS: &str = "Takt";

fn test_setting(name: &str) -> Option<String> {
    if cfg!(debug_assertions) { std::env::var(name).ok().filter(|value| !value.is_empty()) } else { None }
}

/// Die Uhrzeit. Zum Testen lässt sie sich mit `TAKT_NOW=2026-12-10T10:07:00` stellen und läuft von dort weiter.
pub fn now() -> DateTime<Local> {
    static START: OnceLock<Option<(DateTime<Local>, Instant)>> = OnceLock::new();
    let start = START.get_or_init(|| {
        let text = test_setting("TAKT_NOW")?;
        let time = NaiveDateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M:%S").ok()?;
        Some((time.and_local_timezone(Local).earliest()?, Instant::now()))
    });
    match start {
        Some((time, since)) => *time + TimeDelta::from_std(since.elapsed()).unwrap_or_default(),
        None => Local::now(),
    }
}

/// Ferngesteuerte Testläufe bleiben mit `TAKT_HIDDEN=1` unsichtbar: Sie nehmen niemandem den Fokus weg,
/// und niemand hält ihr Fenster für die echte App.
pub fn hidden() -> bool {
    test_setting("TAKT_HIDDEN").is_some()
}

/// Ein eigener Ordner zum Testen, damit die echten Daten unberührt bleiben.
pub fn test_folder() -> Option<PathBuf> {
    test_setting("TAKT_DATA").map(PathBuf::from)
}

/// Hier liegen Einstellungen und gestoppte Zeiten: `%APPDATA%\Takt`
pub fn data_folder() -> PathBuf {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    test_folder().unwrap_or_else(|| roaming.join("Takt"))
}

/// Der Ordner der früheren Fassung, die noch „Tagwerk“ hieß. Von dort kommen beim ersten Start Einstellungen und Zeiten.
pub fn former_folder() -> PathBuf {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    test_folder().unwrap_or(roaming).join("Tagwerk")
}

/// Zwischenspeicher der eingebauten Browseransicht
pub fn webview_folder() -> PathBuf {
    match test_folder() {
        Some(folder) => folder.join("webview"),
        None => std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Takt"),
    }
}

/// Lässt eine Kalenderdatei auswählen. Zum Testen nennt `TAKT_FILE` sie, dann öffnet sich kein Fenster.
pub async fn pick_calendar_file() -> Option<PathBuf> {
    if let Some(path) = test_setting("TAKT_FILE") {
        return Some(path.into());
    }
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Kalenderdatei auswählen")
        .add_filter("Kalender (*.ics)", &["ics", "ical", "ifb", "vcs"])
        .add_filter("Alle Dateien", &["*"])
        .set_parent(&*dioxus::desktop::window().window);
    Some(dialog.pick_file().await?.path().to_path_buf())
}

/// Die Wahl aus den Einstellungen
static THEME: Mutex<Theme> = Mutex::new(Theme::System);

pub fn theme() -> Theme {
    *THEME.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn set_theme(theme: Theme) {
    *THEME.lock().unwrap_or_else(PoisonError::into_inner) = theme;
}

/// Ist Takt gerade dunkel? Die eigene Wahl geht vor, sonst entscheidet Windows.
pub fn dark() -> bool {
    match theme() {
        Theme::System => dark_windows(),
        Theme::Light => false,
        Theme::Dark => true,
    }
}

fn dark_windows() -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let light = RegKey::predef(HKEY_CURRENT_USER).open_subkey(key).and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"));
    light.is_ok_and(|light| light == 0)
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Takt";

fn start_command() -> Option<String> {
    Some(format!("\"{}\"", std::env::current_exe().ok()?.display()))
}

/// Startet Takt mit Windows? `None` beim Entwickeln, dort gibt es nichts einzutragen.
pub fn autostart() -> Option<bool> {
    if cfg!(debug_assertions) {
        return None;
    }
    let entry = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|run| run.get_value::<String, _>(RUN_NAME));
    Some(entry.is_ok_and(|command| Some(command) == start_command()))
}

pub fn set_autostart(on: bool) -> Option<bool> {
    autostart()?;
    if let Ok((run, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN) {
        let _ = match start_command().filter(|_| on) {
            Some(command) => run.set_value(RUN_NAME, &command),
            None => run.delete_value(RUN_NAME),
        };
    }
    autostart()
}

/// Sorgt dafür, dass Takt nur einmal läuft. Läuft es schon, kommt dessen Fenster nach vorn und `false` zurück.
pub fn first_instance() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    // Testläufe mit eigenem Ordner dürfen neben dem echten Takt laufen.
    if test_folder().is_some() {
        return true;
    }
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: Alle Zeiger zeigen auf nullterminierte Texte, die bis zum Ende des Aufrufs leben.
    // Das Handle bleibt absichtlich offen, solange das Programm läuft.
    unsafe {
        CreateMutexW(std::ptr::null(), 0, wide("Takt.Einmal").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
    }
    wake_other();
    false
}

/// Holt das Fenster des schon laufenden Takt nach vorn.
fn wake_other() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IsIconic, PostMessageW, SW_RESTORE, SetForegroundWindow,
        ShowWindow, WM_COMMAND,
    };

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: Die Texte sind nullterminiert und leben bis zum Ende. Die Aufrufe danach prüfen das Fenster selbst.
    unsafe {
        // Mit der Anzeige am Bildschirm kann das Fenster geschlossen sein. Dann holt das andere Takt es selbst zurück,
        // und dieser Aufruf erlaubt ihm, sich nach vorn zu stellen.
        let display = FindWindowW(wide(crate::badge::CLASS).as_ptr(), std::ptr::null());
        if !display.is_null() {
            let mut process = 0;
            GetWindowThreadProcessId(display, &mut process);
            AllowSetForegroundWindow(process);
            PostMessageW(display, WM_COMMAND, crate::badge::OPEN, 0);
            return;
        }
        let window = FindWindowW(wide(WINDOW_CLASS).as_ptr(), std::ptr::null());
        if !window.is_null() {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
}

/// Öffnet eine Seite im Standardbrowser.
pub fn open(url: &str) {
    let _ = webbrowser::open(url);
}
