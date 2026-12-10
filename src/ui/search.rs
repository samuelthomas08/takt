//! Das Suchfenster: Tickets und Befehle finden. Auf der Seite „Gemacht“ wählt man hier auch,
//! woran man arbeitet oder gearbeitet hat.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use takt_core::planner::is_closed;
use takt_core::time::{clock, duration, relative_day};
use takt_core::track::Work;

use super::parts::Icon;
use super::{icons, show_board, show_day};
use crate::store::{self, Face, LOG, Mode, NOW, PLAN, Panel, Pick, Pop, PopSide, SELECTED, STATE, SYNC, Selected, Span, Tab, VIEW};
use crate::system;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Replan,
    Undo,
    Refresh,
    Board,
    Clock,
    Day,
    Week,
    Settings,
}

impl Command {
    fn run(self) {
        match self {
            Command::Replan => store::replan(),
            Command::Undo => store::undo(),
            Command::Refresh => store::scan(),
            Command::Board => show_board(),
            Command::Clock => store::toggle_clock(),
            Command::Day => VIEW.write().span = Span::Day,
            Command::Week => VIEW.write().span = Span::Week,
            Command::Settings => store::open_panel(Panel::Settings(Tab::Time)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    /// Den Block im Plan zeigen
    Show(String),
    /// Diese Arbeit wählen: Uhr starten, nachtragen oder umhängen
    Work(Work),
    Command(Command),
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    group: &'static str,
    action: Action,
    icon: &'static str,
    /// Ticketnummer vorn, bei Befehlen leer
    lead: String,
    text: String,
    note: String,
}

/// Zeigt den Block eines Tickets im Plan und öffnet sein Fenster. Ist es nicht eingeplant, öffnet sich YouTrack.
fn show(id: &str) {
    let found = PLAN.peek().segments().find(|segment| segment.id == id).cloned();
    let Some(segment) = found else {
        return store::ticket_url(id).iter().for_each(|url| system::open(url));
    };
    show_day(segment.date);
    *SELECTED.write() = Some(Selected { key: segment.key, what: Pop::Ticket(id.into()), side: PopSide::Bottom });
}

/// Je kleiner, desto besser passt der Eintrag zur Eingabe. `None`: passt gar nicht.
fn rank(item: &Item, words: &[String]) -> Option<u8> {
    let (lead, text) = (item.lead.to_lowercase(), item.text.to_lowercase());
    let hit = |word: &String| lead.contains(word.as_str()) || text.contains(word.as_str());
    let first = words.first()?;
    words.iter().all(hit).then(|| match () {
        () if lead.starts_with(first.as_str()) => 0,
        () if text.split_whitespace().any(|part| part.starts_with(first.as_str())) => 1,
        () => 2,
    })
}

fn items(pick: Option<Pick>, commands: bool, query: &str) -> Vec<Item> {
    let (state, plan, log, now) = (STATE.peek(), PLAN.peek(), LOG.peek(), *NOW.peek());
    let live = SYNC.peek().mode == Mode::Live;
    let mut all = Vec::new();

    let planned = |id: &str| {
        let segment = plan.segments().find(|segment| segment.id == id)?;
        Some(format!("{}, {}", relative_day(segment.date, now.date), clock(segment.start)))
    };
    if pick.is_some() {
        // Offene Tickets zuerst: An denen arbeitet man eher als an erledigten.
        let (open, closed): (Vec<_>, Vec<_>) = state.tickets.iter().partition(|ticket| !is_closed(ticket, &state.settings));
        for ticket in open.into_iter().chain(closed) {
            let work = Work::new(&ticket.id, &ticket.title);
            let spent = log.spent_on(&work, system::now());
            let note = if log.running().is_some_and(|running| running.work.same(&work)) {
                "läuft".to_string()
            } else if spent > 0 {
                duration(spent)
            } else {
                ticket.column.clone().unwrap_or_default()
            };
            all.push(Item {
                group: "Tickets",
                action: Action::Work(work),
                icon: "",
                lead: ticket.id.clone(),
                text: ticket.title.clone(),
                note,
            });
        }
    } else {
        for ticket in &state.tickets {
            let note = planned(&ticket.id).or(ticket.column.clone()).unwrap_or_default();
            all.push(Item {
                group: "Tickets",
                action: Action::Show(ticket.id.clone()),
                icon: "",
                lead: ticket.id.clone(),
                text: ticket.title.clone(),
                note,
            });
        }
    }

    if pick.is_some() {
        // Was zuletzt ohne Ticket gestoppt wurde, lässt sich mit einem Griff wieder wählen.
        let mut recent: Vec<&str> = Vec::new();
        for entry in log.entries().iter().rev().filter(|entry| entry.work.ticket.is_empty()) {
            if !recent.contains(&entry.work.title.as_str()) && recent.len() < 5 {
                recent.push(&entry.work.title);
            }
        }
        let typed = query.trim();
        if !typed.is_empty() && !recent.iter().any(|title| title.eq_ignore_ascii_case(typed)) {
            all.push(Item {
                group: "Ohne Ticket",
                action: Action::Work(Work::new("", typed)),
                icon: icons::PLUS,
                lead: String::new(),
                text: format!("„{typed}“"),
                note: "neu".into(),
            });
        }
        for title in recent {
            all.push(Item {
                group: "Ohne Ticket",
                action: Action::Work(Work::new("", title)),
                icon: icons::CLOCK,
                lead: String::new(),
                text: title.into(),
                note: String::new(),
            });
        }
    }

    if commands {
        let mut command = |command: Command, icon: &'static str, text: &str, keys: &str| {
            all.push(Item {
                group: "Befehle",
                action: Action::Command(command),
                icon,
                lead: String::new(),
                text: text.into(),
                note: keys.into(),
            });
        };
        match (log.running(), log.latest()) {
            (Some(_), _) => command(Command::Clock, icons::PAUSE, "Uhr anhalten", "P"),
            (None, Some(latest)) => command(Command::Clock, icons::PLAY, &format!("Weitermachen mit {}", latest.work.label()), "P"),
            (None, None) => {}
        }
        command(Command::Replan, icons::ROTATE_CCW, "Ab jetzt neu planen", "");
        command(Command::Undo, icons::UNDO, "Rückgängig", "Strg Z");
        if live {
            command(Command::Refresh, icons::REFRESH, "Aktualisieren", "Strg R");
            command(Command::Board, icons::ARROW_UP_RIGHT, "Board ansehen", "");
        }
        command(Command::Day, icons::CALENDAR_DAYS, "Tagesansicht", "D");
        command(Command::Week, icons::CALENDAR_RANGE, "Wochenansicht", "W");
        command(Command::Settings, icons::SETTINGS, "Einstellungen öffnen", "Strg ,");
    }

    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return all;
    }
    // Neu Getipptes ohne Ticket bleibt immer stehen, auch wenn es zu nichts passt.
    let mut found: Vec<(u8, Item)> =
        all.into_iter().filter_map(|item| Some((if item.note == "neu" { 3 } else { rank(&item, &words)? }, item))).collect();
    found.sort_by_key(|(rank, item)| (group_order(item.group), *rank));
    found.into_iter().map(|(_, item)| item).collect()
}

fn group_order(group: &str) -> u8 {
    ["Tickets", "Ohne Ticket", "Befehle"].iter().position(|name| *name == group).unwrap_or(0) as u8
}

#[component]
pub fn SearchDialog(panel: Panel) -> Element {
    let mut query = use_signal(String::new);
    let mut active = use_signal(|| 0usize);
    let rows = use_hook(|| Rc::new(RefCell::new(HashMap::<String, Rc<MountedData>>::new())));
    // Auf der Seite „Gemacht“ startet die Suche gleich die Uhr.
    let (pick, commands) = match panel {
        Panel::Pick(pick) => (Some(pick), false),
        _ if VIEW().face == Face::Done => (Some(Pick::Start), true),
        _ => (None, true),
    };
    // Neu lesen, sobald sich etwas davon ändert
    let _ = (STATE.read(), LOG.read(), NOW());
    let found = items(pick, commands, &query());
    let chosen = active().min(found.len().saturating_sub(1));

    let (placeholder, hint) = match pick {
        None => ("Ticket oder Befehl suchen", String::new()),
        Some(Pick::Start) if commands => ("Woran arbeitest du? Ticket, Stichwort oder Befehl", String::new()),
        Some(Pick::Start) => ("Woran arbeitest du?", "Die Uhr startet für das, was du wählst.".into()),
        Some(Pick::New { date, span }) => {
            let day = relative_day(date, NOW.peek().date);
            (
                "Woran hast du gearbeitet?",
                format!("Trägt {day} {}–{} ein, das sind {}.", clock(span.start), clock(span.end), duration(span.len())),
            )
        }
        Some(Pick::Change(_)) => {
            ("Zu welchem Ticket gehört die Zeit?", "Der Eintrag behält seine Zeit und wechselt nur das Ticket.".into())
        }
    };

    let run = move |action: Action| {
        store::close_panel();
        match action {
            Action::Show(id) => show(&id),
            Action::Work(work) => store::picked(pick.unwrap_or(Pick::Start), work),
            Action::Command(command) => command.run(),
        }
    };
    let keys = {
        let (found, rows) = (found.clone(), rows.clone());
        move |event: KeyboardEvent| {
            let to = match event.key() {
                Key::ArrowDown => (chosen + 1).min(found.len().saturating_sub(1)),
                Key::ArrowUp => chosen.saturating_sub(1),
                Key::Enter => {
                    event.prevent_default();
                    return found.get(chosen).into_iter().for_each(|item| run(item.action.clone()));
                }
                _ => return,
            };
            event.prevent_default();
            active.set(to);
            // Die gewählte Zeile bleibt im Blick.
            let row = found.get(to).and_then(|item| rows.borrow().get(&key_of(item)).cloned());
            spawn(async move {
                if let Some(row) = row {
                    let nearest = ScrollToOptions {
                        behavior: ScrollBehavior::Instant,
                        vertical: ScrollLogicalPosition::Nearest,
                        horizontal: ScrollLogicalPosition::Nearest,
                    };
                    let _ = row.scroll_to_with_options(nearest).await;
                }
            });
        }
    };

    rsx! {
        div { class: "fixed inset-0 z-40 bg-black/35 backdrop-blur-[2px]", onclick: move |_| store::close_panel() }
        div {
            role: "dialog",
            aria_label: "Suchen",
            class: "pop-in fixed inset-x-0 top-[14vh] z-50 mx-auto w-[min(600px,calc(100vw-48px))] overflow-hidden rounded-3xl border border-line bg-card shadow-[0_32px_80px_-20px_rgb(0_0_0/0.45)] outline-none",
            div { class: "flex items-center gap-3 border-b border-line px-5",
                Icon { shape: icons::SEARCH, class: "size-5 text-soft" }
                input {
                    class: "h-14 flex-1 bg-transparent text-base outline-none placeholder:text-soft",
                    placeholder,
                    spellcheck: "false",
                    value: "{query}",
                    onmounted: move |event| async move {
                        let _ = event.set_focus(true).await;
                    },
                    oninput: move |event| {
                        query.set(event.value());
                        active.set(0);
                    },
                    onkeydown: keys,
                }
            }
            div { role: "listbox", class: "max-h-[46vh] overflow-y-auto p-2",
                if !hint.is_empty() {
                    p { class: "px-3 pt-2 pb-1 text-[13px] text-soft", "{hint}" }
                }
                if found.is_empty() {
                    p { class: "px-3 py-8 text-center text-sm text-soft", "Nichts gefunden." }
                }
                for (index, item) in found.iter().cloned().enumerate() {
                    div { key: "{key_of(&item)}",
                        // Über der ersten Zeile jeder Gruppe steht deren Name.
                        if index == 0 || found[index - 1].group != item.group {
                            p { class: "px-3 pt-3 pb-1 text-[13px] text-soft", "{item.group}" }
                        }
                        div {
                            role: "option",
                            aria_selected: if index == chosen { "true" } else { "false" },
                            class: "flex h-11 items-center gap-3 rounded-xl px-3 text-[15px]",
                            class: if index == chosen { "bg-ink/6" },
                            onmounted: {
                                let (rows, key) = (rows.clone(), key_of(&item));
                                move |event: MountedEvent| drop(rows.borrow_mut().insert(key.clone(), event.data()))
                            },
                            onmouseenter: move |_| active.set(index),
                            onclick: {
                                let action = item.action.clone();
                                move |_| run(action.clone())
                            },
                            if !item.icon.is_empty() {
                                Icon { shape: item.icon, class: "size-[18px]" }
                            }
                            if !item.lead.is_empty() {
                                span { class: "w-[76px] shrink-0 text-sm text-soft tabular-nums", "{item.lead}" }
                            }
                            span { class: "min-w-0 flex-1 truncate", "{item.text}" }
                            span { class: "shrink-0 text-[13px] text-soft tabular-nums", "{item.note}" }
                        }
                    }
                }
            }
        }
    }
}

fn key_of(item: &Item) -> String {
    format!("{}:{}:{}", item.group, item.lead, item.text)
}
