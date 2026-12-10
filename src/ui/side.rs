//! Die Seite „Geplant“ links: was jetzt dran ist und was danach kommt.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use takt_core::day::left_over;
use takt_core::planner::{Segment, Source, is_closed};
use takt_core::time::{clock, duration, relative_day};
use takt_core::types::{Minute, Moment};
use takt_core::view::{Current, QueueRow, Quiet, countdown, current_of, due_label, queue_of};

use super::icons;
use super::parts::{Button, Icon, Priority, Rolling, Variant};
use crate::store::{self, NOW, PLAN, Pop, PopSide, SELECTED, STATE, Selected};
use crate::system;

/// Höhe einer Zeile der Liste und des Kopfs über jeder Gruppe, um das Gleiten zu berechnen
const ROW: f64 = 58.0;
const GROUP_HEAD: f64 = 50.0;

pub fn upper(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
}

pub fn Side() -> Element {
    rsx! {
        NowCard {}
        LeftOver {}
        Queue {}
    }
}

fn NowCard() -> Element {
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    let (current, next) = current_of(&plan, now, &state.settings);
    let title_of = |id: &str| state.tickets.iter().find(|ticket| ticket.id == id).map_or(id.to_string(), |ticket| ticket.title.clone());

    if let Current::Ticket(segment) = &current {
        let (left, unit) = countdown(segment.end - now.minute);
        let progress = f64::from(now.minute - segment.start) / f64::from(segment.end - segment.start) * 100.0;
        let url = store::ticket_url(&segment.id);
        let (id, done) = (segment.id.clone(), segment.id.clone());
        return rsx! {
            // Als Liste mit Schlüssel, damit die Karte bei jedem neuen Ticket neu erscheint
            for id in [id] {
                section {
                    key: "{id}",
                    aria_label: "Aktuelles Ticket",
                    class: "card-in beam relative overflow-hidden rounded-[22px] bg-linear-to-b from-accent to-accent-deep p-5 text-white",
                    class: "{super::hue(&id)}",
                    div { class: "dots absolute inset-0 opacity-25 mask-[linear-gradient(215deg,#000,transparent_52%)]", aria_hidden: "true" }
                    div { class: "relative",
                        div { class: "flex justify-between text-sm font-medium text-white/85",
                            span { "Jetzt" }
                            span { class: "tabular-nums", "bis {clock(segment.end)}" }
                        }
                        div { class: "mt-1 flex items-baseline gap-1.5",
                            Rolling { text: left.clone(), class: "text-[76px] leading-none font-light tracking-[-0.05em]" }
                            span { class: "text-lg text-white/85", "{unit}" }
                        }
                        div { class: "mt-3 h-1.5 overflow-hidden rounded-full bg-white/25",
                            div { class: "h-full rounded-full bg-white transition-[width] duration-600 ease-out", style: "width: {progress:.2}%" }
                        }
                        h2 { class: "selectable mt-4 line-clamp-3 text-[17px]/[1.35] font-semibold text-balance", "{title_of(&id)}" }
                        div { class: "mt-4 flex gap-2",
                            Button {
                                variant: Variant::OnAccent,
                                class: "flex-1",
                                onclick: {
                                    let done = done.clone();
                                    move |_| store::complete(&done)
                                },
                                Icon { shape: icons::CHECK, class: "size-4", stroke: 2.6 }
                                "Erledigt"
                            }
                            Button {
                                variant: Variant::OnAccentGhost,
                                disabled: url.is_none(),
                                label: "{id} in YouTrack öffnen",
                                onclick: {
                                    let url = url.clone();
                                    move |_| url.iter().for_each(|url| system::open(url))
                                },
                                "{id}"
                                Icon { shape: icons::ARROW_UP_RIGHT, class: "size-4" }
                            }
                        }
                    }
                }
            }
        };
    }

    let (label, value, unit, text) = quiet_card(&current, next.as_ref(), now, title_of);
    rsx! {
        section { aria_label: "Gerade", class: "rounded-[22px] border border-line bg-card p-5",
            p { class: "text-sm font-medium text-soft", "{label}" }
            if !value.is_empty() {
                div { class: "mt-1 flex items-baseline gap-1.5",
                    Rolling { text: value, class: "text-[56px] leading-none font-light tracking-[-0.05em]" }
                    if !unit.is_empty() {
                        span { class: "text-lg text-soft", "{unit}" }
                    }
                }
            }
            p { class: "mt-3 line-clamp-3 text-[15px] text-pretty", "{text}" }
        }
    }
}

