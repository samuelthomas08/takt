use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;

use crate::fields::{priority_rank, ticket_role};
use crate::time::{add_days, ceil_to, floor_to, iso_weekday};
use crate::types::{Adjust, Clock, ColumnRole, Minute, Moment, Pin, PlanState, Settings, Ticket};

/// Kleinere Lücken werden nicht mit einem Teilstück gefüllt.
pub const MIN_CHUNK: Minute = 30;
pub const SNAP: Minute = 15;
/// So viel wird noch eingeplant, wenn die Schätzung schon aufgebraucht ist.
const OVERRUN: Minute = 30;
/// So viele Arbeitstage schaut der Plan voraus.
const WORKDAYS: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub start: Minute,
    pub end: Minute,
}

impl Interval {
    pub fn new(start: Minute, end: Minute) -> Self {
        Interval { start, end }
    }

    pub fn len(self) -> Minute {
        self.end - self.start
    }

    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }

    pub fn contains(self, minute: Minute) -> bool {
        self.start <= minute && minute < self.end
    }

    pub fn overlaps(self, other: Interval) -> bool {
        self.start < other.end && other.start < self.end
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// Bleibt beim Umplanen gleich, damit Blöcke weich an ihren neuen Platz gleiten.
    pub key: String,
    pub id: String,
    pub date: NaiveDate,
    pub start: Minute,
    pub end: Minute,
    pub part: usize,
    pub parts: usize,
    pub pinned: bool,
    /// Auf diesem Ticket läuft gerade die Uhr.
    pub running: bool,
}

