//! Der Kalender: das Tagesblatt mit den Stunden, darauf die gestoppte Zeit als Blöcke. Sie lassen sich verschieben
//! und kürzen, und wer über eine freie Zeit zieht, trägt dort etwas nach.

use std::cell::Cell;
use std::rc::Rc;

use chrono::NaiveDate;
use dioxus::html::geometry::{PixelsVector2D, WheelDelta};
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use takt_core::time::{ceil_to, clock, duration, floor_to, moment_of, round_to, short_duration};
use takt_core::track::Block;
use takt_core::types::Minute;
use takt_core::workday::{Interval, fixed_slots, is_workday};

use super::{swallow_click, take_stray_click};
use crate::store::{self, LOG, NOW, PANEL, Panel, Pick, Pop, PopSide, SELECTED, STATE, Selected, ZOOM};

/// Gestoppte Zeit rastet auf fünf Minuten.
const STEP: Minute = 5;

/// Abstand über der ersten Stunde, damit deren Beschriftung Platz hat
const TOP: f64 = 12.0;
const BOTTOM: f64 = 16.0;
const MIN_SCALE: f64 = 1.2;
/// Kleiner wird eine Minute nie gezeichnet, auch wenn der ganze Tag dann nicht ins Fenster passt.
const LEAST_SCALE: f64 = 0.4;
const DAY: Minute = 24 * 60;
/// Links stehen die Uhrzeiten, rechts bleibt ein Rand: so viel vom Blatt gehört nicht den Tagen.
const LEFT: f64 = 80.0;
const RIGHT: f64 = 24.0;

/// Welche Stunden das Blatt zeigt und wie hoch eine Minute ist
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    start: Minute,
    end: Minute,
    px: f64,
}

impl Scale {
    /// Volle Stunden um die Zeitspanne, so hoch gezogen, dass der Tag das Fenster füllt. `zoom` vergrößert das:
    /// Über 1 wird jede Stunde höher, und das Blatt rollt. Unter 1 wird sie niedriger, und in den frei werdenden
    /// Platz kommen volle Stunden davor und danach, bis der ganze Tag zu sehen ist.
    fn new(start: Minute, end: Minute, height: f64, zoom: f64) -> Scale {
        let (mut start, mut end) = (floor_to(start, 60), ceil_to(end, 60).max(floor_to(start, 60) + 60));
        let room = (height - TOP - BOTTOM).max(0.0);
        let fill = |start: Minute, end: Minute| room / f64::from(end - start);
        let px = (MIN_SCALE.max(fill(start, end)) * zoom).max(LEAST_SCALE);
        // Abwechselnd eine Stunde am Abend und eine am Morgen. Der halbe Punkt fängt Rundung ab.
        let mut later = true;
        while (start > 0 || end < DAY) && f64::from(end - start + 60) * px <= room + 0.5 {
            if (later && end < DAY) || start == 0 {
                end += 60;
            } else {
                start -= 60;
            }
            later = !later;
        }
        // Was dann noch frei bleibt, füllt der Tag selbst.
        Scale { start, end, px: px.max(fill(start, end)) }
    }

    /// Der kleinste Zoom, der noch etwas ändert: Mit ihm passt der ganze Tag ins Fenster.
    fn floor(start: Minute, end: Minute, height: f64) -> f64 {
        let room = (height - TOP - BOTTOM).max(0.0);
        let usual = MIN_SCALE.max(room / f64::from((ceil_to(end, 60) - floor_to(start, 60)).max(60)));
        ((room / f64::from(DAY)).max(LEAST_SCALE) / usual).min(1.0)
    }

    fn y(self, minute: Minute) -> f64 {
        TOP + f64::from(minute - self.start) * self.px
    }

    /// Die Minute an einer Stelle des Blatts, von dessen Oberkante gemessen
    fn minute_at(self, y: f64) -> f64 {
        f64::from(self.start) + (y - TOP) / self.px
    }

    fn len(self, minutes: Minute) -> f64 {
        f64::from(minutes) * self.px
    }

