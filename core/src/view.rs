//! Was die Oberfläche aus Plan und Zeiten abliest: was gerade gilt, was als Nächstes kommt, kurze Texte.

use chrono::{Datelike, NaiveDate};

use crate::planner::{DayPlan, FixedSlot, Plan, Segment, is_workday};
use crate::time::{add_days, clock, duration, monday_of, relative_day};
use crate::track::{Block, TimeLog, totals};
use crate::types::{Minute, Moment, Settings};

/// In welchem Abschnitt des Tages man gerade ist
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Arbeitszeit
    Work,
    /// Eine feste Zeit wie die Mittagspause
    Fixed(FixedSlot),
    Before,
    Over,
    /// Heute ist kein Arbeitstag.
    Off,
}

pub fn phase_of(plan: &Plan, now: Moment, settings: &Settings) -> Phase {
    let day = &plan.days[0];
    if !day.workday {
        Phase::Off
    } else if let Some(slot) = day.fixed.iter().find(|f| f.start <= now.minute && now.minute < f.end) {
        Phase::Fixed(slot.clone())
    } else if now.minute >= settings.work_end {
        Phase::Over
    } else if now.minute < settings.work_start {
        Phase::Before
    } else {
        Phase::Work
    }
}

/// Womit es weitergeht: das erste Ticket im Plan, auf dem die Uhr nicht schon läuft.
pub fn next_of(plan: &Plan) -> Option<&Segment> {
    plan.segments().find(|s| !s.running)
}

