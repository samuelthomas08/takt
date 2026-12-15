//! Beispieldaten zum Ausprobieren, immer passend zum heutigen Tag.

use chrono::{DateTime, Local, NaiveDate, TimeDelta};

use crate::calendar::{Calendar, Event};
use crate::time::{add_days, iso_weekday, moment_of};
use crate::track::{Entry, Running, TimeLog, Work};
use crate::types::{Column, Minute, Settings, Ticket};
use crate::workday::{Interval, is_workday, subtract};

type Row = (&'static str, &'static str, &'static str, &'static str, Option<Minute>, Minute, Option<i64>, i64);

/// Nummer, Titel, Spalte, Priorität, Schätzung, erfasste Zeit, fällig in so vielen Tagen, angelegt vor so vielen Tagen
const TICKETS: &[Row] = &[
    ("WEB-412", "Sitzung läuft mitten im Formular ab", "In Arbeit", "Critical", Some(180), 60, None, 3),
    ("WEB-398", "CSV-Export bricht bei Umlauten ab", "Offen", "Major", Some(90), 0, Some(0), 9),
    ("WEB-431", "Preise in der Übersicht falsch gerundet", "Offen", "Major", Some(60), 0, Some(1), 1),
    ("APP-87", "Push-Nachrichten kommen auf Android doppelt an", "Offen", "Major", Some(120), 0, None, 20),
    ("OPS-33", "Backup-Skript auf den neuen Server umziehen", "Offen", "Normal", None, 0, None, 70),
    ("WEB-420", "Treffer in der Suche hervorheben", "Offen", "Normal", Some(45), 0, None, 12),
    ("APP-91", "Bilder vor dem Hochladen verkleinern", "Offen", "Normal", Some(240), 30, Some(5), 27),
    ("WEB-405", "Fokus im Menü sichtbar machen", "Offen", "Normal", Some(150), 0, None, 41),
    ("APP-64", "Konflikte beim Offline-Abgleich auflösen", "Offen", "Normal", Some(720), 0, Some(12), 58),
    ("OPS-29", "Zertifikat der Testumgebung erneuern", "Offen", "Minor", Some(30), 0, Some(8), 34),
    ("WEB-388", "Ladezeit der Startseite halbieren", "Review", "Normal", Some(300), 210, None, 16),
    ("WEB-377", "Fehlermeldung bei leerem Warenkorb", "Fertig", "Normal", Some(60), 60, None, 6),
];

pub fn columns() -> Vec<Column> {
    ["Offen", "In Arbeit", "Review", "Fertig"].map(|name| Column { name: name.into(), resolved: name == "Fertig" }).into()
}

pub fn tickets(today: NaiveDate) -> Vec<Ticket> {
    let ticket = |(index, &(id, title, column, priority, estimate, spent, due, age)): (usize, &Row)| Ticket {
        id: id.into(),
        title: title.into(),
        column: Some(column.into()),
        resolved: column == "Fertig",
        resolved_on: (column == "Fertig").then(|| add_days(today, -1)),
        priority: Some(priority.into()),
        estimate,
        spent: Some(spent),
        due: due.map(|days| add_days(today, days)),
        board_index: index,
        created: Some(add_days(today, -age)),
    };
    TICKETS.iter().enumerate().map(ticket).collect()
}

/// Womit der Beispieltag verbracht wird, der Reihe nach: Ticket oder freier Text, und wie lange.
const WORK: &[(&str, Minute)] = &[
    ("WEB-412", 80),
    ("Daily", 15),
    ("WEB-398", 55),
    ("WEB-431", 40),
    ("APP-87", 75),
    ("WEB-412", 50),
    ("WEB-420", 45),
    ("APP-91", 90),
    ("WEB-405", 60),
];

/// Womit die Tage davor verbracht wurden: Tickets, die längst erledigt und vom Board verschwunden sind.
const EARLIER: &[(&str, &str, Minute)] = &[
    ("WEB-361", "Passwort per E-Mail zurücksetzen", 85),
    ("", "Daily", 15),
    ("APP-58", "Dunkles Design für die Einstellungen", 110),
    ("WEB-370", "Rechnung als PDF herunterladen", 70),
    ("OPS-21", "Protokolle nach 30 Tagen löschen", 45),
    ("", "Code-Review", 30),
    ("APP-49", "Anmeldung mit Fingerabdruck", 95),
    ("WEB-352", "Tabellen auf dem Handy lesbar machen", 60),
    ("OPS-18", "Überwachung für die Warteschlange", 75),
    ("WEB-344", "Sortierung in der Bestellliste merken", 50),
];

fn work(name: &str) -> Work {
    match TICKETS.iter().find(|row| row.0 == name) {
        Some(row) => Work::new(row.0, row.1),
        None => Work::new("", name),
    }
}

/// Wochentag, Beginn, Dauer und Titel der Beispieltermine
const EVENTS: &[(u32, Minute, Minute, &str)] = &[
    (1, 10 * 60, 60, "Sprint-Planung"),
    (2, 14 * 60, 60, "Abstimmung Design"),
    (2, 14 * 60 + 30, 45, "Bewerbungsgespräch"),
    (3, 9 * 60 + 30, 30, "Team-Runde"),
    (4, 14 * 60, 45, "Termin mit Kunde"),
    (5, 10 * 60, 30, "Team-Runde"),
    (5, 13 * 60 + 30, 90, "Rückblick auf die Woche"),
];