    fn covers(self, minute: Minute) -> bool {
        (self.start..=self.end).contains(&minute)
    }
}

type Mounted = Signal<Option<Rc<MountedData>>>;

/// Lage des Blatts im Fenster, gemessen in dem Moment, in dem die Maus zupackt
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    left: f64,
    top: f64,
    width: f64,
}

impl Place {
    async fn of(sheet: Mounted) -> Option<Place> {
        let sheet = sheet.peek().clone()?;
        let rect = sheet.get_client_rect().await.ok()?;
        Some(Place { left: rect.origin.x, top: rect.origin.y, width: rect.size.width })
    }

    /// Über welchem der Tage steht die Maus?
    fn column(self, x: f64, columns: usize) -> Option<usize> {
        let width = (self.width - LEFT - RIGHT) / columns as f64;
        let column = ((x - self.left - LEFT) / width).floor();
        (column >= 0.0 && (column as usize) < columns).then_some(column as usize)
    }
}

/// Das Blatt mit den Stunden. Misst seine Höhe, zeichnet die Linien und die Marke für „jetzt“.
#[component]
fn Sheet(
    scale: Scale,
    /// Der Zoom, mit dem `scale` entstanden ist
    zoom: f64,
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
    // Beim Zoomen bleibt stehen, worauf die Maus zeigt, sonst die Mitte des Fensters. Dafür merkt sich das Blatt,
    // wie es vor dem Zoomen aussah.
    let trail = use_hook(|| Rc::new(Cell::new((scale, zoom))));
    let (from, was) = trail.replace((scale, zoom));
    let zoomed = was != zoom;
    let step = use_hook(|| Rc::new(Cell::new(None::<(Scale, Scale)>)));
    let aim = use_hook(|| Rc::new(Cell::new(None::<f64>)));
    if zoomed {
        step.set(Some((from, scale)));
    }
    use_effect(use_reactive((&zoom,), {
        let aim = aim.clone();
        move |_| {
            let (step, aim, frame) = (step.take(), aim.take(), frame.peek().clone());
            let (Some((from, to)), Some(frame)) = (step, frame) else { return };
            spawn(async move {
                let (Ok(rect), Ok(rolled)) = (frame.get_client_rect().await, frame.get_scroll_offset().await) else { return };
                let at = aim.map_or(rect.size.height / 2.0, |y| y - rect.origin.y);
                let top = TOP + (from.minute_at(rolled.y + at) - f64::from(to.start)) * to.px - at;
                let _ = frame.scroll(PixelsVector2D::new(0.0, top.max(0.0)), ScrollBehavior::Instant).await;
            });
        }
    }));
    let hours = (scale.start..=scale.end).step_by(60);
    rsx! {
        div {
            class: "min-h-0 flex-1 overflow-y-auto",
            onmounted: move |event| frame.set(Some(event.data())),
            // Strg und Mausrad zoomen, auch die Zweifingergeste auf dem Touchpad kommt so an.
            onwheel: move |event| {
                if !event.modifiers().ctrl() {
                    return;
                }
                event.prevent_default();
                let turned = match event.delta() {
                    WheelDelta::Pixels(by) => by.y,
                    WheelDelta::Lines(by) => by.y * 33.0,
                    WheelDelta::Pages(by) => by.y * 300.0,
                };
                aim.set(Some(event.client_coordinates().y));
                store::zoom_by((-turned.clamp(-150.0, 150.0) * 0.0018).exp());
            },
            onresize: move |event| {
                if let Ok(size) = event.get_content_box_size()
                    && *height.peek() != size.height
                {
                    height.set(size.height);
                }
            },
            if ready {
                div {
                    class: "relative flex",
                    // Beim Zoomen springen die Blöcke mit den Stundenlinien, statt ihnen nachzugleiten.
                    class: if zoomed { "zoomed" },
                    style: "height: {scale.y(scale.end) + BOTTOM}px",
                    onmounted: move |event| sheet.set(Some(event.data())),
                    for hour in hours {
                        div { key: "{hour}", "data-hour": "{hour}", class: "pointer-events-none absolute right-6 left-0 flex items-center", style: "top: {scale.y(hour)}px; height: 0",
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
fn Fixed(title: String, top: f64, height: f64, week: bool) -> Element {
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
    /// Den Beginn ziehen
    Top,
    /// Das Ende ziehen
    Bottom,
    /// Über freie Zeit ziehen, um etwas nachzutragen
    Draw,
}

/// Was die Maus gerade hält: einen Block oder, beim Nachtragen, ein Stück freie Zeit
#[derive(Clone, Debug, PartialEq)]
struct Hold {
    kind: Kind,
    /// Beim Nachtragen gibt es noch keinen Block.
    block: Option<Block>,
    /// Der Tag, an dem die Maus zupackte
    date: NaiveDate,
    side: PopSide,
    origin: (f64, f64),
    /// Lage des Blatts. Fehlt, bis es vermessen ist.
    place: Option<Place>,
    /// Tag und Zeit unter der Maus. Leer, solange es noch ein Klick sein könnte.
    to: Option<(NaiveDate, Interval)>,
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

fn key_of(block: &Block) -> String {
    format!("entry:{}:{}", block.id, block.date)
}

fn pop(block: &Block, side: PopSide) -> Selected {
    Selected { key: key_of(block), what: Pop::Entry { id: block.id, date: block.date }, side }
}

fn finish(commit: bool) {
    let Some(hold) = HOLD.write().take() else { return };
    let Some((date, span)) = hold.to else {
        // Kaum bewegt: Das war ein Klick. Ins Leere schließt er wie überall das offene Fenster.
        if let Some(block) = &hold.block {
            swallow_click();
            if commit {
                store::toggle_pop(pop(block, hold.side));
            }
        }
        return;
    };
    // Das Loslassen löst noch einen Klick aus, der nichts mehr auslösen soll.
    swallow_click();
    if !commit || span.is_empty() {
        return;
    }
    match &hold.block {
        Some(block) if (date, span) != (block.date, block.span()) => {
            store::close_pop();
            store::change_entry(block.id, date, span);
        }
        Some(_) => {}
        None => {
            store::close_pop();
            store::open_panel(Panel::Pick(Pick::New { date, span }));
        }
    }
}

/// Welche Zeit gemeint ist, wenn die Maus an dieser Stelle steht. `None`: Dort ist kein Platz.
fn target(hold: &Hold, place: Place, x: f64, y: f64, scale: Scale, dates: &[NaiveDate]) -> Option<(NaiveDate, Interval)> {
    let (log, now) = (LOG.peek(), *NOW.peek());
    let minute = scale.minute_at(y - place.top);
    let grabbed = scale.minute_at(hold.origin.1 - place.top);
    let Some(block) = &hold.block else {
        // Nachtragen geht nur in der Lücke, in der die Maus zupackte.
        let free = log.gaps(hold.date, None, now);
        let gap = free.into_iter().find(|gap| f64::from(gap.start) <= grabbed && grabbed <= f64::from(gap.end))?;
        let (first, last) = (gap.start.max(scale.start), gap.end.min(scale.end));
        let (from, to) = (round_to(grabbed.min(minute), STEP), round_to(grabbed.max(minute), STEP));
        return (first <= last).then(|| (hold.date, Interval::new(from.clamp(first, last), to.clamp(first, last))));
    };
    let len = block.end - block.start;
    if hold.kind == Kind::Move {
        // Gemacht ist gemacht: An einem Tag, der noch kommt, liegt nichts.
        let over = place.column(x, dates.len()).map(|column| dates[column]).filter(|date| *date <= now.date);
        let date = over.unwrap_or(block.date);
        let wanted = round_to(minute - (grabbed - f64::from(block.start)), STEP);
        let wanted = wanted.clamp(scale.start, (scale.end - len).max(scale.start));
        return log.place(date, wanted, len, Some(block.id), now).map(|span| (date, span));
    }
    // Die Kante folgt der Maus von dort, wo sie gegriffen wurde. Beginn und Ende reichen höchstens bis zum Nachbarn.
    let edge = if hold.kind == Kind::Top { block.start } else { block.end };
    let snapped = round_to(minute - (grabbed - f64::from(edge)), STEP).clamp(scale.start, scale.end);
    let free = log.gaps(block.date, Some(block.id), now);
    let gap = free.into_iter().find(|gap| gap.start <= block.start && block.end <= gap.end)?;
    let shortest = STEP.min(len);
    let span = if hold.kind == Kind::Top {
        Interval::new(snapped.clamp(gap.start, block.end - shortest), block.end)
    } else {
        Interval::new(block.start, snapped.clamp(block.start + shortest, gap.end))
    };
    Some((block.date, span))
}

#[component]
pub fn Record(dates: Vec<NaiveDate>, week: bool) -> Element {
    let now = NOW();
    let (state, log) = (STATE.read(), LOG.read());
    let settings = &state.settings;
    let blocks = log.blocks(&dates, now);
    let height = use_signal(|| 0.0);
    let sheet: Mounted = use_signal(|| None);

    // Das Blatt zeigt die Arbeitszeit und alles, was davor oder danach gestoppt wurde.
    // Nach Feierabend wächst es mit der Uhr, damit auch der Abend Platz zum Nachtragen hat.
    let today = dates.contains(&now.date);
    let start = blocks.iter().map(|block| block.start).fold(settings.work_start, Minute::min);
    let end = blocks.iter().map(|block| block.end).fold(settings.work_end, Minute::max);
    let (zoom, end) = (ZOOM(), if today { end.max(now.minute) } else { end });
    let scale = Scale::new(start, end, height(), zoom);
    let floor = Scale::floor(start, end, height());
    use_effect(use_reactive((&floor,), |(floor,)| store::set_zoom_floor(floor)));
    let shows_today = today && scale.covers(now.minute);
    // Läuft die Uhr seit gestern, gehört ihr Beginn nicht zu heute und lässt sich hier nicht ziehen.
    let since = log.running().map(|running| moment_of(running.since).date);

    let hold = HOLD();
    let dragged = hold.as_ref().and_then(|hold| hold.to.map(|to| (hold, to)));
    // Was gerade nachgetragen wird, bleibt sichtbar, bis feststeht, woran es war.
    let draft = match PANEL() {
        Some(Panel::Pick(Pick::New { date, span })) => Some((date, span)),
        _ => dragged.filter(|(hold, _)| hold.kind == Kind::Draw).map(|(_, to)| to),
    };
    let side = if week { PopSide::Right } else { PopSide::Bottom };
    let moving = dragged.filter(|(hold, _)| hold.kind == Kind::Move).and_then(|(hold, _)| hold.block.as_ref());
    let moving_hue = moving.as_ref().map(|block| super::hue(&block.work.ticket)).unwrap_or_default();
    let moving_title = moving.map(|block| block.work.title.clone()).unwrap_or_default();
    let gaps_of = |date: NaiveDate| {
        let free = log.gaps(date, None, now).into_iter().map(|gap| Interval::new(gap.start.max(scale.start), gap.end.min(scale.end)));
        free.filter(|gap| !gap.is_empty()).collect::<Vec<_>>()
    };

    // Beginnt erst nach ein paar Pixeln, damit ein Klick ein Klick bleibt.
    let grab = use_callback(move |(event, kind, block, date): (PointerEvent, Kind, Option<Block>, NaiveDate)| {
        if event.trigger_button() != Some(MouseButton::Primary) {
            return;
        }
        event.stop_propagation();
        let point = event.client_coordinates();
        let origin = (point.x, point.y);
        *HOLD.write() = Some(Hold { kind, block, date, side, origin, place: None, to: None });
        spawn(async move {
            let Some(place) = Place::of(sheet).await else { return };
            // Bis das Blatt vermessen ist, kann die Maus schon wieder losgelassen haben.
            let still = HOLD.peek().as_ref().is_some_and(|hold| hold.origin == origin && hold.kind == kind);
            if let Some(hold) = HOLD.write().as_mut().filter(|_| still) {
                hold.place = Some(place);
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
            // Wo kein Platz ist, bleibt der letzte gültige Stand stehen.
            let Some(to) = target(&hold, place, at.x, at.y, scale, &dates) else { return };
            if hold.to != Some(to) {
                hold.to = Some(to);
                *HOLD.write() = Some(hold);
            }
        }
    };

    rsx! {
        Sheet { scale, zoom, height, sheet, now: shows_today.then_some(now.minute), shows: "gemacht {dates.first():?} {week}",
            div { class: "grid flex-1 pr-6 pl-20", style: "grid-template-columns: repeat({dates.len()}, minmax(0, 1fr))",
                for date in dates.iter().copied() {
                    div { key: "{date}", class: "relative", class: if week { "border-l border-line px-1" },
                        if is_workday(date, settings) {
                            // Nur Hintergrund: Gestoppt wird auch in der Pause.
                            div { class: "pointer-events-none",
                                for slot in fixed_slots(date, settings) {
                                    Fixed { key: "{slot.id}{slot.start}", title: slot.title.clone(), top: scale.y(slot.start), height: scale.len(slot.end - slot.start), week }
                                }
                            }
                        }
                        // Freie Zeit, die schon vergangen ist: Hier lässt sich etwas nachtragen.
                        for gap in gaps_of(date) {
                            div {
                                key: "{gap.start}",
                                class: "absolute inset-x-0 cursor-crosshair",
                                "data-gap": "{date}",
                                style: "top: {scale.y(gap.start)}px; height: {scale.len(gap.len())}px; touch-action: none",
                                onpointerdown: move |event| grab.call((event, Kind::Draw, None, date)),
                            }
                        }
                        for block in blocks.iter().filter(|block| block.date == date) {
                            Piece {
                                key: "{block.id}",
                                block: block.clone(),
                                week,
                                // Beim Ziehen an Beginn oder Ende folgt die Kante der Maus.
                                span: dragged.filter(|(hold, _)| hold.kind != Kind::Move && hold.block.as_ref().is_some_and(|held| held.id == block.id && held.date == date)).map_or(block.span(), |(_, to)| to.1),
                                scale,
                                faded: dragged.is_some_and(|(hold, _)| hold.kind == Kind::Move && hold.block.as_ref().is_some_and(|held| held.id == block.id)),
                                held: dragged.is_some_and(|(hold, _)| hold.block.as_ref().is_some_and(|held| held.id == block.id)),
                                top_grip: !block.is_running() || since == Some(date),
                                ongrab: grab,
                            }
                        }
                        if let Some((_, (_, span))) = dragged.filter(|(hold, to)| hold.kind == Kind::Move && to.0 == date) {
                            div {
                                class: "pointer-events-none absolute z-20 overflow-hidden rounded-xl border-2 border-accent bg-tint px-3 py-1 text-sm font-medium",
                                class: if week { "inset-x-1" } else { "inset-x-0" },
                                class: "{moving_hue}",
                                "data-ghost": "{date}",
                                style: "top: {scale.y(span.start) + 1.0}px; height: {(scale.len(span.len()) - 2.0).max(28.0)}px",
                                p { class: "truncate leading-5", class: if !week { "flex gap-2.5" },
                                    span { class: "mr-1.5 text-accent-ink tabular-nums", "{clock(span.start)}" }
                                    "{moving_title}"
                                }
                            }
                        }
                        if let Some((_, span)) = draft.filter(|(day, span)| *day == date && !span.is_empty()) {
                            div {
                                class: "pointer-events-none absolute z-20 overflow-hidden rounded-xl border-2 border-dashed border-accent bg-tint/70 px-3 text-sm font-medium",
                                class: if week { "inset-x-1" } else { "inset-x-0" },
                                "data-draft": "{date}",
                                style: "top: {scale.y(span.start) + 1.0}px; height: {(scale.len(span.len()) - 2.0).max(4.0)}px",
                                if scale.len(span.len()) >= 26.0 {
                                    p { class: "flex gap-2.5 truncate py-1 leading-5",
                                        span { class: "text-accent-ink tabular-nums", "{clock(span.start)}–{clock(span.end)}" }
                                        if !week {
                                            span { class: "text-soft tabular-nums", "{duration(span.len())}" }
                                        }
                                    }
                                }
                            }
                        }
                        // Beim Ziehen an einer Kante oder über freie Zeit steht die Zeit daneben, auch wenn der Block dafür zu klein ist.
                        if let Some((_, (_, span))) = dragged.filter(|(hold, to)| hold.kind != Kind::Move && to.0 == date && !to.1.is_empty()) {
                            div {
                                class: "pointer-events-none absolute left-2 z-30 rounded-md bg-ink px-1.5 text-[13px] leading-5 font-medium whitespace-nowrap text-bg tabular-nums",
                                "data-times": "true",
                                style: if scale.y(span.start) >= 30.0 { "top: {scale.y(span.start) - 24.0}px" } else { "top: {scale.y(span.end) + 4.0}px" },
                                "{clock(span.start)}–{clock(span.end)}, {duration(span.len())}"
                            }
                        }
                        if shows_today && date == now.date {
                            div { class: "pointer-events-none absolute inset-x-0 z-10 h-0.5 rounded-full bg-signal", style: "top: {scale.y(now.minute) - 1.0}px" }
                        }
                    }
                }
            }
        }
        if let Some(hold) = &hold {
            // Liegt über allem, solange etwas gehalten wird, und bekommt so jede Mausbewegung.
            div {
                class: "fixed inset-0 z-[80]",
                class: if hold.to.is_some() && hold.kind == Kind::Move { "cursor-grabbing" },
                class: if hold.to.is_some() && hold.kind != Kind::Move { "cursor-ns-resize" },
                "data-drag": "true",
                onpointermove: moved,
                onpointerup: move |_| finish(true),
            }
        }
    }
}

/// Ein gestopptes Stück Zeit im Kalender
#[component]
fn Piece(
    block: Block,
    week: bool,
    /// Wo der Block gerade liegt. Beim Ziehen an einer Kante weicht das vom gespeicherten Stand ab.
    span: Interval,
    scale: Scale,
    faded: bool,
    held: bool,
    top_grip: bool,
    ongrab: EventHandler<(PointerEvent, Kind, Option<Block>, NaiveDate)>,
) -> Element {
    let running = block.is_running();
    let free = block.work.ticket.is_empty();
    // Sehr kurze Stücke bleiben als Strich sichtbar.
    let inner = (scale.len(span.len()) - 2.0).max(3.0);
    let one_line = inner < 48.0;
    let quiet = if running { "text-white/80" } else { "text-soft" };
    let times = format!("{}–{}", clock(span.start), clock(span.end));
    let side = if week { PopSide::Right } else { PopSide::Bottom };
    let open = SELECTED.read().as_ref().is_some_and(|selected| selected.key == key_of(&block));
    let from = if free { "ohne Ticket" } else { block.work.ticket.as_str() };
    let label = format!("{from}, {}, {times}{}", block.work.title, if running { ", läuft" } else { "" });
    let grab = |kind: Kind| {
        let block = block.clone();
        move |event: PointerEvent| ongrab.call((event, kind, Some(block.clone()), block.date))
    };
    let nudge = {
        let block = block.clone();
        move |event: KeyboardEvent| {
            let by = match event.key() {
                Key::ArrowUp => -STEP,
                Key::ArrowDown => STEP,
                _ => return,
            };
            if !event.modifiers().alt() || block.is_running() {
                return;
            }
            event.prevent_default();
            let free = LOG.peek().gaps(block.date, Some(block.id), store::moment());
            let wanted = Interval::new(block.start + by, block.end + by);
            if free.iter().any(|gap| gap.start <= wanted.start && wanted.end <= gap.end) {
                store::change_entry(block.id, block.date, wanted);
            }
        }
    };

    rsx! {
        div {
            "data-entry": "{block.id}",
            class: "tile group @container absolute z-[12]",
            // Ein Strich wäre mit der Maus kaum zu treffen: Seine Fläche zum Klicken reicht etwas darüber hinaus.
            class: if inner < 10.0 { "rounded-sm" } else { "overflow-hidden" },
            class: if (10.0..24.0).contains(&inner) { "rounded-md" },
            class: if inner >= 24.0 { "rounded-xl" },
            class: if week { "tile-week inset-x-1" } else { "inset-x-0" },
            class: if held { "held" },
            class: if faded { "opacity-35" },
            class: "{super::hue(&block.work.ticket)}",
            class: if running { "tile-on bg-accent text-white" },
            class: if !running && free { "tile-free bg-ink/10 hover:bg-ink/14" },
            class: if !running && !free { "bg-tint hover:bg-tint-hover" },
            style: "top: {scale.y(span.start) + 1.0}px; height: {inner}px; touch-action: none",
            onpointerdown: {
                let hold = grab(Kind::Move);
                move |event: PointerEvent| {
                    // Die laufende Uhr bleibt, wo sie ist. Ein Klick öffnet trotzdem ihr Fenster.
                    if running {
                        event.stop_propagation();
                    } else {
                        hold(event);
                    }
                }
            },
            // Ein schneller Klick lässt los, bevor die Fläche zum Ziehen über dem Fenster liegt.
            onpointerup: move |_| {
                if HOLD.peek().is_some() {
                    finish(true);
                }
            },

            button {
                r#type: "button",
                aria_label: "{label}",
                // Kurze Stücke haben keinen Platz für Text.
                title: if inner < 16.0 { "{label}" },
                class: "absolute inset-0 rounded-[inherit]",
                class: if inner < 10.0 { "before:absolute before:inset-x-0 before:-inset-y-1" } else { "focus-visible:outline-offset-[-3px]" },
                class: if running && inner >= 10.0 { "focus-visible:outline-white" },
                style: if open { "anchor-name: --pop" },
                onkeydown: nudge,
                // Mit der Maus öffnet das Loslassen das Fenster, mit der Tastatur dieser Klick.
                onclick: {
                    let selected = pop(&block, side);
                    move |event: MouseEvent| {
                        event.stop_propagation();
                        if !take_stray_click() {
                            store::toggle_pop(selected.clone());
                        }
                    }
                },
            }

            if inner >= 16.0 {
                div {
                    class: "pointer-events-none relative flex h-full gap-2.5",
                    class: if week { "px-2.5" } else { "px-3" },
                    class: if one_line { "items-center" } else { "py-2.5" },
                    div { class: "min-w-0 flex-1", class: if one_line { "flex items-center gap-2.5" },
                        p {
                            class: "font-medium",
                            class: if week && !one_line { "line-clamp-(--lines) break-words hyphens-auto" } else { "truncate" },
                            class: if week || inner < 24.0 { "text-[13px]" } else { "leading-5" },
                            style: "--lines: {((inner - 38.0) / 20.0).floor().max(1.0)}",
                            "{block.work.title}"
                        }
                        if !week || !one_line {
                            p {
                                class: "flex items-center gap-2 text-[13px] leading-5 whitespace-nowrap {quiet}",
                                class: if one_line { "shrink-0" } else { "min-w-0" },
                                if free {
                                    span { class: "truncate", "Ohne Ticket" }
                                } else {
                                    span { class: "truncate", "{block.work.ticket}" }
                                }
                                if running {
                                    span { "läuft" }
                                }
                                if !week && block.parts > 1 {
                                    span { class: if one_line { "hidden @2xl:inline" }, "Stück {block.part} von {block.parts}" }
                                }
                                if week && inner > 60.0 {
                                    span { class: "ml-auto hidden @[140px]:inline", "{short_duration(span.len())}" }
                                }
                            }
                        }
                    }
                    if !week {
                        div {
                            class: "flex shrink-0 gap-2.5 text-[13px] leading-5 tabular-nums {quiet}",
                            class: if one_line { "items-center" } else { "items-start" },
                            span { class: if one_line { "hidden @md:inline" }, "{duration(span.len())}" }
                            span { "{times}" }
                        }
                    }
                }
            }

            if inner >= 24.0 {
                if top_grip {
                    div {
                        class: "absolute inset-x-0 top-0 flex h-2 cursor-ns-resize justify-center opacity-0 group-hover:opacity-100",
                        title: "Beginn ändern",
                        onpointerdown: grab(Kind::Top),
                        span { class: "h-[3px] w-8 rounded-full", class: if running { "bg-white/70" } else { "bg-accent/50" } }
                    }
                }
                if !running {
                    div {
                        class: "absolute inset-x-0 bottom-0 flex h-2 cursor-ns-resize items-end justify-center opacity-0 group-hover:opacity-100",
                        title: "Ende ändern",
                        onpointerdown: grab(Kind::Bottom),
                        span { class: "h-[3px] w-8 rounded-full bg-accent/50" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ein Fenster, in dem neun Stunden mit zwei Punkten je Minute genau Platz haben
    const HEIGHT: f64 = 9.0 * 120.0 + TOP + BOTTOM;

    fn day(zoom: f64) -> Scale {
        Scale::new(8 * 60, 17 * 60, HEIGHT, zoom)
    }

    #[test]
    fn fuellt_ohne_zoom_das_fenster_mit_dem_arbeitstag() {
        assert_eq!(day(1.0), Scale { start: 8 * 60, end: 17 * 60, px: 2.0 });
        // Angebrochene Stunden zählen ganz.
        assert_eq!(Scale::new(8 * 60 + 20, 16 * 60 + 5, HEIGHT, 1.0), day(1.0));
        // Bevor das Fenster vermessen ist, gilt die kleinste lesbare Höhe.
        assert_eq!(Scale::new(8 * 60, 17 * 60, 0.0, 1.0).px, MIN_SCALE);
    }

    #[test]
    fn macht_hineingezoomt_die_stunden_hoeher_und_laesst_den_tag_wie_er_ist() {
        assert_eq!(day(2.0), Scale { start: 8 * 60, end: 17 * 60, px: 4.0 });
    }

    #[test]
    fn zeigt_herausgezoomt_stunden_davor_und_danach() {
        // Erst wenn eine ganze Stunde mehr hineinpasst, ändert sich etwas.
        assert_eq!(day(0.95), day(1.0));
        // Eine Stunde am Abend, dann eine am Morgen. Was übrig bleibt, füllt der Tag.
        assert_eq!(day(0.9), Scale { start: 8 * 60, end: 18 * 60, px: 1.8 });
        assert_eq!(day(0.8), Scale { start: 7 * 60, end: 18 * 60, px: 1080.0 / 660.0 });
        // Ist am Morgen nichts mehr übrig, wächst nur noch der Abend, und umgekehrt.
        let early = Scale::new(60, 10 * 60, HEIGHT, 0.75);
        assert_eq!((early.start, early.end), (0, 12 * 60));
    }

    #[test]
    fn endet_beim_ganzen_tag() {
        let floor = Scale::floor(8 * 60, 17 * 60, HEIGHT);
        assert_eq!(floor, 0.375);
        let whole = Scale { start: 0, end: DAY, px: 0.75 };
        assert_eq!(day(floor), whole);
        // Ein gespeicherter Wert darunter schadet nicht.
        assert_eq!(day(0.1), whole);
        // In einem kleinen Fenster bleibt die Minute lesbar: Es kommen nur so viele Stunden dazu, wie dann passen.
        let small = Scale::new(8 * 60, 17 * 60, 400.0, 0.1);
        assert_eq!((small.start, small.end), (5 * 60, 20 * 60));
        assert!(small.px >= LEAST_SCALE && small.px < 0.45);
        assert!(Scale::floor(8 * 60, 17 * 60, 400.0) < 1.0);
    }
}
