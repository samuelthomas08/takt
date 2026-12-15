//! Die Überschrift über dem Kalender: welcher Tag, wie viel Zeit, und in der Wochenansicht eine Zeile je Tag.

use chrono::NaiveDate;
use dioxus::prelude::*;
use takt_core::calendar;
use takt_core::time::{duration, long_date, short_date, short_duration, weekday_short};
use takt_core::track::totals;
use takt_core::types::Minute;
use takt_core::view::{done_summary, events_summary, tracked, week_number};
use takt_core::workday::{capacity, capacity_beside};

use super::show_day;
use crate::store::{CALENDARS, LOG, NOW, STATE, Span, VIEW};

#[derive(Clone, Debug, PartialEq)]
struct Day {
    date: NaiveDate,
    minutes: Minute,
    capacity: Minute,
    /// So viele Termine stehen an dem Tag an.
    events: usize,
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

/// Was gemacht wurde
#[component]
pub fn DoneHead(dates: Vec<NaiveDate>) -> Element {
    let now = NOW();
    let week = VIEW().span == Span::Week;
    let (state, log) = (STATE.read(), LOG.read());
    let Some(first) = dates.first().copied() else { return rsx! {} };
    let events: Vec<_> = dates.iter().map(|date| calendar::on(&CALENDARS.read(), *date)).collect();
    if first > now.date {
        // Gestoppt ist hier noch nichts. Es zählt, was ansteht und wie viel Zeit daneben bleibt.
        let free: Minute = dates.iter().zip(&events).map(|(date, events)| capacity_beside(*date, &state.settings, events)).sum();
        let text = events_summary(&events.concat());
        let day = |(date, events): (&NaiveDate, &Vec<_>)| Day { date: *date, minutes: 0, capacity: 1, events: events.len() };
        return rsx! {
            Head {
                title: span_title(&dates, week),
                text: if week { format!("Kalenderwoche {}. {text}", week_number(first)) } else { text },
                figure: (duration(free), "neben Terminen frei".to_string()),
                days: if week { dates.iter().zip(&events).map(day).collect() } else { Vec::new() },
            }
        };
    }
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
    let days = dates.iter().zip(&events);
    let days = days.map(|(date, events)| Day {
        date: *date,
        minutes: on(*date),
        capacity: capacity(*date, &state.settings),
        events: events.len(),
    });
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
fn Head(title: String, text: String, figure: (String, String), days: Vec<Day>) -> Element {
    let today = NOW().date;
    let columns = days.len();
    let ahead = !CALENDARS.read().is_empty();
    let (amount, caption) = figure;
    rsx! {
        div { class: "flex items-end justify-between gap-10 px-10 pt-7 pb-7 max-[1120px]:px-8",
            // Als Liste mit Schlüssel, damit die Überschrift bei jedem Blättern neu hereinkommt
            for key in [title.clone()] {
                div { key: "{key}", class: "title-in min-w-0",
                    h1 { class: "text-[36px]/[1.1] font-semibold tracking-[-0.03em] text-balance", "{title}" }
                    p { class: "mt-2.5 text-[15px] text-pretty text-soft", "{text}" }
                }
            }
            div { class: "shrink-0 text-right",
                p { class: "text-[22px]/[1.1] font-medium tracking-[-0.02em] tabular-nums", "{amount}" }
                p { class: "mt-2.5 text-[13px] text-soft", "{caption}" }
            }
        }
        if columns > 0 {
            div { class: "grid border-b border-line pr-10 pl-[92px]", style: "grid-template-columns: repeat({columns}, minmax(0, 1fr))",
                for day in days {
                    button {
                        key: "{day.date}",
                        r#type: "button",
                        // Ohne Kalenderabo gibt es an Tagen, die noch kommen, nichts zu sehen.
                        disabled: day.date > today && !ahead,
                        class: "rounded-t-xl px-3 pt-2 pb-4 text-left transition-colors enabled:hover:bg-ink/4",
                        onclick: move |_| show_day(day.date),
                        span { class: "block truncate text-[15px] font-semibold", class: if day.date == today { "text-accent-ink" },
                            if day.date == today {
                                "Heute"
                            } else {
                                "{weekday_short(day.date)}, {short_date(day.date)}"
                            }
                        }
                        span { class: "mt-2 flex items-center gap-2.5 text-[13px] text-soft tabular-nums",
                            if day.date > today && ahead {
                                span { class: "truncate",
                                    match day.events {
                                        0 => "Keine Termine".to_string(),
                                        1 => "1 Termin".to_string(),
                                        count => format!("{count} Termine"),
                                    }
                                }
                            } else {
                                span { class: "h-1 min-w-4 flex-1 overflow-hidden rounded-full bg-ink/10",
                                    span {
                                        class: "grow-in block h-full rounded-full bg-accent transition-[width] duration-600 ease-out",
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
}
