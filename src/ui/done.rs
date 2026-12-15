//! Die linke Spalte: die laufende Uhr, die Ziele des Tages, was gestoppt wurde, und woran es weitergehen kann.

use chrono::{DateTime, Local, NaiveDate};
use dioxus::prelude::*;
use takt_core::calendar::{self, Event};
use takt_core::fields::ticket_role;
use takt_core::goals::{is_closed, is_open, is_reached, sort_tickets};
use takt_core::time::{clock, duration, moment_of, relative_day, short_duration, weekday_short};
use takt_core::track::{Total, Work, totals};
use takt_core::types::{ColumnRole, Goal, Minute, Ticket};
use takt_core::view::{countdown, due_label, stopwatch, tracked, week_number};

use super::parts::{Button, Icon, Priority, Rolling, Variant};
use super::{SHOWN, icons};
use crate::store::{self, CALENDARS, CUT, LOG, NOW, Panel, Pick, Pop, PopSide, SELECTED, STATE, SYNC, Selected, Span, TIME, VIEW};
use crate::system;

pub fn upper(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
}

pub fn Side() -> Element {
    rsx! {
        Clock {}
        CutNotice {}
        Goals {}
        Totals {}
        Launcher {}
    }
}

/// Die laufende Uhr. Steht sie, zeigt die Karte, was heute zusammengekommen ist.
fn Clock() -> Element {
    let now = NOW();
    let (state, log) = (STATE.read(), LOG.read());
    let Some(running) = log.running() else {
        return rsx! {
            Idle {}
        };
    };
    let work = running.work.clone();
    let ticket = state.tickets.iter().find(|ticket| ticket.id == work.ticket);
    let spent = log.spent_on(&work, system::now());
    let estimate = ticket.and_then(|ticket| ticket.estimate).filter(|estimate| *estimate > 0);
    let since = moment_of(running.since);
    let started = if since.date == now.date {
        clock(since.minute)
    } else {
        format!("{}, {}", relative_day(since.date, now.date), clock(since.minute))
    };
    let url = store::ticket_url(&work.ticket);
    let known = ticket.is_some();
    let id = work.ticket.clone();
    rsx! {
        // Als Liste mit Schlüssel, damit die Karte bei jedem Wechsel neu erscheint
        for key in [work.label().to_string()] {
            section {
                key: "{key}",
                aria_label: "Laufende Uhr",
                class: "card-in beam relative overflow-hidden rounded-[26px] bg-linear-to-b from-accent to-accent-deep p-6 text-white max-[1120px]:p-5",
                class: "{super::hue(&work.ticket)}",
                div { class: "dots absolute inset-0 opacity-25 mask-[linear-gradient(215deg,#000,transparent_52%)]", aria_hidden: "true" }
                div { class: "relative",
                    div { class: "flex justify-between text-sm font-medium text-white/85",
                        span { class: "flex items-center gap-2",
                            span { class: "pulse size-2 rounded-full bg-white", aria_hidden: "true" }
                            "Läuft"
                        }
                        span { class: "tabular-nums", "seit {started}" }
                    }
                    Stopwatch { since: running.since }
                    if let Some(estimate) = estimate {
                        div { class: "mt-5 h-1.5 overflow-hidden rounded-full bg-white/25",
                            div {
                                class: "grow-in h-full rounded-full bg-white transition-[width] duration-600 ease-out",
                                style: "width: {(f64::from(spent) / f64::from(estimate) * 100.0).min(100.0):.2}%",
                            }
                        }
                    }
                    h2 { class: "selectable mt-6 line-clamp-3 text-[17px]/[1.35] font-semibold text-balance", "{work.title}" }
                    p { class: "mt-2 flex flex-wrap gap-x-2.5 gap-y-1 text-[13px] text-white/80 tabular-nums",
                        if id.is_empty() {
                            span { "Ohne Ticket" }
                        } else if let Some(url) = url.clone() {
                            button {
                                r#type: "button",
                                aria_label: "{id} in YouTrack öffnen",
                                class: "inline-flex items-center gap-0.5 rounded font-medium text-white hover:underline focus-visible:outline-white",
                                onclick: move |_| system::open(&url),
                                "{id}"
                                Icon { shape: icons::ARROW_UP_RIGHT, class: "size-3.5" }
                            }
                        } else {
                            span { "{id}" }
                        }
                        if let Some(estimate) = estimate {
                            span { "{duration(spent)} von {duration(estimate)} gestoppt" }
                        } else if spent > 0 && !id.is_empty() {
                            span { "insgesamt {duration(spent)} gestoppt" }
                        }
                    }
                    div { class: "mt-6 flex gap-2.5",
                        Button { variant: Variant::OnAccent, class: "h-10 flex-1", onclick: move |_| store::pause(),
                            Icon { shape: icons::PAUSE, class: "size-4 fill-current", stroke: 1.5 }
                            "Pause"
                        }
                        if known {
                            Button {
                                variant: Variant::OnAccentGhost,
                                class: "h-10",
                                onclick: {
                                    let id = id.clone();
                                    move |_| store::complete(&id)
                                },
                                Icon { shape: icons::CHECK, class: "size-4", stroke: 2.6 }
                                "Erledigt"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Stunden und Minuten groß, die Sekunden klein dahinter. Nur dieser Teil zeichnet sich jede Sekunde neu.
#[component]
fn Stopwatch(since: DateTime<Local>) -> Element {
    let (minutes, seconds) = stopwatch((TIME() - since).num_seconds());
    rsx! {
        div { class: "mt-3 flex items-baseline",
            Rolling { text: minutes, class: "text-[76px] leading-none font-light tracking-[-0.05em]" }
            span { class: "ml-1 text-[26px] font-light tracking-[-0.03em] text-white/70 tabular-nums", ":{seconds}" }
        }
    }
}

fn Idle() -> Element {
    let now = NOW();
    let log = LOG.read();
    let (value, unit) = countdown(tracked(&log.blocks(&[now.date], now)));
    let latest = log.latest().map(|entry| entry.work.clone());
    rsx! {
        section { aria_label: "Uhr", class: "card-in rounded-[26px] border border-line bg-card p-6 max-[1120px]:p-5",
            p { class: "text-sm font-medium text-soft", "Heute gestoppt" }
            div { class: "mt-3 flex items-baseline gap-1.5",
                Rolling { text: value, class: "text-[56px] leading-none font-light tracking-[-0.05em]" }
                span { class: "text-lg text-soft", "{unit}" }
            }
            p { class: "mt-5 line-clamp-2 text-[15px] text-pretty",
                if let Some(work) = &latest {
                    "Die Uhr steht. Zuletzt: {work.title}"
                } else {
                    "Die Uhr steht. Such dir aus, woran du arbeitest, und sie läuft mit."
                }
            }
            div { class: "mt-6 flex flex-wrap gap-2.5 *:flex-1",
                if latest.is_some() {
                    Button { variant: Variant::Primary, class: "h-10 flex-1", onclick: move |_| store::resume(),
                        Icon { shape: icons::PLAY, class: "size-4 fill-current", stroke: 1.5 }
                        "Weitermachen"
                    }
                    Button { class: "h-10", onclick: move |_| store::open_panel(Panel::Pick(Pick::Start)), "Etwas anderes" }
                } else {
                    Button { variant: Variant::Primary, class: "h-10 flex-1", onclick: move |_| store::open_panel(Panel::Pick(Pick::Start)),
                        Icon { shape: icons::PLAY, class: "size-4 fill-current", stroke: 1.5 }
                        "Uhr starten"
                    }
                }
            }
        }
    }
}

/// Hinweis, wenn die Uhr anhielt, weil Takt oder der PC aus war
fn CutNotice() -> Element {
    let today = NOW().date;
    let Some(cut) = CUT() else { return rsx! {} };
    let at = moment_of(cut.at);
    let when = if at.date == today {
        format!("um {}", clock(at.minute))
    } else {
        format!("{} um {}", relative_day(at.date, today), clock(at.minute))
    };
    rsx! {
        section { class: "title-in mt-4 rounded-2xl bg-signal-tint p-5",
            p { class: "text-sm text-pretty", "Takt oder der PC war zwischendurch aus. Die Uhr für {cut.work.label()} endet deshalb {when}." }
            div { class: "mt-3 flex flex-wrap gap-1",
                Button { class: "h-8 px-3", onclick: move |_| store::mend_cut(),
                    Icon { shape: icons::ROTATE_CCW, class: "size-4" }
                    "Durchlaufen lassen"
                }
                Button { variant: Variant::Ghost, class: "h-8 px-3", onclick: move |_| store::accept_cut(), "So lassen" }
            }
        }
    }
}

/// Die Ziele des gezeigten Tages: was Takt vorgeschlagen und was man sich selbst vorgenommen hat. Die Woche zeigt die
/// von heute. Ändern lassen sich nur die von heute, an vergangenen Tagen steht, was aus ihnen wurde.
fn Goals() -> Element {
    let today = NOW().date;
    let dates = SHOWN().dates;
    let week = VIEW().span == Span::Week;
    let state = STATE.read();
    let shown = if week { dates.contains(&today).then_some(today) } else { dates.first().copied() };
    // Ein vergangener Tag ohne Ziele zeigt nichts. Heute steht dann da, wie man zu welchen kommt.
    let Some(date) = shown.filter(|date| *date == today || !state.goals_of(*date).is_empty()) else { return rsx! {} };
    let goals = state.goals_of(date).to_vec();
    let reached = goals.iter().filter(|goal| is_reached(goal, &state)).count();
    rsx! {
        section { aria_label: "Ziele", class: "mt-10",
            div { class: HEAD,
                h2 { class: "text-sm font-semibold", "Ziele {relative_day(date, today)}" }
                if !goals.is_empty() {
                    // Mit Schlüssel, damit der Zähler bei jedem erreichten Ziel kurz aufhüpft
                    for count in [reached] {
                        span { key: "{count}", class: if count > 0 { "bump" }, class: "text-[13px] text-soft tabular-nums", "{count} von {goals.len()} erreicht" }
                    }
                }
            }
            if goals.is_empty() {
                p { class: "px-2 text-[13px] text-pretty text-soft",
                    "Für heute steht noch kein Ziel. Öffne ein Ticket und wähle „Ziel für heute“, oder lass dir welche vorschlagen."
                }
                Button { class: "mt-3 ml-2 h-8 px-3", onclick: move |_| store::propose_goals(), "Ziele vorschlagen" }
            }
            ul { class: "space-y-1",
                for goal in goals {
                    GoalRow { key: "{goal.id}", goal, date }
                }
            }
        }
    }
}

/// Ein Ziel in der Liste. Heute und noch offen ist es eine Zeile wie in den Listen des Boards, mit dem Knopf für die
/// Uhr und einem zum Abhaken. Sonst steht da, was aus ihm wurde.
#[component]
fn GoalRow(goal: Goal, date: NaiveDate) -> Element {
    let today = NOW().date;
    let state = STATE.read();
    let ticket = state.tickets.iter().find(|ticket| ticket.id == goal.id);
    let reached = is_reached(&goal, &state);
    if let Some(ticket) = ticket.filter(|_| date == today && !reached) {
        let running = LOG.read().running().is_some_and(|running| running.work.same(&Work::new(&ticket.id, &ticket.title)));
        return rsx! {
            OpenRow { ticket: ticket.clone(), running, goal: true }
        };
    }
    let id = goal.id.clone();
    // Was nicht mehr auf dem Board steht, trägt den Titel von damals.
    let title = ticket.map_or(&goal.title, |ticket| &ticket.title).clone();
    let known = ticket.is_some();
    let key = format!("goal:{id}");
    let open = known && SELECTED.read().as_ref().is_some_and(|selected| selected.key == key);
    let selected = Selected { key, what: Pop::Ticket(id.clone()), side: PopSide::Right };
    let outcome = match () {
        () if reached => "erreicht",
        () if date < today => "offen geblieben",
        () => "nicht mehr auf dem Board",
    };
    rsx! {
        li { class: "rise group relative", class: "{super::hue(&id)}",
            button {
                r#type: "button",
                // Was nicht mehr auf dem Board steht, hat kein Ticketfenster.
                disabled: !known,
                class: "grid w-full grid-cols-[48px_minmax(0,1fr)_auto] gap-x-2.5 rounded-[14px] px-2 py-2.5 text-left transition-colors",
                class: if open { "bg-ink/7" } else { "enabled:hover:bg-ink/5" },
                style: if open { "anchor-name: --pop" },
                onclick: move |event| {
                    event.stop_propagation();
                    store::toggle_pop(selected.clone());
                },
                if reached {
                    span { class: "{START} ticked row-span-2 self-center border-accent bg-tint text-accent-ink",
                        Icon { shape: icons::CHECK, class: "size-3.5", stroke: 2.8 }
                    }
                } else {
                    span { class: "{START} row-span-2 self-center border-dashed border-ink/25" }
                }
                span { class: "col-span-2 truncate text-sm leading-5 font-medium text-soft", "{title}" }
                span { class: "mt-1 flex min-w-0 items-center gap-2.5 text-[13px] leading-5 whitespace-nowrap text-soft",
                    super::parts::TicketId { id: id.clone() }
                    span { class: "truncate", "{outcome}" }
                }
            }
            // Heute noch offen und trotzdem hier: Das Ticket ist vom Board verschwunden. Das Ziel lässt sich nur noch streichen.
            if date == today && !reached {
                button {
                    r#type: "button",
                    aria_label: "{id} ist kein Ziel mehr",
                    title: "Kein Ziel mehr",
                    class: "absolute right-2 bottom-2 grid size-6 scale-60 place-items-center rounded-full border-[1.5px] border-ink/30 bg-card opacity-0 springy group-hover:scale-100 group-hover:opacity-100 hover:border-accent hover:bg-accent hover:text-white focus-visible:scale-100 focus-visible:opacity-100 active:scale-90",
                    onclick: {
                        let id = id.clone();
                        move |_| store::remove_goal(&id)
                    },
                    Icon { shape: icons::X, class: "size-3.5", stroke: 2.8 }
                }
            }
        }
    }
}

/// Was an den gezeigten Tagen gestoppt wurde, je Ticket zusammengezählt
fn Totals() -> Element {
    let now = NOW();
    let dates = SHOWN().dates;
    let week = VIEW().span == Span::Week;
    let log = LOG.read();
    let blocks = log.blocks(&dates, now);
    let mut works = totals(&blocks);
    if week {
        // Die Woche liest sich wie ein Stundenzettel: das meiste zuerst.
        works.sort_by_key(|total| std::cmp::Reverse(total.minutes));
    }
    let sum: Minute = works.iter().map(|total| total.minutes).sum();
    let days_of = |work: &Work| {
        let mut days: Vec<_> = blocks.iter().filter(|block| block.work.same(work)).map(|block| block.date).collect();
        days.dedup();
        days.into_iter().map(weekday_short).collect::<Vec<_>>().join(", ")
    };
    let heading = match dates.first() {
        Some(_) if week && dates.contains(&now.date) => "Diese Woche".to_string(),
        Some(first) if week => format!("Kalenderwoche {}", week_number(*first)),
        Some(first) => upper(&relative_day(*first, now.date)),
        None => String::new(),
    };
    if dates.first().is_some_and(|first| *first > now.date) {
        let events = dates.iter().flat_map(|date| calendar::on(&CALENDARS.read(), *date)).collect();
        return rsx! {
            Upcoming { heading, events, week }
        };
    }
    rsx! {
        section { class: "mt-10",
            div { class: HEAD,
                h2 { class: "text-sm font-semibold", "{heading}" }
                span { class: "text-[13px] text-soft tabular-nums", "{duration(sum)}" }
            }
            if works.is_empty() {
                p { class: "px-2 text-[13px] text-pretty text-soft",
                    "Noch nichts gestoppt. Starte die Uhr bei einem Ticket, oder zieh im Kalender über eine freie Zeit, um etwas nachzutragen."
                }
            }
            ul { class: "space-y-1",
                for total in works {
                    TotalRow { key: "{total.work.ticket}:{total.work.title}", days: if week { days_of(&total.work) } else { String::new() }, total, week }
                }
            }
        }
    }
}

/// An Tagen, die noch kommen, ist nichts gestoppt. Dort steht, welche Termine anstehen.
#[component]
fn Upcoming(heading: String, events: Vec<Event>, week: bool) -> Element {
    rsx! {
        section { class: "mt-10", aria_label: "Termine",
            div { class: HEAD,
                h2 { class: "text-sm font-semibold", "{heading}" }
                span { class: "text-[13px] text-soft tabular-nums", if events.len() == 1 { "1 Termin" } else { "{events.len()} Termine" } }
            }
            if events.is_empty() {
                p { class: "px-2 text-[13px] text-pretty text-soft", "In deinen Kalendern steht dafür nichts." }
            }
            ul { class: "space-y-1",
                for event in events {
                    li { key: "{event.date}{event.start}{event.end}{event.title}", class: "rise grid grid-cols-[48px_minmax(0,1fr)] gap-x-2.5 px-2 py-2.5",
                        span { class: "text-sm leading-5 font-medium tabular-nums", if week { "{weekday_short(event.date)}" } else { "{clock(event.start)}" } }
                        span { class: "truncate text-sm leading-5 font-medium", "{event.title}" }
                        span { class: "col-start-2 mt-1 text-[13px] leading-5 text-soft tabular-nums",
                            if week { "{clock(event.start)}–{clock(event.end)}" } else { "{duration(event.span().len())}" }
                        }
                    }
                }
            }
        }
    }
}

fn start_or_pause(work: &Work, running: bool) {
    if running { store::pause() } else { store::start(work.clone()) }
}

#[component]
fn TotalRow(
    total: Total,
    week: bool,
    /// In der Wochenansicht: an welchen Tagen daran gearbeitet wurde
    days: String,
) -> Element {
    let work = total.work.clone();
    let known = STATE.read().tickets.iter().any(|ticket| ticket.id == work.ticket);
    let key = format!("total:{}", work.ticket);
    let open = known && SELECTED.read().as_ref().is_some_and(|selected| selected.key == key);
    let selected = Selected { key, what: Pop::Ticket(work.ticket.clone()), side: PopSide::Right };
    // Am Tag steht vorn, wann es losging, in der Woche, wie viel es war.
    let lead = if week { short_duration(total.minutes) } else { clock(total.start) };
    let running = total.running;
    rsx! {
        li { class: "rise group relative",
            button {
                r#type: "button",
                // Was nicht mehr auf dem Board steht, hat kein Ticketfenster.
                disabled: !known,
                class: "{super::hue(&work.ticket)}",
                class: "grid w-full gap-x-2.5 rounded-[14px] px-2 py-2.5 text-left transition-colors",
                class: if week { "grid-cols-[56px_minmax(0,1fr)_auto]" } else { "grid-cols-[48px_minmax(0,1fr)_auto]" },
                class: if open { "bg-ink/7" } else { "enabled:hover:bg-ink/5" },
                style: if open { "anchor-name: --pop" },
                onclick: move |event| {
                    event.stop_propagation();
                    store::toggle_pop(selected.clone());
                },
                span { class: "text-sm leading-5 font-medium tabular-nums", "{lead}" }
                span { class: "col-span-2 truncate text-sm leading-5 font-medium", "{work.title}" }
                span { class: "col-start-2 mt-1 flex min-w-0 items-center gap-2.5 text-[13px] leading-5 whitespace-nowrap text-soft",
                    if work.ticket.is_empty() {
                        "Ohne Ticket"
                    } else {
                        super::parts::TicketId { id: work.ticket.clone() }
                    }
                    if running {
                        span { class: "font-medium text-accent-ink", "läuft" }
                    }
                    if week {
                        span { class: "truncate", "{days}" }
                    } else if total.pieces > 1 && !running {
                        span { class: "truncate", "{total.pieces} Stücke" }
                    }
                }
                if !week {
                    span { class: "mt-1 text-[13px] leading-5 text-soft tabular-nums transition-opacity group-hover:opacity-0", "{duration(total.minutes)}" }
                }
            }
            button {
                r#type: "button",
                aria_label: if running { "Uhr anhalten" } else { "Weitermachen mit {work.label()}" },
                class: "absolute right-2 bottom-2 grid size-6 scale-60 place-items-center rounded-full border-[1.5px] border-ink/30 bg-card opacity-0 springy group-hover:scale-100 group-hover:opacity-100 hover:border-accent hover:bg-accent hover:text-white focus-visible:scale-100 focus-visible:opacity-100 active:scale-90",
                onclick: {
                    let work = work.clone();
                    move |_| start_or_pause(&work, running)
                },
                Icon { shape: if running { icons::PAUSE } else { icons::PLAY }, class: "size-3 fill-current", stroke: 1.5 }
            }
        }
    }
}

const HEAD: &str = "flex items-baseline justify-between px-2 pb-3";
/// Der runde Knopf vor einer Zeile, der die Uhr startet
const START: &str = "grid size-8 shrink-0 place-items-center rounded-full border springy group-hover:scale-106 active:scale-90";

/// Womit es weitergehen kann: die offenen Tickets des Boards und Arbeit ohne Ticket
fn Launcher() -> Element {
    let (state, log) = (STATE.read(), LOG.read());
    let today = NOW.peek().date;
    let open = state.tickets.iter().filter(|ticket| is_open(ticket, &state.settings, &state.adjust));
    // Wichtiges und Fälliges zuerst, zusammengefasst nach Spalte
    let mut groups: Vec<(String, Vec<Ticket>)> = Vec::new();
    for ticket in sort_tickets(open, &state, &store::clock_of(&log), today) {
        let column = ticket.column.clone().unwrap_or_else(|| "Ohne Spalte".to_string());
        match groups.iter_mut().find(|(name, _)| *name == column) {
            Some((_, tickets)) => tickets.push(ticket.clone()),
            None => groups.push((column, vec![ticket.clone()])),
        }
    }
    // Erst die Spalten, an denen gerade gearbeitet wird, dann die übrigen wie auf dem Board
    let columns = SYNC.read().columns.clone();
    groups.sort_by_key(|(name, tickets)| {
        let first = tickets.first().is_some_and(|ticket| ticket_role(ticket, &state.settings) == ColumnRole::First);
        (!first, columns.iter().position(|column| column.name == *name).unwrap_or(usize::MAX))
    });
    let running = log.running().map(|running| running.work.clone());
    // Was zuletzt ohne Ticket lief, lässt sich mit einem Griff wieder starten.
    let mut recent: Vec<String> = Vec::new();
    for entry in log.entries().iter().rev().filter(|entry| entry.work.ticket.is_empty()) {
        if !recent.contains(&entry.work.title) && recent.len() < 4 {
            recent.push(entry.work.title.clone());
        }
    }
    let on_board = |id: &&String| state.tickets.iter().any(|ticket| ticket.id == **id && !is_closed(ticket, &state.settings));
    let runs = |work: &Work| running.as_ref().is_some_and(|running| running.same(work));
    // Was heute noch kein Ziel ist, lässt sich aus der Liste heraus dazu machen.
    let is_goal = |ticket: &Ticket| state.goals_of(today).iter().any(|goal| goal.id == ticket.id);
    rsx! {
        for (column, tickets) in groups {
            section { key: "{column}", class: "mt-10",
                div { class: HEAD,
                    h2 { class: "text-sm font-semibold", "{column}" }
                    span { class: "text-[13px] text-soft tabular-nums", "{tickets.len()}" }
                }
                ul { class: "space-y-1",
                    for ticket in tickets {
                        OpenRow { key: "{ticket.id}", running: runs(&Work::new(&ticket.id, &ticket.title)), addable: !is_goal(&ticket), ticket }
                    }
                }
            }
        }

        section { class: "mt-10",
            div { class: HEAD,
                h2 { class: "text-sm font-semibold", "Ohne Ticket" }
            }
            ul { class: "space-y-1",
                for title in recent {
                    li { key: "{title}", class: "rise",
                        button {
                            r#type: "button",
                            class: "group flex h-12 w-full items-center gap-[18px] rounded-[14px] px-2 text-left text-sm font-medium transition-colors hover:bg-ink/5",
                            onclick: {
                                let work = Work::new("", &title);
                                let running = runs(&work);
                                move |_| start_or_pause(&work, running)
                            },
                            if runs(&Work::new("", &title)) {
                                span { class: "{START} border-accent bg-accent text-white",
                                    Icon { shape: icons::PAUSE, class: "size-3.5 fill-current", stroke: 1.5 }
                                }
                            } else {
                                span { class: "{START} border-line bg-card text-soft group-hover:border-accent group-hover:bg-accent group-hover:text-white",
                                    Icon { shape: icons::PLAY, class: "size-3.5 fill-current", stroke: 1.5 }
                                }
                            }
                            span { class: "min-w-0 flex-1 truncate", "{title}" }
                        }
                    }
                }
                li {
                    button {
                        r#type: "button",
                        class: "group flex h-12 w-full items-center gap-[18px] rounded-[14px] px-2 text-left text-sm font-medium text-soft transition-colors hover:bg-ink/5 hover:text-ink",
                        onclick: move |_| store::open_panel(Panel::Pick(Pick::Start)),
                        span { class: "{START} border-dashed border-ink/25",
                            Icon { shape: icons::PLUS, class: "size-4" }
                        }
                        "Etwas anderes"
                    }
                }
            }
        }

        Folded { title: "Von dir abgehakt", ids: state.adjust.done.keys().filter(on_board).cloned().collect::<Vec<_>>() }
    }
}

/// Ein offenes Ticket mit dem Knopf für die Uhr davor. Beim Überfahren erscheint rechts ein kleiner Knopf: unter den
/// Zielen hakt er das Ticket ab, in den Listen des Boards macht er es zum Ziel für heute.
#[component]
fn OpenRow(
    ticket: Ticket,
    running: bool,
    /// Die Zeile steht unter den Zielen.
    #[props(default)]
    goal: bool,
    /// Das Ticket ist heute noch kein Ziel und kann eines werden.
    #[props(default)]
    addable: bool,
) -> Element {
    let today = NOW().date;
    let work = Work::new(&ticket.id, &ticket.title);
    let spent = LOG.read().spent_on(&work, system::now());
    let due = ticket.due.map(|due| due_label(due, today));
    let key = format!("{}:{}", if goal { "goal" } else { "open" }, ticket.id);
    let open = SELECTED.read().as_ref().is_some_and(|selected| selected.key == key);
    let selected = Selected { key, what: Pop::Ticket(ticket.id.clone()), side: PopSide::Right };
    let id = ticket.id.clone();
    rsx! {
        li { class: "rise group relative", class: "{super::hue(&ticket.id)}",
            button {
                r#type: "button",
                class: "grid w-full grid-cols-[48px_minmax(0,1fr)_auto] gap-x-2.5 rounded-[14px] px-2 py-2.5 text-left transition-colors",
                class: if open { "bg-ink/7" } else { "hover:bg-ink/5" },
                style: if open { "anchor-name: --pop" },
                onclick: move |event| {
                    event.stop_propagation();
                    store::toggle_pop(selected.clone());
                },
                // Hier liegt der Knopf, der die Uhr startet.
                span { class: "row-span-2" }
                span { class: "col-span-2 truncate text-sm leading-5 font-medium", "{ticket.title}" }
                span { class: "mt-1 flex min-w-0 items-center gap-2.5 text-[13px] leading-5 whitespace-nowrap text-soft",
                    super::parts::TicketId { id: ticket.id.clone() }
                    Priority { value: ticket.priority.clone() }
                    if running {
                        span { class: "font-medium text-accent-ink", "läuft" }
                    } else if let Some((text, urgent)) = due {
                        span { class: "truncate", class: if urgent { "font-medium text-signal-ink" }, "{text}" }
                    }
                }
                if spent > 0 {
                    span {
                        class: "mt-1 text-[13px] leading-5 text-soft tabular-nums",
                        // Macht dem kleinen Knopf Platz, der beim Überfahren an dieser Stelle erscheint.
                        class: if goal || addable { "transition-opacity group-hover:opacity-0 group-has-[:focus-visible]:opacity-0" },
                        title: "Bisher gestoppt",
                        "{duration(spent)}"
                    }
                }
            }
            button {
                r#type: "button",
                aria_label: if running { "Uhr anhalten" } else { "Uhr für {ticket.id} starten" },
                class: "absolute top-1/2 left-2 -translate-y-1/2 {START}",
                class: if running { "border-accent bg-accent text-white" } else { "border-line bg-card text-soft hover:border-accent hover:bg-accent hover:text-white" },
                onclick: move |_| start_or_pause(&work, running),
                Icon { shape: if running { icons::PAUSE } else { icons::PLAY }, class: "size-3.5 fill-current", stroke: 1.5 }
            }
            if goal || addable {
                button {
                    r#type: "button",
                    aria_label: if goal { "{id} erledigt" } else { "{id} als Ziel für heute" },
                    title: if goal { "Erledigt" } else { "Ziel für heute" },
                    class: "absolute right-2 bottom-2 grid size-6 scale-60 place-items-center rounded-full border-[1.5px] border-ink/30 bg-card opacity-0 springy group-hover:scale-100 group-hover:opacity-100 group-has-[:focus-visible]:scale-100 group-has-[:focus-visible]:opacity-100 hover:border-accent hover:bg-accent hover:text-white focus-visible:scale-100 focus-visible:opacity-100 active:scale-90",
                    onclick: move |_| if goal { store::complete(&id) } else { store::add_goal(&id) },
                    Icon { shape: if goal { icons::CHECK } else { icons::PLUS }, class: "size-3.5", stroke: 2.8 }
                }
            }
        }
    }
}

/// Zugeklappte Liste der Tickets, die man selbst abgehakt hat. Der Knopf daneben öffnet eines wieder.
#[component]
fn Folded(title: &'static str, ids: Vec<String>) -> Element {
    let state = STATE.read();
    if ids.is_empty() {
        return rsx! {};
    }
    let title_of = |id: &str| state.tickets.iter().find(|ticket| ticket.id == id).map(|ticket| ticket.title.clone()).unwrap_or_default();
    rsx! {
        details { class: "group/fold mt-6",
            summary { class: "flex list-none items-center gap-1 rounded-lg px-2 py-1.5 text-sm font-medium text-soft hover:text-ink",
                Icon { shape: icons::CHEVRON_RIGHT, class: "size-4 transition-transform group-open/fold:rotate-90" }
                "{title}"
                span { class: "ml-auto text-[13px] tabular-nums", "{ids.len()}" }
            }
            ul { class: "space-y-1",
                for id in ids {
                    li { key: "{id}", class: "flex items-center gap-2 rounded-xl py-1 pr-1 pl-7 text-sm text-soft",
                        span { class: "min-w-0 flex-1 truncate", "{id} {title_of(&id)}" }
                        button {
                            r#type: "button",
                            aria_label: "{id} wieder öffnen",
                            title: "Wieder öffnen",
                            class: "grid size-8 place-items-center rounded-lg hover:bg-ink/7 hover:text-ink",
                            onclick: {
                                let id = id.clone();
                                move |_| store::reopen(&id)
                            },
                            Icon { shape: icons::UNDO, class: "size-4" }
                        }
                    }
                }
            }
        }
    }
}