impl Segment {
    pub fn span(&self) -> Interval {
        Interval::new(self.start, self.end)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FixedSlot {
    pub id: String,
    pub title: String,
    pub start: Minute,
    pub end: Minute,
}

impl FixedSlot {
    pub fn span(&self) -> Interval {
        Interval::new(self.start, self.end)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayPlan {
    pub date: NaiveDate,
    pub workday: bool,
    pub fixed: Vec<FixedSlot>,
    pub segments: Vec<Segment>,
    /// Arbeitszeit ohne feste Zeiten. Heute: was davon noch vor einem liegt.
    pub capacity: Minute,
    /// Was davon verplant ist
    pub planned: Minute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Youtrack,
    Local,
    Default,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effort {
    pub minutes: Minute,
    pub source: Source,
    /// Schätzung ist aufgebraucht, das Ticket aber noch offen
    pub over: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub days: Vec<DayPlan>,
    pub effort: BTreeMap<String, Effort>,
    /// Tickets, die im betrachteten Zeitraum nicht mehr (ganz) unterkommen
    pub overflow: Vec<String>,
}

impl Plan {
    pub fn segments(&self) -> impl Iterator<Item = &Segment> {
        self.days.iter().flat_map(|day| &day.segments)
    }
}

pub fn subtract(free: Vec<Interval>, busy: Interval) -> Vec<Interval> {
    free.into_iter()
        .flat_map(|f| {
            if !f.overlaps(busy) {
                return [Some(f), None];
            }
            [Interval::new(f.start, busy.start), Interval::new(busy.end, f.end)].map(|part| (!part.is_empty()).then_some(part))
        })
        .flatten()
        .collect()
}

fn total(intervals: impl IntoIterator<Item = Interval>) -> Minute {
    intervals.into_iter().map(Interval::len).sum()
}

pub fn is_workday(date: NaiveDate, settings: &Settings) -> bool {
    settings.work_days.contains(&iso_weekday(date))
}

pub fn fixed_slots(date: NaiveDate, settings: &Settings) -> Vec<FixedSlot> {
    let mut slots: Vec<_> = settings
        .fixed
        .iter()
        .filter(|f| f.days.contains(&iso_weekday(date)))
        .map(|f| FixedSlot {
            id: f.id.clone(),
            title: f.title.clone(),
            start: f.start.max(settings.work_start),
            end: f.end.min(settings.work_end),
        })
        .filter(|slot| !slot.span().is_empty())
        .collect();
    slots.sort_by_key(|slot| slot.start);
    slots
}

pub fn free_time(date: NaiveDate, settings: &Settings) -> Vec<Interval> {
    let work = Interval::new(settings.work_start, settings.work_end);
    if !is_workday(date, settings) || work.is_empty() {
        return Vec::new();
    }
    fixed_slots(date, settings).iter().map(FixedSlot::span).fold(vec![work], subtract)
}

/// Arbeitszeit eines Tages ohne feste Zeiten
pub fn capacity(date: NaiveDate, settings: &Settings) -> Minute {
    total(free_time(date, settings))
}

pub fn next_workday(after: NaiveDate, settings: &Settings) -> Option<NaiveDate> {
    (1..=7).map(|i| add_days(after, i)).find(|date| is_workday(*date, settings))
}

/// Ist das Ticket in YouTrack gelöst oder steht es in einer Spalte, die nicht eingeplant wird?
pub fn is_closed(ticket: &Ticket, settings: &Settings) -> bool {
    ticket.resolved || ticket_role(ticket, settings) == ColumnRole::Skip
}

pub fn is_open(ticket: &Ticket, settings: &Settings, adjust: &Adjust) -> bool {
    !is_closed(ticket, settings) && !adjust.done.contains_key(&ticket.id) && !adjust.hidden.contains(&ticket.id)
}

/// Wie viel an einem Ticket schon gearbeitet ist: was in YouTrack gebucht oder in Takt gestoppt wurde, je nachdem,
/// was mehr ist. So zählt gestoppte Zeit sofort und nach dem Buchen nicht doppelt.
pub fn worked_on(ticket: &Ticket, clock: &Clock) -> Minute {
    ticket.spent.unwrap_or(0).max(clock.tracked.get(&ticket.id).copied().unwrap_or(0))
}

/// Was von der Planzeit noch offen ist, auf die Minute. Null oder weniger heißt: aufgebraucht.
fn left_of(ticket: &Ticket, state: &PlanState, clock: &Clock) -> (Minute, Source) {
    let worked = worked_on(ticket, clock);
    if let Some(own) = state.adjust.planned.get(&ticket.id).filter(|own| own.estimate == ticket.estimate) {
        return (own.minutes - (worked - own.spent).max(0), Source::Local);
    }
    match ticket.estimate {
        Some(estimate) => (estimate - worked, Source::Youtrack),
        // Ohne Schätzung sagt die Buchung in YouTrack nichts darüber, wie viel noch fehlt.
        None => (state.settings.default_estimate.max(SNAP) - clock.tracked.get(&ticket.id).copied().unwrap_or(0), Source::Default),
    }
}

pub fn effort_of(ticket: &Ticket, state: &PlanState, clock: &Clock) -> Effort {
    match left_of(ticket, state, clock) {
        // Eine eigene Planzeit läuft nie ganz ab: Solange das Ticket offen ist, bleibt ein kleines Stück.
        (left, Source::Local) => Effort { minutes: ceil_to(left, 5).max(SNAP), source: Source::Local, over: false },
        (left, source) if left <= 0 => Effort { minutes: OVERRUN, source, over: source == Source::Youtrack },
        (left, source) => Effort { minutes: ceil_to(left, 5).max(SNAP), source, over: false },
    }
}

/// Reihenfolge: erst „Als Nächstes“, dann das zuletzt gestoppte Ticket, dann Spalten in Arbeit, dann Fälligkeit,
/// Priorität und zuletzt die Reihenfolge auf dem Board.
pub fn sort_tickets<'a>(
    tickets: impl IntoIterator<Item = &'a Ticket>,
    state: &PlanState,
    clock: &Clock,
    today: NaiveDate,
) -> Vec<&'a Ticket> {
    let soon = add_days(today, 2);
    let mut sorted: Vec<_> = tickets.into_iter().collect();
    sorted.sort_by_key(|t| {
        (
            state.adjust.front.iter().position(|id| *id == t.id).unwrap_or(usize::MAX),
            clock.latest.as_deref() != Some(t.id.as_str()),
            ticket_role(t, &state.settings) != ColumnRole::First,
            match t.due {
                Some(due) if due <= today => 0,
                Some(due) if due <= soon => 1,
                _ => 2,
            },
            priority_rank(t.priority.as_deref()),
            t.due.unwrap_or(NaiveDate::MAX),
            t.board_index,
        )
    });
    sorted
}

struct Raw {
    id: String,
    date: NaiveDate,
    start: Minute,
    end: Minute,
}

/// Verteilt Arbeit auf die freien Zeiten der Tage.
struct Desk<'a> {
    dates: &'a [NaiveDate],
    free: Vec<Vec<Interval>>,
    raw: Vec<Raw>,
    overflow: Vec<String>,
}

impl Desk<'_> {
    fn occupy(&mut self, day: usize, busy: Interval) {
        self.free[day] = subtract(std::mem::take(&mut self.free[day]), busy);
    }

    /// `pin`: auf diesen Tag und diese Zeit gelegt, also beginnt es dort auch in einer kleinen Lücke.
    fn place(&mut self, id: &str, minutes: Minute, pin: Option<(usize, Minute)>) {
        let mut rest = minutes;
        let (first, from) = pin.unwrap_or((0, 0));
        for day in first..self.dates.len() {
            for slot in self.free[day].clone() {
                if rest <= 0 {
                    return;
                }
                let start = if day == first { slot.start.max(from) } else { slot.start };
                let room = slot.end - start;
                let wanted = pin.is_some() && day == first && start == from;
                if room <= 0 || (room < rest && room < MIN_CHUNK && !wanted) {
                    continue;
                }
                let end = start + room.min(rest);
                self.raw.push(Raw { id: id.into(), date: self.dates[day], start, end });
                self.occupy(day, Interval::new(start, end));
                rest -= end - start;
            }
        }
        if rest > 0 {
            self.overflow.push(id.into());
        }
    }
}

/// Verteilt alle offenen Tickets auf die Zeit ab jetzt und die nächsten Arbeitstage. Der Plan nimmt nichts an:
/// Was heute schon gemacht ist, weiß nur die Uhr. Läuft sie auf einem offenen Ticket, steht es vorn, und sein Block
/// reicht vom Start der Uhr bis dorthin, wo seine Planzeit aufgebraucht ist. Alles andere folgt dahinter.
pub fn build_plan(state: &PlanState, clock: &Clock, now: Moment) -> Plan {
    let PlanState { tickets, settings, adjust } = state;
    // „Jetzt“ auf fünf Minuten abgerundet, damit Blöcke auf dem Raster liegen.
    let from = floor_to(now.minute, 5);

    // Der erste Eintrag ist immer heute, auch wenn heute frei ist.
    let dates: Vec<_> = std::iter::successors(Some(now.date), |date| next_workday(*date, settings)).take(WORKDAYS + 1).collect();
    let mut desk =
        Desk { dates: &dates, free: dates.iter().map(|date| free_time(*date, settings)).collect(), raw: Vec::new(), overflow: Vec::new() };
    desk.occupy(0, Interval::new(0, from));
    let room_today = total(desk.free[0].iter().copied());

    let open: Vec<_> = tickets.iter().filter(|t| is_open(t, settings, adjust)).collect();
    let effort: BTreeMap<_, _> = open.iter().map(|t| (t.id.clone(), effort_of(t, state, clock))).collect();

    // Das Ticket der laufenden Uhr zuerst, egal was Rang und Pins sagen.
    let running = clock.running.as_ref().and_then(|(id, since)| Some((*open.iter().find(|t| t.id == *id)?, *since)));
    if let Some((ticket, since)) = running {
        // Solange die Uhr läuft, bleibt das Ende stehen: jetzt plus Rest, auf fünf Minuten aufgerundet.
        let left = match left_of(ticket, state, clock).0 {
            left if left <= 0 => OVERRUN,
            left => left,
        };
        desk.place(&ticket.id, ceil_to(now.minute + left, 5) - from, Some((0, from)));
        let start = floor_to(since.minute, 5);
        if since.date == now.date && start < from {
            desk.raw.push(Raw { id: ticket.id.clone(), date: now.date, start, end: from });
        }
    }
    let running = running.map(|(ticket, _)| ticket.id.as_str());

    // Dann Angepinnte, der letzte Griff gewinnt. Alles Übrige fließt darum herum.
    let pin_of = |id: &str| -> Option<(usize, &Pin)> {
        let pin = adjust.pins.get(id)?;
        Some((dates.iter().position(|date| *date == pin.date)?, pin))
    };
    let waiting = open.into_iter().filter(|t| running != Some(t.id.as_str()));
    let (mut pinned, flowing): (Vec<_>, Vec<_>) = waiting.partition(|t| pin_of(&t.id).is_some());
    pinned.sort_by_key(|t| Reverse(adjust.pins[&t.id].at));
    for t in pinned {
        let at = pin_of(&t.id).map(|(index, pin)| (index, pin.start));
        desk.place(&t.id, effort[&t.id].minutes, at);
    }
    for t in sort_tickets(flowing, state, clock, now.date) {
        desk.place(&t.id, effort[&t.id].minutes, None);
    }

    // Aneinanderstoßende Stücke desselben Tickets sind ein Block.
    let Desk { mut raw, overflow, .. } = desk;
    raw.sort_by_key(|s| (s.date, s.start));
    raw.dedup_by(|next, last| {
        let joined = last.id == next.id && last.date == next.date && last.end == next.start;
        if joined {
            last.end = next.end;
        }
        joined
    });

    let mut parts: HashMap<String, usize> = HashMap::new();
    for s in &raw {
        *parts.entry(s.id.clone()).or_default() += 1;
    }
    let mut counter: HashMap<String, usize> = HashMap::new();
    let segments: Vec<_> = raw
        .into_iter()
        .map(|s| {
            let part = counter.entry(s.id.clone()).or_default();
            *part += 1;
            Segment {
                key: format!("{}/{part}", s.id),
                part: *part,
                parts: parts[&s.id],
                pinned: running != Some(s.id.as_str()) && pin_of(&s.id).is_some(),
                running: running == Some(s.id.as_str()),
                id: s.id,
                date: s.date,
                start: s.start,
                end: s.end,
            }
        })
        .collect();

    let days = dates
        .iter()
        .map(|&date| {
            let segments: Vec<_> = segments.iter().filter(|s| s.date == date).cloned().collect();
            let workday = is_workday(date, settings);
            // Heute zählt nur, was noch kommt: Der Teil eines laufenden Blocks vor „jetzt“ ist schon gearbeitet.
            let ahead = |s: &Segment| Interval::new(if date == now.date { s.start.max(from) } else { s.start }, s.end);
            DayPlan {
                date,
                workday,
                fixed: if workday { fixed_slots(date, settings) } else { Vec::new() },
                capacity: if date == now.date { room_today } else { capacity(date, settings) },
                planned: total(segments.iter().map(ahead)),
                segments,
            }
        })
        .collect();
    Plan { days, effort, overflow }
}
