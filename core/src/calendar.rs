//! Kalender: lädt ein Abo oder liest eine Kalenderdatei (iCalendar, RFC 5545) und macht daraus die Termine der nächsten Zeit.
//! Serien werden ausgerechnet, samt Ausnahmen, verschobenen Terminen und Zeitzonen. Es wird nur gelesen.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use ureq::Agent;
use ureq::http::Uri;

use crate::time::add_days;
use crate::types::Minute;
use crate::workday::Interval;
use crate::youtrack::{Problem, ProblemKind, config, connection_problem};

/// So viele Tage zurück und voraus merkt sich Takt die Termine eines Abos.
const BACK: i64 = 90;
pub const AHEAD: i64 = 366;
pub const MAX_BODY: u64 = 32 * 1024 * 1024;
const DAY_END: Minute = 24 * 60;

/// Ein Termin an einem Tag. Was über Mitternacht geht, steht an jedem der Tage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub date: NaiveDate,
    pub start: Minute,
    pub end: Minute,
    pub title: String,
}

impl Event {
    pub fn span(&self) -> Interval {
        Interval::new(self.start, self.end)
    }
}

/// Ein Kalender mit den Terminen, die zuletzt darin standen: entweder ein Abo mit `address` oder aus einer Datei
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    /// Leer bei einer Datei
    pub address: String,
    /// Name der Datei, aus der die Termine kommen. Leer bei einem Abo.
    pub file: String,
    pub events: Vec<Event>,
    /// Millisekunden seit 1970
    pub last_read: Option<i64>,
    /// Warum das letzte Lesen nicht geklappt hat
    #[serde(skip)]
    pub problem: String,
}

/// Was in einer Kalenderdatei stand
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub name: String,
    pub events: Vec<Event>,
}

/// Die Termine eines Tages aus allen Abos, der Reihe nach. Derselbe Termin aus zwei Kalendern steht nur einmal da.
pub fn on(calendars: &[Calendar], date: NaiveDate) -> Vec<Event> {
    let mut events: Vec<_> = calendars.iter().flat_map(|calendar| &calendar.events).filter(|event| event.date == date).cloned().collect();
    arrange(&mut events);
    events
}

fn arrange(events: &mut Vec<Event>) {
    events.sort_by(|a, b| (a.date, a.start, a.end, &a.title).cmp(&(b.date, b.start, b.end, &b.title)));
    events.dedup();
}

/// Termine, die sich überschneiden, stehen nebeneinander. Nennt zu jedem Termin eines Tages seine Spur und wie viele
/// Spuren es dort gibt. Die Termine müssen nach Beginn sortiert sein.
pub fn lanes(events: &[Event]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    // Bis wann jede Spur der laufenden Gruppe belegt ist
    let mut busy: Vec<Minute> = Vec::new();
    let mut group = 0;
    for (index, event) in events.iter().enumerate() {
        if busy.iter().all(|end| *end <= event.start) {
            let count = busy.len();
            found[group..].iter_mut().for_each(|(_, of)| *of = count);
            busy.clear();
            group = index;
        }
        let lane = busy.iter().position(|end| *end <= event.start).unwrap_or(busy.len());
        if lane == busy.len() {
            busy.push(event.end);
        } else {
            busy[lane] = event.end;
        }
        found.push((lane, 1));
    }
    let count = busy.len();
    found[group..].iter_mut().for_each(|(_, of)| *of = count);
    found
}

// ── Laden ───────────────────────────────────────────────────────────────────

/// Macht aus dem, was jemand einfügt, eine Adresse zum Laden. „webcal“ heißt nur: abonnieren statt einmal laden.
/// Geladen wird dann verschlüsselt, denn die Adresse ist bei privaten Kalendern selbst der Schlüssel.
pub fn address(typed: &str) -> Result<String, Problem> {
    let wrong = || Problem::new(ProblemKind::Other, "Das ist keine gültige Adresse.");
    let typed = typed.trim();
    let (scheme, rest) = typed.split_once("://").unwrap_or(("https", typed));
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "webcal" | "webcals" | "https" => "https",
        "http" => "http",
        _ => return Err(wrong()),
    };
    let full = format!("{scheme}://{rest}");
    let uri: Uri = full.parse().map_err(|_| wrong())?;
    if uri.host().is_none_or(str::is_empty) { Err(wrong()) } else { Ok(full) }
}

/// Der Rechner, von dem ein Kalender kommt. Mehr von der Adresse zeigt Takt nicht, sie ist oft geheim.
pub fn host(address: &str) -> String {
    address.parse::<Uri>().ok().and_then(|uri| uri.host().map(str::to_string)).unwrap_or_default()
}

/// Macht aus dem Inhalt einer Datei Text. Ältere Programme schreiben Umlaute noch nicht als UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.into(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// Die Termine aus dem Text eines Kalenders, soweit Takt sie sich merkt. `None`, wenn es kein Kalender ist.
pub fn read_around(text: &str, today: NaiveDate) -> Option<Feed> {
    read(text, add_days(today, -BACK), add_days(today, AHEAD), &Local)
}

