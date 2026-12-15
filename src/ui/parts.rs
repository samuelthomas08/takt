//! Kleine Bausteine, aus denen alle Ansichten bestehen: Knöpfe, Umschalter, rollende Ziffern.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
use takt_core::fields::priority_rank;

use super::icons;

/// Was eine Klasse regelt, samt Bedingung davor: `hover:bg-side` → (`hover`, `bg-`)
fn concern(class: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    let colon = class.char_indices().filter(|&(_, c)| {
        depth += i32::from(c == '[') - i32::from(c == ']');
        c == ':' && depth == 0
    });
    let (when, name) = colon.last().map_or(("", class), |(at, _)| (&class[..at], &class[at + 1..]));
    if let Some(value) = name.strip_prefix("text-") {
        let sized = value.starts_with('[') && value[1..].starts_with(|c: char| c.is_ascii_digit());
        let size = sized || matches!(value, "xs" | "sm" | "base" | "lg" | "xl");
        return Some((when, if size { "text-size" } else { "text-colour" }));
    }
    const KINDS: [&str; 13] = ["h-", "w-", "size-", "px-", "py-", "pl-", "pr-", "p-", "gap-", "rounded-", "bg-", "font-", "opacity-"];
    KINDS.into_iter().find(|kind| name.starts_with(kind)).map(|kind| (when, kind))
}

/// Setzt Klassen zusammen. Die späteren gewinnen gegen frühere, die dasselbe regeln: `h-8` gegen `h-9`.
pub fn merge(base: &str, extra: &str) -> String {
    let beaten = |class: &&str| concern(class).is_some_and(|kind| extra.split_whitespace().any(|other| concern(other) == Some(kind)));
    let kept = base.split_whitespace().filter(|class| !beaten(class));
    kept.chain(extra.split_whitespace()).collect::<Vec<_>>().join(" ")
}

/// Ein Zeichen aus `icons`
#[component]
pub fn Icon(
    shape: &'static str,
    #[props(into, default = "size-[18px]".to_string())] class: String,
    #[props(default = 2.0)] stroke: f64,
) -> Element {
    rsx! {
        svg {
            class,
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "{stroke}",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            dangerous_inner_html: shape,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    Primary,
    #[default]
    Outline,
    Ghost,
    OnAccent,
    OnAccentGhost,
}

impl Variant {
    fn class(self) -> &'static str {
        match self {
            Variant::Primary => "bg-accent text-white hover:bg-accent-deep",
            Variant::Outline => "border border-line bg-card hover:bg-side",
            Variant::Ghost => "hover:bg-ink/6",
            Variant::OnAccent => "bg-white text-accent-deep hover:bg-white/90 focus-visible:outline-white",
            Variant::OnAccentGhost => "bg-white/15 text-white hover:bg-white/25 focus-visible:outline-white",
        }
    }
}

pub const BUTTON: &str = "inline-flex shrink-0 items-center justify-center gap-2 rounded-[10px] font-medium whitespace-nowrap transition active:scale-[0.97] disabled:pointer-events-none disabled:opacity-45";

#[component]
pub fn Button(
    #[props(default)] variant: Variant,
    #[props(into, default)] class: String,
    #[props(default)] disabled: bool,
    /// Für Vorleseprogramme, wenn der sichtbare Text allein nicht reicht
    #[props(into, default)]
    label: String,
    #[props(default)] onclick: EventHandler<MouseEvent>,
    children: Element,
) -> Element {
    let base = format!("{BUTTON} h-9 px-3.5 text-sm {}", variant.class());
    rsx! {
        button {
            r#type: "button",
            class: merge(&base, &class),
            disabled,
            aria_label: if !label.is_empty() { "{label}" },
            onclick: move |event| onclick.call(event),
            {children}
        }
    }
}

/// Das Zeichen der App: ein Tagesblatt mit einem laufenden Block
#[component]
pub fn Mark(#[props(into)] class: String) -> Element {
    rsx! {
        svg { class, view_box: "0 0 24 24", "aria-hidden": "true",
            rect { width: "24", height: "24", rx: "6.5", fill: "var(--accent)" }
            rect { x: "5", y: "5.5", width: "9", height: "3", rx: "1.5", fill: "#fff", opacity: ".55" }
            rect { x: "5", y: "10.5", width: "14", height: "3", rx: "1.5", fill: "#fff" }
            rect { x: "5", y: "15.5", width: "6", height: "3", rx: "1.5", fill: "#fff", opacity: ".55" }
        }
    }
}

/// Hinweis unter einem Knopf. Gehört als Kind in ein Element mit der Klasse `tip-host`.
#[component]
pub fn Tip(#[props(into)] label: String, #[props(default)] keys: &'static str) -> Element {
    rsx! {
        span { class: "tip z-50 flex items-center gap-2 rounded-lg bg-ink px-2.5 py-1.5 text-[13px] leading-[1.45] font-normal whitespace-nowrap text-bg", aria_hidden: "true",
            "{label}"
            if !keys.is_empty() {
                span { class: "opacity-60", "{keys}" }
            }
        }
    }
}

#[component]
pub fn IconButton(
    icon: &'static str,
    #[props(into)] label: String,
    #[props(default)] keys: &'static str,
    #[props(into, default)] class: String,
    #[props(default)] spin: bool,
    /// Wie sich das Zeichen bewegt, wenn die Maus darüber ist, zum Beispiel `group-hover/icon:rotate-90`
    #[props(default)]
    motion: &'static str,
    #[props(default)] disabled: bool,
    #[props(default)] onclick: EventHandler<MouseEvent>,
) -> Element {
    let base = format!("tip-host group/icon {BUTTON} size-9 text-soft hover:bg-ink/6 hover:text-ink");
    rsx! {
        button {
            r#type: "button",
            aria_label: "{label}",
            class: merge(&base, &class),
            disabled,
            onclick: move |event| onclick.call(event),
            Icon { shape: icon, class: if spin { "size-[18px] animate-spin".to_string() } else { format!("size-[18px] springy {motion}") }, stroke: 1.9 }
            Tip { label: label.clone(), keys }
        }
    }
}

/// Umschalter mit gleitender Markierung, auch für die Auswahl in den Einstellungen
#[component]
pub fn Segmented<T: Clone + PartialEq + 'static>(
    #[props(into)] label: String,
    options: Vec<(T, &'static str)>,
    value: T,
    onchange: EventHandler<T>,
    #[props(into, default)] class: String,
) -> Element {
    rsx! {
        div { role: "group", aria_label: label, class: merge("seg relative inline-flex rounded-[11px] bg-ink/6 p-[3px]", &class),
            span { class: "seg-marker rounded-lg bg-card shadow-[0_1px_2px_rgb(0_0_0/0.12)]" }
            for (option, text) in options {
                button {
                    key: "{text}",
                    r#type: "button",
                    aria_pressed: if option == value { "true" } else { "false" },
                    class: "relative flex h-[30px] items-center gap-1.5 rounded-lg px-3 text-sm font-medium whitespace-nowrap transition-colors",
                    class: if option == value { "text-ink" } else { "text-soft hover:text-ink" },
                    onclick: {
                        let option = option.clone();
                        move |_| onchange.call(option.clone())
                    },
                    "{text}"
                }
            }
        }
    }
}

#[component]
pub fn Switch(checked: bool, label: &'static str, onchange: EventHandler<bool>) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "switch",
            aria_checked: if checked { "true" } else { "false" },
            aria_label: label,
            class: "group/switch relative h-6 w-10 shrink-0 rounded-full transition-colors duration-200",
            class: if checked { "bg-accent" } else { "bg-ink/18" },
            onclick: move |_| onchange.call(!checked),
            span {
                // Unter dem Finger wird der Knopf breiter, dann rutscht er hinüber.
                class: "block h-5 w-5 rounded-full bg-white shadow-sm springy group-active/switch:w-6",
                class: if checked { "translate-x-[18px] group-active/switch:translate-x-[14px]" } else { "translate-x-0.5" },
            }
        }
    }
}

