//! Was man selbst festlegt: welche Tickets abgehakt sind und was die Ziele eines Tages sind. Vorgeschlagen werden
//! die Ziele in `goals`, hier steht, was gilt.

use chrono::NaiveDate;

use crate::goals::is_reached;
use crate::time::add_days;
use crate::types::{Adjust, DoneMark, Goal, PlanState, Settings, Ticket};

/// So viele Tage zurück bleiben die Ziele eines Tages nachlesbar.
const GOAL_DAYS: i64 = 90;

impl PlanState {
    pub fn new(tickets: Vec<Ticket>, settings: Settings, adjust: Adjust) -> PlanState {
        PlanState { tickets, settings, adjust }
    }

    /// Ein neuer Tag: Die Ziele der Tage davor halten fest, ob sie erreicht wurden. Was später mit dem Ticket
    /// geschieht, ändert daran nichts mehr.
    pub fn start_day(&mut self, today: NaiveDate) {
        let mut goals = std::mem::take(&mut self.adjust.goals);
        let oldest = add_days(today, -GOAL_DAYS);
        goals.retain(|date, _| *date >= oldest);
        for goal in goals.range_mut(..today).flat_map(|(_, day)| day) {
            if goal.reached.is_none() {
                goal.reached = Some(is_reached(goal, self));
            }
        }
        self.adjust.goals = goals;
    }

    /// Nach dem Lesen des Boards: Was in YouTrack schon an seinem Tag gelöst war, ist erreicht. Beim Wechsel des
    /// Tages wusste Takt davon vielleicht noch nichts, weil das Board zuletzt am Abend davor gelesen wurde.
    pub fn confirm_goals(&mut self, today: NaiveDate) {
        let tickets = &self.tickets;
        for (date, day) in self.adjust.goals.range_mut(..today) {
            for goal in day.iter_mut().filter(|goal| goal.reached == Some(false)) {
                let solved = |ticket: &Ticket| ticket.id == goal.id && ticket.resolved_on.is_some_and(|on| on <= *date);
                if tickets.iter().any(solved) {
                    goal.reached = Some(true);
                }
            }
        }
    }

    /// Nimmt die Ziele eines Tages ganz weg, so als wären nie welche vorgeschlagen worden.
    pub fn clear_goals(&mut self, date: NaiveDate) {
        self.adjust.goals.remove(&date);
    }

    /// Hakt ein Ticket ab. Es verschwindet aus den Listen, und ein Ziel mit ihm ist erreicht.
    pub fn complete(&mut self, id: &str, today: NaiveDate) {
        self.adjust.done.insert(id.into(), DoneMark { date: today });
    }

    pub fn reopen(&mut self, id: &str) {
        self.adjust.done.remove(id);
    }

    /// Die Ziele eines Tages, in der Reihenfolge, in der sie gezeigt werden
    pub fn goals_of(&self, date: NaiveDate) -> &[Goal] {
        self.adjust.goals.get(&date).map_or(&[], Vec::as_slice)
    }

    /// Gibt es für den Tag schon Ziele? Auch ein Tag, an dem alle entfernt wurden, hat welche gehabt.
    pub fn has_goals(&self, date: NaiveDate) -> bool {
        self.adjust.goals.contains_key(&date)
    }

    /// Nimmt sich ein Ticket für den Tag vor. Es steht dann vorn. `false`, wenn es nicht auf dem Board steht
    /// oder an dem Tag schon Ziel ist.
    pub fn add_goal(&mut self, date: NaiveDate, id: &str) -> bool {
        let Some(ticket) = self.tickets.iter().find(|t| t.id == id) else { return false };
        if self.goals_of(date).iter().any(|goal| goal.id == id) {
            return false;
        }
        let goal = Goal { id: id.into(), title: ticket.title.clone(), reached: None, own: true };
        self.adjust.goals.entry(date).or_default().insert(0, goal);
        true
    }

    /// Nimmt ein Ziel wieder heraus. Der Tag bleibt eingetragen, auch leer: So schlägt Takt für ihn nichts mehr vor.
    pub fn remove_goal(&mut self, date: NaiveDate, id: &str) -> bool {
        let Some(goals) = self.adjust.goals.get_mut(&date) else { return false };
        let before = goals.len();
        goals.retain(|goal| goal.id != id);
        goals.len() < before
    }

    /// Legt die Ziele eines Tages fest, zum Beispiel die vorgeschlagenen.
    pub fn set_goals(&mut self, date: NaiveDate, goals: Vec<Goal>) {
        self.adjust.goals.insert(date, goals);
    }
}
