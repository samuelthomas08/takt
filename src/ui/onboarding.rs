//! Erster Start: Adresse des Boards und API-Schlüssel eintragen oder mit Beispieldaten umsehen.

use dioxus::prelude::*;
use takt_core::time::clock;
use takt_core::youtrack::Board;

use super::icons;
use super::parts::{Button, INPUT, Icon, Mark, Variant, merge};
use crate::store::{self, STATE, SYNC};
use crate::system;

pub fn Onboarding() -> Element {
    let mut address = use_signal(|| STATE.peek().settings.board_url.clone());
    let mut key = use_signal(String::new);
    // Ein Schlüssel von früher liegt vielleicht noch im Tresor von Windows.
    let stored = use_hook(store::has_key);
    let sync = SYNC.read();
    let busy = sync.busy;
    let connect = move || store::connect(address.peek().clone(), key.peek().clone());
    let on_enter = move |event: KeyboardEvent| {
        if event.key() == Key::Enter {
            connect();
        }
    };
    let key_page = Board::parse(&address()).ok().map(|board| board.key_page());
    let field = merge(INPUT, "mt-1.5 h-11 w-full text-base");

    rsx! {
        main { class: "grid h-full grid-cols-[minmax(0,1fr)_minmax(0,1fr)]",
            div { class: "drag absolute inset-x-0 top-0 h-13" }
            section { class: "flex flex-col justify-center overflow-y-auto px-[clamp(32px,5vw,80px)] py-16",
                Mark { class: "size-12" }
                h1 { class: "mt-7 max-w-[13ch] text-[42px]/[1.06] font-semibold tracking-[-0.03em] text-balance", "Dein Tag, geplant aus YouTrack" }
                p { class: "mt-4 max-w-[46ch] text-base text-pretty text-soft",
                    "Takt liest dein Board, verteilt die Tickets nach Termin, Priorität und Schätzung auf deine Arbeitszeit und stoppt mit, woran du wirklich gearbeitet hast."
                }

                div { class: "mt-8 max-w-[460px]",
                    label { r#for: "board", class: "text-sm font-medium", "Adresse deines Boards" }
                    input {
                        id: "board",
                        class: "{field}",
                        spellcheck: "false",
                        placeholder: "https://youtrack.example.com/agiles/12-3/current",
                        value: "{address}",
                        oninput: move |event| address.set(event.value()),
                        onkeydown: on_enter,
                    }
                    label { r#for: "key", class: "mt-4 block text-sm font-medium", "API-Schlüssel" }
                    input {
                        id: "key",
                        r#type: "password",
                        class: "{field}",
                        autocomplete: "off",
                        spellcheck: "false",
                        placeholder: if stored { "Gespeichert. Leer lassen, um ihn weiter zu nutzen" } else { "Schlüssel aus YouTrack einfügen" },
                        value: "{key}",
                        oninput: move |event| key.set(event.value()),
                        onkeydown: on_enter,
                    }
                    if let Some(problem) = &sync.problem {
                        p { role: "alert", class: "mt-2 text-sm text-pretty text-signal-ink", "{problem.detail}" }
                    }
                    div { class: "mt-4 flex flex-wrap gap-2",
                        Button { variant: Variant::Primary, class: "h-11 px-5 text-[15px]", disabled: busy, onclick: move |_| connect(),
                            if busy {
                                Icon { shape: icons::LOADER, class: "size-[18px] animate-spin" }
                                "Verbindung wird geprüft"
                            } else {
                                Icon { shape: icons::LOG_IN, class: "size-[18px]" }
                                "Verbinden"
                            }
                        }
                        Button { variant: Variant::Ghost, class: "h-11 px-4 text-[15px]", disabled: busy, onclick: move |_| store::start_demo(), "Mit Beispielen ansehen" }
                    }
                }
                p { class: "mt-6 max-w-[54ch] text-sm text-pretty text-soft",
                    "Den Schlüssel legst du in YouTrack in deinem Profil unter „Kontosicherheit“ als neues Token an. Takt bewahrt ihn in der Anmeldeinformationsverwaltung von Windows auf, liest damit nur und ändert in YouTrack nichts."
                }
                button {
                    r#type: "button",
                    disabled: key_page.is_none(),
                    class: "mt-2 inline-flex items-center gap-1 self-start rounded text-sm font-medium text-accent-ink enabled:hover:underline disabled:opacity-45",
                    onclick: move |_| key_page.iter().for_each(|page| system::open(page)),
                    "Schlüssel in YouTrack erstellen"
                    Icon { shape: icons::ARROW_UP_RIGHT, class: "size-4" }
                }
            }
            PlanPicture {}
        }
    }
}

/// Titel, Beginn und Ende in Stunden, und von wo die Karte hereinfliegt: Versatz und Drehung
const CARDS: [(&str, f64, f64, &str, i32, i32); 4] = [
    ("Sitzung läuft ab", 8.0, 10.0, "-64%", 230, -7),
    ("CSV-Export bricht ab", 10.0, 11.5, "-38%", 60, 5),
    ("Treffer hervorheben", 11.5, 12.25, "-58%", -120, -4),
    ("Push kommt doppelt an", 13.0, 15.0, "-44%", -60, 6),
];
/// Höhe einer Stunde in Prozent des Bilds
const HOUR: f64 = 12.0;

/// Karten vom Board ordnen sich einmal zum Tagesplan und bleiben dann liegen.
pub fn PlanPicture() -> Element {
    rsx! {
        section { aria_hidden: "true", class: "relative overflow-hidden bg-linear-to-br from-accent to-accent-deep",
            div { class: "dots absolute inset-0 opacity-20 mask-[radial-gradient(circle_at_80%_15%,#000,transparent_60%)]" }
            div { class: "absolute inset-y-[13%] right-[9%] left-[12%]",
                for (i , hour) in ["08:00", "10:00", "12:00", "14:00", "16:00"].into_iter().enumerate() {
                    div { key: "{hour}", class: "absolute inset-x-0 flex h-0 items-center gap-4 text-white/75", style: "top: {i as f64 * 2.0 * HOUR}%",
                        span { class: "w-12 text-[15px] tabular-nums", "{hour}" }
                        span { class: "h-px flex-1 bg-white/20" }
                    }
                }
                div { class: "absolute inset-y-0 right-0 left-16",
                    for (i , (title , start , end , x , y , turn)) in CARDS.into_iter().enumerate() {
                        div {
                            key: "{title}",
                            class: "fly-in absolute inset-x-0 flex justify-between gap-3 rounded-2xl px-4 text-[15px] leading-6 font-medium",
                            class: if end - start < 1.0 { "items-center" } else { "py-3" },
                            class: if i == 1 { "bg-white text-[#1d37cf] shadow-[0_20px_40px_-16px_rgb(0_0_30/0.5)]" } else { "bg-[color-mix(in_oklab,var(--accent),#fff_20%)] text-white" },
                            style: "top: calc({(start - 8.0) * HOUR}% + 2px); height: calc({(end - start) * HOUR}% - 4px); --x: {x}; --y: {y}px; --turn: {turn}deg; --wait: {0.35 + i as f64 * 0.16:.2}s; --fade-wait: {0.1 + i as f64 * 0.08:.2}s",
                            span { class: "truncate", "{title}" }
                            span { class: "shrink-0 font-normal tabular-nums opacity-80", "{clock((start * 60.0) as i32)}–{clock((end * 60.0) as i32)}" }
                        }
                    }
                }
            }
        }
    }
}
