use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;

use crate::fields::{priority_rank, ticket_role};
use crate::time::{add_days, ceil_to, iso_weekday};
use crate::types::{Adjust, ColumnRole, Minute, Pin, PlanState, Settings, Ticket};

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
    pub done: bool,
    pub pinned: bool,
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
    /// Arbeitszeit ohne feste Zeiten
    pub capacity: Minute,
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

pub fn effort_of(ticket: &Ticket, state: &PlanState) -> Effort {
    let spent = state.day.spent.get(&ticket.id).copied().or(ticket.spent).unwrap_or(0);
    if let Some(own) = state.adjust.planned.get(&ticket.id).filter(|own| own.estimate == ticket.estimate) {
        let since = (spent - own.spent).max(0);
        return Effort { minutes: (own.minutes - since).max(SNAP), source: Source::Local, over: false };
    }
    let Some(estimate) = ticket.estimate else {
        return Effort { minutes: state.settings.default_estimate.max(SNAP), source: Source::Default, over: false };
    };
    match estimate - spent {
        rest if rest <= 0 => Effort { minutes: OVERRUN, source: Source::Youtrack, over: true },
        rest => Effort { minutes: ceil_to(rest, 5).max(SNAP), source: Source::Youtrack, over: false },
    }
}

/// Reihenfolge: Angefangenes fertig machen, dann „Als Nächstes“, dann Spalten in Arbeit,
/// dann Fälligkeit, Priorität und zuletzt die Reihenfolge auf dem Board.
pub fn sort_tickets<'a>(tickets: impl IntoIterator<Item = &'a Ticket>, state: &PlanState, started: &HashSet<&str>) -> Vec<&'a Ticket> {
    let today = state.day.date;
    let soon = add_days(today, 2);
    let mut sorted: Vec<_> = tickets.into_iter().collect();
    sorted.sort_by_key(|t| {
        (
            !started.contains(t.id.as_str()),
            state.adjust.front.iter().position(|id| *id == t.id).unwrap_or(usize::MAX),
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
    done: bool,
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

    /// `pin`: von Hand auf diesen Tag und diese Zeit gelegt, also beginnt es dort auch in einer kleinen Lücke.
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
                self.raw.push(Raw { id: id.into(), date: self.dates[day], start, end, done: false });
                self.occupy(day, Interval::new(start, end));
                rest -= end - start;
            }
        }
        if rest > 0 {
            self.overflow.push(id.into());
        }
    }
}

/// Verteilt alle offenen Tickets auf heute und die nächsten Arbeitstage.
pub fn build_plan(state: &PlanState) -> Plan {
    let PlanState { tickets, settings, adjust, day } = state;

    // Der erste Eintrag ist immer der laufende Tag, auch wenn er frei ist.
    let dates: Vec<_> = std::iter::successors(Some(day.date), |date| next_workday(*date, settings)).take(WORKDAYS + 1).collect();
    let mut desk =
        Desk { dates: &dates, free: dates.iter().map(|date| free_time(*date, settings)).collect(), raw: Vec::new(), overflow: Vec::new() };
    desk.occupy(0, Interval::new(0, day.from));

    let known: HashSet<_> = tickets.iter().map(|t| t.id.as_str()).collect();
    let mut used: HashMap<&str, Minute> = HashMap::new();
    for lock in day.locked.iter().filter(|lock| known.contains(lock.id.as_str())) {
        desk.raw.push(Raw { id: lock.id.clone(), date: day.date, start: lock.start, end: lock.end, done: lock.done });
        desk.occupy(0, Interval::new(lock.start, lock.end));
        if !lock.done && lock.counts {
            *used.entry(&lock.id).or_default() += lock.end - lock.start;
        }
    }

    let open: Vec<_> = tickets.iter().filter(|t| is_open(t, settings, adjust)).collect();
    let effort: BTreeMap<_, _> = open.iter().map(|t| (t.id.clone(), effort_of(t, state))).collect();
    let rest = |id: &str| effort[id].minutes - used.get(id).copied().unwrap_or(0);

    // Angepinnte zuerst, der letzte Griff gewinnt. Alles Übrige fließt darum herum.
    let pin_of = |id: &str| -> Option<(usize, &Pin)> {
        let pin = adjust.pins.get(id)?;
        Some((dates.iter().position(|date| *date == pin.date)?, pin))
    };
    let (mut pinned, flowing): (Vec<_>, Vec<_>) = open.into_iter().partition(|t| pin_of(&t.id).is_some());
    pinned.sort_by_key(|t| Reverse(adjust.pins[&t.id].at));
    for t in pinned {
        let at = pin_of(&t.id).map(|(index, pin)| (index, pin.start));
        desk.place(&t.id, rest(&t.id), at);
    }
    let started = day.locked.iter().filter(|l| !l.done).map(|l| l.id.as_str()).collect();
    for t in sort_tickets(flowing, state, &started) {
        desk.place(&t.id, rest(&t.id), None);
    }

    // Aneinanderstoßende Stücke desselben Tickets sind ein Block.
    let Desk { mut raw, overflow, .. } = desk;
    raw.sort_by_key(|s| (s.date, s.start));
    raw.dedup_by(|next, last| {
        let joined = last.id == next.id && last.date == next.date && last.end == next.start && last.done == next.done;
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
                pinned: !s.done && pin_of(&s.id).is_some(),
                id: s.id,
                date: s.date,
                start: s.start,
                end: s.end,
                done: s.done,
            }
        })
        .collect();

    let days = dates
        .iter()
        .map(|&date| {
            let segments: Vec<_> = segments.iter().filter(|s| s.date == date).cloned().collect();
            let workday = is_workday(date, settings);
            DayPlan {
                date,
                workday,
                fixed: if workday { fixed_slots(date, settings) } else { Vec::new() },
                capacity: capacity(date, settings),
                planned: total(segments.iter().map(Segment::span)),
                segments,
            }
        })
        .collect();
    Plan { days, effort, overflow }
}
