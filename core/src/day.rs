//! Was im Lauf eines geplanten Tages passiert. Grundregel: Was schon begonnen hat, bleibt stehen;
//! geändert wird nur die Zukunft. Alle Funktionen ändern den Zustand an Ort und Stelle.

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;

use crate::planner::{Interval, Plan, SNAP, build_plan, effort_of, is_closed, subtract};
use crate::time::floor_to;
use crate::types::{Adjust, DayState, DoneMark, Lock, Minute, Moment, Pin, PlanState, Planned, Settings, Ticket};

fn spent_of(tickets: &[Ticket]) -> BTreeMap<String, Minute> {
    tickets.iter().map(|t| (t.id.clone(), t.spent.unwrap_or(0))).collect()
}

/// „Jetzt“ auf fünf Minuten abgerundet. So schließt das nächste Ticket ohne Lücke an.
fn cut_of(now: Moment) -> Minute {
    floor_to(now.minute, 5)
}

impl Lock {
    /// Läuft der Block gerade? Auf die Minute genau begonnene zählen noch als Zukunft.
    fn is_running(&self, now: Moment) -> bool {
        self.start < now.minute && now.minute < self.end
    }

    /// Kürzt einen Block; was dann keine fünf Minuten mehr hat, fällt weg.
    fn cut_to(self, end: Minute) -> Option<Lock> {
        (end - self.start >= 5).then(|| Lock { end: self.end.min(end), ..self })
    }
}

impl DayState {
    /// Beginnt einen neuen Tag. Öffnet man die App mitten am Tag, startet der Plan bei jetzt.
    pub fn begin(tickets: &[Ticket], settings: &Settings, now: Moment) -> DayState {
        DayState { date: now.date, from: settings.work_start.max(floor_to(now.minute, 15)), locked: Vec::new(), spent: spent_of(tickets) }
    }

    /// Schließt die heutigen Blöcke eines Tickets ab; ein laufender Block endet jetzt.
    fn finish(&mut self, id: &str, now: Moment) {
        if self.locked.iter().any(|l| l.id == id && !l.done && l.is_running(now)) {
            self.from = cut_of(now);
        }
        self.change_locks(|lock| {
            if lock.id != id || lock.done {
                return Some(lock);
            }
            let end = lock.end.min(cut_of(now));
            Lock { done: true, ..lock }.cut_to(end)
        });
    }

    fn change_locks(&mut self, change: impl FnMut(Lock) -> Option<Lock>) {
        self.locked = std::mem::take(&mut self.locked).into_iter().filter_map(change).collect();
    }
}

impl PlanState {
    pub fn new(tickets: Vec<Ticket>, settings: Settings, adjust: Adjust, now: Moment) -> PlanState {
        let day = DayState::begin(&tickets, &settings, now);
        let mut state = PlanState { tickets, settings, adjust, day };
        state.start_day(now);
        state
    }

    pub fn start_day(&mut self, now: Moment) {
        self.adjust.pins.retain(|_, pin| pin.date >= now.date);
        self.day = DayState::begin(&self.tickets, &self.settings, now);
    }

    /// Hält fest, was heute schon begonnen hat, damit spätere Änderungen es nicht verschieben.
    pub fn checkpoint(&mut self, now: Moment) {
        if self.day.date != now.date {
            return self.start_day(now);
        }
        let today = build_plan(self).days.swap_remove(0).segments;
        let known: HashSet<_> = self.tickets.iter().map(|t| t.id.as_str()).collect();
        let locked = &mut self.day.locked;
        locked.retain(|l| known.contains(l.id.as_str()));
        for segment in today.into_iter().filter(|s| !s.done) {
            // Bestehende Stücke bleiben unverändert, nur was neu begonnen hat, kommt dazu.
            let fresh =
                locked.iter().filter(|l| l.id == segment.id).map(|l| Interval::new(l.start, l.end)).fold(vec![segment.span()], subtract);
            for part in fresh.into_iter().filter(|part| part.start < now.minute) {
                locked.push(Lock { id: segment.id.clone(), start: part.start, end: part.end, done: false, counts: true });
            }
        }
        locked.sort_by_key(|l| l.start);
        let running = locked.iter().find(|l| l.end > now.minute).map(|l| l.end);
        self.day.from = self.day.from.max(running.unwrap_or(cut_of(now)));
    }

    /// Braucht das laufende Ticket weniger Zeit als gedacht, endet sein Block früher und der Rest rückt nach.
    fn trim_running(&mut self, id: &str, minutes: Minute, now: Moment) {
        let mut before = 0;
        for lock in self.day.locked.iter_mut().filter(|l| l.id == id && !l.done && l.counts) {
            let end = (lock.start + minutes - before).max(cut_of(now));
            before += lock.end - lock.start;
            if lock.is_running(now) && end < lock.end {
                lock.end = end;
                self.day.from = end;
            }
        }
    }

    /// Nimmt offene Blöcke eines Tickets von heute weg. Lief es gerade, geht es ab jetzt weiter.
    fn release(&mut self, id: &str, now: Moment) {
        if self.day.locked.iter().any(|l| l.id == id && !l.done && l.is_running(now)) {
            self.day.from = cut_of(now);
        }
        self.day.locked.retain(|l| l.id != id || l.done);
    }

    fn unfront(&mut self, id: &str) {
        self.adjust.front.retain(|f| f != id);
    }

