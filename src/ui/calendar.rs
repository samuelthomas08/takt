//! Der Kalender der Seite „Geplant“: Tickets als Blöcke auf dem Tagesblatt, zum Verschieben und Verlängern.

use std::cell::Cell;
use std::rc::Rc;

use chrono::NaiveDate;
use dioxus::html::geometry::PixelsVector2D;
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use takt_core::planner::{SNAP, Segment, Source};
use takt_core::time::{ceil_to, clock, floor_to, round_to, short_duration, weekday_name};
use takt_core::types::Minute;
use takt_core::view::due_label;

use super::parts::{Icon, Priority};
use super::{icons, swallow_click, take_stray_click};
use crate::store::{self, NOW, PLAN, Pop, PopSide, SELECTED, STATE, Selected};

/// Abstand über der ersten Stunde, damit deren Beschriftung Platz hat
const TOP: f64 = 12.0;
const BOTTOM: f64 = 16.0;
const MIN_SCALE: f64 = 1.2;
/// Links stehen die Uhrzeiten, rechts bleibt ein Rand: so viel vom Blatt gehört nicht den Tagen.
const LEFT: f64 = 80.0;
const RIGHT: f64 = 24.0;

/// Welche Stunden das Blatt zeigt und wie hoch eine Minute ist
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub start: Minute,
    pub end: Minute,
    pub px: f64,
}

impl Scale {
    /// Volle Stunden um die Zeitspanne, so hoch gezogen, dass der Tag das Fenster füllt
    pub fn new(start: Minute, end: Minute, height: f64) -> Scale {
        let (start, end) = (floor_to(start, 60), ceil_to(end, 60).max(floor_to(start, 60) + 60));
        Scale { start, end, px: MIN_SCALE.max((height - TOP - BOTTOM) / f64::from(end - start)) }
    }

    pub fn y(self, minute: Minute) -> f64 {
        TOP + f64::from(minute - self.start) * self.px
    }

    /// Die Minute an einer Stelle des Blatts, von dessen Oberkante gemessen
    pub fn minute_at(self, y: f64) -> f64 {
        f64::from(self.start) + (y - TOP) / self.px
    }

    pub fn len(self, minutes: Minute) -> f64 {
        f64::from(minutes) * self.px
    }

    pub fn covers(self, minute: Minute) -> bool {
        (self.start..=self.end).contains(&minute)
    }
}

pub type Mounted = Signal<Option<Rc<MountedData>>>;

/// Lage des Blatts im Fenster, gemessen in dem Moment, in dem die Maus zupackt
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f64,
    pub top: f64,
    pub width: f64,
}

impl Place {
    pub async fn of(sheet: Mounted) -> Option<Place> {
        let sheet = sheet.peek().clone()?;
        let rect = sheet.get_client_rect().await.ok()?;
        Some(Place { left: rect.origin.x, top: rect.origin.y, width: rect.size.width })
    }

    /// Über welchem der Tage steht die Maus?
    pub fn column(self, x: f64, columns: usize) -> Option<usize> {
        let width = (self.width - LEFT - RIGHT) / columns as f64;
        let column = ((x - self.left - LEFT) / width).floor();
        (column >= 0.0 && (column as usize) < columns).then_some(column as usize)
    }
}