/// Ein Kalender mit Terminen für heute und die nächsten vier Wochen
pub fn calendar(today: NaiveDate) -> Calendar {
    let on = |date: NaiveDate| {
        let events = EVENTS.iter().filter(move |event| event.0 == iso_weekday(date));
        events.map(move |&(_, start, length, title)| Event { date, start, end: start + length, title: title.into() })
    };
    let events = (0..28).flat_map(|days| on(add_days(today, days))).collect();
    Calendar { id: "beispiel".into(), name: "Beispielkalender".into(), events, ..Calendar::default() }
}

/// Füllt die Arbeitszeit eines Tages der Reihe nach. Was um `until` noch läuft, kommt als Zweites zurück.
fn fill(
    date: NaiveDate,
    settings: &Settings,
    until: Minute,
    events: &[Event],
    mut pieces: impl Iterator<Item = (Work, Minute)>,
) -> (Vec<Entry>, Option<(Work, Minute)>) {
    let events = events.iter().filter(|event| event.date == date).map(Event::span);
    let pause = settings.fixed.iter().map(|f| Interval::new(f.start, f.end)).chain(events);
    let free = pause.fold(vec![Interval::new(settings.work_start, settings.work_end.min(until))], subtract);
    let mut entries = Vec::new();
    let mut open = None;
    for slot in free {
        let mut start = slot.start;
        while start < slot.end {
            let Some((work, minutes)) = pieces.next() else { return (entries, open) };
            let end = (start + minutes).min(slot.end);
            // Wer an der Grenze noch nicht fertig war, arbeitet gerade daran.
            if end == until && start + minutes > until {
                open = Some((work, start));
            } else {
                entries.push(Entry { id: 0, date, start, end, work });
            }
            start = end;
        }
    }
    (entries, open)
}

/// Ein paar gestoppte Tage, damit die Done-Liste nicht leer ist. Heute läuft die Uhr noch.
pub fn log(now: DateTime<Local>, settings: &Settings) -> TimeLog {
    let today = moment_of(now);
    let past = (1..=9).map(|back| add_days(today.date, -back)).filter(|date| is_workday(*date, settings));
    let earlier = |shift: usize| EARLIER.iter().cycle().skip(shift).map(|&(ticket, title, minutes)| (Work::new(ticket, title), minutes));
    let mut entries: Vec<Entry> =
        past.take(6).enumerate().flat_map(|(i, date)| fill(date, settings, 24 * 60, &[], earlier(i * 3)).0).collect();
    let planned = WORK.iter().cycle().map(|&(name, minutes)| (work(name), minutes));
    let events = calendar(today.date).events;
    let (mut done, open) =
        if is_workday(today.date, settings) { fill(today.date, settings, today.minute, &events, planned) } else { Default::default() };
    entries.append(&mut done);
    let running = open.map(|(work, start)| Running { work, since: now - TimeDelta::minutes(i64::from(today.minute - start)) });
    TimeLog::new(entries, running)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::time::clock;

    #[test]
    fn stoppt_den_beispieltag_bis_jetzt() {
        let now = Local.with_ymd_and_hms(2026, 12, 10, 10, 7, 30).unwrap();
        let log = log(now, &Settings::default());
        let today: Vec<_> = log.entries().iter().filter(|e| e.date == now.date_naive()).collect();
        let shown: Vec<_> = today.iter().map(|e| format!("{} {}-{}", e.work.label(), clock(e.start), clock(e.end))).collect();
        assert_eq!(shown, ["WEB-412 08:00-09:20", "Daily 09:20-09:35"]);
        let running = log.running().unwrap();
        assert_eq!((running.work.ticket.as_str(), running.since), ("WEB-398", Local.with_ymd_and_hms(2026, 12, 10, 9, 35, 30).unwrap()));

        // Während eines Termins läuft keine Uhr.
        let later = super::log(now + TimeDelta::hours(5), &Settings::default());
        let event = Interval::new(14 * 60, 14 * 60 + 45);
        assert!(later.entries().iter().any(|e| e.date == now.date_naive() && e.end == event.start));
        assert!(later.entries().iter().all(|e| e.date != now.date_naive() || !e.span().overlaps(event)));

        // Die Tage davor sind voll, ohne Pause und ohne Wochenende.
        let wednesday: Minute = log.entries().iter().filter(|e| e.date == add_days(now.date_naive(), -1)).map(|e| e.end - e.start).sum();
        assert_eq!(wednesday, 8 * 60);
        assert!(log.entries().iter().all(|e| is_workday(e.date, &Settings::default()) && !(e.start < 13 * 60 && e.end > 12 * 60)));
    }

    #[test]
    fn laesst_die_tickets_verschieden_alt_sein() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let ages: Vec<_> = tickets(today).iter().map(|ticket| ticket.created.map(|created| (today - created).num_days())).collect();
        // Von gestern bis vor zehn Wochen. Das Alter wandert mit dem Tag, an dem die Beispiele starten.
        assert_eq!((ages.iter().min(), ages.iter().max()), (Some(&Some(1)), Some(&Some(70))));
        assert_eq!(tickets(add_days(today, 30))[0].created, Some(add_days(today, 27)));
    }
}