/// Lädt einen Kalender. `address` kommt aus [`address`].
pub fn fetch(address: &str, today: NaiveDate) -> Result<Feed, Problem> {
    let host = host(address);
    let agent: Agent = config(&host).accept("text/calendar, text/plain;q=0.5, */*;q=0.1").build().into();
    let offline = |error: ureq::Error| connection_problem(&host, &error);
    let mut response = agent.get(address).config().timeout_global(Some(Duration::from_secs(60))).build().call().map_err(offline)?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(match status {
            401 | 403 => Problem::new(ProblemKind::Other, format!("{host} gibt diesen Kalender nicht heraus (Fehler {status}).")),
            404 | 410 => Problem::new(ProblemKind::Other, format!("Unter dieser Adresse gibt es bei {host} keinen Kalender.")),
            429 | 500.. => Problem::new(ProblemKind::Offline, format!("{host} hat gerade ein Problem (Fehler {status}).")),
            _ => Problem::new(ProblemKind::Other, format!("{host} meldet Fehler {status}.")),
        });
    }
    let body = response.body_mut().with_config().limit(MAX_BODY).lossy_utf8(true).read_to_string().map_err(offline)?;
    let mut feed = read_around(&body, today).ok_or_else(|| {
        Problem::new(
            ProblemKind::Other,
            format!(
                "{host} antwortet, aber nicht mit einem Kalender. Gebraucht wird die Adresse zum Abonnieren, oft endet sie auf „.ics“."
            ),
        )
    })?;
    if feed.name.is_empty() {
        feed.name = host;
    }
    Ok(feed)
}

// ── Die Datei in Teile zerlegen ─────────────────────────────────────────────

/// Eine Zeile wie `DTSTART;TZID=Europe/Berlin:20261210T090000`
struct Property {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Property {
    fn parse(line: &str) -> Option<Property> {
        // In Anführungszeichen trennen Doppelpunkt und Strichpunkt nicht.
        let mut quoted = false;
        let mut cuts = Vec::new();
        let colon = line.char_indices().find_map(|(at, c)| {
            match c {
                '"' => quoted = !quoted,
                ';' if !quoted => cuts.push(at),
                ':' if !quoted => return Some(at),
                _ => {}
            }
            None
        })?;
        cuts.push(colon);
        let name = line[..cuts[0]].trim().to_ascii_uppercase();
        let params = cuts.windows(2).filter_map(|pair| line[pair[0] + 1..pair[1]].split_once('='));
        let params = params.map(|(name, value)| (name.to_ascii_uppercase(), value.trim_matches('"').to_string())).collect();
        Some(Property { name, params, value: line[colon + 1..].trim().to_string() })
    }

    fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str())
    }

    fn text(&self) -> String {
        let mut text = String::new();
        let mut chars = self.value.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n' | 'N') => text.push(' '),
                    Some(other) => text.push(other),
                    None => {}
                },
                c => text.push(c),
            }
        }
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Die Zeitpunkte dieser Zeile, bei Ausnahmen können es mehrere sein.
    fn stamps(&self) -> Vec<Stamp> {
        // Ein Zeitraum „von/bis“ zählt mit seinem Beginn.
        let parts = self.value.split(',').map(|part| part.split('/').next().unwrap_or_default());
        parts.filter_map(|part| Stamp::parse(part, self.param("TZID"))).collect()
    }

    fn stamp(&self) -> Option<Stamp> {
        self.stamps().into_iter().next()
    }
}

#[derive(Default)]
struct Part {
    name: String,
    properties: Vec<Property>,
    parts: Vec<Part>,
}

impl Part {
    fn get(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|property| property.name == name)
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> {
        self.properties.iter().filter(move |property| property.name == name)
    }

    fn is(&self, name: &str, value: &str) -> bool {
        self.get(name).is_some_and(|property| property.value.eq_ignore_ascii_case(value))
    }
}

/// Lange Zeilen gehen in der nächsten weiter, die dann mit einem Leerzeichen beginnt.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_string()),
        }
    }
    lines
}

