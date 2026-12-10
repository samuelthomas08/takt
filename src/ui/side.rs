//! Die Seite „Geplant“ links: woran die Uhr läuft oder womit es weitergeht, und was danach kommt.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use takt_core::planner::{Source, is_closed};
use takt_core::time::{clock, duration, relative_day};
use takt_core::track::Work;
use takt_core::types::Minute;
use takt_core::view::{QueueRow, countdown, due_label, next_of, queue_of};

use super::icons;
use super::parts::{Button, Icon, Priority, Rolling, Variant};
use crate::store::{self, LOG, NOW, PLAN, Pop, PopSide, SELECTED, STATE, Selected};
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
        Queue {}
    }
}

/// Läuft die Uhr, steht hier dieselbe Karte wie auf der Seite „Gemacht“. Sonst: womit es weitergeht, zum Starten.
fn NowCard() -> Element {
    if LOG.read().running().is_some() {
        return rsx! {
            super::done::Clock {}
        };
    }
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    let next = next_of(&plan).and_then(|next| Some((next, state.tickets.iter().find(|ticket| ticket.id == next.id)?)));
    let Some((next, ticket)) = next else {
        return rsx! {
            section { aria_label: "Als Nächstes", class: "rounded-[22px] border border-line bg-card p-5",
                p { class: "text-sm font-medium text-soft", "Als Nächstes" }
                p { class: "mt-3 text-[15px] text-pretty", "Es ist kein offenes Ticket eingeplant." }
            }
        };
    };
    let (value, unit) = countdown(plan.effort.get(&next.id).map_or(next.end - next.start, |effort| effort.minutes));
    // Leer, wenn es sofort losgehen kann: Dann sagt der Knopf schon alles.
    let when = if next.date != now.date {
        format!("{}, {}", relative_day(next.date, now.date), clock(next.start))
    } else if next.start > now.minute {
        format!("ab {}", clock(next.start))
    } else {
        String::new()
    };
    let url = store::ticket_url(&next.id);
    let work = Work::new(&ticket.id, &ticket.title);
    rsx! {
        // Als Liste mit Schlüssel, damit die Karte bei jedem neuen Ticket neu erscheint
        for id in [next.id.clone()] {
            section {
                key: "{id}",
                aria_label: "Als Nächstes",
                class: "card-in rounded-[22px] border border-line bg-card p-5",
                class: "{super::hue(&id)}",
                div { class: "flex justify-between text-sm font-medium text-soft",
                    span { "Als Nächstes" }
                    span { class: "tabular-nums", "{when}" }
                }
                div { class: "mt-1 flex items-baseline gap-1.5",
                    Rolling { text: value.clone(), class: "text-[56px] leading-none font-light tracking-[-0.05em]" }
                    span { class: "text-lg text-soft", "{unit} eingeplant" }
                }
                h2 { class: "selectable mt-3 line-clamp-3 text-[17px]/[1.35] font-semibold text-balance", "{ticket.title}" }
                div { class: "mt-4 flex gap-2",
                    Button {
                        variant: Variant::Primary,
                        class: "flex-1",
                        onclick: {
                            let work = work.clone();
                            move |_| store::start(work.clone())
                        },
                        Icon { shape: icons::PLAY, class: "size-4 fill-current", stroke: 1.5 }
                        "Uhr starten"
                    }
                    Button {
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
}

/// Woher eine Zeile gleitet (in Pixeln) und welche der zwei gleichen Bewegungen gerade dran ist
type Slide = (f64, bool);

fn Queue() -> Element {
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    // Ohne laufende Uhr steht das erste Ticket schon oben in der Karte.
    let shown = next_of(&plan).filter(|_| LOG.read().running().is_none()).map(|next| next.id.clone());
    let groups = queue_of(&plan, shown.as_deref());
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
