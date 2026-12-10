//! Das kleine Fenster an einem Block oder einer Zeile: alles zu einem Ticket oder zu einem gestoppten Stück Zeit.

use chrono::NaiveDate;
use dioxus::prelude::*;
use takt_core::planner::{Interval, Source};
use takt_core::time::{clock, duration, parse_clock, relative_day};
use takt_core::track::{Block, Work};
use takt_core::types::Minute;
use takt_core::view::due_label;

use super::parts::{Button, INPUT, Icon, Priority, Variant, merge};
use super::side::upper;
use super::{icons, typing};
use crate::store::{self, Face, LOG, NOW, PLAN, Panel, Pick, Pop, PopSide, SELECTED, STATE, VIEW};
use crate::system;

pub fn Popover() -> Element {
    let selected = SELECTED();
    // Was das Fenster zeigt, kann inzwischen fehlen: das Ticket nicht mehr auf dem Board, der Eintrag gelöscht.
    let gone = selected.as_ref().is_some_and(|selected| match &selected.what {
        Pop::Ticket(id) => !STATE.read().tickets.iter().any(|ticket| ticket.id == *id),
        Pop::Entry { id, date } => !LOG.read().blocks(&[*date], NOW()).iter().any(|block| block.id == *id),
    });
    use_effect(use_reactive(&gone, |gone| {
        if gone {
            store::close_pop();
        }
    }));
    rsx! {
        // Als Liste mit Schlüssel, damit jedes Fenster neu aufgeht, statt umzuspringen
        for selected in selected {
            div {
                key: "{selected.key}",
                role: "dialog",
                tabindex: "-1",
                onmounted: move |event| async move {
                    let _ = event.set_focus(true).await;
                },
                "data-side": if selected.side == PopSide::Right { "right" } else { "bottom" },
                class: "pop pop-in w-[352px] rounded-2xl border border-line bg-card p-5 shadow-[0_24px_60px_-16px_rgb(0_0_0/0.35)] outline-none",
                onclick: move |event| event.stop_propagation(),
                if let Pop::Ticket(id) = &selected.what {
                    Ticket { id: id.clone() }
                }
                if let Pop::Entry { id, date } = selected.what {
                    Entry { id, date }
                }
            }
        }
    }
}

fn open_ticket(id: &str) {
    if let Some(url) = store::ticket_url(id) {
        system::open(&url);
    }
}

/// Ticketnummer als Verweis nach YouTrack. Bei Beispieldaten gibt es kein Ziel.
#[component]
fn TicketLink(id: String) -> Element {
    let live = store::ticket_url(&id).is_some();
    rsx! {
        button {
            r#type: "button",
            disabled: !live,
            aria_label: "{id} in YouTrack öffnen",
            class: "inline-flex items-center gap-1 rounded-md text-sm font-medium text-accent-ink enabled:hover:underline",
            onclick: {
                let id = id.clone();
                move |_| open_ticket(&id)
            },
            "{id}"
            if live {
                Icon { shape: icons::ARROW_UP_RIGHT, class: "size-4" }
            }
        }
    }
}

#[component]
fn Fact(name: &'static str, children: Element) -> Element {
    rsx! {
        div {
            dt { class: "text-[13px] text-soft", "{name}" }
            dd { class: "mt-0.5 tabular-nums", {children} }
        }
    }
}

