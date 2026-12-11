//! Die Oberfläche: Startseite oder Planer, darüber Ticketfenster, Dialoge und Meldungen.

mod calendar;
mod done;
mod head;
mod icons;
mod onboarding;
mod parts;
mod popover;
mod record;
mod search;
mod settings;
pub mod setup;
mod side;

use std::cell::Cell;

use chrono::NaiveDate;
use dioxus::prelude::*;
use parts::{Button, Icon, IconButton, Mark, Segmented, Variant};
use takt_core::planner::is_workday;
use takt_core::time::{add_days, monday_of};
use takt_core::types::HUES;
use takt_core::view::{ago_label, start_index, week_dates};
use takt_core::youtrack::{Board, ProblemKind};

use crate::store::{self, Face, LOG, Mode, NOW, PANEL, PLAN, Panel, SELECTED, STATE, SYNC, Span, TOAST, Tab, VIEW};
use crate::system;
use crate::window::Controls;

/// Wohin die Ansicht springt: ein bestimmter Tag oder, ohne Tag, zurück auf heute
type Cursor = Option<NaiveDate>;

/// Welche Tage zu sehen sind und wohin es von dort geht
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub dates: Vec<NaiveDate>,
    /// Zeigt die Ansicht das, wohin „Heute“ führt?
    pub is_start: bool,
    pub back: Option<Cursor>,
    pub forward: Option<Cursor>,
}

pub static SHOWN: GlobalMemo<Shown> = Memo::global(|| {
    let (view, now) = (VIEW(), NOW());
    let state = STATE.read();
    let week = view.span == Span::Week;
    if view.face == Face::Plan {
        // Der Plan reicht von heute drei Wochen voraus: ein Tag oder fünf Arbeitstage davon.
        let plan = PLAN.read();
        let first = start_index(&plan, now, &state.settings);
        let index = view.cursor.and_then(|date| plan.days.iter().position(|day| day.date == date)).unwrap_or(first);
        let step = if week { 5 } else { 1 };
        let cursor_at = |target: usize| (target != first).then(|| plan.days[target].date);
        return Shown {
            dates: plan.days.iter().skip(index).take(step).map(|day| day.date).collect(),
            is_start: index == first,
            back: (index > 0).then(|| if index < step { None } else { cursor_at(index - step) }),
            forward: (index + step < plan.days.len()).then(|| cursor_at(index + step)),
        };
    }

    // Gemachtes reicht beliebig weit zurück, aber nie in die Zukunft.
    let log = LOG.read();
    let today = now.date;
    let date = view.done_cursor.unwrap_or(today).min(today);
    if week {
        let this_week = monday_of(date) == monday_of(today);
        let next = add_days(date, 7);
        return Shown {
            dates: week_dates(date, &state.settings, &log),
            is_start: this_week,
            back: Some(Some(add_days(date, -7))),
            forward: (!this_week).then(|| (monday_of(next) != monday_of(today)).then_some(next)),
        };
    }
    let counts = |day: &NaiveDate| is_workday(*day, &state.settings) || log.has_entries(*day);
    let before = (1..=31).map(|days| add_days(date, -days)).find(counts).or_else(|| log.day_before(date));
    let after = (1..).map(|days| add_days(date, days)).take_while(|day| *day <= today).find(|day| *day == today || counts(day));
    Shown { dates: vec![date], is_start: date == today, back: before.map(Some), forward: after.map(|day| (day != today).then_some(day)) }
});

/// Blättert in der Seite, die gerade offen ist.
pub fn go(to: Cursor) {
    store::close_pop();
    let mut view = VIEW.write();
    match view.face {
        Face::Plan => view.cursor = to,
        Face::Done => view.done_cursor = to,
    }
}

/// Öffnet einen Tag in der Tagesansicht.
pub fn show_day(date: NaiveDate) {
    let today = NOW.peek().date;
    VIEW.write().span = Span::Day;
    go((date != today).then_some(date));
}

fn set_span(span: Span) {
    store::close_pop();
    VIEW.write().span = span;
}