fn parts(text: &str) -> Part {
    let mut open = vec![Part::default()];
    fn close(open: &mut Vec<Part>) {
        if open.len() > 1
            && let Some(done) = open.pop()
            && let Some(parent) = open.last_mut()
        {
            parent.parts.push(done);
        }
    }
    for property in unfold(text).iter().filter_map(|line| Property::parse(line)) {
        match property.name.as_str() {
            "BEGIN" => open.push(Part { name: property.value.to_ascii_uppercase(), ..Part::default() }),
            "END" => close(&mut open),
            _ => {
                if let Some(part) = open.last_mut() {
                    part.properties.push(property);
                }
            }
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().unwrap_or_default()
}

// ── Zeiten ──────────────────────────────────────────────────────────────────

/// Worauf sich eine Uhrzeit bezieht
#[derive(Clone, Debug, PartialEq)]
enum Place {
    Utc,
    /// Eine Zeitzone, die in der Datei beschrieben ist
    Zone(String),
    /// Ohne Angabe: dort, wo man gerade ist
    Here,
}

#[derive(Clone, Debug, PartialEq)]
struct Stamp {
    at: NaiveDateTime,
    place: Place,
    /// Nur ein Tag, ohne Uhrzeit
    whole_day: bool,
}

impl Stamp {
    fn parse(text: &str, zone: Option<&str>) -> Option<Stamp> {
        let text = text.trim();
        let (text, utc) = text.strip_suffix(['Z', 'z']).map_or((text, false), |text| (text, true));
        if let Ok(date) = NaiveDate::parse_from_str(text, "%Y%m%d") {
            return Some(Stamp { at: date.and_time(NaiveTime::MIN), place: Place::Here, whole_day: true });
        }
        let at =
            NaiveDateTime::parse_from_str(text, "%Y%m%dT%H%M%S").or_else(|_| NaiveDateTime::parse_from_str(text, "%Y%m%dT%H%M")).ok()?;
        let place = match zone {
            _ if utc => Place::Utc,
            Some(zone) => Place::Zone(zone.to_string()),
            None => Place::Here,
        };
        Some(Stamp { at, place, whole_day: false })
    }
}

/// „P1DT2H30M“
fn length(text: &str) -> Option<TimeDelta> {
    let rest = text.trim().trim_start_matches('+').strip_prefix('P')?;
    let mut total = TimeDelta::zero();
    let mut number = 0i64;
    for c in rest.chars() {
        match c {
            '0'..='9' => number = number.checked_mul(10)?.checked_add(i64::from(c.to_digit(10)?))?,
            'T' => {}
            unit => {
                let seconds = match unit {
                    'W' => 7 * 86_400,
                    'D' => 86_400,
                    'H' => 3_600,
                    'M' => 60,
                    'S' => 1,
                    _ => return None,
                };
                total += TimeDelta::try_seconds(number.checked_mul(seconds)?)?;
                number = 0;
            }
        }
    }
    Some(total)
}

/// „+0100“ in Sekunden
fn offset(text: &str) -> Option<i64> {
    let (sign, digits) = match text.trim().split_at_checked(1)? {
        ("-", digits) => (-1, digits),
        ("+", digits) => (1, digits),
        _ => (1, text.trim()),
    };
    let pair = |at: usize| digits.get(at..at + 2).map_or(Some(0), |pair| pair.parse::<i64>().ok());
    Some(sign * (pair(0)? * 3600 + pair(2)? * 60 + pair(4)?))
}

/// Eine Umstellung der Uhr: ab wann (nach der Uhr davor), und wie weit sie davor und danach von UTC weg ist
#[derive(Clone, Copy)]
struct Shift {
    at: NaiveDateTime,
    before: i64,
    after: i64,
}

/// Rechnet die Uhrzeiten einer Datei in wirkliche Zeitpunkte um.
struct Clocks<'a, Z: TimeZone> {
    zones: HashMap<String, Vec<Shift>>,
    here: &'a Z,
}

impl<Z: TimeZone> Clocks<'_, Z> {
    fn instant(&self, at: NaiveDateTime, place: &Place) -> DateTime<Utc> {
        let shifts = match place {
            Place::Utc => return at.and_utc(),
            Place::Zone(name) => self.zones.get(name).filter(|shifts| !shifts.is_empty()),
            Place::Here => None,
        };
        if let Some(shifts) = shifts {
            let offset = shifts.iter().rev().find(|shift| shift.at <= at).map_or(shifts[0].before, |shift| shift.after);
            return (at - TimeDelta::seconds(offset)).and_utc();
        }
        // Ist die Zeitzone nicht beschrieben, gilt die des PCs. Die Stunde, die im Frühjahr fehlt, rückt vor.
        let local = |at: NaiveDateTime| self.here.from_local_datetime(&at).earliest();
        local(at).or_else(|| local(at + TimeDelta::hours(1))).map_or(at.and_utc(), |time| time.with_timezone(&Utc))
    }

    fn of(&self, stamp: &Stamp) -> DateTime<Utc> {
        self.instant(stamp.at, &stamp.place)
    }
}

fn shifts(zone: &Part, first: NaiveDate, last: NaiveDate) -> Vec<Shift> {
    let mut shifts = Vec::new();
    for part in &zone.parts {
        let value = |name: &str| part.get(name).and_then(|property| offset(&property.value));
        let start = part.get("DTSTART").and_then(Property::stamp);
        let (Some(start), Some(before), Some(after)) = (start, value("TZOFFSETFROM"), value("TZOFFSETTO")) else { continue };
        let mut add = |at: NaiveDateTime| shifts.push(Shift { at, before, after });
        add(start.at);
        part.all("RDATE").flat_map(Property::stamps).for_each(|stamp| add(stamp.at));
        for rule in part.all("RRULE").filter_map(|rule| Rule::parse(&rule.value)) {
            // Zwei Jahre Vorlauf: So ist die letzte Umstellung vor dem ersten Tag immer dabei.
            let dates = rule.dates(start.at.date(), first.checked_sub_days(Days::new(800)).unwrap_or(first), last);
            let times = dates.into_iter().map(|date| date.and_time(start.at.time()));
            times.filter(|at| rule.until.as_ref().is_none_or(|until| *at <= until.at + TimeDelta::days(1))).for_each(&mut add);
        }
    }
    shifts.sort_by_key(|shift| shift.at);
    shifts
}

// ── Serien ──────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

/// Nach welcher Regel sich etwas wiederholt
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    every: Every,
    interval: i64,
    count: Option<u32>,
    until: Option<Stamp>,
    /// Wochentage, auf Wunsch gezählt: 2 heißt der zweite, -1 der letzte, 0 jeder
    weekdays: Vec<(i32, Weekday)>,
    month_days: Vec<i32>,
    months: Vec<u32>,
    /// Welche der gefundenen Tage je Runde gelten, -1 ist der letzte
    positions: Vec<i32>,
    week_start: Weekday,
}

