//! Tickets und die Ziele für einen Tag: welche Tickets offen sind, wie viel an ihnen noch fehlt und in welcher
//! Reihenfolge sie in den Listen stehen. Daraus schlägt Takt die Ziele vor, nach Priorität, Alter und Umfang.
//! Hier wird nur gerechnet. Was gilt, steht in `Adjust::goals` (siehe `day`).

use std::cmp::Reverse;

use chrono::NaiveDate;

use crate::fields::{priority_rank, ticket_role};
use crate::time::{add_days, ceil_to};
use crate::types::{Adjust, Clock, ColumnRole, Goal, Minute, PlanState, Settings, Ticket};

/// Mehr Ziele hat ein Tag nicht, auch wenn noch Zeit wäre.
pub const MAX_GOALS: usize = 5;
/// Kleiner wird der Umfang eines Tickets nie.
const SNAP: Minute = 15;
/// So viel Umfang gilt noch, wenn die Schätzung schon aufgebraucht ist.
const OVERRUN: Minute = 30;
/// Bald fällig ist, was in so vielen Tagen fällig wird. Dieselbe Grenze zieht die Reihenfolge der Listen.
const SOON: i64 = 2;

/// Ist das Ticket in YouTrack gelöst oder steht es in einer Spalte, die ausgeblendet ist?
pub fn is_closed(ticket: &Ticket, settings: &Settings) -> bool {
    ticket.resolved || ticket_role(ticket, settings) == ColumnRole::Skip
}

/// Kann das Ticket noch ein Ziel werden? Nicht, wenn es in YouTrack geschlossen oder in Takt abgehakt ist.
pub fn is_open(ticket: &Ticket, settings: &Settings, adjust: &Adjust) -> bool {
    !is_closed(ticket, settings) && !adjust.done.contains_key(&ticket.id)
}

/// Wie viel an einem Ticket schon gearbeitet ist: was in YouTrack gebucht oder in Takt gestoppt wurde, je nachdem,
/// was mehr ist. So zählt gestoppte Zeit sofort und nach dem Buchen nicht doppelt.
pub fn worked_on(ticket: &Ticket, clock: &Clock) -> Minute {
    ticket.spent.unwrap_or(0).max(clock.tracked.get(&ticket.id).copied().unwrap_or(0))
}

/// Der Umfang, der an einem Ticket noch offen ist: die Schätzung ohne das, was schon gearbeitet ist. Auf fünf Minuten
/// aufgerundet und nie unter einer Viertelstunde. Ist die Schätzung aufgebraucht, bleibt eine halbe Stunde.
pub fn rest_of(ticket: &Ticket, settings: &Settings, clock: &Clock) -> Minute {
    let left = match ticket.estimate {
        Some(estimate) => estimate - worked_on(ticket, clock),
        // Ohne Schätzung sagt die Buchung in YouTrack nichts darüber, wie viel noch fehlt.
        None => settings.default_estimate.max(SNAP) - clock.tracked.get(&ticket.id).copied().unwrap_or(0),
    };
    if left <= 0 { OVERRUN } else { ceil_to(left, 5).max(SNAP) }
}