thread_local! {
    /// Der nächste Klick gehört noch zum Loslassen nach dem Ziehen und soll nichts schließen.
    static STRAY_CLICK: Cell<bool> = const { Cell::new(false) };
}

/// Nach dem Loslassen eines Blocks meldet der Browser noch einen Klick. Der wird verschluckt.
pub fn swallow_click() {
    STRAY_CLICK.set(true);
    spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        STRAY_CLICK.set(false);
    });
}

/// War der Klick nur das Ende eines Griffs? Dann ist er damit verbraucht.
pub fn take_stray_click() -> bool {
    STRAY_CLICK.replace(false)
}

/// Felder in einem Ticketfenster behalten ihre Tasten für sich, bis auf Escape.
pub fn typing(event: KeyboardEvent) {
    if event.key() != Key::Escape {
        event.stop_propagation();
    }
}

fn keys(event: KeyboardEvent) {
    let (key, held) = (event.key(), event.modifiers());
    let letter = match &key {
        Key::Character(text) => text.to_lowercase(),
        _ => String::new(),
    };
    if key == Key::Escape {
        // Erst das, was gerade in der Hand liegt, dann das kleinste offene Fenster
        if calendar::cancel() || record::cancel() {
        } else if SELECTED.peek().is_some() {
            store::close_pop();
        } else {
            store::close_panel();
        }
        return;
    }
    if SYNC.peek().mode == Mode::New {
        return;
    }
    if held.ctrl() && letter == "k" {
        event.prevent_default();
        return if PANEL.peek().is_some() { store::close_panel() } else { store::open_panel(Panel::Search) };
    }
    if PANEL.peek().is_some() {
        return;
    }
    if held.ctrl() {
        match letter.as_str() {
            "z" => store::undo(),
            "r" => store::scan(),
            "," => store::open_panel(Panel::Settings(Tab::Time)),
            _ => return,
        }
        return event.prevent_default();
    }
    if key == Key::F5 {
        return store::scan();
    }
    if held.alt() || held.meta() || SELECTED.peek().is_some() {
        return;
    }
    let shown = SHOWN.peek().clone();
    match (letter.as_str(), &key) {
        ("t", _) => go(None),
        ("d", _) => set_span(Span::Day),
        ("w", _) => set_span(Span::Week),
        ("p", _) => store::toggle_clock(),
        (_, Key::ArrowLeft) => shown.back.into_iter().for_each(go),
        (_, Key::ArrowRight) => shown.forward.into_iter().for_each(go),
        _ => return,
    }
    event.prevent_default();
}

pub fn App() -> Element {
    // Jede Änderung landet sofort auf der Platte.
    use_effect(|| store::save(&store::snapshot()));
    let mode = use_memo(|| SYNC.read().mode);
    let panel = PANEL();
    let clicked = move |_| {
        if !take_stray_click() {
            store::close_pop();
        }
    };
    rsx! {
        div { class: "h-full", onkeydown: keys, onclick: clicked,
            if mode() == Mode::New {
                onboarding::Onboarding {}
            } else {
                Planner { inert: panel.is_some() }
                popover::Popover {}
                if let Some(Panel::Settings(tab)) = panel {
                    settings::SettingsDialog { tab }
                }
                if let Some(panel @ (Panel::Search | Panel::Pick(_))) = panel {
                    search::SearchDialog { panel }
                }
            }
            Toaster {}
            Controls { on_accent: mode() == Mode::New }
        }
    }
}

