//! Was auf der Platte liegt: Einstellungen und Tickets, die gestoppten Zeiten, die Lage des Fensters
//! und der API-Schlüssel. Der Schlüssel steht nie in einer Datei, sondern bei Windows.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::{fs, io};

use chrono::{DateTime, Local, NaiveDate};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use takt_core::calendar::Calendar;
use takt_core::track::{Entry, Running, TimeLog};
use takt_core::types::{Adjust, Column, Settings, Ticket};
use takt_core::youtrack::Board;

use crate::store::{Mode, Span};
use crate::system::{data_folder, now, test_folder};

fn file(name: &str) -> PathBuf {
    data_folder().join(name)
}

fn read<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(file(name)).ok()?).ok()
}

/// Erst daneben schreiben, dann umbenennen: ein Absturz hinterlässt nie eine halbe Datei.
fn write(name: &str, text: &str) -> io::Result<()> {
    fs::create_dir_all(data_folder())?;
    let draft = file(&format!("{name}.neu"));
    fs::write(&draft, text)?;
    fs::rename(draft, file(name))
}

// ── Einstellungen, Tickets, Ziele ───────────────────────────────────────────

const STATE: &str = "state.json";

/// Der Tag, an dem zuletzt gespeichert wurde. Frühere Fassungen legten hier auch den Tagesablauf ab.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub date: NaiveDate,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub version: u32,
    pub mode: Mode,
    pub view: Span,
    /// Vergrößerung des Kalenders in der Höhe; 0 heißt: nicht gespeichert
    pub zoom: f64,
    pub settings: Settings,
    pub tickets: Vec<Ticket>,
    pub board_columns: Vec<Column>,
    pub board_name: String,
    pub adjust: Adjust,
    pub day: Option<Day>,
    /// Millisekunden seit 1970
    pub last_scan: Option<i64>,
}

/// Liest auch die Datei der früheren Fassung (Version 1).
pub fn load_state() -> Option<Saved> {
    // Beim ersten Start gilt, was die frühere Fassung hinterlassen hat. Deren Datei bleibt, wie sie ist.
    let former = || serde_json::from_str(&fs::read_to_string(crate::system::former_folder().join(STATE)).ok()?).ok();
    let value: Value = read(STATE).or_else(former)?;
    let version = value.get("version")?.as_u64()?;
    if !matches!(version, 1 | 2) {
        return None;
    }
    // Jedes Stück einzeln: Was sich nicht lesen lässt, fällt auf den Standard zurück, statt alles mitzureißen.
    fn part<T: DeserializeOwned + Default>(value: &Value, name: &str) -> T {
        value.get(name).cloned().and_then(|part| serde_json::from_value(part).ok()).unwrap_or_default()
    }
    Some(Saved {
        version: 2,
        mode: part(&value, "mode"),
        view: part(&value, "view"),
        zoom: part(&value, "zoom"),
        settings: part(&value, "settings"),
        tickets: part(&value, "tickets"),
        board_columns: part(&value, "boardColumns"),
        board_name: part(&value, "boardName"),
        adjust: part(&value, "adjust"),
        day: part(&value, "day"),
        last_scan: part(&value, "lastScan"),
    })
}

pub fn save_state(text: &str) {
    let _ = write(STATE, text);
}

// ── Gestoppte Zeiten ────────────────────────────────────────────────────────

const TIMES: &str = "times.json";
const TIMES_BACKUP: &str = "times.sicherung.json";
const ALIVE: &str = "times.lebenszeichen.txt";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Times {
    running: Option<Running>,
    entries: Vec<Entry>,
}

/// Liest die gestoppten Zeiten. Eine lesbare Datei wird dabei zur Sicherung für das nächste Mal.
pub fn load_times() -> TimeLog {
    let times = match read::<Times>(TIMES) {
        Some(times) => {
            let _ = fs::copy(file(TIMES), file(TIMES_BACKUP));
            times
        }
        None => {
            // Unlesbares aufheben statt überschreiben, dann zurück zum letzten guten Stand.
            if file(TIMES).exists() {
                let _ = fs::rename(file(TIMES), file(&format!("times.unlesbar-{}.json", now().format("%Y%m%d-%H%M%S"))));
            }
            read(TIMES_BACKUP).unwrap_or_default()
        }
    };
    TimeLog::new(times.entries, times.running)
}

/// Ein Eintrag je Zeile, damit die Datei auch ohne Takt lesbar bleibt.
pub fn times_text(log: &TimeLog) -> String {
    fn line<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap_or_else(|_| "null".into())
    }
    let entries: Vec<String> = log.entries().iter().map(line).collect();
    format!("{{\n\"version\": 1,\n\"running\": {},\n\"entries\": [\n{}\n]\n}}\n", line(&log.running()), entries.join(",\n"))
}