/// Das Blatt mit den Stunden. Misst seine Höhe, zeichnet die Linien und die Marke für „jetzt“.
#[component]
pub fn Sheet(
    scale: Scale,
    height: Signal<f64>,
    sheet: Mounted,
    /// Die Minute von „jetzt“, wenn heute zu sehen ist
    now: Option<Minute>,
    /// Ändert sich dieser Text, zeigt das Blatt etwas anderes und rollt an seinen Anfang.
    shows: String,
    children: Element,
) -> Element {
    let mut frame: Mounted = use_signal(|| None);
    let ready = height() > 0.0;
    // Passt der Tag nicht ganz ins Fenster, beginnt die Ansicht kurz vor „jetzt“.
    let start = use_hook(|| Rc::new(Cell::new(0.0)));
    start.set(now.map_or(0.0, |now| scale.y(now) - height() * 0.3));
    use_effect(use_reactive((&shows, &ready), move |_| {
        let (frame, start) = (frame.peek().clone(), start.get());
        spawn(async move {
            if let Some(frame) = frame {
                let _ = frame.scroll(PixelsVector2D::new(0.0, start.max(0.0)), ScrollBehavior::Instant).await;
            }
        });
    }));
    let hours = (scale.start..=scale.end).step_by(60);
    rsx! {
        div {
            class: "min-h-0 flex-1 overflow-y-auto",
            onmounted: move |event| frame.set(Some(event.data())),
            onresize: move |event| {
                if let Ok(size) = event.get_content_box_size()
                    && *height.peek() != size.height
                {
                    height.set(size.height);
                }
            },
            if ready {
                div { class: "relative flex", style: "height: {scale.y(scale.end) + BOTTOM}px", onmounted: move |event| sheet.set(Some(event.data())),
                    for hour in hours {
                        div { key: "{hour}", class: "pointer-events-none absolute right-6 left-0 flex items-center", style: "top: {scale.y(hour)}px; height: 0",
                            span {
                                class: "w-[68px] shrink-0 pl-8 text-[13px] text-soft tabular-nums transition-opacity",
                                // Die Marke für „jetzt“ verdeckt sonst die Uhrzeit der Stunde.
                                class: if now.is_some_and(|now| scale.len((now - hour).abs()) < 18.0) { "opacity-0" },
                                "{clock(hour)}"
                            }
                            span { class: "ml-3 h-px flex-1 bg-line" }
                        }
                    }
                    {children}
                    if let Some(now) = now {
                        span {
                            class: "pointer-events-none absolute left-[22px] z-10 rounded-md bg-signal px-1.5 text-[13px] leading-5 font-semibold text-white tabular-nums",
                            style: "top: {scale.y(now) - 10.0}px",
                            "{clock(now)}"
                        }
                    }
                }
            }
        }
    }
}