    /// Legt ein Ticket auf eine feste Zeit. `at` entscheidet, wer bei Überschneidung Vorrang hat.
    /// Liegt die Zeit im gerade laufenden Ticket, wird dieses dort unterbrochen und danach fortgesetzt.
    pub fn pin(&mut self, id: &str, date: NaiveDate, start: Minute, now: Moment, at: i64) {
        self.checkpoint(now);
        self.release(id, now);
        let today = date == now.date;
        let earliest = if today { start.max(cut_of(now)) } else { start };
        let interrupts = |l: &Lock| today && l.is_running(now) && l.end > earliest;
        if self.day.locked.iter().any(interrupts) {
            self.day.from = earliest;
            self.day.change_locks(|l| if interrupts(&l) { l.cut_to(earliest) } else { Some(l) });
        }
        self.unfront(id);
        self.adjust.pins.insert(id.into(), Pin { date, start: earliest, at });
    }

    pub fn unpin(&mut self, id: &str, now: Moment) {
        self.checkpoint(now);
        self.adjust.pins.remove(id);
    }

    /// „Als Nächstes“: kommt direkt nach dem laufenden Ticket dran.
    pub fn move_to_front(&mut self, id: &str, now: Moment) {
        self.checkpoint(now);
        self.release(id, now);
        self.unfront(id);
        self.adjust.front.insert(0, id.into());
        self.adjust.pins.remove(id);
    }

    /// Setzt die Planzeit von Hand, bis sich die Schätzung in YouTrack ändert.
    pub fn set_planned(&mut self, id: &str, minutes: Minute, now: Moment) {
        self.checkpoint(now);
        let Some(ticket) = self.tickets.iter().find(|t| t.id == id) else { return };
        let minutes = minutes.max(SNAP);
        let spent = self.day.spent.get(id).copied().or(ticket.spent).unwrap_or(0);
        self.adjust.planned.insert(id.into(), Planned { minutes, estimate: ticket.estimate, spent });
        self.trim_running(id, minutes, now);
    }

    /// Hakt ein Ticket ab. Lief es gerade, rücken die nächsten sofort nach.
    pub fn complete(&mut self, id: &str, now: Moment) {
        self.checkpoint(now);
        self.day.finish(id, now);
        self.adjust.done.insert(id.into(), DoneMark { date: now.date });
        self.unfront(id);
        self.adjust.pins.remove(id);
    }

    pub fn reopen(&mut self, id: &str, now: Moment) {
        self.checkpoint(now);
        self.adjust.done.remove(id);
        for lock in self.day.locked.iter_mut().filter(|l| l.id == id) {
            lock.done = false;
        }
    }

    pub fn hide(&mut self, id: &str, now: Moment) {
        self.checkpoint(now);
        self.release(id, now);
        self.adjust.hidden.retain(|h| h != id);
        self.adjust.hidden.push(id.into());
        self.adjust.pins.remove(id);
        self.unfront(id);
    }

    pub fn unhide(&mut self, id: &str, now: Moment) {
        self.checkpoint(now);
        self.adjust.hidden.retain(|h| h != id);
    }

    /// Plant alles Offene ab jetzt neu. Liegengebliebenes bekommt wieder seine volle Planzeit; beim
    /// laufenden Ticket zählt die schon gearbeitete Zeit, außer sie ist in YouTrack bereits erfasst.
    pub fn replan(&mut self, now: Moment) {
        self.checkpoint(now);
        let spent = spent_of(&self.tickets);
        let before = std::mem::take(&mut self.day.spent);
        let logged = |id: &str| spent.get(id).copied().unwrap_or(0) > before.get(id).copied().unwrap_or(0);
        self.day.change_locks(|lock| match lock {
            lock if lock.done => Some(lock),
            lock if !lock.is_running(now) => None,
            lock => Lock { counts: !logged(&lock.id), ..lock }.cut_to(cut_of(now)),
        });
        self.day.from = cut_of(now);
        self.day.spent = spent;
    }

    /// Neue Arbeitszeiten gelten ab jetzt. Der laufende Block wird dafür geteilt und fließt neu weiter.
    pub fn change_settings(&mut self, settings: Settings, now: Moment) {
        self.checkpoint(now);
        self.day.change_locks(|l| if !l.done && l.is_running(now) { l.cut_to(cut_of(now)) } else { Some(l) });
        self.day.from = settings.work_start.max(cut_of(now));
        self.settings = settings;
    }

    /// Übernimmt neu gelesene Tickets, ohne den laufenden Tag durcheinanderzubringen.
    pub fn apply_tickets(&mut self, tickets: Vec<Ticket>, now: Moment) {
        self.checkpoint(now);
        let touched: HashSet<_> = self.day.locked.iter().filter(|l| !l.done).map(|l| l.id.clone()).collect();
        self.tickets = tickets;
        for (id, minutes) in spent_of(&self.tickets) {
            self.day.spent.entry(id).or_insert(minutes);
        }
        for id in touched {
            match self.tickets.iter().find(|t| t.id == id) {
                None => self.release(&id, now),
                Some(ticket) if is_closed(ticket, &self.settings) => self.day.finish(&id, now),
                Some(ticket) => {
                    let minutes = effort_of(ticket, self).minutes;
                    self.trim_running(&id, minutes, now);
                }
            }
        }
    }
}

/// Tickets, deren Zeit heute vorbei ist, die aber noch offen sind.
pub fn left_over(plan: &Plan, now: Moment) -> Vec<String> {
    if plan.days[0].date != now.date {
        return Vec::new();
    }
    let mut past: Vec<(&str, bool)> = Vec::new();
    for s in plan.segments() {
        let over = !s.done && s.date == now.date && s.end <= now.minute;
        match past.iter_mut().find(|(id, _)| *id == s.id) {
            Some(entry) => entry.1 = over,
            None => past.push((&s.id, over)),
        }
    }
    past.into_iter().filter(|(_, over)| *over).map(|(id, _)| id.into()).collect()
}
