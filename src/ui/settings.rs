//! Die Einstellungen: Arbeitszeit, Umgang mit Tickets und die Verbindung zu YouTrack.

use dioxus::prelude::*;
use takt_core::calendar;
use takt_core::fields::role_of;
use takt_core::time::{clock, parse_clock};
use takt_core::types::{ColumnRole, FixedBlock, HUES, Minute, Settings, Theme, project_of};
use takt_core::update::{self, LineKind};
use takt_core::view::ago_label;
use takt_core::youtrack::Board;

use super::icons;
use super::parts::{Button, INPUT, Icon, Segmented, Switch, Variant, merge};
use super::{HUE_NAMES, hue_class};
use crate::store::{self, CALENDARS, Mode, NOW, STATE, SUBSCRIBING, SYNC, Tab, UPDATE, Update};
use crate::{system, window};

const DAYS: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Time, "Arbeitszeit", icons::CALENDAR_CLOCK),
    (Tab::Calendars, "Kalender", icons::CALENDAR_DAYS),
    (Tab::Tickets, "Tickets", icons::LIST_CHECKS),
    (Tab::Look, "Aussehen", icons::SUN),
    (Tab::Youtrack, "YouTrack", icons::PLUG),
    (Tab::Update, "Updates", icons::DOWNLOAD),
];