#[component]
fn Planner(inert: bool) -> Element {
    let view = VIEW();
    let shown = SHOWN();
    let running = use_memo(|| LOG.read().running().is_some());
    let switch_face = move |face| {
        store::close_pop();
        VIEW.write().face = face;
    };
    rsx! {
        div { class: "flex h-full", inert: if inert { "true" },
            aside { class: "flex w-[352px] shrink-0 flex-col bg-side max-[1120px]:w-[300px]",
                div { class: "drag flex h-13 shrink-0 items-center gap-2.5 pr-4 pl-6",
                    Mark { class: "size-[22px] shrink-0" }
                    if system::test_folder().is_some() {
                        // Ein Lauf mit eigenem Ordner und gestellter Uhr soll niemand für die echte App halten.
                        span { class: "text-[15px] font-semibold tracking-[-0.01em] text-signal-ink max-[1120px]:hidden", "Testlauf" }
                    } else {
                        span { class: "text-[15px] font-semibold tracking-[-0.01em] max-[1120px]:hidden", "Takt" }
                    }
                    span { class: "flex-1" }
                    Segmented {
                        label: "Seite",
                        options: vec![(Face::Done, "Gemacht"), (Face::Plan, "Geplant")],
                        value: view.face,
                        live: running().then_some(Face::Done),
                        onchange: switch_face,
                    }
                }
                div { class: "min-h-0 flex-1 overflow-y-auto px-4 pb-6",
                    if view.face == Face::Plan {
                        side::Side {}
                    } else {
                        done::Side {}
                    }
                }
            }
            main { class: "flex min-w-0 flex-1 flex-col",
                header { class: "drag beside-controls flex h-13 shrink-0 items-center gap-1 pl-8",
                    Segmented { label: "Ansicht", options: vec![(Span::Day, "Tag"), (Span::Week, "Woche")], value: view.span, onchange: set_span }
                    div { class: "ml-2 flex items-center",
                        IconButton { icon: icons::CHEVRON_LEFT, label: "Zurück", keys: "←", disabled: shown.back.is_none(), onclick: move |_| shown.back.into_iter().for_each(go) }
                        Button { variant: Variant::Ghost, class: if shown.is_start { "px-2.5 text-soft" } else { "px-2.5" }, onclick: move |_| go(None), "Heute" }
                        IconButton { icon: icons::CHEVRON_RIGHT, label: "Weiter", keys: "→", disabled: shown.forward.is_none(), onclick: move |_| shown.forward.into_iter().for_each(go) }
                    }
                    span { class: "flex-1" }
                    UpdateHint {}
                    SyncStatus {}
                    IconButton { icon: icons::SEARCH, label: "Suchen", keys: "Strg K", onclick: move |_| store::open_panel(Panel::Search) }
                    IconButton { icon: icons::SETTINGS, label: "Einstellungen", keys: "Strg ,", onclick: move |_| store::open_panel(Panel::Settings(Tab::Time)) }
                }
                Banner {}
                if view.face == Face::Plan {
                    head::PlanHead { dates: shown.dates.clone() }
                    calendar::Timeline { dates: shown.dates.clone(), week: view.span == Span::Week }
                } else {
                    head::DoneHead { dates: shown.dates.clone() }
                    record::Record { dates: shown.dates.clone(), week: view.span == Span::Week }
                }
            }
        }
    }
}

/// Gibt es eine neuere Fassung, steht das oben in der Leiste. Ein Klick führt zu den Einzelheiten.
fn UpdateHint() -> Element {
    let update = store::UPDATE.read();
    let Some(release) = update.release() else { return rsx! {} };
    rsx! {
        Button {
            variant: Variant::Ghost,
            class: "bg-tint px-3 text-accent-ink hover:bg-tint-hover",
            label: "Update auf Version {release.version} ansehen",
            onclick: move |_| store::open_panel(Panel::Settings(Tab::Update)),
            Icon { shape: icons::DOWNLOAD, class: "size-4" }
            span { class: "max-[1120px]:hidden", "Update" }
            " {release.version}"
        }
    }
}

fn SyncStatus() -> Element {
    let sync = SYNC.read();
    NOW(); // jede Minute neu, damit „vor 3 min“ stimmt
    if sync.mode == Mode::Demo {
        return rsx! {
            Button { variant: Variant::Ghost, class: "text-accent-ink", onclick: move |_| store::leave(),
                span { class: "max-[1120px]:hidden", "Beispieldaten." }
                " Jetzt verbinden"
            }
        };
    }
    if sync.busy {
        return rsx! {
            Icon { shape: icons::LOADER, class: "size-4 shrink-0 animate-spin text-soft" }
            span { class: "truncate px-1 text-[13px] text-soft tabular-nums", role: "status", "Board wird gelesen" }
        };
    }
    let ago = sync.last_scan.map(|last| ago_label((system::now() - last).num_minutes()));
    rsx! {
        if let Some(ago) = ago {
            span { class: "truncate px-1 text-[13px] text-soft tabular-nums", "{ago}" }
        }
        IconButton { icon: icons::REFRESH, label: "Jetzt aktualisieren", keys: "Strg R", onclick: move |_| store::scan() }
    }
}