/// Text für alle Momente, in denen kein Ticket läuft: Überschrift, große Zahl, Einheit, Satz darunter
fn quiet_card(
    current: &Current,
    next: Option<&Segment>,
    now: Moment,
    title_of: impl Fn(&str) -> String,
) -> (String, String, &'static str, String) {
    let then = next.map(|next| title_of(&next.id));
    if let Current::Fixed(slot) = current {
        let (left, unit) = countdown(slot.end - now.minute);
        let text = then.map_or("Danach ist nichts mehr eingeplant.".into(), |then| format!("Danach: {then}"));
        return (slot.title.clone(), left, unit, text);
    }
    let (Some(next), Some(then)) = (next, then) else {
        return (quiet_label(current).into(), String::new(), "", "Es ist kein offenes Ticket eingeplant.".into());
    };
    if next.date == now.date {
        let (left, unit) = countdown(next.start - now.minute);
        let label = if matches!(current, Current::Quiet(Quiet::Before)) { "Los geht es in" } else { "Frei, weiter in" };
        return (label.into(), left, unit, then);
    }
    (quiet_label(current).into(), clock(next.start), "", format!("{} zuerst: {then}", upper(&relative_day(next.date, now.date))))
}

fn quiet_label(current: &Current) -> &'static str {
    match current {
        Current::Quiet(Quiet::Over) => "Feierabend",
        Current::Quiet(Quiet::Off) => "Heute ist frei",
        _ => "Nichts mehr für heute",
    }
}