pub const INPUT: &str = "h-10 rounded-[10px] border border-line bg-card px-3 text-[15px] outline-none transition-colors hover:border-ink/25 focus:border-accent focus-visible:outline-2 focus-visible:outline-offset-0 focus-visible:outline-accent/35";

/// Zahlen, deren Ziffern beim Wechsel nach oben rollen.
#[component]
pub fn Rolling(#[props(into)] text: String, #[props(into, default)] class: String) -> Element {
    // Der Text von eben, der davor und wie oft schon gewechselt wurde
    let past = use_hook(|| Rc::new(RefCell::new((String::new(), String::new(), 0u32))));
    let (before, turn) = {
        let mut past = past.borrow_mut();
        if past.0 != text {
            let old = std::mem::replace(&mut past.0, text.clone());
            *past = (text.clone(), old, past.2 + 1);
        }
        (past.1.chars().rev().collect::<Vec<_>>(), past.2)
    };
    let places = text.chars().count();
    rsx! {
        span { class: "inline-flex tabular-nums {class}", role: "img", aria_label: "{text}",
            // Von rechts zählen, damit „10:00“ → „9:59“ nicht alle Stellen neu aufbaut.
            for (place, char) in text.chars().enumerate().map(|(i, char)| (places - 1 - i, char)) {
                span { key: "{place}", class: "relative inline-block overflow-hidden py-[0.04em]", aria_hidden: "true",
                    // Als Liste mit Schlüssel, damit jeder Wechsel neue Elemente und damit eine neue Bewegung bringt
                    for old in before.get(place).filter(|old| **old != char) {
                        span { key: "{turn}", class: "roll-out inline-block", "{old}" }
                        span { class: "roll-in inline-block", "{char}" }
                    }
                    if before.get(place).is_none_or(|old| *old == char) {
                        span { class: "inline-block", "{char}" }
                    }
                }
            }
        }
    }
}

/// Priorität als kleines Zeichen; Normal bleibt unmarkiert, damit Besonderes auffällt.
#[component]
pub fn Priority(value: Option<String>, #[props(default)] always: bool) -> Element {
    let rank = priority_rank(value.as_deref());
    let Some(value) = value.filter(|_| rank != 3 || always) else { return rsx! {} };
    let shape = match rank {
        ..=1 => icons::CHEVRONS_UP,
        2 => icons::CHEVRON_UP,
        3 => icons::EQUAL,
        _ => icons::CHEVRON_DOWN,
    };
    rsx! {
        span { title: "Priorität: {value}", class: "inline-flex shrink-0",
            Icon { shape, class: if rank <= 1 { "size-4 text-signal" } else { "size-4" }, stroke: 2.4 }
        }
    }
}

/// Die Nummer eines Tickets mit dem Farbpunkt seines Projekts
#[component]
pub fn TicketId(id: String) -> Element {
    rsx! {
        span { class: "inline-flex items-center gap-1.5",
            span { class: "{super::hue(&id)} size-2 shrink-0 rounded-full bg-accent", aria_hidden: "true" }
            "{id}"
        }
    }
}
