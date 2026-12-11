//! Die Done-Liste: gestoppte Zeit. Es läuft höchstens eine Uhr, und Einträge überschneiden sich nie.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};

use crate::time::{add_days, moment_of};
use crate::types::{Clock, FixedBlock, Minute, Moment};
use crate::workday::{Interval, subtract};

const DAY_END: Minute = 24 * 60;
/// Kürzeres war ein Fehlgriff und wird nicht gespeichert.
const SHORTEST: TimeDelta = TimeDelta::minutes(1);
/// So lange darf Takt kein Lebenszeichen gegeben haben, bevor die Uhr als unterbrochen gilt.
const SILENCE: TimeDelta = TimeDelta::minutes(5);

/// Nummer des laufenden Blocks. Gespeicherte Einträge zählen ab 1.
pub const RUNNING: u32 = 0;

/// Woran gearbeitet wurde: ein Ticket oder, ohne Nummer, etwas anderes wie „Besprechung“.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ticket: String,
    /// Titel von damals. Tickets verschwinden irgendwann vom Board, der Eintrag bleibt lesbar.
    pub title: String,
}

impl Work {
    pub fn new(ticket: impl Into<String>, title: impl Into<String>) -> Work {
        Work { ticket: ticket.into(), title: title.into() }
    }

    /// Dasselbe Ticket, auch wenn es inzwischen anders heißt
    pub fn same(&self, other: &Work) -> bool {
        self.ticket == other.ticket && (!self.ticket.is_empty() || self.title == other.title)
    }

    pub fn label(&self) -> &str {
        if self.ticket.is_empty() { &self.title } else { &self.ticket }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(skip)]
    pub id: u32,
    pub date: NaiveDate,
    #[serde(with = "clock_text")]
    pub start: Minute,
    #[serde(with = "clock_text")]
    pub end: Minute,
    #[serde(flatten)]
    pub work: Work,
}

impl Entry {
    pub fn span(&self) -> Interval {
        Interval::new(self.start, self.end)
    }
}

/// In der Datei stehen Uhrzeiten, damit sie auch ohne Takt lesbar ist.
mod clock_text {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use crate::time::{clock, parse_clock};
    use crate::types::Minute;

    pub fn serialize<S: Serializer>(minute: &Minute, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&clock(*minute))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Minute, D::Error> {
        let text = String::deserialize(from)?;
        parse_clock(&text).ok_or_else(|| D::Error::custom(format!("keine Uhrzeit: {text}")))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Running {
    #[serde(flatten)]
    pub work: Work,
    pub since: DateTime<Local>,
}

/// Ein Stück Arbeit an einem Tag, so wie es im Kalender liegt.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: u32,
    pub work: Work,
    pub date: NaiveDate,
    pub start: Minute,
    pub end: Minute,
    pub part: usize,
    pub parts: usize,
}

impl Block {
    pub fn span(&self) -> Interval {
        Interval::new(self.start, self.end)
    }