#[component]
fn Ticket(id: String) -> Element {
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    let Some(ticket) = state.tickets.iter().find(|ticket| ticket.id == id) else { return rsx! {} };
    let done = state.adjust.done.contains_key(&id);
    let pinned = state.adjust.pins.contains_key(&id);
    let effort = plan.effort.get(&id).copied().filter(|_| !done);
    // „fällig morgen“ steht hier unter „Termin“, also reicht „morgen“.
    let due = ticket.due.map(|due| due_label(due, now.date)).map(|(text, urgent)| (text.replace("fällig ", ""), urgent));
    let work = Work::new(&ticket.id, &ticket.title);
    let (tracked, clock_on) = {
        let log = LOG.read();
        (log.spent_on(&work, system::now()), log.running().is_some_and(|running| running.work.same(&work)))
    };
    let plans = VIEW().face == Face::Plan;
    // „1 Tag“ ist so lang wie ein Arbeitstag ohne Pausen.
    let day = plan.days.iter().skip(1).find(|day| day.workday).map_or(480, |day| day.capacity);
    let act = |action: fn(&str)| {
        let id = id.clone();
        move |_: MouseEvent| {
            store::close_pop();
            action(&id);
        }
    };
    let plan_to = |minutes: Minute| {
        let id = id.clone();
        move |_: MouseEvent| store::set_planned(&id, minutes)
    };

    rsx! {
        div { class: "flex items-center justify-between gap-3",
            TicketLink { id: id.clone() }
            if let Some(column) = &ticket.column {
                span { class: "rounded-full bg-ink/7 px-2.5 py-0.5 text-[13px]", "{column}" }
            }
        }

        h3 { class: "selectable mt-2 text-[18px]/[1.3] font-semibold tracking-[-0.01em] text-balance", "{ticket.title}" }

        dl { class: "mt-4 grid grid-cols-2 gap-x-4 gap-y-3 text-sm",
            Fact { name: "Schätzung",
                if let Some(estimate) = ticket.estimate {
                    "{duration(estimate)}"
                } else {
                    "fehlt"
                }
            }
            Fact { name: "Erfasst",
                if let Some(spent) = ticket.spent.filter(|spent| *spent > 0) {
                    "{duration(spent)}"
                } else {
                    "noch nichts"
                }
            }
            if let Some(priority) = &ticket.priority {
                Fact { name: "Priorität",
                    span { class: "inline-flex items-center gap-1.5",
                        Priority { value: priority.clone(), always: true }
                        "{priority}"
                    }
                }
            }
            if let Some((text, urgent)) = &due {
                Fact { name: "Termin",
                    span { class: if *urgent { "font-medium text-signal-ink" }, "{text}" }
                }
            }
            if tracked > 0 {
                Fact { name: "Von dir gestoppt", "{duration(tracked)}" }
            }
        }

        if let Some(effort) = effort.filter(|_| plans) {
            section { class: "mt-5 rounded-xl bg-ink/4 p-3.5", aria_label: "Planzeit",
                div { class: "flex items-center justify-between",
                    span { class: "text-sm", "Noch eingeplant" }
                    div { class: "flex items-center gap-1",
                        Step { icon: icons::MINUS, label: "15 Minuten weniger", disabled: effort.minutes <= 15, onclick: plan_to(effort.minutes - 15) }
                        span { class: "min-w-[84px] text-center text-[15px] font-semibold tabular-nums", "{duration(effort.minutes)}" }
                        Step { icon: icons::PLUS, label: "15 Minuten mehr", onclick: plan_to(effort.minutes + 15) }
                    }
                }
                div { class: "mt-2.5 grid grid-cols-5 gap-1.5",
                    for (minutes, name) in [(30, duration(30)), (60, duration(60)), (120, duration(120)), (240, duration(240)), (day, "1 Tag".into())] {
                        button {
                            key: "{name}",
                            r#type: "button",
                            class: "h-8 rounded-lg border text-[13px] font-medium transition active:scale-95",
                            class: if effort.minutes == minutes { "border-accent bg-tint text-accent-ink" } else { "border-line bg-card hover:border-ink/25" },
                            onclick: plan_to(minutes),
                            "{name}"
                        }
                    }
                }
                p { class: "mt-2.5 text-[13px] text-soft",
                    if effort.over {
                        "Die Schätzung ist aufgebraucht, das Ticket aber noch offen."
                    } else if effort.source == Source::Default {
                        "In YouTrack fehlt eine Schätzung, deshalb diese Annahme."
                    } else if effort.source == Source::Local {
                        "Von dir gesetzt. Gilt, bis sich die Schätzung in YouTrack ändert."
                    } else {
                        "Schätzung abzüglich dessen, was erfasst oder gestoppt ist."
                    }
                }
            }
        }

        div { class: "mt-5 grid grid-cols-2 gap-2",
            if done {
                Button { class: "col-span-2", onclick: act(store::reopen),
                    Icon { shape: icons::UNDO, class: "size-4" }
                    "Wieder öffnen"
                }
            } else if plans {
                ClockButton { work: work.clone(), running: clock_on }
                Button { onclick: act(store::complete),
                    Icon { shape: icons::CHECK, class: "size-4", stroke: 2.5 }
                    "Erledigt"
                }
                Button { onclick: act(store::front),
                    Icon { shape: icons::ZAP, class: "size-4" }
                    "Als Nächstes"
                }
                if pinned {
                    Button { onclick: act(store::unpin),
                        Icon { shape: icons::PIN_OFF, class: "size-4" }
                        "Zeit lösen"
                    }
                }
                Button { variant: Variant::Ghost, class: if pinned { "col-span-2 text-soft" } else { "text-soft" }, onclick: act(store::hide),
                    Icon { shape: icons::EYE_OFF, class: "size-4" }
                    "Nicht einplanen"
                }
            } else {
                // Auf der Seite „Gemacht“ geht es nur um die Uhr, nicht um den Plan.
                ClockButton { work: work.clone(), running: clock_on }
                Button { onclick: act(store::complete),
                    Icon { shape: icons::CHECK, class: "size-4", stroke: 2.5 }
                    "Erledigt"
                }
            }
        }
    }
}