pub fn save_times(log: &TimeLog) {
    let _ = write(TIMES, &times_text(log));
}

/// Hält fest, dass Takt gerade noch lief. Daran endet die Uhr, falls der PC ausgeht.
pub fn save_alive(time: DateTime<Local>) {
    let _ = write(ALIVE, &time.to_rfc3339());
}

pub fn load_alive() -> Option<DateTime<Local>> {
    let text = fs::read_to_string(file(ALIVE)).ok()?;
    Some(DateTime::parse_from_rfc3339(text.trim()).ok()?.with_timezone(&Local))
}

// ── Kalenderabos ────────────────────────────────────────────────────────────

/// Die Abos samt ihren Adressen und den zuletzt gelesenen Terminen. So stehen die Termine auch ohne Netz gleich da.
const CALENDARS: &str = "calendars.json";

pub fn load_calendars() -> Vec<Calendar> {
    read(CALENDARS).unwrap_or_default()
}

pub fn save_calendars(calendars: &[Calendar]) {
    if let Ok(text) = serde_json::to_string(calendars) {
        let _ = write(CALENDARS, &text);
    }
}

/// Der Text einer eingelesenen Kalenderdatei. Takt hebt ihn auf, weil Serien jeden Tag weiterlaufen und die Datei
/// selbst meist nur im Ordner für Downloads liegt.
fn calendar_copy(id: &str) -> String {
    format!("{id}.ics")
}

pub fn load_calendar_copy(id: &str) -> Option<String> {
    fs::read_to_string(file(&calendar_copy(id))).ok()
}

pub fn save_calendar_copy(id: &str, text: &str) -> io::Result<()> {
    write(&calendar_copy(id), text)
}

pub fn remove_calendar_copy(id: &str) {
    let _ = fs::remove_file(file(&calendar_copy(id)));
}

// ── Fenster ─────────────────────────────────────────────────────────────────

const WINDOW: &str = "window.json";

/// Lage des nicht maximierten Fensters in Bildschirmpunkten, so wie Windows sie führt
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

pub fn load_place() -> Option<Place> {
    read(WINDOW)
}

pub fn save_place(place: Place) {
    if let Ok(text) = serde_json::to_string(&place) {
        let _ = write(WINDOW, &text);
    }
}

// ── Anzeige am Bildschirm ───────────────────────────────────────────────────

const BADGE: &str = "badge.json";

/// Wohin die kleine Anzeige geschoben wurde: ihre linke obere Ecke in Bildschirmpunkten
pub fn load_badge() -> Option<(i32, i32)> {
    read(BADGE)
}

pub fn save_badge(x: i32, y: i32) {
    if let Ok(text) = serde_json::to_string(&(x, y)) {
        let _ = write(BADGE, &text);
    }
}

// ── API-Schlüssel ───────────────────────────────────────────────────────────

/// Unter diesem Namen steht der Schlüssel in der Anmeldeinformationsverwaltung von Windows,
/// je YouTrack-Adresse einer. So geht er nie an einen anderen Rechner.
const VAULT: &str = "Takt";
/// Nur für Testläufe gegen ein nachgebautes YouTrack auf dem eigenen Rechner: der erfundene Schlüssel
/// in einer Datei, damit er nicht bei Windows landet. Ein echter Schlüssel steht nie in einer Datei.
const TEST_KEYS: &str = "keys.json";

fn in_file(board: &Board) -> bool {
    test_folder().is_some() && board.is_local()
}

fn vault(board: &Board) -> Result<keyring::Entry, String> {
    keyring::Entry::new(VAULT, &board.base).map_err(|error| error.to_string())
}

pub fn load_key(board: &Board) -> Option<String> {
    let key = if in_file(board) {
        read::<BTreeMap<String, String>>(TEST_KEYS)?.remove(&board.base)
    } else {
        vault(board).ok()?.get_password().ok()
    };
    key.filter(|key| !key.trim().is_empty())
}

/// Speichert den Schlüssel, ein leerer löscht ihn.
pub fn save_key(board: &Board, key: &str) -> Result<(), String> {
    let failed = |error: String| format!("Windows konnte den Schlüssel nicht speichern: {error}");
    if in_file(board) {
        let mut keys: BTreeMap<String, String> = read(TEST_KEYS).unwrap_or_default();
        keys.insert(board.base.clone(), key.into());
        keys.retain(|_, key| !key.is_empty());
        let text = serde_json::to_string(&keys).map_err(|error| failed(error.to_string()))?;
        return write(TEST_KEYS, &text).map_err(|error| failed(error.to_string()));
    }
    let entry = vault(board).map_err(failed)?;
    let done = if key.is_empty() { entry.delete_credential() } else { entry.set_password(key) };
    match done {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(failed(error.to_string())),
    }
}
