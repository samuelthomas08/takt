//! Was die Oberfläche aus den gestoppten Zeiten abliest: kurze Texte, Summen und die Tage einer Woche.

use chrono::{Datelike, NaiveDate};

use crate::calendar::Event;
use crate::time::{add_days, clock, duration, monday_of, relative_day};
use crate::track::{Block, TimeLog, totals};
use crate::types::{Minute, Moment, Settings};
use crate::workday::is_workday;

fn tickets(count: usize) -> String {
    format!("{count} Ticket{}", if count == 1 { "" } else { "s" })
}

fn distinct<'a>(ids: impl Iterator<Item = &'a str>) -> usize {
    let mut seen: Vec<&str> = ids.collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// Ein Satz zu dem, was an einem Tag gestoppt wurde.
pub fn done_summary(blocks: &[Block], date: NaiveDate, now: Moment) -> String {
    let (Some(first), Some(last)) = (blocks.first(), blocks.iter().map(|b| b.end).max()) else {
        let today = "Heute ist noch nichts gestoppt.";
        return if date == now.date { today } else { "An diesem Tag wurde nichts gestoppt." }.into();
    };
    let count = distinct(blocks.iter().filter(|b| !b.work.ticket.is_empty()).map(|b| b.work.ticket.as_str()));
    let other = blocks.iter().any(|b| b.work.ticket.is_empty());
    let what = match (count, other) {
        (0, _) => "ohne Ticket".to_string(),
        (_, false) => format!("an {}", tickets(count)),
        (_, true) => format!("an {} und anderem", tickets(count)),
    };
    if date == now.date && blocks.iter().any(Block::is_running) {
        format!("Seit {} {what} gearbeitet.", clock(first.start))
    } else {
        format!("Von {} bis {} {what} gearbeitet.", clock(first.start), clock(last))
    }
}

/// Ein Satz zu den Terminen von Tagen, die noch kommen: „3 Termine, zusammen 2 h.“
pub fn events_summary(events: &[Event]) -> String {
    let minutes: Minute = events.iter().map(|event| event.span().len()).sum();
    match events.len() {
        0 => "Keine Termine.".into(),
        1 => format!("1 Termin, {}.", duration(minutes)),
        count => format!("{count} Termine, zusammen {}.", duration(minutes)),
    }
}

/// Zeit groß geschrieben: „1:24“ + „h“ oder „24“ + „min“
pub fn countdown(minutes: Minute) -> (String, &'static str) {
    let m = minutes.max(0);
    if m >= 60 { (format!("{}:{:02}", m / 60, m % 60), "h") } else { (m.to_string(), "min") }
}

/// Laufende Uhr: „1:24“ und die Sekunden „07“
pub fn stopwatch(seconds: i64) -> (String, String) {
    let s = seconds.max(0);
    (format!("{}:{:02}", s / 3600, s / 60 % 60), format!("{:02}", s % 60))
}

/// „vor 3 min“, „vor 2 h“ oder „gerade eben“
pub fn ago_label(minutes: i64) -> String {
    match minutes {
        ..1 => "gerade eben".into(),
        1..60 => format!("vor {}", duration(minutes as Minute)),
        60..1440 => format!("vor {}", duration((minutes / 60 * 60) as Minute)),
        _ => "vor über einem Tag".into(),
    }
}

/// „überfällig“ oder „fällig morgen“, und ob es drängt
pub fn due_label(due: NaiveDate, today: NaiveDate) -> (String, bool) {
    if due < today { ("überfällig".into(), true) } else { (format!("fällig {}", relative_day(due, today)), due == today) }
}

/// Die Tage einer Kalenderwoche, die man sehen will: Arbeitstage und alles, woran gearbeitet wurde.
pub fn week_dates(date: NaiveDate, settings: &Settings, log: &TimeLog) -> Vec<NaiveDate> {
    let monday = monday_of(date);
    let days = (0..7).map(|i| add_days(monday, i));
    let shown: Vec<_> = days.filter(|day| is_workday(*day, settings) || log.has_entries(*day)).collect();
    if shown.is_empty() { vec![date] } else { shown }
}

pub fn week_number(date: NaiveDate) -> u32 {
    date.iso_week().week()
}

/// Gestoppte Minuten in diesen Blöcken
pub fn tracked(blocks: &[Block]) -> Minute {
    totals(blocks).iter().map(|total| total.minutes).sum()
}

#[cfg(test)]
mod tests {
    use chrono::{Local, TimeZone};

    use super::*;
    use crate::track::Work;
    use crate::workday::Interval;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn at(hour: Minute, minute: Minute) -> Moment {
        Moment { date: date(10), minute: hour * 60 + minute }
    }

    #[test]
    fn schreibt_zeiten_kurz() {
        assert_eq!([countdown(84), countdown(24), countdown(-3)], [("1:24".into(), "h"), ("24".into(), "min"), ("0".into(), "min")]);
        assert_eq!(stopwatch(5047), ("1:24".into(), "07".into()));
        assert_eq!([0, 3, 125, 3000].map(ago_label), ["gerade eben", "vor 3\u{a0}min", "vor 2\u{a0}h", "vor über einem Tag"]);
        assert_eq!(due_label(date(9), date(10)), ("überfällig".into(), true));
        assert_eq!(due_label(date(10), date(10)), ("fällig heute".into(), true));
        assert_eq!(due_label(date(14), date(10)), ("fällig Montag".into(), false));
    }

    #[test]
    fn fasst_kommende_termine_zusammen() {
        let event = |start, end| Event { date: date(11), start, end, title: "X".into() };
        assert_eq!(events_summary(&[]), "Keine Termine.");
        assert_eq!(events_summary(&[event(540, 570)]), "1 Termin, 30\u{a0}min.");
        assert_eq!(events_summary(&[event(540, 570), event(600, 690)]), "2 Termine, zusammen 2\u{a0}h.");
    }

    #[test]
    fn fasst_den_gestoppten_tag_zusammen() {
        let mut log = TimeLog::default();
        assert_eq!(done_summary(&[], date(10), at(10, 0)), "Heute ist noch nichts gestoppt.");
        log.add(date(10), Interval::new(480, 560), Work::new("A", "Eins"));
        log.add(date(10), Interval::new(560, 575), Work::new("", "Daily"));
        let blocks = log.blocks(&[date(10)], at(10, 0));
        assert_eq!(done_summary(&blocks, date(10), at(10, 0)), "Von 08:00 bis 09:35 an 1 Ticket und anderem gearbeitet.");
        assert_eq!(tracked(&blocks), 95);

        log.start(Work::new("B", "Zwei"), Local.with_ymd_and_hms(2026, 12, 10, 9, 40, 0).unwrap());
        let blocks = log.blocks(&[date(10)], at(10, 0));
        assert_eq!(done_summary(&blocks, date(10), at(10, 0)), "Seit 08:00 an 2 Tickets und anderem gearbeitet.");

        // Samstagsarbeit erscheint in der Woche, ein freier Sonntag nicht.
        log.add(date(12), Interval::new(600, 660), Work::new("A", "Eins"));
        let week: Vec<_> = week_dates(date(10), &Settings::default(), &log).iter().map(|d| d.day()).collect();
        assert_eq!((week, week_number(date(10))), (vec![7, 8, 9, 10, 11, 12], 50));
    }
}