/// Heute, solange Arbeitszeit ist, sonst der nächste Arbeitstag.
pub fn start_index(plan: &Plan, now: Moment, settings: &Settings) -> usize {
    usize::from(plan.days.len() > 1 && (!plan.days[0].workday || now.minute >= settings.work_end))
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueRow {
    pub segment: Segment,
    pub minutes: Minute,
}

/// Die Liste „Danach“: jedes Ticket einmal, dort wo es beginnt, mit seiner ganzen Planzeit.
/// Das Ticket der laufenden Uhr und `shown`, das schon oben in der Karte steht, fehlen.
pub fn queue_of(plan: &Plan, shown: Option<&str>) -> Vec<(NaiveDate, Vec<QueueRow>)> {
    let mut rows: Vec<QueueRow> = Vec::new();
    for segment in plan.segments().filter(|s| !s.running && shown != Some(s.id.as_str())) {
        match rows.iter_mut().find(|row| row.segment.id == segment.id) {
            Some(row) => row.minutes += segment.end - segment.start,
            None => rows.push(QueueRow { segment: segment.clone(), minutes: segment.end - segment.start }),
        }
    }
    let group = |day: &DayPlan| (day.date, rows.iter().filter(|r| r.segment.date == day.date).cloned().collect::<Vec<_>>());
    plan.days.iter().map(group).filter(|(_, rows)| !rows.is_empty()).collect()
}

fn tickets(count: usize) -> String {
    format!("{count} Ticket{}", if count == 1 { "" } else { "s" })
}

fn distinct<'a>(ids: impl Iterator<Item = &'a str>) -> usize {
    let mut seen: Vec<&str> = ids.collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// Ein Satz, der den geplanten Tag zusammenfasst.
pub fn summary_of(day: &DayPlan, plan: &Plan, now: Moment) -> String {
    if !day.workday {
        return "Heute ist kein Arbeitstag.".into();
    }
    let is_today = day.date == now.date;
    let count = distinct(day.segments.iter().map(|s| s.id.as_str()));
    let (Some(first), Some(end)) = (day.segments.first(), day.segments.iter().map(|s| s.end).max()) else {
        return if is_today { "Für heute ist nichts mehr eingeplant." } else { "Noch nichts eingeplant." }.into();
    };
    if !is_today {
        return format!("{}, {} bis {}.", tickets(count), clock(first.start), clock(end));
    }

    let here = |id: &str| day.segments.iter().any(|s| s.id == id);
    let later = plan.days.iter().skip(1).find(|d| d.segments.iter().any(|s| !here(&s.id)));
    let rest = plan.effort.keys().filter(|id| !here(id)).count();
    let more = match later {
        Some(later) if rest > 0 => {
            let follows = if rest == 1 { "Ein weiteres folgt".into() } else { format!("{rest} weitere folgen") };
            format!(" {follows} ab {}.", relative_day(later.date, now.date))
        }
        _ => String::new(),
    };
    format!("Noch {}, voraussichtlich fertig um {}.{more}", tickets(count), clock(end))
}

/// Ein Satz zu dem, was an einem Tag gestoppt wurde.
pub fn done_summary(blocks: &[Block], date: NaiveDate, now: Moment) -> String {
    let (Some(first), Some(last)) = (blocks.first(), blocks.iter().map(|b| b.end).max()) else {
        let today = "Heute ist noch nichts gestoppt.";
        return if date == now.date { today } else { "An diesem Tag wurde nichts gestoppt." }.into();
    };
    let count = distinct(blocks.iter().filter(|b| !b.work.ticket.is_empty()).map(|b| b.work.ticket.as_str()));
    let other = blocks.iter().any(|b| b.work.ticket.is_empty());
    let what = match (count, other) {
        (0, _) => "ohne Ticket".to_string(),
        (_, false) => format!("an {}", tickets(count)),
        (_, true) => format!("an {} und anderem", tickets(count)),
    };
    if date == now.date && blocks.iter().any(Block::is_running) {
        format!("Seit {} {what} gearbeitet.", clock(first.start))
    } else {
        format!("Von {} bis {} {what} gearbeitet.", clock(first.start), clock(last))
    }
}

/// Zeit groß geschrieben: „1:24“ + „h“ oder „24“ + „min“
pub fn countdown(minutes: Minute) -> (String, &'static str) {
    let m = minutes.max(0);
    if m >= 60 { (format!("{}:{:02}", m / 60, m % 60), "h") } else { (m.to_string(), "min") }
}

/// Laufende Uhr: „1:24“ und die Sekunden „07“
pub fn stopwatch(seconds: i64) -> (String, String) {
    let s = seconds.max(0);
    (format!("{}:{:02}", s / 3600, s / 60 % 60), format!("{:02}", s % 60))
}

/// „vor 3 min“, „vor 2 h“ oder „gerade eben“
pub fn ago_label(minutes: i64) -> String {
    match minutes {
        ..1 => "gerade eben".into(),
        1..60 => format!("vor {}", duration(minutes as Minute)),
        60..1440 => format!("vor {}", duration((minutes / 60 * 60) as Minute)),
        _ => "vor über einem Tag".into(),
    }
}

/// „überfällig“ oder „fällig morgen“, und ob es drängt
pub fn due_label(due: NaiveDate, today: NaiveDate) -> (String, bool) {
    if due < today { ("überfällig".into(), true) } else { (format!("fällig {}", relative_day(due, today)), due == today) }
}

/// Die Tage einer Kalenderwoche, die man sehen will: Arbeitstage und alles, woran gearbeitet wurde.
pub fn week_dates(date: NaiveDate, settings: &Settings, log: &TimeLog) -> Vec<NaiveDate> {
    let monday = monday_of(date);
    let days = (0..7).map(|i| add_days(monday, i));
    let shown: Vec<_> = days.filter(|day| is_workday(*day, settings) || log.has_entries(*day)).collect();
    if shown.is_empty() { vec![date] } else { shown }
}

pub fn week_number(date: NaiveDate) -> u32 {
    date.iso_week().week()
}

/// Gestoppte Minuten in diesen Blöcken
pub fn tracked(blocks: &[Block]) -> Minute {
    totals(blocks).iter().map(|total| total.minutes).sum()
}

#[cfg(test)]
mod tests {
    use chrono::{Local, TimeZone};

    use super::*;
    use crate::planner::{Interval, build_plan};
    use crate::track::Work;
    use crate::types::{Adjust, Clock, PlanState, Ticket};

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    fn at(hour: Minute, minute: Minute) -> Moment {
        Moment { date: date(10), minute: hour * 60 + minute }
    }

    fn state() -> PlanState {
        let ticket = |id: &str, estimate| Ticket { id: id.into(), estimate: Some(estimate), ..Ticket::default() };
        PlanState::new(vec![ticket("A", 120), ticket("B", 180), ticket("C", 480)], Settings::default(), Adjust::default())
    }

    #[test]
    fn weiss_in_welchem_abschnitt_des_tages_man_ist() {
        let state = state();
        let kind = |now| {
            let plan = build_plan(&state, &Clock::default(), now);
            let phase = match phase_of(&plan, now, &state.settings) {
                Phase::Fixed(slot) => slot.title,
                other => format!("{other:?}"),
            };
            format!("{phase}, dann {}", next_of(&plan).map_or("nichts", |next| next.id.as_str()))
        };
        assert_eq!(kind(at(7, 30)), "Before, dann A");
        assert_eq!(kind(at(9, 0)), "Work, dann A");
        assert_eq!(kind(at(12, 30)), "Pause, dann A");
        assert_eq!(kind(at(17, 0)), "Over, dann A");
        let plan = build_plan(&state, &Clock::default(), at(9, 0));
        assert_eq!((start_index(&plan, at(16, 59), &state.settings), start_index(&plan, at(17, 0), &state.settings)), (0, 1));
    }

    #[test]
    fn nennt_als_naechstes_nie_das_ticket_der_laufenden_uhr() {
        let clock = Clock { tracked: [("A".to_string(), 30)].into(), running: Some(("A".into(), at(8, 30))), latest: None };
        let plan = build_plan(&state(), &clock, at(9, 0));
        assert_eq!(next_of(&plan).map(|next| next.id.as_str()), Some("B"));
    }

    #[test]
    fn listet_was_danach_kommt() {
        let plan = build_plan(&state(), &Clock::default(), at(8, 0));
        let rows = |shown| -> Vec<_> {
            let queue = queue_of(&plan, shown);
            queue
                .iter()
                .map(|(day, rows)| (day.day(), rows.iter().map(|r| (r.segment.id.clone(), r.minutes)).collect::<Vec<_>>()))
                .collect()
        };
        // B verteilt sich um die Pause und steht trotzdem nur einmal da, mit seiner ganzen Zeit.
        assert_eq!(rows(Some("A")), [(10, vec![("B".to_string(), 180), ("C".to_string(), 480)])]);
        assert_eq!(rows(None)[0].1[0], ("A".to_string(), 120));
        assert_eq!(summary_of(&plan.days[0], &plan, at(8, 0)), "Noch 3 Tickets, voraussichtlich fertig um 17:00.");
        assert_eq!(summary_of(&plan.days[1], &plan, at(8, 0)), "1 Ticket, 08:00 bis 14:00.");
    }

    #[test]
    fn schreibt_zeiten_kurz() {
        assert_eq!([countdown(84), countdown(24), countdown(-3)], [("1:24".into(), "h"), ("24".into(), "min"), ("0".into(), "min")]);
        assert_eq!(stopwatch(5047), ("1:24".into(), "07".into()));
        assert_eq!([0, 3, 125, 3000].map(ago_label), ["gerade eben", "vor 3\u{a0}min", "vor 2\u{a0}h", "vor über einem Tag"]);
        assert_eq!(due_label(date(9), date(10)), ("überfällig".into(), true));
        assert_eq!(due_label(date(10), date(10)), ("fällig heute".into(), true));
        assert_eq!(due_label(date(14), date(10)), ("fällig Montag".into(), false));
    }

    #[test]
    fn fasst_den_gestoppten_tag_zusammen() {
        let mut log = TimeLog::default();
        assert_eq!(done_summary(&[], date(10), at(10, 0)), "Heute ist noch nichts gestoppt.");
        log.add(date(10), Interval::new(480, 560), Work::new("A", "Eins"));
        log.add(date(10), Interval::new(560, 575), Work::new("", "Daily"));
        let blocks = log.blocks(&[date(10)], at(10, 0));
        assert_eq!(done_summary(&blocks, date(10), at(10, 0)), "Von 08:00 bis 09:35 an 1 Ticket und anderem gearbeitet.");
        assert_eq!(tracked(&blocks), 95);

        log.start(Work::new("B", "Zwei"), Local.with_ymd_and_hms(2026, 12, 10, 9, 40, 0).unwrap());
        let blocks = log.blocks(&[date(10)], at(10, 0));
        assert_eq!(done_summary(&blocks, date(10), at(10, 0)), "Seit 08:00 an 2 Tickets und anderem gearbeitet.");

        // Samstagsarbeit erscheint in der Woche, ein freier Sonntag nicht.
        log.add(date(12), Interval::new(600, 660), Work::new("A", "Eins"));
        let week: Vec<_> = week_dates(date(10), &Settings::default(), &log).iter().map(|d| d.day()).collect();
        assert_eq!((week, week_number(date(10))), (vec![7, 8, 9, 10, 11, 12], 50));
    }
}
