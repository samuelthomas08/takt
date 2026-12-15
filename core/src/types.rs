use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Minuten seit Mitternacht oder eine Dauer in Minuten
pub type Minute = i32;

/// Was eine Board-Spalte für die Listen und die Ziele heißt: zuerst, normal oder ausgeblendet
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnRole {
    First,
    Normal,
    Skip,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ticket {
    pub id: String,
    pub title: String,
    pub column: Option<String>,
    /// In YouTrack als gelöst markiert (durchgestrichene ID)
    pub resolved: bool,
    /// Der Tag, an dem das Ticket in YouTrack gelöst wurde. Fehlt in Ständen, die eine ältere Fassung gespeichert hat.
    pub resolved_on: Option<NaiveDate>,
    pub priority: Option<String>,
    pub estimate: Option<Minute>,
    pub spent: Option<Minute>,
    pub due: Option<NaiveDate>,
    pub board_index: usize,
    /// Der Tag, an dem das Ticket in YouTrack angelegt wurde. Fehlt in Ständen, die eine ältere Fassung gespeichert hat.
    pub created: Option<NaiveDate>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    /// Steht in YouTrack für erledigte Tickets.
    pub resolved: bool,
}

/// Wiederkehrende belegte Zeit, zum Beispiel Pause oder Daily.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixedBlock {
    pub id: String,
    pub title: String,
    /// ISO-Wochentage, 1 = Montag
    pub days: Vec<u32>,
    pub start: Minute,
    pub end: Minute,
}

/// Helles oder dunkles Fenster. Ohne eigene Wahl gilt, was in Windows eingestellt ist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    /// Der Wert für `color-scheme` in der Seite. Alle Farben dort hängen daran.
    pub fn scheme(self) -> &'static str {
        match self {
            Theme::System => "light dark",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub board_url: String,
    pub work_days: Vec<u32>,
    pub work_start: Minute,
    pub work_end: Minute,
    pub fixed: Vec<FixedBlock>,
    /// Annahme für Tickets ohne Schätzung
    pub default_estimate: Minute,
    /// 0 = nur von Hand
    pub refresh_minutes: u32,
    pub column_roles: BTreeMap<String, ColumnRole>,
    /// Name des Schätzfelds. Leer = das Feld des Boards oder bekannte Namen.
    pub estimate_field: String,
    /// Welche der Farben ein Projekt trägt, zum Beispiel „APP“ die erste
    pub hues: BTreeMap<String, u8>,
    /// Schließen lässt Takt als kleine Anzeige weiterlaufen, statt es zu beenden.
    pub keep_running: bool,
    /// Beim Start und alle paar Stunden bei GitHub nach einer neueren Fassung fragen
    pub check_updates: bool,
    /// Beginnt eine feste Zeit, zum Beispiel die Pause, hält die Uhr von selbst an.
    pub pause_at_fixed: bool,
    /// Beginnt ein Termin aus einem Kalenderabo, hält die Uhr von selbst an.
    pub pause_at_events: bool,
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            board_url: String::new(),
            work_days: vec![1, 2, 3, 4, 5],
            work_start: 8 * 60,
            work_end: 17 * 60,
            fixed: vec![FixedBlock { id: "pause".into(), title: "Pause".into(), days: (1..=7).collect(), start: 12 * 60, end: 13 * 60 }],
            default_estimate: 60,
            refresh_minutes: 15,
            column_roles: BTreeMap::new(),
            estimate_field: String::new(),
            hues: BTreeMap::new(),
            keep_running: true,
            check_updates: true,
            pause_at_fixed: true,
            pause_at_events: true,
            theme: Theme::System,
        }
    }
}

/// So viele Farben gibt es für Projekte. Die erste ist das Blau der App.
pub const HUES: u8 = 6;

/// Das Projekt eines Tickets: „APP“ bei „APP-12“. Leer, wenn es keine Ticketnummer ist.
pub fn project_of(ticket: &str) -> &str {
    match ticket.rsplit_once('-') {
        Some((project, number)) if !project.is_empty() && !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()) => {
            project
        }
        _ => "",
    }
}

impl Settings {
    /// Die Farbe für ein Ticket. Ohne Projekt gilt die erste.
    pub fn hue_of(&self, ticket: &str) -> u8 {
        self.hues.get(project_of(ticket)).copied().unwrap_or(0) % HUES
    }

