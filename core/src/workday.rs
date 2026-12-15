//! Der Arbeitstag als Zeit: wann gearbeitet wird, welche festen Zeiten darin liegen und wie viel übrig bleibt.

use chrono::NaiveDate;

use crate::calendar::Event;
use crate::time::iso_weekday;
use crate::types::{Minute, Settings};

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

    pub fn overlaps(self, other: Interval) -> bool {
        self.start < other.end && other.start < self.end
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

pub fn is_workday(date: NaiveDate, settings: &Settings) -> bool {
    settings.work_days.contains(&iso_weekday(date))
}

/// Die festen Zeiten eines Tages, auf die Arbeitszeit beschnitten und der Reihe nach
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

fn free_time(date: NaiveDate, settings: &Settings) -> Vec<Interval> {
    let work = Interval::new(settings.work_start, settings.work_end);
    if !is_workday(date, settings) || work.is_empty() {
        return Vec::new();
    }
    fixed_slots(date, settings).iter().map(FixedSlot::span).fold(vec![work], subtract)
}

/// Arbeitszeit eines Tages ohne feste Zeiten
pub fn capacity(date: NaiveDate, settings: &Settings) -> Minute {
    capacity_beside(date, settings, &[])
}

/// Was von der Arbeitszeit neben den Terminen bleibt. Sie dürfen sich überschneiden.
pub fn capacity_beside(date: NaiveDate, settings: &Settings, events: &[Event]) -> Minute {
    let free = events.iter().map(Event::span).fold(free_time(date, settings), subtract);
    free.into_iter().map(Interval::len).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zieht_termine_von_der_arbeitszeit_ab() {
        let (date, settings) = (NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(), Settings::default());
        let event = |start: Minute, end: Minute| Event { date, start, end, title: String::new() };
        assert_eq!(capacity(date, &settings), 8 * 60);
        // Zwei gleichzeitige Termine, einer in die Pause hinein, einer nach Feierabend
        let events = [event(540, 600), event(570, 630), event(690, 750), event(1140, 1200)];
        assert_eq!(capacity_beside(date, &settings, &events), 8 * 60 - 90 - 30);
    }
}
