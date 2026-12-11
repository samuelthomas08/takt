//! Das Fenster zum Einrichten, Aktualisieren und Entfernen. Es sieht aus wie die Startseite von Takt.

use std::time::{Duration, Instant};

use dioxus::desktop::tao::event::{Event, WindowEvent};
use dioxus::desktop::use_wry_event_handler;
use dioxus::prelude::*;

use super::icons;
use super::onboarding::PlanPicture;
use super::parts::{Button, Icon, Mark, Switch, Variant};
use crate::setup::{self, Kind, Options, VERSION};

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    Ready,
    Working,
    Done,
    Failed(String),
}

/// Überschrift und Satz darunter
fn words(kind: Kind, phase: &Phase, installed: Option<&str>, keep_data: bool) -> (&'static str, String) {
    match (kind, phase) {
        (_, Phase::Failed(_)) => ("Das hat nicht geklappt", String::new()),
        (Kind::Install, Phase::Ready) => match installed {
            None => ("Takt einrichten", format!("Version {VERSION}. Takt wird nur für dich eingerichtet, Adminrechte braucht es nicht.")),
            Some(old) if old == VERSION => {
                ("Takt neu einrichten", format!("Version {VERSION} ist schon eingerichtet. Einstellungen und gestoppte Zeiten bleiben."))
            }
            Some(old) => (
                "Takt aktualisieren",
                format!("Eingerichtet ist Version {old}, neu ist {VERSION}. Einstellungen und gestoppte Zeiten bleiben."),
            ),
        },
        (Kind::Install, Phase::Working) => ("Takt wird eingerichtet", String::new()),
        (Kind::Install, Phase::Done) => (
            "Takt ist eingerichtet",
            "Du findest Takt im Startmenü. Geschlossen bleibt es als kleine Anzeige am Bildschirmrand und stoppt weiter mit.".into(),
        ),
        (Kind::Update, Phase::Done) => ("Takt ist aktuell", format!("Version {VERSION} startet gleich.")),
        (Kind::Update, _) => {
            ("Takt wird aktualisiert", format!("Version {VERSION} wird eingespielt. Einstellungen und gestoppte Zeiten bleiben."))
        }
        (Kind::Remove, Phase::Ready) => {
            ("Takt entfernen", "Das Programm, seine Verknüpfungen und der Eintrag bei Windows verschwinden.".into())
        }
        (Kind::Remove, Phase::Working) => ("Takt wird entfernt", String::new()),
        (Kind::Remove, Phase::Done) if keep_data => (
            "Takt ist entfernt",
            "Einstellungen und gestoppte Zeiten liegen weiter unter %APPDATA%\\Takt, falls du Takt wieder einrichtest.".into(),
        ),
        (Kind::Remove, Phase::Done) => {
            ("Takt ist entfernt", "Auch Einstellungen, gestoppte Zeiten und der API-Schlüssel sind gelöscht.".into())
        }
    }
}