pub fn show_board() {
    if let Ok(board) = Board::parse(&STATE.peek().settings.board_url) {
        system::open(&board.address());
    }
}

/// Nur sichtbar, wenn das Lesen nicht geklappt hat: was los ist und was hilft
fn Banner() -> Element {
    let sync = SYNC.read();
    let empty = sync.mode == Mode::Live && sync.last_scan.is_some() && STATE.read().tickets.is_empty();
    let (text, detail, key) = match &sync.problem {
        Some(problem) if problem.kind == ProblemKind::Offline => {
            ("YouTrack ist gerade nicht erreichbar. Du siehst den letzten Stand.".to_string(), problem.detail.clone(), false)
        }
        Some(problem) => (problem.detail.clone(), String::new(), problem.kind == ProblemKind::Key),
        None if empty => ("Auf dem Board wurden keine Karten gefunden.".to_string(), String::new(), false),
        None => return rsx! {},
    };
    let busy = sync.busy;
    rsx! {
        div { role: "alert", class: "mx-6 mt-2 ml-8 flex items-center gap-2 rounded-2xl bg-signal-tint py-2 pr-2 pl-4 text-sm",
            Icon { shape: icons::TRIANGLE_ALERT, class: "mr-1 size-[18px] shrink-0 text-signal-ink" }
            span { class: "min-w-0 flex-1 text-pretty", title: "{detail}", "{text}" }
            if key {
                Button { class: "h-8", disabled: busy, onclick: move |_| store::open_panel(Panel::Settings(Tab::Youtrack)), "Schlüssel eintragen" }
            } else if empty {
                Button { class: "h-8", onclick: move |_| show_board(), "Board ansehen" }
            }
            Button { class: "h-8", disabled: busy, onclick: move |_| store::scan(), "Erneut versuchen" }
        }
    }
}

/// Kurze Meldung unten rechts, auf Wunsch mit „Rückgängig“
fn Toaster() -> Element {
    let toast = TOAST();
    rsx! {
        div { class: "pointer-events-none fixed right-6 bottom-6 z-[90]", aria_live: "polite",
            for toast in toast {
                div {
                    key: "{toast.id}",
                    class: "toast pointer-events-auto flex min-h-[52px] w-[356px] items-center gap-1.5 rounded-[14px] bg-ink p-4 text-sm text-bg shadow-[0_4px_12px_rgb(0_0_0/0.1)]",
                    class: if toast.leaving { "leaving" },
                    span { class: "min-w-0 flex-1 font-medium text-pretty", "{toast.text}" }
                    if toast.undo {
                        button { r#type: "button", class: "h-6 shrink-0 rounded px-2 font-medium underline", onclick: move |_| store::undo(), "Rückgängig" }
                    }
                }
            }
        }
    }
}

/// Die Farben für Projekte, in der Reihenfolge von „Farbe je Projekt“ in assets/tailwind.css
pub const HUE_NAMES: [&str; HUES as usize] = ["Blau", "Grün", "Bernstein", "Pink", "Violett", "Türkis"];

pub fn hue_class(hue: u8) -> &'static str {
    ["hue-0", "hue-1", "hue-2", "hue-3", "hue-4", "hue-5"][usize::from(hue % HUES)]
}

/// Gibt einem Bereich die Farbe des Projekts, zu dem das Ticket gehört. Die Klasse stellt dort nur die
/// Farbwerte um: Was „accent“ oder „tint“ benutzt, folgt von selbst.
pub fn hue(ticket: &str) -> &'static str {
    hue_class(STATE.read().settings.hue_of(ticket))
}