/// Hinweis, wenn die Zeit eines Tickets um ist und es noch offen ist
fn LeftOver() -> Element {
    let open = left_over(&PLAN.read(), NOW());
    // Beim Zuklappen bleibt der letzte Text stehen, bis nichts mehr davon zu sehen ist.
    let last = use_hook(|| Rc::new(RefCell::new(Vec::<String>::new())));
    if !open.is_empty() {
        last.replace(open.clone());
    }
    let shown = last.borrow().clone();
    let text = match shown.as_slice() {
        [one] => format!("Die Zeit für {one} ist um, das Ticket ist noch offen."),
        many => format!("Die Zeit für {} Tickets ist um, sie sind noch offen: {}.", many.len(), many.join(", ")),
    };
    rsx! {
        section { class: "fold", class: if !open.is_empty() { "open" }, inert: if open.is_empty() { "true" },
            div {
                div { class: "mt-3 rounded-2xl bg-signal-tint p-4",
                    p { class: "text-sm text-pretty", "{text}" }
                    div { class: "mt-3 flex flex-wrap gap-1",
                        Button { class: "h-8 px-3", onclick: move |_| store::replan(),
                            Icon { shape: icons::ROTATE_CCW, class: "size-4" }
                            "Neu planen"
                        }
                        if let [one] = shown.as_slice() {
                            Button {
                                variant: Variant::Ghost,
                                class: "h-8 px-3",
                                onclick: {
                                    let one = one.clone();
                                    move |_| store::complete(&one)
                                },
                                "Ist erledigt"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Woher eine Zeile gleitet (in Pixeln) und welche der zwei gleichen Bewegungen gerade dran ist
type Slide = (f64, bool);

fn Queue() -> Element {
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    let groups = queue_of(&plan, now);
    let guesses = plan.effort.values().filter(|effort| effort.source == Source::Default).count();
    let on_board = |id: &&String| state.tickets.iter().any(|ticket| ticket.id == **id && !is_closed(ticket, &state.settings));

    // Wo jede Zeile zuletzt stand. Ändert sich ihr Platz, gleitet sie vom alten herüber.
    let places = use_hook(|| Rc::new(RefCell::new(HashMap::<String, (f64, Slide)>::new())));
    let mut top = 0.0;
    let mut slides = HashMap::new();
    for (_, rows) in &groups {
        top += GROUP_HEAD;
        for row in rows {
            let slide = match places.borrow().get(&row.segment.key) {
                Some(&(before, (_, turn))) if before != top => (before - top, !turn),
                Some(&(_, slide)) => slide,
                None => (0.0, false),
            };
            slides.insert(row.segment.key.clone(), (top, slide));
            top += ROW;
        }
    }
    places.replace(slides.clone());
    let groups = groups.into_iter().map(|(date, rows)| {
        let heading = if date == now.date { "Danach".to_string() } else { upper(&relative_day(date, now.date)) };
        let sum = duration(rows.iter().map(|row| row.minutes).sum::<Minute>());
        (date, heading, sum, rows)
    });

    rsx! {
        for (date, heading, sum, rows) in groups {
            section { key: "{date}", class: "mt-6",
                div { class: "flex items-baseline justify-between px-2 pb-1.5",
                    h2 { class: "text-sm font-semibold", "{heading}" }
                    span { class: "text-[13px] text-soft tabular-nums", "{sum}" }
                }
                ul {
                    for row in rows {
                        Row { key: "{row.segment.key}", slide: slides[&row.segment.key].1, row: row.clone() }
                    }
                }
            }
        }

        if guesses > 0 {
            p { class: "mt-5 px-2 text-[13px] text-pretty text-soft",
                if guesses == 1 {
                    "Ein Ticket hat in YouTrack noch keine Schätzung und ist mit {duration(state.settings.default_estimate)} angenommen."
                } else {
                    "{guesses} Tickets haben in YouTrack noch keine Schätzung und sind mit {duration(state.settings.default_estimate)} angenommen."
                }
            }
        }

        Folded { title: "Passt nicht in die nächsten drei Wochen", ids: plan.overflow.clone(), restore: Restore::No }
        Folded { title: "Nicht eingeplant", ids: state.adjust.hidden.iter().filter(on_board).cloned().collect::<Vec<_>>(), restore: Restore::Unhide }
        Folded { title: "Von dir abgehakt", ids: state.adjust.done.keys().filter(on_board).cloned().collect::<Vec<_>>(), restore: Restore::Reopen }
    }
}

#[component]
fn Row(row: QueueRow, slide: Slide) -> Element {
    let state = STATE.read();
    let today = NOW().date;
    let segment = &row.segment;
    let Some(ticket) = state.tickets.iter().find(|ticket| ticket.id == segment.id) else { return rsx! {} };
    let due = ticket.due.map(|due| due_label(due, today));
    let key = format!("row:{}", segment.key);
    let open = SELECTED.read().as_ref().is_some_and(|selected| selected.key == key);
    let selected = Selected { key, what: Pop::Ticket(segment.id.clone()), side: PopSide::Right };
    let id = segment.id.clone();
    let (from, turn) = slide;
    rsx! {
        li {
            class: "group relative",
            class: if from != 0.0 && turn { "slide-a" },
            class: if from != 0.0 && !turn { "slide-b" },
            style: "--from: {from}px",
            button {
                r#type: "button",
                class: "grid w-full grid-cols-[46px_minmax(0,1fr)_auto] gap-x-2 rounded-xl px-2 py-2 text-left transition-colors",
                class: if open { "bg-ink/7" } else { "hover:bg-ink/5" },
                style: if open { "anchor-name: --pop" },
                onclick: move |event| {
                    event.stop_propagation();
                    store::toggle_pop(selected.clone());
                },
                span { class: "text-sm leading-5 font-medium tabular-nums", "{clock(segment.start)}" }
                span { class: "col-span-2 truncate text-sm leading-5 font-medium", "{ticket.title}" }
                span { class: "col-start-2 mt-0.5 flex min-w-0 items-center gap-2 text-[13px] leading-5 whitespace-nowrap text-soft",
                    super::parts::TicketId { id: ticket.id.clone() }
                    Priority { value: ticket.priority.clone() }
                    if let Some((text, urgent)) = due {
                        span { class: "truncate", class: if urgent { "font-medium text-signal-ink" }, "{text}" }
                    }
                }
                span { class: "mt-0.5 text-[13px] leading-5 text-soft tabular-nums transition-opacity group-hover:opacity-0", "{duration(row.minutes)}" }
            }
            button {
                r#type: "button",
                aria_label: "{id} erledigt",
                class: "absolute right-2 bottom-1.5 grid size-6 place-items-center rounded-full border-[1.5px] border-ink/30 bg-card opacity-0 transition group-hover:opacity-100 hover:border-accent hover:bg-accent hover:text-white focus-visible:opacity-100 active:scale-90",
                onclick: move |_| store::complete(&id),
                Icon { shape: icons::CHECK, class: "size-3.5", stroke: 2.8 }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    No,
    Unhide,
    Reopen,
}

/// Zugeklappte Liste von Tickets, die gerade nicht im Plan stehen
#[component]
pub fn Folded(title: &'static str, ids: Vec<String>, restore: Restore) -> Element {
    let state = STATE.read();
    if ids.is_empty() {
        return rsx! {};
    }
    let title_of = |id: &str| state.tickets.iter().find(|ticket| ticket.id == id).map(|ticket| ticket.title.clone()).unwrap_or_default();
    rsx! {
        details { class: "group/fold mt-4",
            summary { class: "flex list-none items-center gap-1 rounded-lg px-2 py-1.5 text-sm font-medium text-soft hover:text-ink",
                Icon { shape: icons::CHEVRON_RIGHT, class: "size-4 transition-transform group-open/fold:rotate-90" }
                "{title}"
                span { class: "ml-auto text-[13px] tabular-nums", "{ids.len()}" }
            }
            ul {
                for id in ids {
                    li { key: "{id}", class: "flex items-center gap-2 rounded-xl py-1 pr-1 pl-7 text-sm text-soft",
                        span { class: "min-w-0 flex-1 truncate", "{id} {title_of(&id)}" }
                        if restore != Restore::No {
                            button {
                                r#type: "button",
                                aria_label: "{id} wieder einplanen",
                                title: "Wieder einplanen",
                                class: "grid size-8 place-items-center rounded-lg hover:bg-ink/7 hover:text-ink",
                                onclick: {
                                    let id = id.clone();
                                    move |_| if restore == Restore::Unhide { store::unhide(&id) } else { store::reopen(&id) }
                                },
                                Icon { shape: icons::UNDO, class: "size-4" }
                            }
                        }
                    }
                }
            }
        }
    }
}