fn weekday(text: &str) -> Option<Weekday> {
    use Weekday::*;
    [("MO", Mon), ("TU", Tue), ("WE", Wed), ("TH", Thu), ("FR", Fri), ("SA", Sat), ("SU", Sun)]
        .into_iter()
        .find_map(|(name, day)| name.eq_ignore_ascii_case(text).then_some(day))
}

fn numbers<T: std::str::FromStr>(text: &str) -> Option<Vec<T>> {
    text.split(',').map(|part| part.trim().trim_start_matches('+').parse().ok()).collect()
}

impl Rule {
    /// `None` bei Regeln, die kaum ein Kalender schreibt, etwa „jede Stunde“ oder „in Woche 20“. Dann gilt nur der erste Termin.
    fn parse(text: &str) -> Option<Rule> {
        let mut rule = Rule {
            every: Every::Day,
            interval: 1,
            count: None,
            until: None,
            weekdays: Vec::new(),
            month_days: Vec::new(),
            months: Vec::new(),
            positions: Vec::new(),
            week_start: Weekday::Mon,
        };
        let mut known = false;
        for (name, value) in text.split(';').filter_map(|part| part.split_once('=')) {
            match name.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    known = true;
                    rule.every = match value.to_ascii_uppercase().as_str() {
                        "DAILY" => Every::Day,
                        "WEEKLY" => Every::Week,
                        "MONTHLY" => Every::Month,
                        "YEARLY" => Every::Year,
                        _ => return None,
                    };
                }
                "INTERVAL" => rule.interval = value.parse().ok().filter(|interval| (1..=10_000).contains(interval))?,
                "COUNT" => rule.count = Some(value.parse().ok()?),
                "UNTIL" => rule.until = Some(Stamp::parse(value, None)?),
                "BYDAY" => {
                    let day = |part: &str| {
                        let part = part.trim();
                        let (number, name) = part.split_at_checked(part.len().checked_sub(2)?)?;
                        let number = if number.is_empty() { 0 } else { number.trim_start_matches('+').parse().ok()? };
                        Some((number, weekday(name)?))
                    };
                    rule.weekdays = value.split(',').map(day).collect::<Option<_>>()?;
                }
                "BYMONTHDAY" => rule.month_days = numbers(value)?,
                "BYMONTH" => rule.months = numbers(value)?,
                "BYSETPOS" => rule.positions = numbers(value)?,
                "WKST" => rule.week_start = weekday(value)?,
                "BYWEEKNO" | "BYYEARDAY" => return None,
                _ => {}
            }
        }
        // „Der 20. Montag im Jahr“
        let counts_in_year = rule.every == Every::Year && rule.months.is_empty() && rule.weekdays.iter().any(|(number, _)| *number != 0);
        (known && !counts_in_year).then_some(rule)
    }

    /// Die Tage der Serie von `first` bis `last`. Der erste Termin zählt immer dazu, auch wenn die Regel ihn nicht trifft.
    /// Das Ende mit Datum prüft, wer die Uhrzeit kennt.
    fn dates(&self, start: NaiveDate, first: NaiveDate, last: NaiveDate) -> Vec<NaiveDate> {
        let months = |date: NaiveDate| i64::from(date.year()) * 12 + i64::from(date.month0());
        let anchor = match self.every {
            Every::Day => start,
            Every::Week => add_days(start, -i64::from(start.weekday().days_since(self.week_start))),
            Every::Month => start.with_day(1).unwrap_or(start),
            Every::Year => NaiveDate::from_ymd_opt(start.year(), 1, 1).unwrap_or(start),
        };
        let begin = |round: i64| -> Option<NaiveDate> {
            let by = round.checked_mul(self.interval)?;
            match self.every {
                Every::Day => anchor.checked_add_days(Days::new(by as u64)),
                Every::Week => anchor.checked_add_days(Days::new(by as u64 * 7)),
                Every::Month => {
                    let month = months(anchor) + by;
                    NaiveDate::from_ymd_opt(month.div_euclid(12) as i32, month.rem_euclid(12) as u32 + 1, 1)
                }
                Every::Year => NaiveDate::from_ymd_opt(i32::try_from(i64::from(anchor.year()) + by).ok()?, 1, 1),
            }
        };
        // Ist die Zahl der Termine begrenzt, muss von Anfang an gezählt werden. Sonst geht es gleich zum ersten Tag.
        let mut round = match self.every {
            _ if self.count.is_some() => 0,
            Every::Day => (first - anchor).num_days() / self.interval,
            Every::Week => (first - anchor).num_days() / 7 / self.interval,
            Every::Month => (months(first) - months(anchor)) / self.interval,
            Every::Year => i64::from(first.year() - anchor.year()) / self.interval,
        }
        .max(0);
        let (mut found, mut seen) = (Vec::new(), 0);
        while let Some(begin) = begin(round).filter(|begin| *begin <= last) {
            let mut days = self.round(begin, start);
            if !self.positions.is_empty() {
                let count = days.len() as i32;
                let at = |position: &i32| if *position < 0 { count + position } else { position - 1 };
                let mut picked: Vec<_> = self.positions.iter().filter_map(|p| days.get(usize::try_from(at(p)).ok()?).copied()).collect();
                picked.sort_unstable();
                picked.dedup();
                days = picked;
            }
            days.retain(|day| *day >= start);
            if round == 0 && days.first() != Some(&start) {
                days.insert(0, start);
            }
            for day in days {
                seen += 1;
                if day > last || self.count.is_some_and(|count| seen > count) {
                    return found;
                }
                if day >= first {
                    found.push(day);
                }
            }
            round += 1;
        }
        found
    }

    /// Alle passenden Tage einer Runde, also eines Tages, einer Woche, eines Monats oder eines Jahres
    fn round(&self, begin: NaiveDate, start: NaiveDate) -> Vec<NaiveDate> {
        let in_month = |day: &NaiveDate| self.months.is_empty() || self.months.contains(&day.month());
        let on_weekday = |day: &NaiveDate| self.weekdays.is_empty() || self.weekdays.iter().any(|(_, weekday)| *weekday == day.weekday());
        match self.every {
            Every::Day => {
                [begin].into_iter().filter(|day| in_month(day) && on_weekday(day) && self.on_month_day(*day, length_of(*day))).collect()
            }
            Every::Week => {
                let usual = |day: &NaiveDate| if self.weekdays.is_empty() { day.weekday() == start.weekday() } else { on_weekday(day) };
                (0..7).map(|days| add_days(begin, days)).filter(|day| in_month(day) && usual(day)).collect()
            }
            Every::Month => self.month(begin, start),
            Every::Year => {
                let plain = self.weekdays.is_empty() && self.month_days.is_empty();
                let months = (1..=12).filter(|month| match self.months.is_empty() {
                    true => !plain || *month == start.month(),
                    false => self.months.contains(month),
                });
                months.filter_map(|month| begin.with_month(month)).flat_map(|begin| self.month(begin, start)).collect()
            }
        }
    }

    fn month(&self, begin: NaiveDate, start: NaiveDate) -> Vec<NaiveDate> {
        if !self.months.is_empty() && !self.months.contains(&begin.month()) {
            return Vec::new();
        }
        let length = length_of(begin);
        let fits = |day: &NaiveDate| {
            if self.weekdays.is_empty() && self.month_days.is_empty() {
                return day.day() == start.day();
            }
            let (from_start, from_end) = ((day.day0() / 7 + 1) as i32, ((length - day.day()) / 7 + 1) as i32);
            let counted = |(number, weekday): &(i32, Weekday)| {
                *weekday == day.weekday() && (*number == 0 || *number == from_start || *number == -from_end)
            };
            (self.weekdays.is_empty() || self.weekdays.iter().any(counted)) && self.on_month_day(*day, length)
        };
        (1..=length).filter_map(|day| begin.with_day(day)).filter(fits).collect()
    }

    fn on_month_day(&self, day: NaiveDate, length: u32) -> bool {
        let (from_start, from_end) = (day.day() as i32, day.day() as i32 - length as i32 - 1);
        self.month_days.is_empty() || self.month_days.iter().any(|wanted| *wanted == from_start || *wanted == from_end)
    }
}

