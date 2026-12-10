//! Eigene Eingriffe in den Plan. Sie merken sich nur, was gewünscht ist: Der Plan selbst entsteht jedes Mal neu
//! ab jetzt (siehe `planner`), und was schon gemacht ist, weiß die Uhr.

use chrono::NaiveDate;

use crate::planner::{SNAP, worked_on};
use crate::time::floor_to;
use crate::types::{Adjust, Clock, DoneMark, Minute, Moment, Pin, PlanState, Planned, Settings, Ticket};

impl PlanState {
    pub fn new(tickets: Vec<Ticket>, settings: Settings, adjust: Adjust) -> PlanState {
        PlanState { tickets, settings, adjust }
    }

    /// Ein neuer Tag: Was auf einen vergangenen Tag gelegt war, fließt wieder frei.
    pub fn start_day(&mut self, today: NaiveDate) {
        self.adjust.pins.retain(|_, pin| pin.date >= today);
    }

    fn unfront(&mut self, id: &str) {
        self.adjust.front.retain(|f| f != id);
    }

    /// Legt ein Ticket auf eine feste Zeit, heute frühestens auf jetzt. `at` entscheidet, wer bei Überschneidung
    /// Vorrang hat. Das Ticket der laufenden Uhr bleibt trotzdem vorn, bis die Uhr steht.
    pub fn pin(&mut self, id: &str, date: NaiveDate, start: Minute, now: Moment, at: i64) {
        let start = if date == now.date { start.max(floor_to(now.minute, 5)) } else { start };
        self.unfront(id);
        self.adjust.pins.insert(id.into(), Pin { date, start, at });
    }

    pub fn unpin(&mut self, id: &str) {
        self.adjust.pins.remove(id);
    }

    /// „Als Nächstes“: kommt als Erstes dran, nach dem Ticket der laufenden Uhr.
    pub fn move_to_front(&mut self, id: &str) {
        self.unfront(id);
        self.adjust.front.insert(0, id.into());
        self.adjust.pins.remove(id);
    }

    /// Setzt von Hand, wie viel Zeit ab jetzt noch eingeplant wird. Gilt, bis sich die Schätzung in YouTrack ändert.
    pub fn set_planned(&mut self, id: &str, minutes: Minute, clock: &Clock) {
        let Some(ticket) = self.tickets.iter().find(|t| t.id == id) else { return };
        let planned = Planned { minutes: minutes.max(SNAP), estimate: ticket.estimate, spent: worked_on(ticket, clock) };
        self.adjust.planned.insert(id.into(), planned);
    }

    /// Hakt ein Ticket ab. Es fällt aus dem Plan, die nächsten rücken nach.
    pub fn complete(&mut self, id: &str, today: NaiveDate) {
        self.adjust.done.insert(id.into(), DoneMark { date: today });
        self.unfront(id);
        self.adjust.pins.remove(id);
    }

    pub fn reopen(&mut self, id: &str) {
        self.adjust.done.remove(id);
    }

    pub fn hide(&mut self, id: &str) {
        self.adjust.hidden.retain(|h| h != id);
        self.adjust.hidden.push(id.into());
        self.adjust.pins.remove(id);
        self.unfront(id);
    }

    pub fn unhide(&mut self, id: &str) {
        self.adjust.hidden.retain(|h| h != id);
    }
}