/// Reihenfolge der Listen: erst das zuletzt gestoppte Ticket, dann Spalten, die zuerst drankommen, dann Fälligkeit,
/// Priorität und zuletzt die Reihenfolge auf dem Board.
pub fn sort_tickets<'a>(
    tickets: impl IntoIterator<Item = &'a Ticket>,
    state: &PlanState,
    clock: &Clock,
    today: NaiveDate,
) -> Vec<&'a Ticket> {
    let soon = add_days(today, SOON);
    let mut sorted: Vec<_> = tickets.into_iter().collect();
    sorted.sort_by_key(|t| {
        (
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

/// Wie sehr ein Ticket an diesem Tag drängt, mehr Punkte kommen zuerst. Die Priorität zählt 20 je Stufe (Blocker 100,
/// normal oder unbekannt 40, trivial 0), das Alter einen Punkt je zwei Tage und höchstens 30. Ohne mehr überholt
/// also ein altes „Minor“ nie ein „Critical“. Dazu kommen 100, wenn es überfällig oder bald fällig ist, und 20,
/// wenn es in einer Spalte steht, die zuerst drankommt.
pub fn score(ticket: &Ticket, settings: &Settings, date: NaiveDate) -> u32 {
    let priority = (5 - u32::from(priority_rank(ticket.priority.as_deref()))) * 20;
    // Ein Datum in der Zukunft zählt wie keines.
    let age = ticket.created.map_or(0, |created| (date - created).num_days().clamp(0, 60) / 2) as u32;
    let due = u32::from(ticket.due.is_some_and(|due| due <= add_days(date, SOON))) * 100;
    let first = u32::from(ticket_role(ticket, settings) == ColumnRole::First) * 20;
    priority + age + due + first
}

/// Die Ziele für einen Tag: erst `keep`, so wie es ist, dann was Takt dazu vorschlägt. `budget` ist die Zeit, die an
/// dem Tag zu füllen ist. Was von `keep` noch offen ist, braucht davon schon seinen Teil.
///
/// Vorgeschlagen werden offene Tickets nach Punkten, bei Gleichstand das kleinere und dann das, was auf dem Board
/// weiter oben steht. Was nicht mehr in die Zeit passt, wird übersprungen, das nächste kann noch passen. Nur das
/// allererste Ziel eines Tages darf größer sein als die Zeit: Ein Ticket für zwölf Stunden ist dann das einzige.
pub fn propose(state: &PlanState, clock: &Clock, date: NaiveDate, budget: Minute, keep: &[Goal]) -> Vec<Goal> {
    let PlanState { tickets, settings, adjust } = state;
    let kept = |ticket: &Ticket| keep.iter().any(|goal| goal.id == ticket.id);
    let open = tickets.iter().filter(|ticket| is_open(ticket, settings, adjust)).map(|ticket| (ticket, rest_of(ticket, settings, clock)));
    let (staying, mut free): (Vec<_>, Vec<_>) = open.partition(|(ticket, _)| kept(ticket));
    free.sort_by_key(|(ticket, rest)| (Reverse(score(ticket, settings, date)), *rest, ticket.board_index));

    let mut left = budget - staying.iter().map(|(_, rest)| rest).sum::<Minute>();
    let mut goals = keep.to_vec();
    for (ticket, rest) in free {
        if left <= 0 || goals.len() >= MAX_GOALS {
            break;
        }
        if rest <= left || goals.is_empty() {
            goals.push(Goal { id: ticket.id.clone(), title: ticket.title.clone(), reached: None, own: false });
            left -= rest;
        }
    }
    goals
}

/// Ist das Ziel erreicht? Nach dem Tageswechsel gilt, was festgehalten wurde. Am Tag selbst zählt der Stand des
/// Tickets: in Takt abgehakt oder in YouTrack gelöst. In einer Spalte zu stehen, die Takt nicht anzeigt, reicht nicht,
/// und was nicht mehr auf dem Board steht, ist nicht erreicht: Takt weiß nicht, warum es verschwand.
pub fn is_reached(goal: &Goal, state: &PlanState) -> bool {
    let finished = |ticket: &Ticket| ticket.id == goal.id && (ticket.resolved || state.adjust.done.contains_key(&ticket.id));
    goal.reached.unwrap_or_else(|| state.tickets.iter().any(finished))
}

/// Womit der Tag beginnt: was man sich am letzten Tag mit Zielen davor selbst vorgenommen und nicht erreicht hat,
/// sofern das Ticket noch offen ist. Vorschläge von Takt wandern nicht mit, die entstehen jeden Tag neu.
pub fn carried(state: &PlanState, date: NaiveDate) -> Vec<Goal> {
    let PlanState { tickets, settings, adjust } = state;
    let Some((_, goals)) = adjust.goals.range(..date).next_back() else { return Vec::new() };
    goals
        .iter()
        .filter(|goal| goal.own && !is_reached(goal, state))
        .filter_map(|goal| tickets.iter().find(|ticket| ticket.id == goal.id))
        .filter(|ticket| is_open(ticket, settings, adjust))
        .map(|ticket| Goal { id: ticket.id.clone(), title: ticket.title.clone(), reached: None, own: true })
        .collect()
}