/// So viele Tage hat der Monat.
fn length_of(day: NaiveDate) -> u32 {
    (28..=31).rev().find(|last| day.with_day(*last).is_some()).unwrap_or(28)
}

// ── Termine ─────────────────────────────────────────────────────────────────

/// Liest eine Kalenderdatei. `None`, wenn es keine ist. Ganztägige Einträge, abgesagte Termine und solche, die im
/// Kalender als „frei“ stehen, unterbrechen niemanden und fehlen deshalb.
pub fn read<Z: TimeZone>(text: &str, first: NaiveDate, last: NaiveDate, here: &Z) -> Option<Feed> {
    let file = parts(text);
    let calendars: Vec<&Part> = file.parts.iter().filter(|part| part.name == "VCALENDAR").collect();
    let name = calendars.first()?.get("X-WR-CALNAME").or_else(|| calendars[0].get("NAME")).map(Property::text).unwrap_or_default();

    let inside = |kind: &'static str| calendars.iter().flat_map(|calendar| &calendar.parts).filter(move |part| part.name == kind);
    let zones = inside("VTIMEZONE").filter_map(|zone| Some((zone.get("TZID")?.value.clone(), shifts(zone, first, last))));
    let clocks = Clocks { zones: zones.collect(), here };

    // Einzelne Termine einer Serie, die verschoben oder abgesagt sind: Für sie gilt der eigene Eintrag.
    let mut moved: HashMap<&str, Vec<Stamp>> = HashMap::new();
    for part in inside("VEVENT") {
        if let (Some(uid), Some(stamp)) = (part.get("UID"), part.get("RECURRENCE-ID").and_then(Property::stamp)) {
            moved.entry(uid.value.as_str()).or_default().push(stamp);
        }
    }

    let mut events = Vec::new();
    for part in inside("VEVENT") {
        let free = part.is("TRANSP", "TRANSPARENT") || part.is("X-MICROSOFT-CDO-BUSYSTATUS", "FREE");
        let Some(start) = part.get("DTSTART").and_then(Property::stamp).filter(|start| !start.whole_day) else { continue };
        if free || part.is("STATUS", "CANCELLED") {
            continue;
        }
        let begin = clocks.of(&start);
        let end = part.get("DTEND").and_then(Property::stamp).map(|end| clocks.of(&end) - begin);
        let Some(length) = end.or_else(|| length(&part.get("DURATION")?.value)).filter(|length| *length > TimeDelta::zero()) else {
            continue;
        };
        let title = part.get("SUMMARY").map(Property::text).filter(|title| !title.is_empty()).unwrap_or_else(|| "Termin".into());
        let mut add = |begin: DateTime<Utc>| {
            let local = |time: DateTime<Utc>| time.with_timezone(here).naive_local();
            split(local(begin), local(begin + length), first, last, |date, span| {
                events.push(Event { date, start: span.start, end: span.end, title: title.clone() });
            });
        };
        if part.get("RECURRENCE-ID").is_some() {
            add(begin);
            continue;
        }

        let rules: Vec<_> = part.all("RRULE").filter_map(|rule| Rule::parse(&rule.value)).collect();
        // Ein Tag mehr an beiden Enden, denn in einer anderen Zeitzone kann schon oder noch ein anderer Tag sein.
        let (from, to) = (add_days(first, -length.num_days() - 2), add_days(last, 2));
        let mut times: Vec<NaiveDateTime> = vec![start.at];
        for rule in &rules {
            let ends = rule.until.as_ref().map(|until| (until.whole_day, until.at.date(), clocks.of(until)));
            let days = rule.dates(start.at.date(), from, to).into_iter().map(|date| date.and_time(start.at.time()));
            times.extend(days.filter(|at| match ends {
                Some((true, day, _)) => at.date() <= day,
                Some((false, _, time)) => clocks.instant(*at, &start.place) <= time,
                None => true,
            }));
        }
        let uid = part.get("UID").map(|uid| uid.value.as_str()).unwrap_or_default();
        let without: Vec<Stamp> =
            part.all("EXDATE").flat_map(Property::stamps).chain(moved.get(uid).into_iter().flatten().cloned()).collect();
        let dropped = |at: NaiveDateTime, time: DateTime<Utc>| {
            without.iter().any(|stamp| if stamp.whole_day { stamp.at.date() == at.date() } else { clocks.of(stamp) == time })
        };
        let mut begins: Vec<_> = times.into_iter().map(|at| (at, clocks.instant(at, &start.place))).collect();
        // Einzelne weitere Termine. Ohne Uhrzeit gilt die der Serie.
        begins.extend(part.all("RDATE").flat_map(Property::stamps).map(|stamp| {
            let at = if stamp.whole_day { stamp.at.date().and_time(start.at.time()) } else { stamp.at };
            (at, clocks.instant(at, if stamp.whole_day { &start.place } else { &stamp.place }))
        }));
        begins.retain(|(at, time)| !dropped(*at, *time));
        begins.sort_by_key(|(_, time)| *time);
        begins.dedup_by_key(|(_, time)| *time);
        begins.into_iter().for_each(|(_, time)| add(time));
    }
    arrange(&mut events);
    Some(Feed { name, events })
}

