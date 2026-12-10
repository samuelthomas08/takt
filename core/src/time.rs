use chrono::{DateTime, Datelike, Days, Local, NaiveDate, Timelike};

use crate::types::{Minute, Moment};

pub fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    let by = Days::new(days.unsigned_abs());
    let moved = if days < 0 { date.checked_sub_days(by) } else { date.checked_add_days(by) };
    moved.unwrap_or(date)
}

/// 1 = Montag … 7 = Sonntag
pub fn iso_weekday(date: NaiveDate) -> u32 {
    date.weekday().number_from_monday()
}

pub fn monday_of(date: NaiveDate) -> NaiveDate {
    add_days(date, 1 - i64::from(iso_weekday(date)))
}

pub fn moment_of(time: DateTime<Local>) -> Moment {
    Moment { date: time.date_naive(), minute: (time.hour() * 60 + time.minute()) as Minute }
}

pub fn floor_to(minute: Minute, step: Minute) -> Minute {
    minute.div_euclid(step) * step
}

pub fn ceil_to(minute: Minute, step: Minute) -> Minute {
    -floor_to(-minute, step)
}

pub fn round_to(minute: f64, step: Minute) -> Minute {
    (minute / f64::from(step)).round() as Minute * step
}

/// 630 → „10:30“
pub fn clock(minute: Minute) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// „10:30“ → 630
pub fn parse_clock(text: &str) -> Option<Minute> {
    let (hours, rest) = text.trim().split_once(':')?;
    let hours: Minute = hours.parse().ok()?;
    let minutes: Minute = rest.get(..2)?.parse().ok()?;
    let minute = hours * 60 + minutes;
    (0..=24 * 60).contains(&minute).then_some(minute)
}

/// Geschütztes Leerzeichen, damit eine Dauer wie „2 h 30 min“ nie umbricht
const NBSP: char = '\u{a0}';

/// 150 → „2 h 30 min“
pub fn duration(minutes: Minute) -> String {
    let total = minutes.max(0);
    match (total / 60, total % 60) {
        (0, m) => format!("{m}{NBSP}min"),
        (h, 0) => format!("{h}{NBSP}h"),
        (h, m) => format!("{h}{NBSP}h{NBSP}{m}{NBSP}min"),
    }
}

/// Platzsparend: 150 → „2:30 h“, 120 → „2 h“, 45 → „45 min“
pub fn short_duration(minutes: Minute) -> String {
    if minutes > 60 && minutes % 60 != 0 { format!("{}:{:02}{NBSP}h", minutes / 60, minutes % 60) } else { duration(minutes) }
}

const WEEKDAYS: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const MONTHS: [&str; 12] =
    ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const MONTHS_SHORT: [&str; 12] = ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."];

pub fn weekday_name(date: NaiveDate) -> &'static str {
    WEEKDAYS[date.weekday().num_days_from_monday() as usize]
}

/// „Mo“
pub fn weekday_short(date: NaiveDate) -> &'static str {
    &weekday_name(date)[..2]
}

/// „Donnerstag, 10. Dezember“
pub fn long_date(date: NaiveDate) -> String {
    format!("{}, {}. {}", weekday_name(date), date.day(), MONTHS[date.month0() as usize])
}

/// „10. Dez.“
pub fn short_date(date: NaiveDate) -> String {
    format!("{}. {}", date.day(), MONTHS_SHORT[date.month0() as usize])
}

/// „heute“, „morgen“, „Montag“ oder „21. Dez.“
pub fn relative_day(date: NaiveDate, today: NaiveDate) -> String {
    match (date - today).num_days() {
        0 => "heute".into(),
        1 => "morgen".into(),
        -1 => "gestern".into(),
        2..=6 => weekday_name(date).into(),
        _ => short_date(date),
    }
}