    /// Gibt jedem neuen Projekt die Farbe, die unter den bekannten am seltensten vergeben ist. Einmal vergeben, bleibt sie.
    /// `known` sind die Tickets vom Board und aus den gestoppten Zeiten. Liefert `true`, wenn etwas dazukam.
    pub fn settle_hues<'a>(&mut self, known: impl IntoIterator<Item = &'a str>) -> bool {
        let projects: std::collections::BTreeSet<&str> = known.into_iter().map(project_of).filter(|project| !project.is_empty()).collect();
        let mut added = false;
        for project in &projects {
            if self.hues.contains_key(*project) {
                continue;
            }
            let used = |hue: &u8| projects.iter().filter(|other| self.hues.get(**other) == Some(hue)).count();
            let hue = (0..HUES).min_by_key(used).unwrap_or(0);
            self.hues.insert((*project).to_string(), hue);
            added = true;
        }
        added
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoneMark {
    pub date: NaiveDate,
}

/// Ein Ticket, das man an einem Tag schaffen will
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Goal {
    pub id: String,
    /// Titel von damals: Tickets verschwinden vom Board, das Ziel bleibt lesbar
    pub title: String,
    /// None = der Tag läuft noch, es zählt der Stand des Tickets. Some = beim Tageswechsel festgehalten.
    pub reached: Option<bool>,
    /// Von Hand gesetzt, nicht von Takt vorgeschlagen
    pub own: bool,
}

/// Was man selbst festgelegt hat. Bleibt lokal, YouTrack wird nie geändert. Frühere Fassungen legten hier auch
/// ihren Zeitplan ab. Was davon noch in einer Datei steht, wird beim Lesen übergangen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjust {
    /// Von Hand abgehakte Tickets
    pub done: BTreeMap<String, DoneMark>,
    /// Die Ziele je Tag. Ein leerer Eintrag heißt: an dem Tag alle entfernt. Kein Eintrag heißt: noch nie vorgeschlagen.
    pub goals: BTreeMap<NaiveDate, Vec<Goal>>,
}

/// Der Stand, mit dem Takt arbeitet, bis auf die Uhr: die Tickets des Boards, die Einstellungen und was man selbst
/// festgelegt hat
#[derive(Clone, Debug, PartialEq)]
pub struct PlanState {
    pub tickets: Vec<Ticket>,
    pub settings: Settings,
    pub adjust: Adjust,
}

/// Was die Uhr über die Tickets sagt: wie viel in Takt schon gestoppt ist und woran zuletzt gearbeitet wurde
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clock {
    /// In Takt gestoppte Minuten je Ticket über alle Tage, die laufende Uhr eingerechnet
    pub tracked: BTreeMap<String, Minute>,
    /// Das Ticket, an dem zuletzt gestoppt wurde. In den Listen steht es vorn.
    pub latest: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub date: NaiveDate,
    pub minute: Minute,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_is_the_part_before_the_number() {
        assert_eq!(project_of("APP-12"), "APP");
        assert_eq!(project_of("WEB-APP-7"), "WEB-APP");
        assert_eq!(project_of("Daily"), "");
        assert_eq!(project_of("Jour-fixe"), "");
        assert_eq!(project_of(""), "");
    }

    #[test]
    fn each_project_gets_its_own_hue_and_keeps_it() {
        let mut settings = Settings::default();
        assert!(settings.settle_hues(["WEB-3", "APP-1", "OPS-9", "APP-2", ""]));
        assert_eq!((settings.hue_of("APP-77"), settings.hue_of("OPS-1"), settings.hue_of("WEB-1")), (0, 1, 2));
        // Ein neues Projekt verschiebt die anderen nicht.
        assert!(settings.settle_hues(["APP-1", "NEU-1", "OPS-9", "WEB-3"]));
        assert_eq!((settings.hue_of("OPS-1"), settings.hue_of("NEU-1")), (1, 3));
        assert!(!settings.settle_hues(["APP-1", "NEU-1"]));
    }

    #[test]
    fn hues_of_projects_no_longer_known_do_not_count() {
        let mut settings = Settings::default();
        settings.settle_hues(["APP-1", "OPS-1", "WEB-1"]);
        // Nach den Beispielen kommt das echte Board: Es beginnt wieder mit der ersten Farbe.
        settings.settle_hues(["APP-1", "OPS-1"]);
        assert_eq!((settings.hue_of("APP-1"), settings.hue_of("OPS-1")), (0, 1));
        // Sind alle Farben vergeben, teilen sich Projekte eine.
        settings.settle_hues(["A-1", "B-1", "C-1", "D-1", "E-1", "F-1", "G-1"]);
        assert_eq!(settings.hue_of("G-1"), 0);
    }
}