/// Startet die Uhr für das Ticket oder hält sie an, wenn sie schon dafür läuft.
#[component]
fn ClockButton(work: Work, running: bool) -> Element {
    rsx! {
        if running {
            Button {
                variant: Variant::Primary,
                onclick: move |_| {
                    store::close_pop();
                    store::pause();
                },
                Icon { shape: icons::PAUSE, class: "size-4" }
                "Pause"
            }
        } else {
            Button {
                variant: Variant::Primary,
                onclick: move |_| {
                    store::close_pop();
                    store::start(work.clone());
                },
                Icon { shape: icons::PLAY, class: "size-4" }
                "Uhr starten"
            }
        }
    }
}

#[component]
fn Step(icon: &'static str, label: &'static str, #[props(default)] disabled: bool, onclick: EventHandler<MouseEvent>) -> Element {
    rsx! {
        button {
            r#type: "button",
            aria_label: label,
            disabled,
            class: "grid size-8 place-items-center rounded-lg transition hover:bg-ink/8 active:scale-90 disabled:opacity-30",
            onclick: move |event| onclick.call(event),
            Icon { shape: icon, class: "size-4", stroke: 2.2 }
        }
    }
}

/// Ein gestopptes Stück Zeit: Beginn und Ende ändern, weitermachen, umhängen, löschen
#[component]
fn Entry(id: u32, date: NaiveDate) -> Element {
    let log = LOG.read();
    let blocks = log.blocks(&[date], NOW());
    let Some(block) = blocks.iter().find(|block| block.id == id).cloned() else { return rsx! {} };
    let same = blocks.iter().filter(|other| other.work.same(&block.work));
    let (pieces, whole) = same.fold((0, 0), |(pieces, whole), other| (pieces + 1, whole + other.end - other.start));
    rsx! {
        EntryCard { block, pieces, whole }
    }
}

