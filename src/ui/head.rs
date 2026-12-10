//! Die Überschrift über dem Kalender: welcher Tag, wie viel Zeit, und in der Wochenansicht eine Zeile je Tag.

use chrono::NaiveDate;
use dioxus::prelude::*;
use takt_core::planner::capacity;
use takt_core::time::{duration, long_date, short_date, short_duration, weekday_short};
use takt_core::track::totals;
use takt_core::types::Minute;
use takt_core::view::{done_summary, summary_of, tracked, week_number};

use super::show_day;
use crate::store::{LOG, NOW, PLAN, STATE, Span, VIEW};

#[derive(Clone, Debug, PartialEq)]
struct Day {
    date: NaiveDate,
    minutes: Minute,
    capacity: Minute,
}

fn plural(count: usize) -> String {
    format!("{count} Ticket{}", if count == 1 { "" } else { "s" })
}

fn span_title(dates: &[NaiveDate], week: bool) -> String {
    match (dates.first(), dates.last()) {
        (Some(first), Some(last)) if week => format!("{} bis {}", short_date(*first), short_date(*last)),
        (Some(first), _) => long_date(*first),
        _ => String::new(),
    }
}

/// Was geplant ist
#[component]
pub fn PlanHead(dates: Vec<NaiveDate>) -> Element {
    let now = NOW();
    let week = VIEW().span == Span::Week;
    let plan = PLAN.read();
    let shown: Vec<_> = dates.iter().filter_map(|date| plan.days.iter().find(|day| day.date == *date)).collect();
    let Some(first) = shown.first() else { return rsx! {} };
    let planned: Minute = shown.iter().map(|day| day.planned).sum();
    let room: Minute = shown.iter().map(|day| day.capacity).sum();
    let mut ids: Vec<&str> = shown.iter().flat_map(|day| day.segments.iter().map(|segment| segment.id.as_str())).collect();
    ids.sort_unstable();
    ids.dedup();
    let text =
        if week { format!("{} in den nächsten {} Arbeitstagen.", plural(ids.len()), shown.len()) } else { summary_of(first, &plan, now) };
    let days = shown.iter().map(|day| Day { date: day.date, minutes: day.planned, capacity: day.capacity });
    rsx! {
        Head {
            title: span_title(&dates, week),
            text,
            figure: (room > 0).then(|| (duration(planned), format!("von {} verplant", duration(room)))),
            days: if week { days.collect() } else { Vec::new() },
        }
    }
}

/// Was gemacht wurde
#[component]
pub fn DoneHead(dates: Vec<NaiveDate>) -> Element {
    let now = NOW();
    let week = VIEW().span == Span::Week;
    let (state, log) = (STATE.read(), LOG.read());
    let Some(first) = dates.first().copied() else { return rsx! {} };
    let blocks = log.blocks(&dates, now);
    let room: Minute = dates.iter().map(|date| capacity(*date, &state.settings)).sum();
    let text = if week {
        let works = totals(&blocks);
        let tickets = works.iter().filter(|total| !total.work.ticket.is_empty()).count();
        let what = match (works.len(), tickets) {
            (0, _) if dates.contains(&now.date) => "noch nichts gestoppt".to_string(),
            (0, _) => "nichts gestoppt".to_string(),
            (_, 0) => "ohne Ticket gearbeitet".to_string(),
            (all, tickets) if all > tickets => format!("an {} und anderem gearbeitet", plural(tickets)),
            (_, tickets) => format!("an {} gearbeitet", plural(tickets)),
        };
        format!("Kalenderwoche {}, {what}.", week_number(first))
    } else {
        done_summary(&blocks, first, now)
    };
    let on = |date: NaiveDate| blocks.iter().filter(|block| block.date == date).map(|block| block.end - block.start).sum();
    let days = dates.iter().map(|date| Day { date: *date, minutes: on(*date), capacity: capacity(*date, &state.settings) });
    let caption = if room > 0 { format!("von {} gestoppt", duration(room)) } else { "gestoppt".to_string() };
    rsx! {
        Head {
            title: span_title(&dates, week),
            text,
            figure: (duration(tracked(&blocks)), caption),
            days: if week { days.collect() } else { Vec::new() },
        }
    }
}

#[component]
fn Head(title: String, text: String, figure: Option<(String, String)>, days: Vec<Day>) -> Element {
    let today = NOW().date;
    let face = VIEW().face;
    let columns = days.len();
    rsx! {
        div { class: "flex items-end justify-between gap-8 px-8 pt-5 pb-4",
            div { class: "min-w-0",
                h1 { class: "text-[34px]/[1.1] font-semibold tracking-[-0.03em] text-balance", "{title}" }
                p { class: "mt-1.5 text-[15px] text-pretty text-soft", "{text}" }
            }
            if let Some((amount, caption)) = figure {
                div { class: "shrink-0 text-right",
                    p { class: "text-[22px]/[1.1] font-medium tracking-[-0.02em] tabular-nums", "{amount}" }
                    p { class: "mt-1.5 text-[13px] text-soft", "{caption}" }
                }
            }
        }
        if columns > 0 {
            div { class: "grid border-b border-line pr-6 pl-20", style: "grid-template-columns: repeat({columns}, minmax(0, 1fr))",
                for day in days {
                    button {
                        key: "{face:?}{day.date}",
                        r#type: "button",
                        // Gemachtes gibt es nicht für Tage, die noch kommen.
                        disabled: face == crate::store::Face::Done && day.date > today,
                        class: "rounded-t-xl px-2.5 pt-1.5 pb-2.5 text-left transition-colors enabled:hover:bg-ink/4",
                        onclick: move |_| show_day(day.date),
                        span { class: "block truncate text-[15px] font-semibold", class: if day.date == today { "text-accent-ink" },
                            if day.date == today {
                                "Heute"
                            } else {
                                "{weekday_short(day.date)}, {short_date(day.date)}"
                            }
                        }
                        span { class: "mt-1.5 flex items-center gap-2 text-[13px] text-soft tabular-nums",
                            span { class: "h-1 min-w-4 flex-1 overflow-hidden rounded-full bg-ink/10",
                                span {
                                    class: "block h-full rounded-full bg-accent",
                                    style: "width: {f64::from(day.minutes) / f64::from(day.capacity.max(1)) * 100.0:.2}%",
                                }
                            }
                            span { class: "whitespace-nowrap", "{short_duration(day.minutes)}" }
                        }
                    }
                }
            }
        }
    }
}