    pub fn is_running(&self) -> bool {
        self.id == RUNNING
    }
}

/// Alles, was an einem Ticket gemacht wurde
#[derive(Clone, Debug, PartialEq)]
pub struct Total {
    pub work: Work,
    pub minutes: Minute,
    pub date: NaiveDate,
    /// Beginn des ersten Stücks
    pub start: Minute,
    pub pieces: usize,
    pub running: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeLog {
    /// Nach Tag und Beginn sortiert
    entries: Vec<Entry>,
    running: Option<Running>,
    last_id: u32,
}

impl TimeLog {
    pub fn new(entries: Vec<Entry>, running: Option<Running>) -> TimeLog {
        let mut log = TimeLog { entries, running, last_id: 0 };
        log.entries.retain(|e| !e.span().is_empty());
        for entry in &mut log.entries {
            log.last_id += 1;
            entry.id = log.last_id;
        }
        log.sort();
        log
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    fn sort(&mut self) {
        self.entries.sort_by_key(|e| (e.date, e.start));
    }

    /// Zuletzt beendeter Eintrag, zum Weitermachen
    pub fn latest(&self) -> Option<&Entry> {
        self.entries.iter().max_by_key(|e| (e.date, e.end))
    }

    pub fn entry(&self, id: u32) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn has_entries(&self, date: NaiveDate) -> bool {
        self.entries.iter().any(|e| e.date == date)
    }

    /// Der letzte Tag vor diesem, an dem etwas gestoppt wurde
    pub fn day_before(&self, date: NaiveDate) -> Option<NaiveDate> {
        self.entries.iter().map(|e| e.date).filter(|day| *day < date).max()
    }

    /// Der nächste Tag nach diesem, an dem etwas gestoppt wurde
    pub fn day_after(&self, date: NaiveDate) -> Option<NaiveDate> {
        self.entries.iter().map(|e| e.date).find(|day| *day > date)
    }

    /// Startet die Uhr. Was bisher lief, endet genau jetzt.
    pub fn start(&mut self, work: Work, now: DateTime<Local>) {
        let before = self.running.as_ref();
        if before.is_some_and(|r| r.work.same(&work)) {
            return;
        }
        // Ein Fehlgriff geht im richtigen Ticket auf, statt eine Lücke zu hinterlassen.
        let since = before.map(|r| r.since).filter(|since| now - since < SHORTEST).unwrap_or(now);
        self.stop(now);
        self.running = Some(Running { work, since });
    }

    /// Hält die Uhr an. Liefert `false`, wenn es dafür zu kurz war und nichts gespeichert wurde.
    pub fn stop(&mut self, now: DateTime<Local>) -> bool {
        let Some(Running { work, since }) = self.running.take() else { return false };
        if now - since < SHORTEST {
            return false;
        }
        let (from, to) = (moment_of(since), moment_of(now));
        let mut date = from.date;
        while date <= to.date {
            let start = if date == from.date { from.minute } else { 0 };
            let end = if date == to.date { to.minute } else { DAY_END };
            let taken = self.entries.iter().filter(|e| e.date == date).map(Entry::span);
            for span in taken.fold(vec![Interval::new(start, end)], subtract) {
                self.add(date, span, work.clone());
            }
            date = add_days(date, 1);
        }
        true
    }

    /// Die feste Zeit, zum Beispiel die Pause, die seit dem Start der Uhr begonnen hat und noch andauert.
    /// Keine gibt es, wenn die Uhr erst in der festen Zeit gestartet wurde, und bei Arbeit ohne Ticket:
    /// Wer „Daily“ stoppt, meint das Daily.
    pub fn fixed_begun<'a>(&self, fixed: &'a [FixedBlock], now: DateTime<Local>) -> Option<&'a FixedBlock> {
        let running = self.running.as_ref().filter(|running| !running.work.ticket.is_empty())?;
        let (since, today) = (moment_of(running.since), moment_of(now));
        let weekday = today.date.weekday().number_from_monday();
        let begun = |block: &&FixedBlock| {
            let inside = block.days.contains(&weekday) && block.start <= today.minute && today.minute < block.end;
            inside && (since.date < today.date || since.minute < block.start)
        };
        fixed.iter().filter(begun).min_by_key(|block| block.start)
    }

    /// Hält die Uhr für eine begonnene feste Zeit an. Die Arbeit endet dort, wo die feste Zeit anfängt,
    /// auch wenn Takt es erst etwas später merkt. Nennt, was angehalten wurde.
    pub fn pause_for_fixed(&mut self, fixed: &[FixedBlock], now: DateTime<Local>) -> Option<(Work, FixedBlock)> {
        let block = self.fixed_begun(fixed, now)?.clone();
        let start =
            now.date_naive().and_hms_opt(block.start as u32 / 60, block.start as u32 % 60, 0)?.and_local_timezone(Local).earliest()?;
        let work = self.running.as_ref()?.work.clone();
        self.stop(start);
        Some((work, block))
    }

    /// War Takt oder der PC zwischendurch aus, endet die Uhr beim letzten Lebenszeichen.
    pub fn interrupt(&mut self, alive: DateTime<Local>, now: DateTime<Local>) -> Option<Running> {
        let running = self.running.clone().filter(|_| now - alive > SILENCE)?;
        self.stop(alive.max(running.since));
        Some(running)
    }

    /// Trägt Zeit ein. Schließt sie nahtlos an dieselbe Arbeit an, wird der Eintrag nur länger.
    pub fn add(&mut self, date: NaiveDate, span: Interval, work: Work) -> u32 {
        if span.is_empty() {
            return RUNNING;
        }
        if let Some(before) = self.entries.iter_mut().find(|e| e.date == date && e.end == span.start && e.work.same(&work)) {
            before.end = span.end;
            return before.id;
        }
        self.last_id += 1;
        self.entries.push(Entry { id: self.last_id, date, start: span.start, end: span.end, work });
        self.sort();
        self.last_id
    }