#[component]
fn EntryCard(block: Block, pieces: usize, whole: Minute) -> Element {
    let today = NOW().date;
    let (id, date, span, running) = (block.id, block.date, block.span(), block.is_running());
    let mut problem = use_signal(String::new);
    // Was in den Feldern steht. Es gilt erst, wenn das Feld verlassen oder Enter gedrückt wird,
    // sonst würde schon jede halb getippte Uhrzeit den Eintrag verschieben. Eine abgelehnte Zeit
    // bleibt im Feld stehen, damit zu sehen ist, worauf sich die Meldung bezieht.
    let mut typed = use_signal(|| (clock(span.start), clock(span.end)));
    // Ändert sich die Zeit von außen, etwa durch Ziehen im Kalender oder „Rückgängig“, gilt wieder sie.
    // Das Ende der laufenden Uhr zählt nicht dazu: Es rückt jede Minute weiter.
    use_effect(use_reactive(&(span.start, if running { 0 } else { span.end }), move |_| {
        typed.set((clock(span.start), clock(span.end)));
    }));
    let commit = use_callback(move |()| {
        let (from, to) = typed.peek().clone();
        let (Some(start), Some(end)) = (parse_clock(&from), parse_clock(&to)) else { return };
        let wanted = Interval::new(start, if running { span.end } else { end });
        if wanted == span {
            return problem.set(String::new());
        }
        let now = store::moment();
        let wrong = if wanted.is_empty() {
            Some("Das Ende muss nach dem Beginn liegen.".to_string())
        } else if date == now.date && wanted.end > now.minute {
            Some("Das liegt in der Zukunft.".to_string())
        } else {
            let log = LOG.peek();
            let other = log.conflict(date, wanted, id);
            other.map(|other| format!("Da liegt schon {} von {} bis {}.", other.work.label(), clock(other.start), clock(other.end)))
        };
        match wrong {
            Some(wrong) => problem.set(wrong),
            None => {
                problem.set(String::new());
                store::change_entry(id, date, wanted);
            }
        }
    });
    let on_key = move |event: KeyboardEvent| {
        if event.key() == Key::Enter {
            commit.call(());
        }
        // Ein Zeitfeld kennt kein eigenes „Rückgängig“. Strg+Z nimmt deshalb auch von hier aus den letzten Schritt zurück.
        let undo = event.modifiers().ctrl() && matches!(event.key(), Key::Character(letter) if letter.eq_ignore_ascii_case("z"));
        if !undo {
            typing(event);
        }
    };
    let field = merge(INPUT, "h-9 w-[104px] px-2.5 tabular-nums");
    let work = block.work.clone();

    rsx! {
        div { class: "flex items-center justify-between gap-3",
            if work.ticket.is_empty() {
                span { class: "text-sm font-medium text-soft", "Ohne Ticket" }
            } else {
                TicketLink { id: work.ticket.clone() }
            }
            span { class: "rounded-full px-2.5 py-0.5 text-[13px]", class: if running { "bg-tint text-accent-ink" } else { "bg-ink/7" },
                if running {
                    "läuft"
                } else {
                    "{upper(&relative_day(date, today))}"
                }
            }
        }

        h3 { class: "selectable mt-2 text-[18px]/[1.3] font-semibold tracking-[-0.01em] text-balance", "{work.title}" }

        div { class: "mt-4 flex items-center gap-2 text-sm",
            input {
                r#type: "time",
                aria_label: "Beginn",
                class: "{field}",
                value: "{typed().0}",
                // Solange ein Teil der Uhrzeit fehlt, meldet das Feld nichts. Dann gilt weiter die letzte ganze.
                oninput: move |event| {
                    if !event.value().is_empty() {
                        typed.write().0 = event.value();
                    }
                },
                onblur: move |_| commit.call(()),
                onkeydown: on_key,
            }
            span { class: "text-soft", "bis" }
            if running {
                span { class: "tabular-nums", "jetzt" }
            } else {
                input {
                    r#type: "time",
                    aria_label: "Ende",
                    class: "{field}",
                    value: "{typed().1}",
                    oninput: move |event| {
                        if !event.value().is_empty() {
                            typed.write().1 = event.value();
                        }
                    },
                    onblur: move |_| commit.call(()),
                    onkeydown: on_key,
                }
            }
            span { class: "ml-auto text-[15px] font-semibold tabular-nums", "{duration(span.len())}" }
        }
        if !problem().is_empty() {
            p { role: "alert", class: "mt-2 text-[13px] text-signal-ink", "{problem}" }
        } else if pieces > 1 {
            p { class: "mt-2 text-[13px] text-soft", "An diesem Tag insgesamt {duration(whole)} in {pieces} Stücken." }
        }

        div { class: "mt-5 grid grid-cols-2 gap-2",
            if running {
                Button {
                    variant: Variant::Primary,
                    class: "col-span-2",
                    onclick: move |_| {
                        store::close_pop();
                        store::pause();
                    },
                    Icon { shape: icons::PAUSE, class: "size-4" }
                    "Pause"
                }
            } else {
                Button {
                    variant: Variant::Primary,
                    class: "col-span-2",
                    onclick: {
                        let work = work.clone();
                        move |_| {
                            store::close_pop();
                            store::start(work.clone());
                        }
                    },
                    Icon { shape: icons::PLAY, class: "size-4" }
                    "Weitermachen"
                }
            }
            Button { onclick: move |_| store::open_panel(Panel::Pick(Pick::Change(id))),
                Icon { shape: icons::REPLACE, class: "size-4" }
                "Ticket ändern"
            }
            Button {
                variant: Variant::Ghost,
                class: "text-soft",
                onclick: move |_| {
                    store::close_pop();
                    store::remove_entry(id);
                },
                Icon { shape: icons::TRASH, class: "size-4" }
                if running {
                    "Verwerfen"
                } else {
                    "Löschen"
                }
            }
        }
    }
}