pub fn Setup() -> Element {
    let job = setup::job();
    let desktop = dioxus::desktop::window();
    let mut phase = use_signal(|| Phase::Ready);
    let mut step = use_signal(|| "");
    // Wer Takt schon eingerichtet hat, behält seine Wahl zum Start mit Windows.
    let mut options =
        use_signal(|| Options { autostart: job.installed.is_none() || setup::autostart(&job.target), desktop: false, keep_data: true });

    let leave = use_callback({
        let desktop = desktop.clone();
        move |start: bool| {
            if start {
                setup::launch(&job.target);
            }
            if job.kind == Kind::Remove {
                setup::clean_up_after_exit();
            }
            desktop.close();
        }
    });
    let run = use_callback(move |()| {
        phase.set(Phase::Working);
        let chosen = *options.peek();
        spawn(async move {
            let began = Instant::now();
            let work = tokio::task::spawn_blocking(move || match job.kind {
                Kind::Remove => setup::remove(job, chosen),
                _ => setup::install(job, chosen),
            });
            let result = work.await.unwrap_or_else(|_| Err("Der Vorgang wurde abgebrochen.".into()));
            // Geht es schneller, als man lesen kann, bleibt der Balken einen Moment stehen.
            if let Some(rest) = Duration::from_millis(1100).checked_sub(began.elapsed()) {
                tokio::time::sleep(rest).await;
            }
            match result {
                Ok(()) => phase.set(Phase::Done),
                Err(text) => phase.set(Phase::Failed(text)),
            }
            if job.kind == Kind::Update && *phase.peek() == Phase::Done {
                tokio::time::sleep(Duration::from_millis(900)).await;
                leave(true);
            }
        });
    });
    // Aus der App heraus gibt es nichts zu fragen.
    use_hook(|| {
        if job.kind == Kind::Update {
            run(());
        }
    });
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_millis(120)).await;
            if *step.peek() != setup::step() {
                step.set(setup::step());
            }
        }
    });
    // Auch wer mit Alt+F4 schließt, hinterlässt keine Kopie im Temp-Ordner.
    use_wry_event_handler(move |event, _| {
        if matches!(event, Event::WindowEvent { event: WindowEvent::CloseRequested, .. }) && job.kind == Kind::Remove {
            setup::clean_up_after_exit();
        }
    });

    let now = phase();
    let chosen = options();
    let (title, text) = words(job.kind, &now, job.installed.as_deref(), chosen.keep_data);
    let folder = job.target.display().to_string();
    let go = match (job.kind, job.installed.as_deref()) {
        (Kind::Remove, _) => "Entfernen",
        (_, Some(old)) if old != VERSION => "Aktualisieren",
        _ => "Einrichten",
    };
    let minimize = desktop.clone();

    rsx! {
        main { class: "grid h-full grid-cols-[minmax(0,1fr)_minmax(0,1fr)]",
            div { class: "drag absolute inset-x-0 top-0 h-13" }
            section { class: "flex flex-col justify-center px-12 py-12",
                Mark { class: "size-11" }
                h1 { class: "mt-6 text-[34px]/[1.08] font-semibold tracking-[-0.03em] text-balance", "{title}" }
                if !text.is_empty() {
                    p { class: "mt-3 text-[15px] text-pretty text-soft", "{text}" }
                }

                if now == Phase::Ready {
                    div { class: "mt-7 space-y-3.5",
                        if job.kind == Kind::Install {
                            label { class: "flex items-center justify-between gap-4",
                                span { class: "text-sm", "Takt mit Windows starten" }
                                Switch { label: "Mit Windows starten", checked: chosen.autostart, onchange: move |on| options.write().autostart = on }
                            }
                            label { class: "flex items-center justify-between gap-4",
                                span { class: "text-sm", "Verknüpfung auf dem Desktop" }
                                Switch { label: "Verknüpfung auf dem Desktop", checked: chosen.desktop, onchange: move |on| options.write().desktop = on }
                            }
                        } else {
                            label { class: "flex items-center justify-between gap-4",
                                span { class: "text-sm", "Einstellungen und gestoppte Zeiten behalten" }
                                Switch { label: "Daten behalten", checked: chosen.keep_data, onchange: move |on| options.write().keep_data = on }
                            }
                        }
                    }
                    p { class: "mt-5 truncate text-[13px] text-soft", title: "{folder}", "{folder}" }
                    div { class: "mt-6 flex gap-2",
                        Button { variant: Variant::Primary, class: "h-11 px-5 text-[15px]", onclick: move |_| run(()),
                            Icon { shape: if job.kind == Kind::Remove { icons::TRASH } else { icons::CHECK }, class: "size-[18px]", stroke: 2.4 }
                            "{go}"
                        }
                        Button { variant: Variant::Ghost, class: "h-11 px-4 text-[15px]", onclick: move |_| leave(false), "Abbrechen" }
                    }
                }

                if now == Phase::Working {
                    div { class: "mt-8 h-1.5 overflow-hidden rounded-full bg-ink/10", role: "progressbar", aria_label: "{title}",
                        div { class: "sweep h-full w-1/3 rounded-full bg-accent" }
                    }
                    p { class: "mt-3 text-sm text-soft", role: "status", "{step}" }
                }

                if now == Phase::Done && job.kind != Kind::Update {
                    div { class: "mt-7 flex gap-2",
                        if job.kind == Kind::Install {
                            Button { variant: Variant::Primary, class: "h-11 px-5 text-[15px]", onclick: move |_| leave(true),
                                Icon { shape: icons::PLAY, class: "size-[18px] fill-current", stroke: 1.5 }
                                "Takt starten"
                            }
                        }
                        Button {
                            variant: if job.kind == Kind::Install { Variant::Ghost } else { Variant::Primary },
                            class: "h-11 px-5 text-[15px]",
                            onclick: move |_| leave(false),
                            "Schließen"
                        }
                    }
                }

                if let Phase::Failed(problem) = &now {
                    p { role: "alert", class: "mt-3 text-[15px] text-pretty text-signal-ink", "{problem}" }
                    div { class: "mt-6 flex gap-2",
                        Button { variant: Variant::Primary, class: "h-11 px-5 text-[15px]", onclick: move |_| run(()), "Noch einmal versuchen" }
                        Button { variant: Variant::Ghost, class: "h-11 px-4 text-[15px]", onclick: move |_| leave(false), "Schließen" }
                    }
                }
            }
            PlanPicture {}
        }
        div { class: "caption on-accent",
            button { tabindex: "-1", aria_label: "Minimieren", onclick: move |_| minimize.window.set_minimized(true), "\u{e921}" }
            button { class: "close", tabindex: "-1", aria_label: "Schließen", onclick: move |_| leave(false), "\u{e8bb}" }
        }
    }
}