    pub fn remove(&mut self, id: u32) {
        if id == RUNNING {
            self.running = None;
        }
        self.entries.retain(|e| e.id != id);
    }

    /// Verschiebt einen Eintrag oder ändert seine Länge. Bei der laufenden Uhr zählt nur der Beginn.
    pub fn change(&mut self, id: u32, date: NaiveDate, span: Interval) {
        if let Some(running) = self.running.as_mut().filter(|_| id == RUNNING) {
            let start = date.and_hms_opt(span.start as u32 / 60, span.start as u32 % 60, 0);
            if let Some(since) = start.and_then(|start| start.and_local_timezone(Local).earliest()) {
                running.since = since;
            }
        } else if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            (entry.date, entry.start, entry.end) = (date, span.start, span.end);
            self.sort();
        }
    }

    pub fn reassign(&mut self, id: u32, work: Work) {
        if let Some(running) = self.running.as_mut().filter(|_| id == RUNNING) {
            running.work = work;
        } else if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.work = work;
        }
    }

    /// Der Anteil der laufenden Uhr an einem Tag
    fn running_on(&self, date: NaiveDate, now: Moment) -> Option<Interval> {
        let since = moment_of(self.running.as_ref()?.since);
        (since.date <= date && date <= now.date).then(|| {
            let start = if date == since.date { since.minute } else { 0 };
            let end = if date == now.date { now.minute } else { DAY_END };
            Interval::new(start, end.max(start))
        })
    }

    /// Freie Zeiten eines Tages, ohne den Block `except`. In der Zukunft ist nichts frei: gemacht ist gemacht.
    pub fn gaps(&self, date: NaiveDate, except: Option<u32>, now: Moment) -> Vec<Interval> {
        let end = match date.cmp(&now.date) {
            std::cmp::Ordering::Less => DAY_END,
            std::cmp::Ordering::Equal => now.minute,
            std::cmp::Ordering::Greater => 0,
        };
        let running = self.running_on(date, now).filter(|_| except != Some(RUNNING));
        let taken = self.entries.iter().filter(|e| e.date == date && Some(e.id) != except).map(Entry::span);
        let whole = Interval::new(0, end);
        if whole.is_empty() { Vec::new() } else { taken.chain(running).fold(vec![whole], subtract) }
    }

    /// Nächster freier Platz für einen Block dieser Länge
    pub fn place(&self, date: NaiveDate, wanted: Minute, len: Minute, except: Option<u32>, now: Moment) -> Option<Interval> {
        self.gaps(date, except, now)
            .into_iter()
            .filter(|gap| gap.len() >= len)
            .map(|gap| wanted.clamp(gap.start, gap.end - len))
            .min_by_key(|start| (start - wanted).abs())
            .map(|start| Interval::new(start, start + len))
    }

    /// Welcher Eintrag würde sich mit dieser Zeit überschneiden?
    pub fn conflict(&self, date: NaiveDate, span: Interval, except: u32) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id != except && e.date == date && e.span().overlaps(span))
    }

    /// Alle Blöcke der gewünschten Tage, die laufende Uhr eingeschlossen
    pub fn blocks(&self, dates: &[NaiveDate], now: Moment) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        for &date in dates {
            let first = blocks.len();
            for e in self.entries.iter().filter(|e| e.date == date) {
                blocks.push(Block { id: e.id, work: e.work.clone(), date, start: e.start, end: e.end, part: 1, parts: 1 });
            }
            if let (Some(running), Some(span)) = (&self.running, self.running_on(date, now)) {
                let work = running.work.clone();
                blocks.push(Block { id: RUNNING, work, date, start: span.start, end: span.end, part: 1, parts: 1 });
            }
            let today = &mut blocks[first..];
            today.sort_by_key(|b| (b.start, b.end));
            for i in 0..today.len() {
                let same = |b: &&Block| b.work.same(&today[i].work);
                let (part, parts) = (today[..=i].iter().filter(same).count(), today.iter().filter(same).count());
                (today[i].part, today[i].parts) = (part, parts);
            }
        }
        blocks
    }

    /// Was Ziele und Listen von der Uhr wissen müssen: gestoppte Zeit je Ticket über alle Tage, die laufende Uhr
    /// eingerechnet, und das zuletzt gestoppte Ticket.
    pub fn clock(&self, now: DateTime<Local>) -> Clock {
        let mut tracked: BTreeMap<String, Minute> = BTreeMap::new();
        for entry in self.entries.iter().filter(|e| !e.work.ticket.is_empty()) {
            *tracked.entry(entry.work.ticket.clone()).or_default() += entry.end - entry.start;
        }
        if let Some(running) = self.running.as_ref().filter(|r| !r.work.ticket.is_empty()) {
            *tracked.entry(running.work.ticket.clone()).or_default() += (now - running.since).num_minutes().max(0) as Minute;
        }
        let with_ticket = self.entries.iter().filter(|e| !e.work.ticket.is_empty());
        let latest = with_ticket.max_by_key(|e| (e.date, e.end)).map(|e| e.work.ticket.clone());
        Clock { tracked, latest }
    }

    /// Gestoppte Zeit an einem Ticket über alle Tage
    pub fn spent_on(&self, work: &Work, now: DateTime<Local>) -> Minute {
        let done: Minute = self.entries.iter().filter(|e| e.work.same(work)).map(|e| e.end - e.start).sum();
        let running = self.running.as_ref().filter(|r| r.work.same(work)).map_or(0, |r| (now - r.since).num_minutes().max(0));
        done + running as Minute
    }
}