#[component]
pub fn SettingsDialog(tab: Tab) -> Element {
    let mut tab = use_signal(|| tab);
    let draft = use_signal(|| STATE.peek().settings.clone());
    // Der Schlüssel gehört nicht zu den Einstellungen: Er wird geprüft und landet dann im Tresor von Windows.
    let key = use_signal(String::new);
    let busy = SYNC.read().busy;
    let typed = !key.read().trim().is_empty();
    let error = {
        let draft = draft.read();
        if draft.work_end - draft.work_start < 30 {
            "Das Arbeitsende muss nach dem Beginn liegen."
        } else if draft.fixed.iter().any(|fixed| fixed.end <= fixed.start) {
            "Bei einer festen Zeit liegt das Ende vor dem Beginn."
        } else {
            ""
        }
    };
    let dirty = *draft.read() != STATE.read().settings;
    let save = move |_| {
        let draft = draft.peek().clone();
        let typed = key.peek().trim().to_string();
        if typed.is_empty() {
            store::save_settings(draft);
            store::close_panel();
            return store::toast("Einstellungen gespeichert", false);
        }
        // Erst wenn das Board mit dem neuen Schlüssel lesbar ist, gilt auch die neue Adresse.
        tab.set(Tab::Youtrack);
        store::connect(draft.board_url.clone(), typed);
        let board_url = STATE.peek().settings.board_url.clone();
        store::save_settings(Settings { board_url, ..draft });
    };

    rsx! {
        div { class: "dim fixed inset-0 z-40 bg-black/35 backdrop-blur-[2px]", onclick: move |_| store::close_panel() }
        div {
            role: "dialog",
            aria_modal: "true",
            aria_label: "Einstellungen",
            tabindex: "-1",
            class: "pop-in fixed inset-0 z-50 m-auto flex h-[min(680px,calc(100vh-48px))] w-[min(880px,calc(100vw-48px))] overflow-hidden rounded-3xl border border-line bg-card shadow-[0_32px_80px_-20px_rgb(0_0_0/0.45)] outline-none",
            onmounted: move |event| async move {
                let _ = event.set_focus(true).await;
            },
            nav { class: "flex w-[212px] shrink-0 flex-col gap-1.5 bg-side p-5", aria_label: "Bereiche",
                h2 { class: "px-3 pt-1 pb-5 text-lg font-semibold tracking-[-0.01em]", "Einstellungen" }
                for (this, name, icon) in TABS {
                    button {
                        key: "{name}",
                        r#type: "button",
                        aria_current: if tab() == this { "true" } else { "false" },
                        class: "flex h-10 items-center gap-3 rounded-[10px] px-3 text-sm font-medium transition-colors",
                        class: if tab() == this { "bg-ink/8 text-ink" } else { "text-soft hover:text-ink" },
                        onclick: move |_| tab.set(this),
                        Icon { shape: icon, class: "size-[18px]", stroke: 1.9 }
                        " {name}"
                    }
                }
            }

            div { class: "flex min-w-0 flex-1 flex-col",
                button {
                    r#type: "button",
                    aria_label: "Schließen",
                    class: "absolute top-4 right-4 grid size-8 place-items-center rounded-lg text-soft hover:bg-ink/6 hover:text-ink",
                    onclick: move |_| store::close_panel(),
                    Icon { shape: icons::X, class: "size-[18px]" }
                }
                div { class: "min-h-0 flex-1 space-y-10 overflow-y-auto p-9 pr-16",
                    match tab() {
                        Tab::Time => rsx! {
                            TimeTab { draft }
                        },
                        Tab::Calendars => rsx! {
                            CalendarsTab { draft }
                        },
                        Tab::Tickets => rsx! {
                            TicketsTab { draft }
                        },
                        Tab::Look => rsx! {
                            LookTab { draft }
                        },
                        Tab::Youtrack => rsx! {
                            YoutrackTab { draft, typed_key: key }
                        },
                        Tab::Update => rsx! {
                            UpdateTab { draft }
                        },
                    }
                }
                footer { class: "flex items-center gap-2 border-t border-line px-9 py-5",
                    p { class: "mr-auto text-sm text-signal-ink", role: "alert", "{error}" }
                    Button { variant: Variant::Ghost, onclick: move |_| store::close_panel(), "Abbrechen" }
                    Button {
                        variant: Variant::Primary,
                        disabled: !error.is_empty() || if typed { busy } else { !dirty },
                        onclick: save,
                        if typed {
                            "Speichern und verbinden"
                        } else {
                            "Speichern"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Group(title: &'static str, #[props(default)] hint: &'static str, children: Element) -> Element {
    rsx! {
        section {
            h3 { class: "text-[15px] font-semibold", "{title}" }
            if !hint.is_empty() {
                p { class: "mt-1 max-w-[58ch] text-sm text-pretty text-soft", "{hint}" }
            }
            div { class: "mt-4", {children} }
        }
    }
}

#[component]
fn TimeInput(#[props(into)] label: String, value: Minute, onchange: EventHandler<Minute>) -> Element {
    rsx! {
        input {
            r#type: "time",
            aria_label: "{label}",
            class: merge(INPUT, "w-[104px] tabular-nums"),
            value: "{clock(value)}",
            // Halb getippte Zeiten bleiben stehen, bis sie vollständig sind.
            oninput: move |event| {
                if let Some(minute) = parse_clock(&event.value()) {
                    onchange.call(minute);
                }
            },
        }
    }
}

#[component]
fn DayToggles(#[props(into)] label: String, days: Vec<u32>, onchange: EventHandler<Vec<u32>>) -> Element {
    rsx! {
        div { role: "group", aria_label: "{label}", class: "flex gap-1",
            for (day, name) in (1u32..).zip(DAYS) {
                button {
                    key: "{name}",
                    r#type: "button",
                    aria_pressed: if days.contains(&day) { "true" } else { "false" },
                    class: "h-9 w-9 rounded-[10px] text-[13px] font-medium transition active:scale-95",
                    class: if days.contains(&day) { "bg-accent text-white" } else { "bg-ink/6 text-soft hover:text-ink" },
                    onclick: {
                        let days = days.clone();
                        move |_| {
                            let mut days = days.clone();
                            match days.iter().position(|other| *other == day) {
                                Some(at) => drop(days.remove(at)),
                                None => days.push(day),
                            }
                            days.sort_unstable();
                            onchange.call(days);
                        }
                    },
                    "{name}"
                }
            }
        }
    }
}

fn edit(mut draft: Signal<Settings>, id: &str, change: impl FnOnce(&mut FixedBlock)) {
    if let Some(fixed) = draft.write().fixed.iter_mut().find(|fixed| fixed.id == id) {
        change(fixed);
    }
}

#[component]
fn TimeTab(draft: Signal<Settings>) -> Element {
    let mut autostart = use_signal(system::autostart);
    let settings = draft.read().clone();
    let add = move |_| {
        let id = format!("fest-{}", system::now().timestamp_millis());
        draft.write().fixed.push(FixedBlock { id, title: "Daily".into(), days: vec![1, 2, 3, 4, 5], start: 570, end: 585 });
    };
    rsx! {
        Group { title: "Wann arbeitest du?",
            div { class: "flex flex-wrap items-center gap-x-5 gap-y-3",
                DayToggles { label: "Arbeitstage", days: settings.work_days.clone(), onchange: move |days| draft.write().work_days = days }
                div { class: "flex items-center gap-2",
                    TimeInput { label: "Arbeitsbeginn", value: settings.work_start, onchange: move |minute| draft.write().work_start = minute }
                    span { class: "text-soft", "bis" }
                    TimeInput { label: "Arbeitsende", value: settings.work_end, onchange: move |minute| draft.write().work_end = minute }
                }
            }
        }

        Group { title: "Feste Zeiten", hint: "Pause, Daily oder Jour fixe. Diese Zeiten zählen nicht zur Arbeitszeit.",
            ul { class: "space-y-3",
                for fixed in settings.fixed.iter().cloned() {
                    li { key: "{fixed.id}", class: "rounded-2xl border border-line p-4",
                        div { class: "flex items-center gap-2",
                            input {
                                aria_label: "Name",
                                class: merge(INPUT, "min-w-0 flex-1"),
                                placeholder: "Name",
                                value: "{fixed.title}",
                                oninput: {
                                    let id = fixed.id.clone();
                                    move |event: FormEvent| edit(draft, &id, |fixed| fixed.title = event.value())
                                },
                            }
                            TimeInput {
                                label: "{fixed.title}, Beginn",
                                value: fixed.start,
                                onchange: {
                                    let id = fixed.id.clone();
                                    move |minute| edit(draft, &id, |fixed| fixed.start = minute)
                                },
                            }
                            TimeInput {
                                label: "{fixed.title}, Ende",
                                value: fixed.end,
                                onchange: {
                                    let id = fixed.id.clone();
                                    move |minute| edit(draft, &id, |fixed| fixed.end = minute)
                                },
                            }
                            button {
                                r#type: "button",
                                aria_label: "{fixed.title} entfernen",
                                class: "grid size-9 shrink-0 place-items-center rounded-lg text-soft hover:bg-signal-tint hover:text-signal-ink",
                                onclick: {
                                    let id = fixed.id.clone();
                                    move |_| draft.write().fixed.retain(|fixed| fixed.id != id)
                                },
                                Icon { shape: icons::TRASH, class: "size-[18px]", stroke: 1.9 }
                            }
                        }
                        div { class: "mt-2",
                            DayToggles {
                                label: "Tage für {fixed.title}",
                                days: fixed.days.clone(),
                                onchange: {
                                    let id = fixed.id.clone();
                                    move |days| edit(draft, &id, |fixed| fixed.days = days)
                                },
                            }
                        }
                    }
                }
            }
            Button { class: "mt-3", onclick: add,
                Icon { shape: icons::PLUS, class: "size-4" }
                "Feste Zeit hinzufügen"
            }
            label { class: "mt-4 flex items-center justify-between gap-4",
                span { class: "text-sm", "Uhr anhalten, wenn eine feste Zeit beginnt" }
                Switch { label: "Uhr anhalten, wenn eine feste Zeit beginnt", checked: settings.pause_at_fixed, onchange: move |on| draft.write().pause_at_fixed = on }
            }
        }

        Group { title: "Beim Schließen", hint: "Takt bleibt als kleine Anzeige am Bildschirmrand und stoppt weiter mit. Ein Klick darauf öffnet das Fenster wieder, mit der Maus lässt sie sich verschieben.",
            label { class: "flex items-center justify-between gap-4",
                span { class: "text-sm", "Im Hintergrund weiterlaufen" }
                Switch { label: "Im Hintergrund weiterlaufen", checked: settings.keep_running, onchange: move |on| draft.write().keep_running = on }
            }
        }

        if let Some(on) = autostart() {
            Group { title: "Programmstart",
                label { class: "flex items-center justify-between gap-4",
                    span { class: "text-sm", "Takt mit Windows starten" }
                    Switch { label: "Mit Windows starten", checked: on, onchange: move |on| autostart.set(system::set_autostart(on)) }
                }
            }
        }
    }
}

/// Kalenderabos und Kalenderdateien. Aufnehmen und Entfernen gilt sofort, denn jeder Kalender wird dabei gleich gelesen.
#[component]
fn CalendarsTab(draft: Signal<Settings>) -> Element {
    let demo = SYNC.read().mode == Mode::Demo;
    let (calendars, subscribing) = (CALENDARS.read(), SUBSCRIBING.read());
    let today = NOW().date;
    // Beim Entfernen ist die Adresse weg, und viele stehen nirgends sonst. Deshalb fragt der Knopf einmal nach.
    let mut asking = use_signal(String::new);
    use_hook(|| {
        if !SUBSCRIBING.peek().busy && !SUBSCRIBING.peek().problem.is_empty() {
            SUBSCRIBING.write().problem.clear();
        }
    });
    rsx! {
            Group { title: "Deine Kalender", hint: "Takt zeigt die Termine im Kalender, auch an den Tagen, die noch kommen. Ganztägige Einträge und Termine, die als „frei“ gelten, lässt es weg. In deinen Kalendern ändert Takt nichts.",
                if demo {
                    p { class: "text-sm text-pretty text-soft", "Du siehst gerade Beispieltermine. Verbinde Takt mit deinem Board, dann kannst du hier eigene Kalender aufnehmen." }
                } else {
                    ul { class: "space-y-3 not-empty:mb-4",
                        for calendar in calendars.iter().cloned() {
                            li { key: "{calendar.id}", class: "rounded-2xl border border-line py-3 pr-3 pl-4", "data-calendar": "{calendar.name}",
                                div { class: "flex items-center gap-3",
                                    Icon { shape: icons::CALENDAR_DAYS, class: "size-[18px] shrink-0 text-soft", stroke: 1.9 }
                                    div { class: "min-w-0 flex-1",
                                        p { class: "truncate text-sm font-medium", "{calendar.name}" }
                                        // Die ganze Adresse steht hier nicht: Wer sie kennt, kann den Kalender lesen.
                                        p { class: "truncate text-[13px] text-soft tabular-nums",
                                            if calendar.file.is_empty() {
    "{calendar::host(&calendar.address)}"
    } else {
    "{calendar.file}"
    }
    ", {upcoming(&calendar, today)}"
                                            if let Some(minutes) = calendar.last_read.map(|at| (system::now().timestamp_millis() - at) / 60_000) {
                                                ", gelesen {ago_label(minutes)}"
                                            }
                                        }
                                    }
                                    if !calendar.file.is_empty() {
                                        button {
                                            r#type: "button",
                                            aria_label: "Neue Datei für {calendar.name}",
                                            title: "Durch eine neue Datei ersetzen",
                                            class: "grid size-9 shrink-0 place-items-center rounded-lg text-soft hover:bg-ink/6 hover:text-ink",
                                            onclick: {
                                                let id = calendar.id.clone();
                                                move |_| store::import_calendar(Some(id.clone()))
                                            },
                                            Icon { shape: icons::FILE_UP, class: "size-[18px]", stroke: 1.9 }
                                        }
                                    }
                                    if asking() == calendar.id {
                                        Button {
                                            variant: Variant::Ghost,
                                            class: "text-signal-ink",
                                            onclick: {
                                                let id = calendar.id.clone();
                                                move |_| store::unsubscribe(&id)
                                            },
                                            "Ja, entfernen"
                                        }
                                    } else {
                                        button {
                                            r#type: "button",
                                            aria_label: "{calendar.name} entfernen",
                                            class: "grid size-9 shrink-0 place-items-center rounded-lg text-soft hover:bg-signal-tint hover:text-signal-ink",
                                            onclick: {
                                                let id = calendar.id.clone();
                                                move |_| asking.set(id.clone())
                                            },
                                            Icon { shape: icons::TRASH, class: "size-[18px]", stroke: 1.9 }
                                        }
                                    }
                                }
                                if !calendar.problem.is_empty() {
                                    p { role: "alert", class: "mt-2 pr-1 text-[13px] text-pretty text-signal-ink", "{calendar.problem} Du siehst die Termine vom letzten Mal." }
                                }
                            }
                        }
                    }
                    div { class: "flex gap-2",
                        input {
                            aria_label: "Adresse des Kalenders",
                            class: merge(INPUT, "min-w-0 flex-1"),
                            autocomplete: "off",
                            spellcheck: "false",
                            placeholder: "webcal://example.com/kalender.ics",
                            value: "{subscribing.address}",
                            oninput: move |event| SUBSCRIBING.write().address = event.value(),
                            onkeydown: move |event| {
                                if event.key() == Key::Enter {
                                    store::subscribe();
                                }
                            },
                        }
                        Button { disabled: subscribing.busy || subscribing.address.trim().is_empty(), onclick: move |_| store::subscribe(),
                            if subscribing.busy {
                                Icon { shape: icons::LOADER, class: "size-4 animate-spin" }
                                "Wird gelesen"
                            } else {
                                Icon { shape: icons::PLUS, class: "size-4" }
                                "Abonnieren"
                            }
                        }
                    }
                    p { class: "mt-2.5 max-w-[58ch] text-[13px] text-pretty text-soft", "Die Adresse steht in deinem Kalenderprogramm beim Freigeben oder Veröffentlichen, oft als „iCal“ oder „ICS“." }
                    Button { class: "mt-5", disabled: subscribing.busy, onclick: move |_| store::import_calendar(None),
                        Icon { shape: icons::FILE_UP, class: "size-4" }
                        "Kalenderdatei auswählen"
                    }
                    p { class: "mt-2.5 max-w-[58ch] text-[13px] text-pretty text-soft", "Hast du nur eine Datei (.ics), geht auch die. Takt hebt eine Kopie auf. Neue Termine kommen dann erst mit einer neuen Datei dazu." }
                    if !subscribing.problem.is_empty() {
                        p { role: "alert", class: "mt-3 text-sm text-pretty text-signal-ink", "{subscribing.problem}" }
                    }
                }
            }

            Group { title: "Wenn ein Termin beginnt", hint: "Takt hält die Uhr des laufenden Tickets an. Danach machst du selbst weiter, mit P oder dem Knopf in der Karte.",
                label { class: "flex items-center justify-between gap-4",
                    span { class: "text-sm", "Uhr bei Terminen anhalten" }
                    Switch { label: "Uhr bei Terminen anhalten", checked: draft.read().pause_at_events, onchange: move |on| draft.write().pause_at_events = on }
                }
            }
        }
}

fn upcoming(calendar: &calendar::Calendar, today: chrono::NaiveDate) -> String {
    match calendar.events.iter().filter(|event| event.date >= today).count() {
        0 => "keine kommenden Termine".into(),
        1 => "1 kommender Termin".into(),
        count => format!("{count} kommende Termine"),
    }
}

/// Hell oder dunkel. Das gilt sofort, denn was man wählt, will man gleich sehen.
#[component]
fn LookTab(draft: Signal<Settings>) -> Element {
    rsx! {
        Group { title: "Hell oder dunkel", hint: "Gilt sofort, auch für die kleine Anzeige am Bildschirm. Mit „Wie Windows“ wechselt Takt mit, wenn du Windows umstellst.",
            Segmented {
                label: "Hell oder dunkel",
                options: vec![(Theme::System, "Wie Windows"), (Theme::Light, "Hell"), (Theme::Dark, "Dunkel")],
                value: STATE.read().settings.theme,
                onchange: move |theme| {
                    // Auch im Entwurf, sonst nähme „Speichern“ die Wahl wieder zurück.
                    draft.write().theme = theme;
                    STATE.write().settings.theme = theme;
                    window::set_theme(theme);
                },
            }
        }
    }
}

#[component]
fn UpdateTab(draft: Signal<Settings>) -> Element {
    let update = UPDATE.read().clone();
    let checks = draft.read().check_updates;
    let busy = matches!(update, Update::Checking | Update::Loading(..));
    let status = match &update {
        _ if store::update_api().is_none() => "Beim Entwickeln sucht Takt nicht nach Updates.".to_string(),
        Update::Unknown => "Noch nicht nach Updates gesucht.".into(),
        Update::Checking => "Sucht nach Updates".into(),
        Update::Current => "Du hast die neueste Fassung.".into(),
        Update::Problem(problem) => problem.clone(),
        Update::Available(release) | Update::Loading(release, _) | Update::Failed(release, _) => {
            format!("Version {} ist da.", release.version)
        }
    };
    rsx! {
        section {
            h3 { class: "text-[15px] font-semibold", "Takt {crate::setup::VERSION}" }
            p { class: "mt-0.5 flex max-w-[58ch] items-center gap-2 text-sm text-pretty text-soft", role: "status",
                if update == Update::Checking {
                    Icon { shape: icons::LOADER, class: "size-4 shrink-0 animate-spin" }
                }
                "{status}"
            }
            if let Some(release) = update.release() {
                div { class: "mt-3 rounded-2xl bg-ink/4 p-4",
                    if !release.notes.is_empty() {
                        div { class: "selectable max-h-44 space-y-1.5 overflow-y-auto text-sm text-pretty",
                            for line in update::lines(&release.notes) {
                                p { class: match line.kind {
                                        LineKind::Heading => "pt-1 font-medium first:pt-0",
                                        LineKind::Item => "relative pl-4 before:absolute before:top-[0.6em] before:left-0.5 before:size-1 before:rounded-full before:bg-soft",
                                        LineKind::Text => "",
                                    },
                                    for (text, bold) in line.parts {
                                        if bold {
                                            span { class: "font-medium", "{text}" }
                                        } else {
                                            "{text}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Update::Failed(_, problem) = &update {
                        p { role: "alert", class: "mt-3 text-sm text-pretty text-signal-ink", "{problem}" }
                    }
                    if let Update::Loading(_, percent) = &update {
                        div { class: "mt-4 h-1.5 overflow-hidden rounded-full bg-ink/10", role: "progressbar", aria_label: "Update wird geladen",
                            div { class: "h-full rounded-full bg-accent transition-[width] duration-200", style: "width: {percent}%" }
                        }
                        p { class: "mt-2 text-[13px] text-soft tabular-nums", "Lädt, {percent} %. Danach startet Takt neu." }
                    } else {
                        div { class: "mt-4 flex flex-wrap items-center gap-2",
                            Button { variant: Variant::Primary, onclick: move |_| store::apply_update(),
                                Icon { shape: icons::DOWNLOAD, class: "size-4" }
                                if matches!(update, Update::Failed(..)) { "Noch einmal versuchen" } else { "Jetzt aktualisieren" }
                            }
                            if !release.page.is_empty() {
                                Button {
                                    variant: Variant::Ghost,
                                    onclick: {
                                        let page = release.page.clone();
                                        move |_| system::open(&page)
                                    },
                                    "Auf GitHub ansehen"
                                    Icon { shape: icons::ARROW_UP_RIGHT, class: "size-4" }
                                }
                            }
                        }
                        p { class: "mt-2.5 text-[13px] text-pretty text-soft", "Takt lädt das Update, schließt sich und startet neu. Die Uhr läuft dabei weiter, Einstellungen und gestoppte Zeiten bleiben." }
                    }
                }
            } else if store::update_api().is_some() {
                Button { class: "mt-3", disabled: busy, onclick: move |_| store::check_update(true),
                    Icon { shape: icons::REFRESH, class: "size-4" }
                    "Nach Updates suchen"
                }
            }
        }

        Group { title: "Von selbst suchen", hint: "Takt fragt beim Start und alle paar Stunden bei GitHub, ob es eine neuere Fassung gibt. Mehr als diese Anfrage wird nicht gesendet, und eingespielt wird nur, wenn du es sagst.",
            label { class: "flex items-center justify-between gap-4",
                span { class: "text-sm", "Nach Updates suchen" }
                Switch { label: "Von selbst nach Updates suchen", checked: checks, onchange: move |on| draft.write().check_updates = on }
            }
        }
    }
}

#[component]
fn TicketsTab(draft: Signal<Settings>) -> Element {
    let columns = SYNC.read().columns.clone();
    let settings = draft.read().clone();
    // Projekte, die auf dem Board oder in den gestoppten Zeiten vorkommen, jedes mit seiner Farbe
    let projects: Vec<(String, u8)> = {
        let (state, log) = (crate::store::STATE.read(), crate::store::LOG.read());
        let board = state.tickets.iter().map(|ticket| ticket.id.as_str());
        let tracked = log.entries().iter().map(|entry| entry.work.ticket.as_str());
        let names: std::collections::BTreeSet<&str> = board.chain(tracked).map(project_of).filter(|project| !project.is_empty()).collect();
        names.into_iter().map(|project| (project.to_string(), settings.hues.get(project).copied().unwrap_or(0) % HUES)).collect()
    };
    rsx! {
        if !projects.is_empty() {
            Group { title: "Farben der Projekte", hint: "In dieser Farbe stehen die Tickets eines Projekts im Kalender und in den Listen.",
                ul { class: "space-y-2.5",
                    for (project, chosen) in projects {
                        li { key: "{project}", class: "flex items-center justify-between gap-4",
                            span { class: "min-w-0 truncate text-sm", "{project}" }
                            div { role: "radiogroup", aria_label: "Farbe für {project}", class: "flex gap-2.5 pr-1",
                                for hue in 0..HUES {
                                    button {
                                        key: "{hue}",
                                        r#type: "button",
                                        role: "radio",
                                        aria_checked: if chosen == hue { "true" } else { "false" },
                                        aria_label: HUE_NAMES[usize::from(hue)],
                                        title: HUE_NAMES[usize::from(hue)],
                                        class: "{hue_class(hue)} size-6 rounded-full bg-accent transition-transform hover:scale-110",
                                        class: if chosen == hue { "outline-2 outline-offset-2 outline-ink" },
                                        onclick: {
                                            let project = project.clone();
                                            move |_| {
                                                draft.write().hues.insert(project.clone(), hue);
                                            }
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Group { title: "Spalten deines Boards", hint: "Was in „Zuerst“ steht, steht in den Listen oben und wird eher als Ziel vorgeschlagen. Ausgeblendete Spalten zeigt Takt nicht in den Listen und schlägt sie nicht als Ziel vor. Über die Suche lässt sich dafür trotzdem Zeit stoppen.",
            if columns.is_empty() {
                p { class: "text-sm text-soft", "Die Spalten erscheinen, sobald das Board einmal gelesen wurde." }
            } else {
                ul { class: "space-y-2",
                    for column in columns {
                        li { key: "{column.name}", class: "flex items-center justify-between gap-4",
                            span { class: "min-w-0 truncate text-sm", "{column.name}" }
                            Segmented {
                                label: "Spalte {column.name}",
                                options: vec![(ColumnRole::First, "Zuerst"), (ColumnRole::Normal, "Normal"), (ColumnRole::Skip, "Ausblenden")],
                                value: role_of(&column, &settings),
                                onchange: {
                                    let name = column.name.clone();
                                    move |role| {
                                        draft.write().column_roles.insert(name.clone(), role);
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }

        Group { title: "Tickets ohne Schätzung", hint: "So viel Umfang nimmt Takt für ein Ziel an, solange in YouTrack keine Schätzung steht.",
            Segmented {
                label: "Annahme ohne Schätzung",
                options: vec![(30, "30 min"), (60, "1 h"), (120, "2 h"), (240, "4 h")],
                value: settings.default_estimate,
                onchange: move |minutes| draft.write().default_estimate = minutes,
            }
        }

        Group { title: "Schätzungen lesen", hint: "Takt erkennt das Feld mit der Schätzung von selbst. Trag den Namen nur ein, wenn Schätzungen fehlen.",
            label { class: "block text-sm",
                "Name des Schätzfelds"
                input {
                    class: merge(INPUT, "mt-1.5 block w-full"),
                    placeholder: "wird automatisch erkannt, z. B. Schätzung oder Estimation",
                    spellcheck: "false",
                    value: "{settings.estimate_field}",
                    oninput: move |event| draft.write().estimate_field = event.value(),
                }
            }
        }
    }
}

#[component]
fn YoutrackTab(draft: Signal<Settings>, typed_key: Signal<String>) -> Element {
    let sync = SYNC.read();
    let live = sync.mode == Mode::Live;
    let stored = use_hook(store::has_key);
    // Trennen löscht den Schlüssel, und einen neuen gibt es nur in YouTrack. Deshalb fragt der Knopf einmal nach.
    let mut asking = use_signal(|| false);
    let settings = draft.read().clone();
    let board = Board::parse(&settings.board_url).ok();
    let (for_keys, for_board) = (board.clone(), board.clone());
    rsx! {
        Group { title: "Board",
            input {
                aria_label: "Adresse des Boards",
                class: merge(INPUT, "w-full"),
                spellcheck: "false",
                placeholder: "https://youtrack.example.com/agiles/12-3/current",
                value: "{settings.board_url}",
                oninput: move |event| draft.write().board_url = event.value(),
            }
        }

        Group {
            title: "API-Schlüssel",
            hint: "Den Schlüssel legst du in YouTrack in deinem Profil unter „Kontosicherheit“ als neues Token an. Takt bewahrt ihn in der Anmeldeinformationsverwaltung von Windows auf und liest damit nur.",
            input {
                r#type: "password",
                aria_label: "API-Schlüssel",
                class: merge(INPUT, "w-full"),
                autocomplete: "off",
                spellcheck: "false",
                placeholder: if stored { "Gespeichert. Zum Ersetzen einen neuen Schlüssel einfügen" } else { "Schlüssel aus YouTrack einfügen" },
                value: "{typed_key}",
                oninput: move |event| typed_key.set(event.value()),
                onkeydown: move |event| {
                    if event.key() == Key::Enter {
                        store::connect(draft.peek().board_url.clone(), typed_key.peek().clone());
                    }
                },
            }
            if let Some(problem) = &sync.problem {
                p { role: "alert", class: "mt-2 text-sm text-pretty text-signal-ink", "{problem.detail}" }
            }
            div { class: "mt-3 flex flex-wrap gap-2",
                Button { disabled: sync.busy, onclick: move |_| store::connect(draft.peek().board_url.clone(), typed_key.peek().clone()),
                    if sync.busy {
                        Icon { shape: icons::LOADER, class: "size-4 animate-spin" }
                        "Verbindung wird geprüft"
                    } else {
                        Icon { shape: icons::PLUG, class: "size-4" }
                        if live {
                            "Neu verbinden"
                        } else {
                            "Verbinden"
                        }
                    }
                }
                Button { disabled: board.is_none(), onclick: move |_| for_keys.iter().for_each(|board| system::open(&board.key_page())),
                    Icon { shape: icons::KEY, class: "size-4" }
                    "Schlüssel erstellen"
                }
                if live {
                    Button { disabled: board.is_none(), onclick: move |_| for_board.iter().for_each(|board| system::open(&board.address())),
                        Icon { shape: icons::EXTERNAL_LINK, class: "size-4" }
                        "Board ansehen"
                    }
                    if asking() {
                        Button { variant: Variant::Ghost, class: "text-signal-ink", onclick: move |_| store::disconnect(),
                            Icon { shape: icons::LOG_OUT, class: "size-4" }
                            "Ja, trennen"
                        }
                    } else {
                        Button { variant: Variant::Ghost, class: "text-soft", onclick: move |_| asking.set(true),
                            Icon { shape: icons::LOG_OUT, class: "size-4" }
                            "Trennen"
                        }
                    }
                }
            }
            if asking() {
                p { role: "status", class: "mt-2 text-[13px] text-pretty text-soft",
                    "Das löscht den Schlüssel von diesem PC, deine Ziele und was du abgehakt hast. Gestoppte Zeiten und Einstellungen bleiben."
                }
            }
        }

        Group { title: "Automatisch aktualisieren", hint: "Beim Start liest Takt das Board immer frisch.",
            Segmented {
                label: "Aktualisieren",
                options: vec![(0, "Nur von Hand"), (5, "5 min"), (15, "15 min"), (30, "30 min"), (60, "1 h")],
                value: settings.refresh_minutes,
                onchange: move |minutes| draft.write().refresh_minutes = minutes,
            }
        }
    }
}