/// Feste Zeit wie die Pause, schraffiert hinter den Blöcken
#[component]
pub fn Fixed(title: String, top: f64, height: f64, week: bool) -> Element {
    rsx! {
        div {
            class: "hatch absolute flex items-center overflow-hidden rounded-lg px-3 text-[13px] text-soft",
            class: if week { "inset-x-1" } else { "inset-x-0" },
            style: "top: {top + 1.0}px; height: {height - 2.0}px",
            // liegt über der Linie für „jetzt“
            span { class: "relative z-[11] truncate rounded bg-bg px-1.5 leading-[18px]", "{title}" }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Move,
    Resize,
}

/// Ein Block, den die Maus gerade hält
#[derive(Clone, Debug, PartialEq)]
struct Hold {
    kind: Kind,
    segment: Segment,
    side: PopSide,
    /// Wo die Maus zupackte
    origin: (f64, f64),
    /// Lage des Blatts und Abstand zwischen Griff und Blockbeginn in Minuten. Fehlt, bis das Blatt vermessen ist.
    place: Option<(Place, f64)>,
    /// Wohin der Block gezogen ist: Tag, Beginn, Ende. Leer, solange es noch ein Klick sein könnte.
    to: Option<(NaiveDate, Minute, Minute)>,
}

static HOLD: GlobalSignal<Option<Hold>> = Signal::global(|| None);

/// Bricht das Ziehen ab. Liefert `false`, wenn gar nichts gehalten wurde.
pub fn cancel() -> bool {
    let held = HOLD.peek().is_some();
    if held {
        finish(false);
    }
    held
}

fn pop(segment: &Segment, side: PopSide) -> Selected {
    Selected { key: segment.key.clone(), what: Pop::Ticket(segment.id.clone()), side }
}

fn finish(commit: bool) {
    let Some(hold) = HOLD.write().take() else { return };
    // Das Loslassen löst noch einen Klick aus, der das Ticketfenster nicht gleich wieder schließen soll.
    swallow_click();
    let Some((date, start, end)) = hold.to else {
        // Kaum bewegt: Das war ein Klick auf den Block.
        if commit {
            store::toggle_pop(pop(&hold.segment, hold.side));
        }
        return;
    };
    if !commit {
        return;
    }
    let id = &hold.segment.id;
    match hold.kind {
        Kind::Move => store::pin(id, date, start),
        Kind::Resize if end != hold.segment.end => {
            let planned = PLAN.peek().effort.get(id).map_or(0, |effort| effort.minutes);
            store::set_planned(id, planned + end - hold.segment.end);
        }
        Kind::Resize => {}
    }
}

/// Wohin der gehaltene Block gehört, wenn die Maus an dieser Stelle steht
fn target(hold: &Hold, (place, grab): (Place, f64), x: f64, y: f64, scale: Scale, dates: &[NaiveDate]) -> (NaiveDate, Minute, Minute) {
    let segment = &hold.segment;
    let minute = scale.minute_at(y - place.top);
    if hold.kind == Kind::Resize {
        let end = (segment.start + SNAP).max(round_to(minute, SNAP));
        return (segment.date, segment.start, end.min(scale.end));
    }
    let (state, plan, now) = (STATE.peek(), PLAN.peek(), *NOW.peek());
    let settings = &state.settings;
    let date = place.column(x, dates.len()).map_or(segment.date, |column| dates[column]);
    let earliest = if date == now.date { settings.work_start.max(floor_to(now.minute, 5)) } else { settings.work_start };
    let wanted = round_to(minute - grab, SNAP);
    let mut start = wanted.max(earliest).min(earliest.max(settings.work_end - SNAP));
    // In der Pause beginnt nichts, also gleich ihr Ende anzeigen.
    let day = plan.days.iter().find(|day| day.date == date);
    let slot = day.and_then(|day| day.fixed.iter().find(|slot| start >= slot.start && start < slot.end));
    if let Some(slot) = slot.filter(|slot| slot.end < settings.work_end) {
        start = slot.end;
    }
    let length = plan.effort.get(&segment.id).map_or(0, |effort| effort.minutes);
    (date, start, (start + length).min(settings.work_end))
}

#[component]
pub fn Timeline(dates: Vec<NaiveDate>, week: bool) -> Element {
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    let days: Vec<_> = dates.iter().filter_map(|date| plan.days.iter().find(|day| day.date == *date)).collect();
    let height = use_signal(|| 0.0);
    let sheet: Mounted = use_signal(|| None);

    let segments = || days.iter().flat_map(|day| &day.segments);
    let start = segments().map(|segment| segment.start).fold(state.settings.work_start, Minute::min);
    let end = segments().map(|segment| segment.end).fold(state.settings.work_end, Minute::max);
    let scale = Scale::new(start, end, height());
    let shows_today = dates.contains(&now.date) && scale.covers(now.minute);
    let running = segments().any(|s| s.date == now.date && !s.done && s.start <= now.minute && s.end > now.minute);
    let title_of = |id: &str| state.tickets.iter().find(|ticket| ticket.id == id).map(|ticket| ticket.title.clone()).unwrap_or_default();

    let hold = HOLD();
    let dragged = hold.as_ref().and_then(|hold| hold.to.map(|to| (hold, to)));
    let side = if week { PopSide::Right } else { PopSide::Bottom };
    // Beginnt erst nach ein paar Pixeln, damit ein Klick ein Klick bleibt.
    let grab = use_callback(move |(event, segment, kind): (PointerEvent, Segment, Kind)| {
        if event.trigger_button() != Some(MouseButton::Primary) || segment.done {
            return;
        }
        event.stop_propagation();
        let point = event.client_coordinates();
        let origin = (point.x, point.y);
        let (key, start) = (segment.key.clone(), segment.start);
        *HOLD.write() = Some(Hold { kind, segment, side, origin, place: None, to: None });
        spawn(async move {
            let Some(place) = Place::of(sheet).await else { return };
            let grab = scale.minute_at(origin.1 - place.top) - f64::from(start);
            // Bis das Blatt vermessen ist, kann die Maus schon wieder losgelassen haben.
            let still = HOLD.peek().as_ref().is_some_and(|hold| hold.segment.key == key && hold.origin == origin);
            if let Some(hold) = HOLD.write().as_mut().filter(|_| still) {
                hold.place = Some((place, grab));
            }
        });
    });
    let moved = {
        let dates = dates.clone();
        move |event: PointerEvent| {
            let Some(mut hold) = HOLD.peek().clone() else { return };
            // Außerhalb des Fensters losgelassen: Davon erfährt die App erst jetzt.
            if !event.held_buttons().contains(MouseButton::Primary) {
                return finish(false);
            }
            let at = event.client_coordinates();
            let Some(place) = hold.place else { return };
            if hold.to.is_none() && (at.x - hold.origin.0).hypot(at.y - hold.origin.1) < 5.0 {
                return;
            }
            hold.to = Some(target(&hold, place, at.x, at.y, scale, &dates));
            if *HOLD.peek() != Some(hold.clone()) {
                *HOLD.write() = Some(hold);
            }
        }
    };

    rsx! {
        Sheet { scale, height, sheet, now: shows_today.then_some(now.minute), shows: "{dates.first():?} {week}",
            div { class: "grid flex-1 pr-6 pl-20", style: "grid-template-columns: repeat({days.len()}, minmax(0, 1fr))",
                for day in days.iter() {
                    div { key: "{day.date}", class: "relative", class: if week { "border-l border-line px-1" },
                        for slot in day.fixed.iter() {
                            Fixed { key: "{slot.id}{slot.start}", title: slot.title.clone(), top: scale.y(slot.start), height: scale.len(slot.end - slot.start), week }
                        }
                        for segment in day.segments.iter() {
                            Block {
                                key: "{segment.key}{segment.done}",
                                segment: segment.clone(),
                                week,
                                top: scale.y(segment.start),
                                // Beim Verlängern folgt die Unterkante der Maus.
                                height: scale.len(dragged.filter(|(hold, _)| hold.kind == Kind::Resize && hold.segment.key == segment.key).map_or(segment.end, |(_, to)| to.2) - segment.start),
                                faded: dragged.is_some_and(|(hold, _)| hold.kind == Kind::Move && hold.segment.id == segment.id),
                                held: dragged.is_some_and(|(hold, _)| hold.segment.key == segment.key),
                                ongrab: grab,
                            }
                        }
                        if let Some((hold, (date, start, end))) = dragged.filter(|(hold, to)| hold.kind == Kind::Move && to.0 == day.date) {
                            div {
                                class: "pointer-events-none absolute z-20 overflow-hidden rounded-xl border-2 border-accent bg-tint px-3 py-1 text-sm font-medium",
                                class: if week { "inset-x-1" } else { "inset-x-0" },
                                class: "{super::hue(&hold.segment.id)}",
                                "data-ghost": "{date}",
                                style: "top: {scale.y(start) + 1.0}px; height: {(scale.len(end - start) - 2.0).max(28.0)}px",
                                p { class: "truncate leading-5", class: if !week { "flex gap-2.5" },
                                    span { class: "mr-1.5 text-accent-ink tabular-nums", "{clock(start)}" }
                                    "{title_of(&hold.segment.id)}"
                                }
                            }
                        }
                        if shows_today && !running && day.date == now.date {
                            div { class: "pointer-events-none absolute inset-x-0 z-10 h-0.5 rounded-full bg-signal", style: "top: {scale.y(now.minute) - 1.0}px" }
                        }
                    }
                }
            }
        }
        if let Some(hold) = &hold {
            // Liegt über allem, solange ein Block gehalten wird, und bekommt so jede Mausbewegung.
            div {
                class: "fixed inset-0 z-[80]",
                class: if hold.to.is_some() && hold.kind == Kind::Move { "cursor-grabbing" },
                class: if hold.to.is_some() && hold.kind == Kind::Resize { "cursor-ns-resize" },
                "data-drag": "true",
                onpointermove: moved,
                onpointerup: move |_| finish(true),
            }
        }
    }
}

#[component]
fn Block(
    segment: Segment,
    week: bool,
    top: f64,
    height: f64,
    faded: bool,
    held: bool,
    ongrab: EventHandler<(PointerEvent, Segment, Kind)>,
) -> Element {
    let now = NOW();
    let (state, plan) = (STATE.read(), PLAN.read());
    let Some(ticket) = state.tickets.iter().find(|ticket| ticket.id == segment.id) else { return rsx! {} };
    let effort = plan.effort.get(&segment.id);
    let done = segment.done;

    let today = segment.date == now.date;
    let running = today && !done && segment.start <= now.minute && segment.end > now.minute;
    let missed = today && !done && segment.end <= now.minute;
    let guess = effort.is_some_and(|effort| effort.source == Source::Default) && !done;
    let over = effort.is_some_and(|effort| effort.over);
    let due = ticket.due.filter(|_| !done).map(|due| due_label(due, now.date));
    let inner = height - 2.0;
    let one_line = inner < 48.0;
    let quiet = if running { "text-white/80" } else { "text-soft" };
    let times = format!("{}–{}", clock(segment.start), clock(segment.end));
    let passed = f64::from(now.minute - segment.start) / f64::from(segment.end - segment.start) * height;

    let side = if week { PopSide::Right } else { PopSide::Bottom };
    let open = SELECTED.read().as_ref().is_some_and(|selected| selected.key == segment.key);
    let id = segment.id.clone();
    let nudge = {
        let segment = segment.clone();
        move |event: KeyboardEvent| {
            let by = match event.key() {
                Key::ArrowUp => -SNAP,
                Key::ArrowDown => SNAP,
                _ => return,
            };
            if event.modifiers().alt() && !segment.done {
                event.prevent_default();
                store::pin(&segment.id, segment.date, segment.start + by);
            }
        }
    };
    let grab = |kind: Kind| {
        let segment = segment.clone();
        move |event: PointerEvent| ongrab.call((event, segment.clone(), kind))
    };
    let label = format!("{}, {}, {times}{}", ticket.id, ticket.title, if done { ", erledigt" } else { "" });

    rsx! {
        div {
            "data-key": "{segment.key}",
            class: "tile group @container absolute overflow-hidden",
            class: if inner < 24.0 { "rounded-md" } else { "rounded-xl" },
            class: if week { "inset-x-1" } else { "inset-x-0" },
            class: if held { "held" },
            class: if faded { "opacity-35" },
            class: if done { "border border-line bg-bg" },
            class: if !done && !running && !guess { "bg-tint hover:bg-tint-hover" },
            class: if guess && !running { "border border-dashed border-accent/55 bg-tint/45 hover:bg-tint" },
            class: if running { "beam bg-accent text-white" },
            class: "{super::hue(&ticket.id)}",
            style: "top: {top + 1.0}px; height: {inner}px; touch-action: none",
            onpointerdown: grab(Kind::Move),
            // Ein schneller Klick lässt los, bevor die Fläche zum Ziehen über dem Fenster liegt.
            onpointerup: move |_| {
                if HOLD.peek().is_some() {
                    finish(true);
                }
            },

            button {
                r#type: "button",
                aria_label: "{label}",
                class: "absolute inset-0 rounded-[inherit] focus-visible:outline-offset-[-3px]",
                class: if running { "focus-visible:outline-white" },
                style: if open { "anchor-name: --pop" },
                onkeydown: nudge,
                // Mit der Maus öffnet das Loslassen das Ticketfenster, mit der Tastatur dieser Klick.
                onclick: {
                    let selected = pop(&segment, side);
                    move |event: MouseEvent| {
                        event.stop_propagation();
                        if !take_stray_click() {
                            store::toggle_pop(selected.clone());
                        }
                    }
                },
            }

            if running {
                // Vergangene Zeit etwas dunkler, die Linie für „jetzt“ läuft hinter dem Text durch.
                span { aria_hidden: "true", class: "pointer-events-none absolute inset-x-0 top-0 border-b-2 border-signal bg-black/12", style: "height: {passed}px" }
            }

            div {
                class: "pointer-events-none relative flex h-full gap-2.5",
                class: if week { "px-2.5" } else { "px-3" },
                class: if one_line { "items-center" } else { "py-2.5" },
                if !week && inner >= 24.0 {
                    button {
                        r#type: "button",
                        aria_label: if done { "{id} wieder öffnen" } else { "{id} erledigt" },
                        class: "pointer-events-auto grid size-5 shrink-0 place-items-center rounded-full border-[1.5px] transition active:scale-90",
                        class: if done { "border-transparent bg-ink/12" },
                        class: if !done && running { "border-white/70 hover:bg-white/25" },
                        class: if !done && !running { "border-accent-ink/50 hover:bg-accent/15" },
                        onpointerdown: move |event| event.stop_propagation(),
                        onclick: {
                            let id = id.clone();
                            move |_| if done { store::reopen(&id) } else { store::complete(&id) }
                        },
                        Icon { shape: icons::CHECK, class: if done { "size-3" } else { "size-3 opacity-0 group-hover:opacity-100" }, stroke: 3.0 }
                    }
                }

                div { class: "min-w-0 flex-1", class: if one_line { "flex items-center gap-2.5" },
                    p {
                        class: "font-medium",
                        class: if week && !one_line { "line-clamp-(--lines) break-words hyphens-auto" } else { "truncate" },
                        class: if week { "text-[13px]" } else { "leading-5" },
                        class: if done { "text-soft line-through" },
                        style: "--lines: {((inner - 38.0) / 20.0).floor().max(1.0)}",
                        "{ticket.title}"
                    }
                    if !week || !one_line {
                        p {
                            class: "flex items-center gap-2 text-[13px] leading-5 whitespace-nowrap {quiet}",
                            class: if one_line { "shrink-0" } else { "min-w-0" },
                            span { class: "truncate", "{ticket.id}" }
                            if !done {
                                Priority {
                                    value: ticket.priority.clone(),
                                    class: match (running, week) {
                                        (true, true) => "[&_svg]:text-white @max-[120px]:hidden",
                                        (true, false) => "[&_svg]:text-white",
                                        (false, true) => "@max-[120px]:hidden",
                                        (false, false) => "",
                                    },
                                }
                            }
                            if let Some((text, urgent)) = due.as_ref().filter(|_| !week) {
                                span { class: if *urgent && !running { "font-medium text-signal-ink" }, "{text}" }
                            }
                            if !week && guess {
                                span { "ohne Schätzung" }
                            }
                            if !week && over {
                                span { class: if !running { "text-signal-ink" }, "Schätzung aufgebraucht" }
                            }
                            if !week && segment.parts > 1 {
                                span { class: if one_line { "hidden @2xl:inline" }, "Teil {segment.part} von {segment.parts}" }
                            }
                            if week && inner > 60.0 {
                                span { class: "ml-auto hidden @[140px]:inline", "{short_duration(segment.end - segment.start)}" }
                            }
                        }
                    }
                }

                div {
                    class: "flex shrink-0 gap-2.5 text-[13px] leading-5 tabular-nums empty:hidden {quiet}",
                    class: if one_line { "items-center" } else { "items-start" },
                    if missed {
                        span { class: "inline-flex h-5 items-center gap-1 font-medium text-signal-ink",
                            Icon { shape: icons::CIRCLE_ALERT, class: "size-4" }
                            if !week {
                                "noch offen"
                            }
                        }
                    }
                    if segment.pinned {
                        Icon { shape: icons::PIN, class: if one_line { "size-4" } else { "mt-0.5 size-4" } }
                    }
                    if !week {
                        span { "{times}" }
                    }
                }
            }

            if !done && segment.part == segment.parts && inner >= 24.0 {
                div {
                    class: "absolute inset-x-0 bottom-0 flex h-2 cursor-ns-resize justify-center opacity-0 group-hover:opacity-100",
                    title: "Dauer ändern (bis {clock(segment.end)}, {weekday_name(segment.date)})",
                    onpointerdown: grab(Kind::Resize),
                    span { class: "h-[3px] w-8 rounded-full", class: if running { "bg-white/70" } else { "bg-accent/50" } }
                }
            }
        }
    }
}