/// Fasst Blöcke je Ticket zusammen, in der Reihenfolge, in der es damit losging.
pub fn totals(blocks: &[Block]) -> Vec<Total> {
    let mut totals: Vec<Total> = Vec::new();
    for block in blocks {
        let minutes = block.end - block.start;
        match totals.iter_mut().find(|t| t.work.same(&block.work)) {
            Some(total) => {
                total.minutes += minutes;
                total.pieces += 1;
                total.running |= block.is_running();
            }
            None => totals.push(Total {
                work: block.work.clone(),
                minutes,
                date: block.date,
                start: block.start,
                pieces: 1,
                running: block.is_running(),
            }),
        }
    }
    totals
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::time::{clock, parse_clock};

    fn at(time: &str) -> DateTime<Local> {
        on(10, time)
    }

    /// Uhrzeit an einem Dezembertag, auf Wunsch mit Sekunden: „10:15:42“
    fn on(day: u32, time: &str) -> DateTime<Local> {
        let parts: Vec<u32> = time.split(':').map(|p| p.parse().unwrap()).collect();
        Local.with_ymd_and_hms(2026, 12, day, parts[0], parts[1], *parts.get(2).unwrap_or(&0)).unwrap()
    }

    fn date(day: u32) -> NaiveDate {
        on(day, "12:00").date_naive()
    }

    fn work(id: &str) -> Work {
        Work::new(id, format!("Titel {id}"))
    }

    fn span(start: &str, end: &str) -> Interval {
        Interval::new(parse_clock(start).unwrap(), parse_clock(end).unwrap())
    }

    /// „A 08:00-09:30, B 09:30-10:00“
    fn show(log: &TimeLog, day: u32) -> String {
        let blocks = log.blocks(&[date(day)], moment_of(on(day, "23:59")));
        let shown = blocks.iter().filter(|b| !b.is_running());
        shown.map(|b| format!("{} {}-{}", b.work.label(), clock(b.start), clock(b.end))).collect::<Vec<_>>().join(", ")
    }

    fn pause(days: std::ops::RangeInclusive<u32>) -> Vec<FixedBlock> {
        vec![FixedBlock { id: "pause".into(), title: "Pause".into(), days: days.collect(), start: 12 * 60, end: 13 * 60 }]
    }

    #[test]
    fn haelt_die_uhr_an_wenn_die_pause_beginnt() {
        let mut log = TimeLog::default();
        log.start(work("A"), at("11:00"));
        assert_eq!(log.pause_for_fixed(&pause(1..=7), at("11:59:59")), None);
        // Takt merkt es eine halbe Minute zu spät: Die Arbeit endet trotzdem, wo die Pause anfängt.
        let (stopped, block) = log.pause_for_fixed(&pause(1..=7), at("12:00:30")).unwrap();
        assert_eq!((stopped.ticket.as_str(), block.title.as_str()), ("A", "Pause"));
        assert_eq!(show(&log, 10), "A 11:00-12:00");
        assert!(log.running().is_none());
        assert_eq!(log.pause_for_fixed(&pause(1..=7), at("12:01")), None);
    }

    #[test]
    fn laesst_die_uhr_in_der_pause_laufen_wenn_es_so_gewollt_ist() {
        // In der Pause gestartet: Die Person arbeitet durch.
        let mut log = TimeLog::default();
        log.start(work("A"), at("12:10"));
        assert_eq!(log.pause_for_fixed(&pause(1..=7), at("12:20")), None);
        assert_eq!(log.running().unwrap().since, at("12:10"));

        // Arbeit ohne Ticket ist oft selbst die feste Zeit, etwa das Daily.
        let mut log = TimeLog::default();
        log.start(Work::new("", "Daily"), at("11:55"));
        assert_eq!(log.pause_for_fixed(&pause(1..=7), at("12:05")), None);

        // Der 10. Dezember 2026 ist ein Donnerstag. Eine Pause nur am Wochenende gilt heute nicht.
        let mut log = TimeLog::default();
        log.start(work("A"), at("11:00"));
        assert_eq!(log.pause_for_fixed(&pause(6..=7), at("12:05")), None);

        // Über Nacht durchgelaufen: Die Uhr lief schon, als die Pause begann.
        let mut log = TimeLog::default();
        log.start(work("A"), at("12:10") - TimeDelta::days(1));
        assert!(log.fixed_begun(&pause(1..=7), at("12:05")).is_some());

        // Nach der Pause ist sie vorbei: Wer bis dahin nicht angehalten wurde, wird es auch nicht mehr.
        assert_eq!(log.pause_for_fixed(&pause(1..=7), at("13:00")), None);
    }

    #[test]
    fn wechselt_das_ticket_ohne_luecke() {
        let mut log = TimeLog::default();
        log.start(work("A"), at("08:00:40"));
        log.start(work("B"), at("09:30:20"));
        assert!(log.stop(at("10:00")));
        assert_eq!(show(&log, 10), "A 08:00-09:30, B 09:30-10:00");
        assert!(log.running().is_none());
    }

    #[test]
    fn laesst_die_uhr_laufen_wenn_dasselbe_ticket_noch_einmal_gestartet_wird() {
        let mut log = TimeLog::default();
        log.start(work("A"), at("08:00"));
        log.start(Work::new("A", "Neuer Titel"), at("08:30"));
        assert_eq!(log.running().unwrap().since, at("08:00"));
    }

    #[test]
    fn uebergeht_fehlgriffe_unter_einer_minute() {
        let mut log = TimeLog::default();
        log.start(work("falsch"), at("08:00:50"));
        log.start(work("richtig"), at("08:01:10"));
        assert_eq!(log.running().unwrap().since, at("08:00:50"));
        log.stop(at("09:00"));
        assert_eq!(show(&log, 10), "richtig 08:00-09:00");

        log.start(work("kurz"), at("09:10:00"));
        assert!(!log.stop(at("09:10:59")));
        assert_eq!(show(&log, 10), "richtig 08:00-09:00");
    }

    #[test]
    fn macht_aus_einer_kurzen_pause_keinen_zweiten_eintrag() {
        let mut log = TimeLog::default();
        log.start(work("A"), at("08:00"));
        log.stop(at("09:00:05"));
        log.start(work("A"), at("09:00:40"));
        log.stop(at("10:00"));
        assert_eq!(show(&log, 10), "A 08:00-10:00");
        assert_eq!(log.entries().len(), 1);
    }

    #[test]
    fn teilt_um_mitternacht() {
        let mut log = TimeLog::default();
        log.start(work("A"), on(10, "23:00"));
        log.stop(on(11, "01:15"));
        assert_eq!(show(&log, 10), "A 23:00-24:00");
        assert_eq!(show(&log, 11), "A 00:00-01:15");
    }

    #[test]
    fn haelt_an_wenn_der_pc_aus_war() {
        let mut log = TimeLog::default();
        log.start(work("A"), on(10, "15:00"));
        assert!(log.interrupt(on(10, "16:58"), on(10, "17:01")).is_none(), "drei Minuten sind ein Neustart");
        let before = log.interrupt(on(10, "17:02"), on(11, "08:00")).unwrap();
        assert_eq!((before.work, before.since), (work("A"), on(10, "15:00")));
        assert_eq!(show(&log, 10), "A 15:00-17:02");
        assert_eq!(show(&log, 11), "");
        assert!(log.running().is_none());
    }

    #[test]
    fn ueberschreibt_nachgetragenes_nicht() {
        let mut log = TimeLog::default();
        log.start(work("A"), at("08:00"));
        log.add(date(10), span("09:00", "09:30"), work("Daily"));
        log.stop(at("10:00"));
        assert_eq!(show(&log, 10), "A 08:00-09:00, Daily 09:00-09:30, A 09:30-10:00");
        let parts: Vec<_> = log.blocks(&[date(10)], moment_of(at("10:00"))).iter().map(|b| (b.part, b.parts)).collect();
        assert_eq!(parts, [(1, 2), (1, 1), (2, 2)]);
    }

    #[test]
    fn kennt_die_freien_zeiten() {
        let mut log = TimeLog::default();
        let id = log.add(date(10), span("08:00", "09:00"), work("A"));
        log.add(date(10), span("10:00", "11:00"), work("B"));
        log.start(work("C"), at("11:30"));
        let now = moment_of(at("12:00"));
        assert_eq!(log.gaps(date(10), None, now), [span("00:00", "08:00"), span("09:00", "10:00"), span("11:00", "11:30")]);
        assert_eq!(log.gaps(date(10), Some(id), now)[0], span("00:00", "10:00"));
        assert_eq!(log.gaps(date(10), Some(RUNNING), now)[2], span("11:00", "12:00"));
        assert_eq!(log.gaps(date(11), None, now), []);

        // Eine Stunde passt nicht in die halbe Stunde vor C, also rückt sie davor oder dahinter.
        assert_eq!(log.place(date(10), 11 * 60, 60, None, now), Some(span("09:00", "10:00")));
        assert_eq!(log.place(date(10), 9 * 60 + 10, 30, None, now), Some(span("09:10", "09:40")));
        assert_eq!(log.place(date(10), 9 * 60, 9 * 60, None, now), None);
    }

    #[test]
    fn aendert_eintraege_und_die_laufende_uhr() {
        let mut log = TimeLog::default();
        let id = log.add(date(10), span("08:00", "09:00"), work("A"));
        log.change(id, date(9), span("13:05", "14:00"));
        log.reassign(id, work("B"));
        assert_eq!((show(&log, 9).as_str(), show(&log, 10).as_str()), ("B 13:05-14:00", ""));

        log.start(work("C"), at("10:20"));
        log.change(RUNNING, date(10), span("10:05", "10:30"));
        assert_eq!(log.running().unwrap().since, at("10:05"));
        log.remove(RUNNING);
        assert!(log.running().is_none());
        log.remove(id);
        assert_eq!(log.entries(), []);
    }

    #[test]
    fn fasst_je_ticket_zusammen() {
        let mut log = TimeLog::default();
        log.add(date(10), span("08:00", "09:00"), work("A"));
        log.add(date(10), span("09:00", "09:20"), Work::new("", "Besprechung"));
        log.add(date(10), span("09:20", "10:00"), work("A"));
        log.start(Work::new("", "Besprechung"), at("10:00"));
        let blocks = log.blocks(&[date(10)], moment_of(at("10:10")));
        let totals: Vec<_> = totals(&blocks).into_iter().map(|t| (t.work.title, t.minutes, t.pieces, t.running)).collect();
        assert_eq!(totals, [("Titel A".to_string(), 100, 2, false), ("Besprechung".to_string(), 30, 2, true)]);
        assert_eq!(log.spent_on(&work("A"), at("10:10")), 100);
        assert_eq!(log.spent_on(&Work::new("", "Besprechung"), at("10:10")), 30);
    }

    #[test]
    fn bleibt_auch_als_datei_lesbar() {
        let mut log = TimeLog::default();
        log.add(date(10), span("08:05", "24:00"), work("A"));
        log.add(date(11), span("09:00", "09:30"), Work::new("", "Besprechung"));
        let text = serde_json::to_string(log.entries()).unwrap();
        assert_eq!(
            text,
            r#"[{"date":"2026-12-10","start":"08:05","end":"24:00","ticket":"A","title":"Titel A"},{"date":"2026-12-11","start":"09:00","end":"09:30","title":"Besprechung"}]"#
        );
        assert_eq!(TimeLog::new(serde_json::from_str(&text).unwrap(), None).entries(), log.entries());
    }
}