/// Teilt einen Termin auf die Tage auf, an denen er stattfindet.
fn split(begin: NaiveDateTime, end: NaiveDateTime, first: NaiveDate, last: NaiveDate, mut add: impl FnMut(NaiveDate, Interval)) {
    let minute = |time: NaiveDateTime| (time.hour() * 60 + time.minute()) as Minute;
    let mut date = begin.date().max(first);
    while date <= end.date().min(last) {
        let from = if date == begin.date() { minute(begin) } else { 0 };
        let to = if date == end.date() { minute(end) } else { DAY_END };
        if from < to {
            add(date, Interval::new(from, to));
        }
        date = add_days(date, 1);
    }
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;
    use crate::time::clock;

    /// So beschreiben Outlook und Exchange die Zeit in Berlin.
    const BERLIN: &str = "BEGIN:VTIMEZONE\nTZID:W. Europe Standard Time\nBEGIN:STANDARD\nDTSTART:16010101T030000\nTZOFFSETFROM:+0200\n\
        TZOFFSETTO:+0100\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:16010101T020000\n\
        TZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3\nEND:DAYLIGHT\nEND:VTIMEZONE\n";

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    /// Liest Termine an einem PC, der eine Stunde vor UTC ist, und schreibt sie als „12-10 09:00-09:30 Daily“.
    fn between(events: &str, first: NaiveDate, last: NaiveDate) -> Vec<String> {
        let text = format!("BEGIN:VCALENDAR\nX-WR-CALNAME:Team\n{BERLIN}{events}\nEND:VCALENDAR\n").replace('\n', "\r\n");
        let feed = read(&text, first, last, &FixedOffset::east_opt(3600).unwrap()).unwrap();
        assert_eq!(feed.name, "Team");
        let show = |e: &Event| format!("{} {}-{} {}", e.date.format("%m-%d"), clock(e.start), clock(e.end), e.title);
        feed.events.iter().map(show).collect()
    }

    #[test]
    fn files_from_older_programs_keep_their_umlauts() {
        assert_eq!(decode("Prüfung".as_bytes()), "Prüfung");
        assert_eq!(decode(b"Pr\xfcfung"), "Prüfung");
        assert_eq!(read_around("Kein Kalender", date(2026, 12, 10)), None);
    }

    fn december(events: &str) -> Vec<String> {
        between(events, date(2026, 12, 1), date(2026, 12, 31))
    }

    fn event(lines: &str) -> String {
        format!("BEGIN:VEVENT\nUID:1\n{lines}\nEND:VEVENT\n")
    }

    fn days(rule: &str, start: NaiveDate, first: NaiveDate, last: NaiveDate) -> Vec<String> {
        Rule::parse(rule).unwrap().dates(start, first, last).iter().map(|day| day.format("%m-%d").to_string()).collect()
    }

    #[test]
    fn liest_einzelne_termine() {
        assert_eq!(december(&event("DTSTART:20261210T080000Z\nDTEND:20261210T083000Z\nSUMMARY:Daily")), ["12-10 09:00-09:30 Daily"]);
        // Ohne Zeitzone gilt die des PCs. Lange Zeilen gehen in der nächsten weiter, Sonderzeichen sind geschützt.
        let folded = "DTSTART:20261210T140000\nDURATION:PT1H15M\nSUMMARY:Angebot\\, Teil\n  2\\nmit Kunde";
        assert_eq!(december(&event(folded)), ["12-10 14:00-15:15 Angebot, Teil 2 mit Kunde"]);
        // Der Wecker eines Termins ist nicht der Termin.
        let alarm = "DTSTART:20261210T080000Z\nBEGIN:VALARM\nSUMMARY:Wecker\nDURATION:PT5M\nEND:VALARM\nDTEND:20261210T090000Z";
        assert_eq!(december(&event(alarm)), ["12-10 09:00-10:00 Termin"]);
        // Über Mitternacht: an jedem der Tage ein Stück.
        let night = "DTSTART:20261210T210000Z\nDTEND:20261212T010000Z\nSUMMARY:Umzug";
        assert_eq!(december(&event(night)), ["12-10 22:00-24:00 Umzug", "12-11 00:00-24:00 Umzug", "12-12 00:00-02:00 Umzug"]);
    }

    #[test]
    fn laesst_weg_was_niemanden_unterbricht() {
        let time = "DTSTART:20261210T080000Z\nDTEND:20261210T083000Z";
        for lines in [
            "DTSTART;VALUE=DATE:20261210\nDTEND;VALUE=DATE:20261211\nSUMMARY:Urlaub",
            &format!("{time}\nTRANSP:TRANSPARENT"),
            &format!("{time}\nSTATUS:CANCELLED"),
            &format!("{time}\nX-MICROSOFT-CDO-BUSYSTATUS:FREE"),
            "DTSTART:20261210T080000Z\nSUMMARY:Erinnerung",
            "SUMMARY:Ohne Zeit",
        ] {
            assert!(december(&event(lines)).is_empty(), "{lines}");
        }
        assert_eq!(read("<html><body>Anmelden</body></html>", date(2026, 12, 1), date(2026, 12, 31), &Utc), None);
    }

    #[test]
    fn rechnet_serien_in_ihrer_zeitzone_aus() {
        let daily = event(
            "DTSTART;TZID=\"W. Europe Standard Time\":20260105T090000\nDTEND;TZID=W. Europe Standard Time:20260105T091500\n\
             RRULE:FREQ=WEEKLY;BYDAY=MO,TH\nSUMMARY:Daily",
        );
        assert_eq!(between(&daily, date(2026, 12, 7), date(2026, 12, 13)), ["12-07 09:00-09:15 Daily", "12-10 09:00-09:15 Daily"]);
        // Im Sommer ist es in Berlin zwei Stunden später als UTC, an diesem PC also eine Stunde früher als dort.
        assert_eq!(between(&daily, date(2026, 10, 22), date(2026, 10, 27)), ["10-22 08:00-08:15 Daily", "10-26 09:00-09:15 Daily"]);
        // Eine Zeitzone, die in der Datei fehlt, gilt als die des PCs.
        let bare = "DTSTART;TZID=Europe/Berlin:20261210T090000\nDTEND;TZID=Europe/Berlin:20261210T100000\nSUMMARY:X";
        assert_eq!(december(&event(bare)), ["12-10 09:00-10:00 X"]);
    }

    #[test]
    fn beachtet_ausnahmen_und_verschobene_termine() {
        let series = event(
            "DTSTART;TZID=W. Europe Standard Time:20261207T100000\nDTEND;TZID=W. Europe Standard Time:20261207T110000\n\
             RRULE:FREQ=DAILY;UNTIL=20261211T090000Z\nEXDATE;TZID=W. Europe Standard Time:20261208T100000\nSUMMARY:Runde",
        );
        let moved = event(
            "RECURRENCE-ID;TZID=W. Europe Standard Time:20261209T100000\nDTSTART:20261209T130000Z\nDTEND:20261209T140000Z\nSUMMARY:Runde später",
        );
        let cancelled = event("RECURRENCE-ID:20261210T090000Z\nDTSTART:20261210T090000Z\nDTEND:20261210T100000Z\nSTATUS:CANCELLED");
        // Der 8. fällt aus, der 9. ist verschoben, der 10. abgesagt. Am 11. um 9 Uhr UTC endet die Serie, dieser Termin zählt noch.
        let expected = ["12-07 10:00-11:00 Runde", "12-09 14:00-15:00 Runde später", "12-11 10:00-11:00 Runde"];
        assert_eq!(december(&format!("{series}{moved}{cancelled}")), expected);
        assert_eq!(december(&format!("{cancelled}{moved}{series}")), expected);
        // Ein zusätzlicher Termin außer der Reihe
        let extra = event("DTSTART:20261207T080000Z\nDTEND:20261207T083000Z\nRDATE:20261216T080000Z\nSUMMARY:Y");
        assert_eq!(december(&extra), ["12-07 09:00-09:30 Y", "12-16 09:00-09:30 Y"]);
    }

    #[test]
    fn kennt_die_ueblichen_regeln() {
        let (first, last) = (date(2026, 12, 1), date(2026, 12, 31));
        // Jede zweite Woche, gezählt ab dem ersten Termin
        assert_eq!(days("FREQ=WEEKLY;INTERVAL=2;BYDAY=WE", date(2026, 11, 4), first, last), ["12-02", "12-16", "12-30"]);
        assert_eq!(days("FREQ=WEEKLY", date(2026, 11, 3), first, last), ["12-01", "12-08", "12-15", "12-22", "12-29"]);
        assert_eq!(days("FREQ=DAILY;INTERVAL=10", date(2026, 11, 25), first, last), ["12-05", "12-15", "12-25"]);
        assert_eq!(days("FREQ=DAILY;BYDAY=SA,SU", date(2026, 12, 12), first, date(2026, 12, 20)), ["12-12", "12-13", "12-19", "12-20"]);
        // Der zweite Dienstag, der letzte Freitag, der letzte Werktag, der letzte Tag im Monat
        assert_eq!(days("FREQ=MONTHLY;BYDAY=2TU", date(2026, 1, 13), first, last), ["12-08"]);
        assert_eq!(days("FREQ=MONTHLY;BYDAY=-1FR", date(2026, 1, 30), first, last), ["12-25"]);
        assert_eq!(
            days("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", date(2026, 1, 30), date(2026, 10, 1), last),
            ["10-30", "11-30", "12-31"]
        );
        assert_eq!(days("FREQ=MONTHLY;BYMONTHDAY=-1", date(2026, 1, 31), date(2026, 11, 1), last), ["11-30", "12-31"]);
        // Den 31. gibt es nicht in jedem Monat.
        assert_eq!(days("FREQ=MONTHLY", date(2026, 8, 31), date(2026, 8, 1), last), ["08-31", "10-31", "12-31"]);
        assert_eq!(days("FREQ=YEARLY", date(2020, 12, 24), first, last), ["12-24"]);
        assert_eq!(days("FREQ=YEARLY;BYMONTH=12;BYDAY=1SU", date(2020, 12, 6), first, last), ["12-06"]);
        // Nach einer festen Zahl von Terminen ist Schluss, gezählt wird auch, was vor dem gefragten Zeitraum liegt.
        assert_eq!(days("FREQ=WEEKLY;COUNT=5;BYDAY=MO,WE", date(2026, 11, 23), first, last), ["12-02", "12-07"]);
        // Der erste Termin zählt, auch wenn die Regel ihn nicht trifft.
        assert_eq!(days("FREQ=WEEKLY;COUNT=3;BYDAY=WE", date(2026, 12, 1), first, last), ["12-01", "12-02", "12-09"]);
        for unknown in ["FREQ=HOURLY", "FREQ=YEARLY;BYWEEKNO=20", "FREQ=YEARLY;BYDAY=20MO", "INTERVAL=2", "FREQ=DAILY;INTERVAL=0"] {
            assert_eq!(Rule::parse(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn macht_aus_webcal_eine_sichere_adresse() {
        let ok = |typed: &str| address(typed).unwrap();
        assert_eq!(ok(" webcal://example.com/team.ics?key=1 "), "https://example.com/team.ics?key=1");
        assert_eq!(ok("WEBCAL://example.com/team.ics"), "https://example.com/team.ics");
        assert_eq!(ok("example.com/team.ics"), "https://example.com/team.ics");
        assert_eq!(ok("http://127.0.0.1:81/a.ics"), "http://127.0.0.1:81/a.ics");
        for wrong in ["", "file:///C:/a.ics", "webcal://", "kein kalender"] {
            assert!(address(wrong).is_err(), "{wrong}");
        }
        assert_eq!(host("https://example.com:8443/geheim/team.ics"), "example.com");
    }

    #[test]
    fn stellt_gleichzeitige_termine_nebeneinander() {
        let event = |start: Minute, end: Minute| Event { date: date(2026, 12, 10), start, end, title: String::new() };
        let day = [event(540, 600), event(550, 570), event(570, 630), event(630, 660), event(700, 720)];
        assert_eq!(lanes(&day), [(0, 2), (1, 2), (1, 2), (0, 1), (0, 1)]);
        assert_eq!(lanes(&[]), []);

        let of = |events: &[Event]| Calendar { events: events.to_vec(), ..Calendar::default() };
        // Derselbe Termin aus zwei Kalendern steht nur einmal da.
        assert_eq!(on(&[of(&day[1..3]), of(&day[..2])], date(2026, 12, 10)), day[..3]);
        assert_eq!(on(&[of(&day)], date(2026, 12, 11)), []);
    }
}
