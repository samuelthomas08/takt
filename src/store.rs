//! Der Zustand der App und alles, was ihn ändert: die Ziele des Tages, die Uhr, das Lesen aus YouTrack.
//! Was man selbst ändert, lässt sich zurücknehmen.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, TimeDelta, TimeZone, Timelike};
use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use takt_core::calendar::{self, Calendar, Event, Feed};
use takt_core::demo;
use takt_core::goals::{self, is_open, is_reached};
use takt_core::time::{clock, duration, moment_of};
use takt_core::track::{TimeLog, Work};
use takt_core::types::{Adjust, Clock, Column, FixedBlock, Goal, Minute, Moment, PlanState, Settings};
use takt_core::update::{self, Release};
use takt_core::view::{stopwatch, tracked};
use takt_core::workday::{Interval, capacity_beside, is_workday};
use takt_core::youtrack::{Board, Client, Problem, ProblemKind, Snapshot};

use crate::{badge, files, setup, system};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Noch nicht verbunden: Es zeigt sich die Startseite.
    #[default]
    New,
    Live,
    Demo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Span {
    #[default]
    Day,
    Week,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sync {
    pub mode: Mode,
    pub busy: bool,
    pub problem: Option<Problem>,
    pub last_scan: Option<DateTime<Local>>,
    pub columns: Vec<Column>,
    pub board_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub span: Span,
    /// Angezeigter Tag; `None` = heute
    pub cursor: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Time,
    Calendars,
    Tickets,
    Look,
    Youtrack,
    Update,
}

/// Wofür im Suchfenster ein Ticket gewählt wird
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    /// Die Uhr dafür starten
    Start,
    /// Zeit nachtragen
    New { date: NaiveDate, span: Interval },
    /// Einen Eintrag einem anderen Ticket zuordnen
    Change(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    Settings(Tab),
    Search,
    Pick(Pick),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pop {
    Ticket(String),
    Entry { id: u32, date: NaiveDate },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopSide {
    Right,
    Bottom,
}

/// Das geöffnete kleine Fenster und woran es hängt
#[derive(Clone, Debug, PartialEq)]
pub struct Selected {
    /// Schlüssel des Blocks oder der Listenzeile
    pub key: String,
    pub what: Pop,
    pub side: PopSide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub undo: bool,
    pub leaving: bool,
}

/// Die Uhr wurde angehalten, weil Takt oder der PC aus war.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub work: Work,
    pub at: DateTime<Local>,
    /// Der Stand davor, falls die Zeit dazwischen doch zählen soll
    before: TimeLog,
}

/// Das Feld für ein neues Kalenderabo und was daraus wurde
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subscribing {
    pub address: String,
    pub busy: bool,
    pub problem: String,
}

pub fn moment() -> Moment {
    moment_of(system::now())
}

pub static STATE: GlobalSignal<PlanState> = Signal::global(|| PlanState::new(Vec::new(), Settings::default(), Adjust::default()));
pub static LOG: GlobalSignal<TimeLog> = Signal::global(TimeLog::default);
/// Tag und Minute, ändert sich einmal je Minute
pub static NOW: GlobalSignal<Moment> = Signal::global(moment);
/// Die Uhrzeit auf die Sekunde, für die laufende Uhr
pub static TIME: GlobalSignal<DateTime<Local>> = Signal::global(system::now);
pub static SYNC: GlobalSignal<Sync> = Signal::global(Sync::default);
pub static VIEW: GlobalSignal<View> = Signal::global(View::default);
/// Wie stark der Kalender in der Höhe vergrößert ist. Bei 1 füllt der Arbeitstag das Fenster. Darunter werden die
/// Stunden kleiner, und es kommen welche davor und danach dazu.
pub static ZOOM: GlobalSignal<f64> = Signal::global(|| 1.0);
/// Kleiner geht es gerade nicht: Dann ist der ganze Tag zu sehen. Der Kalender sagt es, er kennt das Fenster.
pub static ZOOM_FLOOR: GlobalSignal<f64> = Signal::global(|| 1.0);
/// Der Zoom, wie er gespeichert wird: erst, wenn das Mausrad wieder ruht.
static ZOOM_KEPT: GlobalSignal<f64> = Signal::global(|| 1.0);
pub const ZOOM_MAX: f64 = 4.0;
/// Ein Schritt mit Taste oder Knopf
pub const ZOOM_STEP: f64 = 1.25;
pub static SELECTED: GlobalSignal<Option<Selected>> = Signal::global(|| None);
pub static PANEL: GlobalSignal<Option<Panel>> = Signal::global(|| None);
pub static TOAST: GlobalSignal<Option<Toast>> = Signal::global(|| None);
pub static CUT: GlobalSignal<Option<Cut>> = Signal::global(|| None);
pub static UPDATE: GlobalSignal<Update> = Signal::global(Update::default);
pub static CALENDARS: GlobalSignal<Vec<Calendar>> = Signal::global(Vec::new);
pub static SUBSCRIBING: GlobalSignal<Subscribing> = Signal::global(Subscribing::default);

/// Was vor einer Änderung galt
struct Past {
    adjust: Option<Adjust>,
    log: Option<TimeLog>,
}

thread_local! {
    static PAST: RefCell<Vec<Past>> = const { RefCell::new(Vec::new()) };
    static TOASTS: Cell<u64> = const { Cell::new(0) };
    /// Letztes Lebenszeichen der Uhr
    static ALIVE: Cell<Option<DateTime<Local>>> = const { Cell::new(None) };
    static LAST_ATTEMPT: Cell<Option<DateTime<Local>>> = const { Cell::new(None) };
    /// Wann zuletzt nach einem Update gesucht wurde
    static LAST_UPDATE_CHECK: Cell<Option<DateTime<Local>>> = const { Cell::new(None) };
    static SAVED: RefCell<String> = const { RefCell::new(String::new()) };
    /// Für welche festen Zeiten und Termine die Uhr schon angehalten wurde: Tag und Beginn
    static HELD: RefCell<Vec<(NaiveDate, Minute)>> = const { RefCell::new(Vec::new()) };
    /// Wann zuletzt die Kalenderabos gelesen wurden, und ob das gerade geschieht
    static LAST_CALENDARS: Cell<Option<DateTime<Local>>> = const { Cell::new(None) };
    static READING_CALENDARS: Cell<bool> = const { Cell::new(false) };
    /// Der Tag, dessen Ziele aus einem alten Stand des Boards entstanden sind, weil es sich nicht lesen ließ.
    /// Solange niemand etwas daran getan hat, schlägt Takt nach dem ersten gelungenen Lesen noch einmal vor.
    static STALE: Cell<Option<NaiveDate>> = const { Cell::new(None) };
}

// ── Zoom des Kalenders ──────────────────────────────────────────────────────

/// Vergrößert oder verkleinert den Kalender in der Höhe um einen Faktor.
pub fn zoom_by(factor: f64) {
    let floor = ZOOM_FLOOR.peek().min(1.0);
    // Gerechnet wird von dem, was gerade zu sehen ist: Ein gespeicherter Wert kann unter dem liegen, was das Fenster hergibt.
    let next = (ZOOM.peek().clamp(floor, ZOOM_MAX) * factor).clamp(floor, ZOOM_MAX);
    // Nahe an 1 rastet es ein, damit „so wie vorher“ leicht zu treffen ist.
    set_zoom(if (next - 1.0).abs() < 0.03 { 1.0 } else { next });
}

pub fn reset_zoom() {
    set_zoom(1.0);
}

fn set_zoom(zoom: f64) {
    if *ZOOM.peek() == zoom {
        return;
    }
    *ZOOM.write() = zoom;
    spawn_forever(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if *ZOOM.peek() == zoom && *ZOOM_KEPT.peek() != zoom {
            *ZOOM_KEPT.write() = zoom;
        }
    });
}

/// Der Kalender meldet, wie weit sich im Moment herauszoomen lässt.
pub fn set_zoom_floor(floor: f64) {
    if *ZOOM_FLOOR.peek() != floor {
        *ZOOM_FLOOR.write() = floor;
    }
}

// ── Meldungen und Rückgängig ────────────────────────────────────────────────

pub fn toast(text: impl Into<String>, undo: bool) {
    let id = TOASTS.get() + 1;
    TOASTS.set(id);
    *TOAST.write() = Some(Toast { id, text: text.into(), undo, leaving: false });
    spawn_forever(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let shown = |toast: &Option<Toast>| toast.as_ref().is_some_and(|toast| toast.id == id);
        if !shown(&TOAST.peek()) {
            return;
        }
        if let Some(toast) = TOAST.write().as_mut() {
            toast.leaving = true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        if shown(&TOAST.peek()) {
            *TOAST.write() = None;
        }
    });
}

pub fn dismiss_toast() {
    if TOAST.peek().is_some() {
        *TOAST.write() = None;
    }
}

fn remember(adjust: Option<Adjust>, log: Option<TimeLog>) {
    PAST.with_borrow_mut(|past| {
        if past.len() >= 30 {
            past.remove(0);
        }
        past.push(Past { adjust, log });
    });
}

fn adjust_now() -> Adjust {
    STATE.peek().adjust.clone()
}

/// Was Ziele und Listen von der Uhr erfahren. Auf die volle Minute gerechnet, wie alles, was die Oberfläche zeigt.
pub fn clock_of(log: &TimeLog) -> Clock {
    let time = system::now();
    log.clock(time.with_second(0).and_then(|time| time.with_nanosecond(0)).unwrap_or(time))
}

pub fn undo() {
    let Some(last) = PAST.with_borrow_mut(Vec::pop) else { return };
    STALE.set(None);
    dismiss_toast();
    if let Some(adjust) = last.adjust {
        STATE.write().adjust = adjust;
    }
    if let Some(log) = last.log {
        *LOG.write() = log;
        save_log();
    }
    close_pop();
    // Der Stand von eben kann älter sein als die Ziele von heute.
    ensure_goals();
}

/// Öffnet ein Ticketfenster. Ein zweiter Klick auf denselben Auslöser schließt es wieder.
pub fn toggle_pop(selected: Selected) {
    let same = SELECTED.peek().as_ref().is_some_and(|open| open.key == selected.key);
    *SELECTED.write() = (!same).then_some(selected);
}

pub fn close_pop() {
    if SELECTED.peek().is_some() {
        *SELECTED.write() = None;
    }
}

pub fn open_panel(panel: Panel) {
    close_pop();
    *PANEL.write() = Some(panel);
}

pub fn close_panel() {
    if PANEL.peek().is_some() {
        *PANEL.write() = None;
    }
}

// ── Abhaken und Ziele ───────────────────────────────────────────────────────

fn act(message: String, change: impl FnOnce(&mut PlanState, Moment)) {
    let now = moment();
    turn_day(now);
    // Ab hier hat die Person selbst Hand angelegt: Von sich aus ändert Takt die Ziele von heute nicht mehr.
    STALE.set(None);
    let before = adjust_now();
    change(&mut STATE.write(), now);
    set_now(now);
    remember(Some(before), None);
    toast(message, true);
}

/// Stellt die Minute nach, damit alles vom genauen Stand ausgeht. Den Tag wechselt nur `turn_day`.
fn set_now(now: Moment) {
    if NOW.peek().date == now.date && *NOW.peek() != now {
        *NOW.write() = now;
    }
}

/// Hakt ein Ticket ab. Läuft die Uhr gerade dafür, hält sie an.
pub fn complete(id: &str) {
    let time = system::now();
    turn_day(moment_of(time));
    let before = adjust_now();
    let log = LOG.peek().running().is_some_and(|running| running.work.ticket == id).then(|| LOG.peek().clone());
    if log.is_some() {
        LOG.write().stop(time);
        save_log();
    }
    STATE.write().complete(id, time.date_naive());
    set_now(moment_of(time));
    remember(Some(before), log);
    toast(format!("{id} erledigt"), true);
}

pub fn reopen(id: &str) {
    act(format!("{id} wieder offen"), |state, _| state.reopen(id));
}

/// Wie viel vom Tag noch zu füllen ist: die Arbeitszeit ohne feste Zeiten, ohne die Termine, die noch kommen, und ohne
/// das, was heute schon gestoppt ist.
fn day_budget(settings: &Settings, log: &TimeLog, now: Moment) -> Minute {
    let mut events = events_on(now.date);
    events.retain(|event| event.start >= now.minute);
    capacity_beside(now.date, settings, &events) - tracked(&log.blocks(&[now.date], now))
}

/// Was Takt für heute vorschlägt. `keep` bleibt, wie es ist, und steht vorn.
fn proposal(keep: &[Goal]) -> Vec<Goal> {
    let (state, log, now) = (STATE.peek(), LOG.peek(), moment());
    goals::propose(&state, &clock_of(&log), now.date, day_budget(&state.settings, &log, now), keep)
}

/// Hat heute noch keine Ziele, schlägt Takt welche vor. Das geschieht für jeden Tag nur einmal: Was danach in der
/// Liste steht, ändert nur noch die Person. Was sie sich zuletzt selbst vorgenommen und nicht erreicht hat, kommt mit.
fn ensure_goals() {
    let today = moment().date;
    if SYNC.peek().mode == Mode::New || STATE.peek().has_goals(today) {
        return;
    }
    let keep = goals::carried(&STATE.peek(), today);
    let goals = proposal(&keep);
    // Ohne Vorschlag bleibt der Tag offen: Vielleicht bringt das nächste Lesen des Boards etwas.
    if !goals.is_empty() {
        STATE.write().set_goals(today, goals);
    }
}

/// Nimmt sich ein Ticket für heute vor. Geht nur mit einem, das noch offen ist.
pub fn add_goal(id: &str) {
    // Vor dem ersten Lesen des Tages: Der Vorschlag von Takt soll nicht ausfallen, weil jemand schneller war.
    ensure_goals();
    let today = moment().date;
    let fits = {
        let state = STATE.peek();
        let open = state.tickets.iter().any(|ticket| ticket.id == id && is_open(ticket, &state.settings, &state.adjust));
        open && !state.goals_of(today).iter().any(|goal| goal.id == id)
    };
    if fits {
        act(format!("{id} ist Ziel für heute"), |state, now| {
            state.add_goal(now.date, id);
        });
    }
}

pub fn remove_goal(id: &str) {
    if STATE.peek().goals_of(moment().date).iter().any(|goal| goal.id == id) {
        act(format!("{id} ist kein Ziel mehr"), |state, now| {
            state.remove_goal(now.date, id);
        });
    }
}

/// Schlägt die Ziele für heute neu vor. Was schon erreicht ist und was man sich selbst vorgenommen hat, bleibt.
/// Ersetzt werden nur die Vorschläge von Takt, die noch offen sind.
pub fn propose_goals() {
    // Der erste Vorschlag des Tages gehört nicht zu dem, was sich zurücknehmen lässt.
    ensure_goals();
    let today = moment().date;
    let (current, keep) = {
        let state = STATE.peek();
        let current = state.goals_of(today).to_vec();
        let keep: Vec<Goal> = current.iter().filter(|goal| goal.own || is_reached(goal, &state)).cloned().collect();
        (current, keep)
    };
    let goals = proposal(&keep);
    if goals == current {
        // Hat sich nichts getan, gibt es auch nichts zurückzunehmen.
        let suggested = goals.len() > keep.len();
        return toast(if suggested { "Ziele neu vorgeschlagen" } else { "Für heute gibt es nichts vorzuschlagen." }, false);
    }
    act("Ziele neu vorgeschlagen".into(), |state, now| state.set_goals(now.date, goals));
}

pub fn save_settings(draft: Settings) {
    let address = Board::parse(&draft.board_url).map(|board| board.address());
    let settings = Settings { board_url: address.unwrap_or_else(|_| draft.board_url.trim().into()), ..draft };
    // Anderes Board oder anderes Feld: Die Schätzungen müssen neu gelesen werden.
    let reread = {
        let old = &STATE.peek().settings;
        old.board_url != settings.board_url || old.estimate_field != settings.estimate_field
    };
    STATE.write().settings = settings;
    if reread {
        scan();
    }
}

// ── Die Uhr ─────────────────────────────────────────────────────────────────

fn save_log() {
    if SYNC.peek().mode != Mode::Demo {
        files::save_times(&LOG.peek());
        files::save_alive(system::now());
    }
}

/// Ändert die gestoppten Zeiten. Hat sich nichts getan, gibt es auch nichts zurückzunehmen.
fn track(change: impl FnOnce(&mut TimeLog, DateTime<Local>)) -> bool {
    let before = LOG.peek().clone();
    change(&mut LOG.write(), system::now());
    if *LOG.peek() == before {
        return false;
    }
    settle_hues();
    if CUT.peek().is_some() {
        *CUT.write() = None;
    }
    remember(None, Some(before));
    save_log();
    show_badge();
    true
}

pub fn start(work: Work) {
    let label = work.label().to_string();
    if track(|log, time| log.start(work, time)) {
        toast(format!("Die Uhr läuft für {label}"), true);
    }
}

pub fn pause() {
    let Some(running) = LOG.peek().running().cloned() else { return };
    // Gemeldet wird, was wirklich im Kalender landet: ganze Minuten von Uhrzeit zu Uhrzeit.
    let booked = || LOG.peek().entries().iter().map(|entry| entry.span().len()).sum::<Minute>();
    let before = booked();
    if track(|log, time| {
        log.stop(time);
    }) {
        let minutes = booked() - before;
        let text = if minutes >= 1 {
            format!("{} für {} gestoppt", duration(minutes), running.work.label())
        } else {
            "Unter einer Minute, nichts eingetragen".into()
        };
        toast(text, true);
    }
}

/// Beginnt eine feste Zeit wie die Pause oder ein Termin, endet die Arbeit am Ticket dort. Das geschieht je Beginn nur
/// einmal: Wer es zurücknimmt, will durcharbeiten.
fn pause_for_fixed(time: DateTime<Local>) {
    if LOG.peek().running().is_none() {
        return;
    }
    let today = time.date_naive();
    let mut fixed = Vec::new();
    {
        let settings = &STATE.peek().settings;
        // An freien Tagen gibt es keine festen Zeiten, der Kalender zeigt dort auch keine. Termine gelten immer.
        if settings.pause_at_fixed && is_workday(today, settings) {
            fixed.extend(settings.fixed.iter().cloned());
        }
        if settings.pause_at_events {
            let block = |Event { start, end, title, .. }| FixedBlock { id: String::new(), title, days: (1..=7).collect(), start, end };
            fixed.extend(events_on(today).into_iter().map(block));
        }
    }
    HELD.with_borrow(|held| fixed.retain(|block| !held.contains(&(today, block.start))));
    let Some(block) = LOG.peek().fixed_begun(&fixed, time).cloned() else { return };
    HELD.with_borrow_mut(|held| {
        held.retain(|(date, _)| *date == today);
        held.push((today, block.start));
    });
    let label = LOG.peek().running().map(|running| running.work.label().to_string()).unwrap_or_default();
    if track(|log, _| {
        log.pause_for_fixed(&fixed, time);
    }) {
        toast(format!("{}: Uhr für {label} angehalten", block.title), true);
    }
}

/// Macht mit dem weiter, woran zuletzt gearbeitet wurde.
pub fn resume() {
    let latest = LOG.peek().latest().map(|entry| entry.work.clone());
    if let Some(work) = latest {
        start(work);
    }
}

pub fn toggle_clock() {
    if LOG.peek().running().is_some() { pause() } else { resume() }
}

pub fn add_entry(date: NaiveDate, span: Interval, work: Work) {
    let label = work.label().to_string();
    if track(|log, _| {
        log.add(date, span, work);
    }) {
        toast(format!("{label} von {} bis {} eingetragen", clock(span.start), clock(span.end)), true);
    }
}

pub fn change_entry(id: u32, date: NaiveDate, span: Interval) {
    if track(|log, _| log.change(id, date, span)) {
        toast("Zeit geändert", true);
    }
}

pub fn reassign_entry(id: u32, work: Work) {
    let label = work.label().to_string();
    if track(|log, _| log.reassign(id, work)) {
        toast(format!("Eintrag gehört jetzt zu {label}"), true);
    }
}

pub fn remove_entry(id: u32) {
    if track(|log, _| log.remove(id)) {
        toast("Eintrag gelöscht", true);
    }
}

/// Führt aus, wofür im Suchfenster gewählt wurde.
pub fn picked(pick: Pick, work: Work) {
    match pick {
        Pick::Start => start(work),
        Pick::New { date, span } => add_entry(date, span, work),
        Pick::Change(id) => reassign_entry(id, work),
    }
}

/// Die Zeit, in der Takt aus war, zählt doch: Die Uhr läuft durchgehend weiter.
pub fn mend_cut() {
    let Some(cut) = CUT.write().take() else { return };
    let before = std::mem::replace(&mut *LOG.write(), cut.before);
    remember(None, Some(before));
    save_log();
    toast(format!("Die Uhr für {} läuft durchgehend weiter", cut.work.label()), true);
}

pub fn accept_cut() {
    *CUT.write() = None;
}

/// Endet die Uhr, weil lange kein Lebenszeichen kam? Dann bleibt ein Hinweis mit dem Stand davor.
fn check_alive(time: DateTime<Local>) {
    let alive = ALIVE.replace(Some(time)).unwrap_or(time);
    if time - alive < TimeDelta::minutes(1) || LOG.peek().running().is_none() {
        return;
    }
    let before = LOG.peek().clone();
    let cut = LOG.write().interrupt(alive, time);
    if let Some(running) = cut {
        *CUT.write() = Some(Cut { work: running.work, at: alive.max(running.since), before });
        save_log();
    }
}

// ── Kalenderabos ────────────────────────────────────────────────────────────

/// Die Termine eines Tages aus allen Abos
pub fn events_on(date: NaiveDate) -> Vec<Event> {
    calendar::on(&CALENDARS.peek(), date)
}

/// Die Beispieltermine gehören nicht auf die Platte.
fn save_calendars() {
    if SYNC.peek().mode != Mode::Demo {
        files::save_calendars(&CALENDARS.peek());
    }
}

/// Liest ein Abo, oder rechnet die Termine aus der aufgehobenen Datei neu aus: Serien laufen jeden Tag weiter.
async fn fetch(calendar: Calendar) -> Result<Feed, Problem> {
    let today = moment().date;
    let work = tokio::task::spawn_blocking(move || {
        if calendar.file.is_empty() {
            return calendar::fetch(&calendar.address, today);
        }
        let lost = || Problem::new(ProblemKind::Other, "Die eingelesene Datei ist nicht mehr da. Wähle sie noch einmal aus.");
        files::load_calendar_copy(&calendar.id).and_then(|text| calendar::read_around(&text, today)).ok_or_else(lost)
    });
    work.await.unwrap_or_else(|_| Err(Problem::new(ProblemKind::Other, "Das Lesen wurde abgebrochen.")))
}

/// Liest alle Kalender neu. Klappt es bei einem nicht, bleiben seine Termine vom letzten Mal.
pub fn read_calendars() {
    if SYNC.peek().mode != Mode::Live || CALENDARS.peek().is_empty() || READING_CALENDARS.replace(true) {
        return;
    }
    LAST_CALENDARS.set(Some(system::now()));
    let list: Vec<_> = CALENDARS.peek().iter().map(|calendar| Calendar { events: Vec::new(), ..calendar.clone() }).collect();
    spawn_forever(async move {
        for calendar in list {
            let id = calendar.id.clone();
            let result = fetch(calendar).await;
            // Inzwischen kann das Abo entfernt sein.
            let Some(at) = CALENDARS.peek().iter().position(|calendar| calendar.id == id) else { continue };
            let mut calendar = CALENDARS.peek()[at].clone();
            match result {
                Ok(feed) => {
                    calendar.events = feed.events;
                    // Eine Datei wird nicht neuer, auch wenn Takt sie neu durchrechnet.
                    if calendar.file.is_empty() {
                        calendar.last_read = Some(system::now().timestamp_millis());
                    }
                    calendar.problem.clear();
                }
                Err(problem) => {
                    // Fehlendes Netz geht vorbei. Alles andere sagt Takt einmal, sonst fehlen Termine, ohne dass es auffällt.
                    if problem.kind != ProblemKind::Offline && calendar.problem.is_empty() {
                        toast(format!("Der Kalender „{}“ ließ sich nicht lesen", calendar.name), false);
                    }
                    calendar.problem = problem.detail;
                }
            }
            CALENDARS.write()[at] = calendar;
        }
        save_calendars();
        READING_CALENDARS.set(false);
    });
}

/// Nimmt die Adresse aus dem Feld in den Einstellungen als neues Abo auf, sobald sie sich lesen lässt.
pub fn subscribe() {
    if SUBSCRIBING.peek().busy || SYNC.peek().mode != Mode::Live {
        return;
    }
    let typed = SUBSCRIBING.peek().address.clone();
    let address = calendar::address(&typed).and_then(|address| {
        let known = CALENDARS.peek().iter().any(|calendar| calendar.address == address);
        if known { Err(Problem::new(ProblemKind::Other, "Diesen Kalender hast du schon abonniert.")) } else { Ok(address) }
    });
    let address = match address {
        Ok(address) => address,
        Err(problem) => return SUBSCRIBING.write().problem = problem.detail,
    };
    *SUBSCRIBING.write() = Subscribing { address: typed, busy: true, problem: String::new() };
    spawn_forever(async move {
        match fetch(Calendar { address: address.clone(), ..Calendar::default() }).await {
            Ok(feed) => {
                let now = system::now().timestamp_millis();
                let name = feed.name.clone();
                CALENDARS.write().push(Calendar {
                    id: format!("kalender-{now}"),
                    name: feed.name,
                    address,
                    events: feed.events,
                    last_read: Some(now),
                    ..Calendar::default()
                });
                save_calendars();
                *SUBSCRIBING.write() = Subscribing::default();
                toast(format!("Kalender „{name}“ abonniert"), false);
            }
            Err(problem) => {
                let mut subscribing = SUBSCRIBING.write();
                subscribing.busy = false;
                subscribing.problem = problem.detail;
            }
        }
    });
}

/// Was in einer Kalenderdatei steht: ihr Name, ihr Text und die Termine daraus
fn open_calendar(path: &Path, today: NaiveDate) -> Result<(String, String, Feed), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let unreadable = |_| format!("„{name}“ lässt sich nicht öffnen.");
    if std::fs::metadata(path).map_err(unreadable)?.len() > calendar::MAX_BODY {
        return Err(format!("„{name}“ ist zu groß für eine Kalenderdatei."));
    }
    let text = calendar::decode(&std::fs::read(path).map_err(unreadable)?);
    let mut feed = calendar::read_around(&text, today)
        .ok_or_else(|| format!("„{name}“ ist keine Kalenderdatei. Gebraucht wird eine mit der Endung „.ics“."))?;
    if feed.name.is_empty() {
        feed.name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    }
    Ok((name, text, feed))
}

/// Liest eine Kalenderdatei ein, die man auswählt. `replace` nennt den Kalender, dessen Stand sie ablöst.
pub fn import_calendar(replace: Option<String>) {
    if SUBSCRIBING.peek().busy || SYNC.peek().mode != Mode::Live {
        return;
    }
    SUBSCRIBING.write().problem.clear();
    spawn_forever(async move {
        let Some(path) = system::pick_calendar_file().await else { return };
        let today = moment().date;
        let work = tokio::task::spawn_blocking(move || open_calendar(&path, today)).await;
        let added = work.unwrap_or_else(|_| Err("Das Lesen wurde abgebrochen.".into())).and_then(|read| keep_calendar(read, replace));
        match added {
            Ok(text) => toast(text, false),
            Err(problem) => SUBSCRIBING.write().problem = problem,
        }
    });
}

fn keep_calendar((file, text, feed): (String, String, Feed), replace: Option<String>) -> Result<String, String> {
    let known = |calendar: &Calendar| !calendar.file.is_empty() && files::load_calendar_copy(&calendar.id).as_deref() == Some(&text);
    if CALENDARS.peek().iter().any(known) {
        return Err(format!("Den Inhalt von „{file}“ kennt Takt schon."));
    }
    let now = system::now().timestamp_millis();
    // Inzwischen kann der Kalender entfernt sein, dann kommt die Datei als neuer dazu.
    let at = replace.and_then(|id| CALENDARS.peek().iter().position(|calendar| calendar.id == id));
    let id = at.map_or_else(|| format!("kalender-{now}"), |at| CALENDARS.peek()[at].id.clone());
    files::save_calendar_copy(&id, &text).map_err(|_| format!("„{file}“ ließ sich nicht speichern."))?;
    let name = feed.name.clone();
    let calendar = Calendar { id, name: feed.name, file, events: feed.events, last_read: Some(now), ..Calendar::default() };
    match at {
        Some(at) => CALENDARS.write()[at] = calendar,
        None => CALENDARS.write().push(calendar),
    }
    save_calendars();
    Ok(format!("Kalender „{name}“ eingelesen"))
}

pub fn unsubscribe(id: &str) {
    if CALENDARS.peek().iter().any(|calendar| calendar.id == id && !calendar.file.is_empty()) {
        files::remove_calendar_copy(id);
    }
    CALENDARS.write().retain(|calendar| calendar.id != id);
    save_calendars();
}

/// Liest das Board und die Kalender neu.
pub fn refresh() {
    scan();
    read_calendars();
}

// ── YouTrack lesen ──────────────────────────────────────────────────────────

const NO_KEY: &str = "Es fehlt noch dein API-Schlüssel.";

fn board() -> Result<Board, Problem> {
    Board::parse(&STATE.peek().settings.board_url)
}

pub fn has_key() -> bool {
    board().is_ok_and(|board| files::load_key(&board).is_some())
}

pub fn ticket_url(id: &str) -> Option<String> {
    (SYNC.peek().mode == Mode::Live).then(|| board().ok().map(|board| board.ticket_url(id)))?
}

async fn read(board: Board, key: String) -> Result<Snapshot, Problem> {
    let field = STATE.peek().settings.estimate_field.clone();
    let work = tokio::task::spawn_blocking(move || Client::new(&board, &key)?.read(&field));
    work.await.unwrap_or_else(|_| Err(Problem::new(ProblemKind::Other, "Das Lesen wurde abgebrochen.")))
}

fn apply(snapshot: Snapshot) {
    let time = system::now();
    let today = moment().date;
    {
        let mut state = STATE.write();
        state.tickets = snapshot.tickets;
        state.confirm_goals(today);
        // Ziele aus dem Stand von gestern, an denen noch niemand etwas getan hat, entstehen jetzt neu.
        if STALE.take() == Some(today) {
            state.clear_goals(today);
        }
    }
    settle_hues();
    {
        let mut sync = SYNC.write();
        sync.columns = snapshot.columns;
        sync.board_name = snapshot.name;
        sync.last_scan = Some(time);
        sync.problem = None;
    }
    // Die Ziele eines neuen Tages entstehen aus dem Board, wie es jetzt ist.
    ensure_goals();
}

/// Das Lesen ist gescheitert: Der letzte Stand bleibt, und aus ihm entstehen auch die Ziele eines neuen Tages.
fn fail(problem: Problem) {
    SYNC.write().problem = Some(problem);
    let today = moment().date;
    let open = !STATE.peek().has_goals(today);
    ensure_goals();
    if open && STATE.peek().has_goals(today) {
        STALE.set(Some(today));
    }
}

/// Liest das Board neu, falls Takt verbunden ist und nicht schon liest.
pub fn scan() {
    if SYNC.peek().busy || SYNC.peek().mode != Mode::Live {
        return;
    }
    LAST_ATTEMPT.set(Some(system::now()));
    let ready = board().and_then(|board| {
        let key = files::load_key(&board).ok_or_else(|| Problem::new(ProblemKind::Key, NO_KEY))?;
        Ok((board, key))
    });
    let (board, key) = match ready {
        Ok(ready) => ready,
        Err(problem) => return fail(problem),
    };
    SYNC.write().busy = true;
    spawn_forever(async move {
        let result = read(board, key).await;
        match result {
            Ok(snapshot) => apply(snapshot),
            Err(problem) => fail(problem),
        }
        SYNC.write().busy = false;
    });
}

/// Verbindet mit einem Board. Ein leerer Schlüssel heißt: den gespeicherten nehmen.
pub fn connect(address: String, typed_key: String) {
    if SYNC.peek().busy {
        return;
    }
    {
        let mut sync = SYNC.write();
        sync.busy = true;
        sync.problem = None;
    }
    spawn_forever(async move {
        if let Err(problem) = try_connect(&address, typed_key.trim()).await {
            SYNC.write().problem = Some(problem);
        }
        SYNC.write().busy = false;
    });
}

async fn try_connect(address: &str, typed_key: &str) -> Result<(), Problem> {
    let board = Board::parse(address)?;
    let stored = || files::load_key(&board).ok_or_else(|| Problem::new(ProblemKind::Key, NO_KEY));
    let key = if typed_key.is_empty() { stored()? } else { typed_key.to_string() };
    let snapshot = read(board.clone(), key.clone()).await?;
    if !typed_key.is_empty() {
        files::save_key(&board, &key).map_err(|detail| Problem::new(ProblemKind::Other, detail))?;
    }

    let address = board.address();
    let mode = SYNC.peek().mode;
    let same = mode == Mode::Live && STATE.peek().settings.board_url == address;
    if mode == Mode::Demo {
        load_log();
    }
    {
        let mut state = STATE.write();
        state.settings.board_url = address;
        if !same {
            state.tickets.clear();
            state.adjust = Adjust::default();
            PAST.with_borrow_mut(Vec::clear);
        }
    }
    SYNC.write().mode = Mode::Live;
    apply(snapshot);
    read_calendars();
    reset_view();
    toast(format!("Verbunden mit {}", SYNC.peek().board_name), false);
    Ok(())
}

fn reset_view() {
    let view = *VIEW.peek();
    *VIEW.write() = View { cursor: None, ..view };
    close_pop();
    close_panel();
}

/// Ein anderes Board oder keines mehr: Abgehaktes und Ziele gelten nicht weiter. Die Einstellungen bleiben.
fn reset_state(tickets: Vec<takt_core::types::Ticket>) {
    let settings = STATE.peek().settings.clone();
    *STATE.write() = PlanState::new(tickets, settings, Adjust::default());
    PAST.with_borrow_mut(Vec::clear);
}

/// Was die Anzeige im Infobereich zeigt: die laufende Zeit, und beim Überfahren die Aufgabe dazu.
fn badge_status() -> badge::Status {
    let (log, time) = (LOG.peek(), system::now());
    let now = moment_of(time);
    let today = tracked(&log.blocks(&[now.date], now));
    let resume = log.latest().map(|entry| entry.work.label().to_string()).unwrap_or_default();
    let Some(running) = log.running() else {
        let note = if resume.is_empty() { String::new() } else { format!("zuletzt {resume}") };
        return match today {
            0 => badge::Status { time: "Takt".into(), title: "Keine Uhr läuft".into(), note, resume, ..badge::Status::default() },
            _ => badge::Status {
                time: stopwatch(i64::from(today) * 60).0,
                title: "heute gestoppt".into(),
                note,
                resume,
                ..badge::Status::default()
            },
        };
    };
    let work = &running.work;
    badge::Status {
        running: true,
        time: stopwatch((time - running.since).num_seconds()).0,
        colour: badge::HUE_COLOURS[usize::from(STATE.peek().settings.hue_of(&work.ticket))],
        ticket: work.ticket.clone(),
        title: work.title.clone(),
        note: format!("seit {}", clock(moment_of(running.since).minute)),
        resume,
    }
}

/// Bringt die Anzeige am Bildschirm auf den Stand. Sie vertritt das Fenster: Steht es vorn, tritt sie zurück.
pub fn show_badge() {
    if badge::installed() {
        badge::show(badge_status(), STATE.peek().settings.keep_running && !crate::window::in_front());
    }
}

/// Jedes Projekt, das auf dem Board oder in den gestoppten Zeiten vorkommt, bekommt einmal eine Farbe.
fn settle_hues() {
    let mut settings = STATE.peek().settings.clone();
    let added = {
        let (state, log) = (STATE.peek(), LOG.peek());
        let board = state.tickets.iter().map(|ticket| ticket.id.as_str());
        let tracked = log.entries().iter().map(|entry| entry.work.ticket.as_str());
        let running = log.running().map(|running| running.work.ticket.as_str());
        settings.settle_hues(board.chain(tracked).chain(running))
    };
    if added {
        STATE.write().settings.hues = settings.hues;
    }
}

/// Löscht den Schlüssel und kehrt zur Startseite zurück. Die gestoppten Zeiten bleiben.
pub fn disconnect() {
    if let Ok(board) = board() {
        let _ = files::save_key(&board, "");
    }
    leave();
}

/// Zurück zur Startseite, zum Beispiel aus den Beispieldaten heraus
pub fn leave() {
    if SYNC.peek().mode == Mode::Demo {
        load_log();
    }
    reset_state(Vec::new());
    *SYNC.write() = Sync::default();
    reset_view();
}

pub fn start_demo() {
    let time = system::now();
    reset_state(demo::tickets(time.date_naive()));
    *CALENDARS.write() = vec![demo::calendar(time.date_naive())];
    *LOG.write() = demo::log(time, &STATE.peek().settings);
    *CUT.write() = None;
    *SYNC.write() = Sync { mode: Mode::Demo, columns: demo::columns(), board_name: "Beispiel".into(), ..Sync::default() };
    settle_hues();
    ensure_goals();
    reset_view();
}

// ── Updates ─────────────────────────────────────────────────────────────────

/// Was Takt über neuere Fassungen weiß
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    /// Noch nicht gesucht
    #[default]
    Unknown,
    Checking,
    /// Es gibt nichts Neueres.
    Current,
    /// Die Suche ist gescheitert, etwa ohne Netz.
    Problem(String),
    Available(Release),
    /// Das Setup wird geladen, so viele Prozent sind da.
    Loading(Release, u8),
    Failed(Release, String),
}

impl Update {
    /// Die neuere Fassung, falls eine bekannt ist
    pub fn release(&self) -> Option<&Release> {
        match self {
            Update::Available(release) | Update::Loading(release, _) | Update::Failed(release, _) => Some(release),
            _ => None,
        }
    }
}

static LOADED: AtomicU64 = AtomicU64::new(0);

/// Wo Takt nach Updates fragt. Beim Entwickeln nirgends, außer ein Test nennt mit `TAKT_UPDATE` einen nachgebauten Server.
pub fn update_api() -> Option<String> {
    if cfg!(debug_assertions) { std::env::var("TAKT_UPDATE").ok().filter(|api| !api.is_empty()) } else { Some(update::API.into()) }
}

fn update_folder() -> std::path::PathBuf {
    system::test_folder().unwrap_or_else(std::env::temp_dir).join("Takt-Update")
}

/// Sucht nach einer neueren Fassung. Von selbst geschieht das leise: Ohne Netz bleibt alles, wie es ist.
pub fn check_update(by_hand: bool) {
    let Some(api) = update_api() else { return };
    let busy = matches!(*UPDATE.peek(), Update::Checking | Update::Loading(..));
    if busy || !(by_hand || STATE.peek().settings.check_updates) {
        return;
    }
    LAST_UPDATE_CHECK.set(Some(system::now()));
    let before = UPDATE.peek().clone();
    if by_hand {
        *UPDATE.write() = Update::Checking;
    }
    spawn_forever(async move {
        let found =
            tokio::task::spawn_blocking(move || update::latest(&api)).await.unwrap_or_else(|_| Err("Die Suche wurde abgebrochen.".into()));
        let next = match found {
            Ok(Some(release)) if update::newer(&release.version, setup::VERSION) => Update::Available(release),
            Ok(_) => Update::Current,
            Err(problem) if by_hand => Update::Problem(problem),
            Err(_) => before,
        };
        if *UPDATE.peek() != next {
            *UPDATE.write() = next;
        }
    });
}

/// Lädt das Setup der neueren Fassung, startet es und beendet Takt. Das Setup ersetzt das Programm und startet es wieder.
pub fn apply_update() {
    let Some(release) = UPDATE.peek().release().cloned() else { return };
    if matches!(*UPDATE.peek(), Update::Loading(..)) {
        return;
    }
    let Some(asset) = release.setup.clone() else {
        // Ohne Setup in der Veröffentlichung bleibt nur ihre Seite.
        return system::open(&release.page);
    };
    LOADED.store(0, Ordering::Relaxed);
    *UPDATE.write() = Update::Loading(release.clone(), 0);
    let size = asset.size.max(1);
    spawn_forever(async move {
        loop {
            // Erst lesen, dann schreiben: Solange der Blick auf den Stand offen ist, lässt er sich nicht ändern.
            let now = UPDATE.peek().clone();
            let Update::Loading(release, shown) = now else { break };
            tokio::time::sleep(Duration::from_millis(150)).await;
            let percent = (LOADED.load(Ordering::Relaxed) * 100 / size).min(100) as u8;
            if percent != shown && matches!(*UPDATE.peek(), Update::Loading(..)) {
                *UPDATE.write() = Update::Loading(release, percent);
            }
        }
    });
    spawn_forever(async move {
        let work = tokio::task::spawn_blocking(move || {
            update::download(&asset, &update_folder(), &|loaded| LOADED.store(loaded, Ordering::Relaxed))
        });
        let started = work.await.unwrap_or_else(|_| Err("Das Laden wurde abgebrochen.".into())).and_then(|file| {
            let mut setup = std::process::Command::new(&file);
            setup.arg("--aktualisieren").arg("--ziel").arg(setup::update_target());
            setup.spawn().map(drop).map_err(|error| format!("Das Update ließ sich nicht starten ({error})."))
        });
        match started {
            // Das Setup wartet, bis Takt beendet ist.
            Ok(()) => crate::window::quit(),
            Err(problem) => *UPDATE.write() = Update::Failed(release, problem),
        }
    });
}

// ── Start, Uhr und Speichern ────────────────────────────────────────────────

/// Liest die gestoppten Zeiten und die Termine, auch beim Verlassen der Beispiele.
fn load_log() {
    *CALENDARS.write() = files::load_calendars();
    *LOG.write() = files::load_times();
    *CUT.write() = None;
    // Lief die Uhr beim letzten Mal noch, endet sie dort, wo Takt zuletzt lebte.
    ALIVE.set(files::load_alive().or_else(|| LOG.peek().running().map(|running| running.since)));
    check_alive(system::now());
}

/// Liest beim Start, was beim letzten Mal galt, und setzt die Uhr in Gang.
pub fn boot() {
    let time = system::now();
    let now = moment_of(time);
    let saved = files::load_state().unwrap_or_default();
    let same_day = saved.day.is_some_and(|day| day.date == now.date);
    {
        let mut state = STATE.write();
        (state.tickets, state.settings, state.adjust) = (saved.tickets, saved.settings, saved.adjust);
        state.start_day(now.date);
    }
    *SYNC.write() = Sync {
        mode: saved.mode,
        columns: saved.board_columns,
        board_name: saved.board_name,
        last_scan: saved.last_scan.and_then(|at| Local.timestamp_millis_opt(at).single()),
        ..Sync::default()
    };
    *VIEW.write() = View { span: saved.view, ..View::default() };
    // Ein Stand ohne Angabe stammt aus einer Fassung ohne Zoom.
    let zoom = if saved.zoom > 0.0 { saved.zoom.clamp(0.1, ZOOM_MAX) } else { 1.0 };
    *ZOOM.write() = zoom;
    *ZOOM_KEPT.write() = zoom;
    SAVED.set(snapshot());

    if saved.mode == Mode::Demo && same_day {
        // Am selben Tag bleiben die Beispiele so, wie man sie verlassen hat. Nur die Uhr dazu entsteht neu.
        *CALENDARS.write() = vec![demo::calendar(now.date)];
        *LOG.write() = demo::log(time, &STATE.peek().settings);
        ensure_goals();
    } else if saved.mode == Mode::Demo {
        // Beispiele sollen zu heute passen, nicht zu dem Tag, an dem man sie zuerst ansah.
        start_demo();
        *VIEW.write() = View { span: saved.view, ..View::default() };
    } else {
        load_log();
    }
    settle_hues();
    // Die Anzeige am Bildschirm: Ein Klick holt das Fenster, aus ihrem Menü lässt sich die Uhr anhalten und Takt beenden.
    if let Some(mut commands) = badge::install() {
        show_badge();
        spawn_forever(async move {
            while let Some(command) = commands.recv().await {
                match command {
                    badge::Command::Open => crate::window::show(),
                    badge::Command::Toggle => toggle_clock(),
                    badge::Command::Quit => crate::window::quit(),
                }
            }
        });
    }
    // Beim Öffnen immer frisch lesen; die Uhr übernimmt danach die regelmäßigen Abgleiche. Aus dem, was dabei
    // herauskommt, entstehen die Ziele für heute, falls es noch keine gibt.
    refresh();
    // Ein früher geladenes Setup hat seine Arbeit getan.
    let _ = std::fs::remove_dir_all(update_folder());
    check_update(false);
    spawn_forever(async {
        loop {
            let rest = 1000 - u64::from(system::now().timestamp_subsec_millis().min(999));
            tokio::time::sleep(Duration::from_millis(rest + 15)).await;
            tick();
        }
    });
}

/// Ein neuer Tag hat begonnen: Die Ziele von gestern halten fest, was erreicht wurde, die von heute entstehen aus
/// einem frisch gelesenen Board. Gelesen wird wie beim Start auch dann, wenn sonst nur von Hand aktualisiert wird.
fn turn_day(now: Moment) {
    if NOW.peek().date == now.date {
        return;
    }
    STATE.write().start_day(now.date);
    PAST.with_borrow_mut(Vec::clear);
    let view = *VIEW.peek();
    *VIEW.write() = View { cursor: None, ..view };
    *NOW.write() = now;
    if SYNC.peek().mode == Mode::Live {
        // Läuft schon ein Lesen, sorgt das für die Ziele.
        refresh();
    } else {
        // Die Beispiele haben kein Board zum Lesen.
        ensure_goals();
    }
}

fn tick() {
    let time = system::now();
    let now = moment_of(time);
    *TIME.write() = time;
    check_alive(time);
    pause_for_fixed(time);
    show_badge();
    if *NOW.peek() != now {
        turn_day(now);
        set_now(now);
        if LOG.peek().running().is_some() && SYNC.peek().mode != Mode::Demo {
            files::save_alive(time);
        }
    }

    if LAST_UPDATE_CHECK.get().is_none_or(|last| time - last >= TimeDelta::hours(6)) {
        check_update(false);
    }

    // Ohne Netz (VPN noch aus?) öfter versuchen, bei einem falschen Schlüssel auf die Person warten.
    let (minutes, waiting) = {
        let sync = SYNC.peek();
        let offline = sync.problem.as_ref().is_some_and(|problem| problem.kind == ProblemKind::Offline);
        let every = STATE.peek().settings.refresh_minutes;
        (if offline { every.min(2) } else { every }, sync.problem.is_some() && !offline)
    };
    let due = LAST_ATTEMPT.get().is_none_or(|last| time - last >= TimeDelta::minutes(i64::from(minutes)));
    if minutes > 0 && !waiting && due {
        scan();
    }
    // Die Kalender kommen von woanders und warten deshalb nicht auf YouTrack.
    let every = i64::from(STATE.peek().settings.refresh_minutes);
    if every > 0 && LAST_CALENDARS.get().is_none_or(|last| time - last >= TimeDelta::minutes(every)) {
        read_calendars();
    }
}

/// Alles, was zwischen zwei Starts erhalten bleibt, als Text der Datei
pub fn snapshot() -> String {
    let (state, sync, view) = (STATE.read(), SYNC.read(), VIEW.read());
    let saved = files::Saved {
        version: 2,
        mode: sync.mode,
        view: view.span,
        zoom: (*ZOOM_KEPT.read() * 1000.0).round() / 1000.0,
        settings: state.settings.clone(),
        tickets: state.tickets.clone(),
        board_columns: sync.columns.clone(),
        board_name: sync.board_name.clone(),
        adjust: state.adjust.clone(),
        day: Some(files::Day { date: moment().date }),
        last_scan: sync.last_scan.map(|time| time.timestamp_millis()),
    };
    serde_json::to_string(&saved).unwrap_or_default()
}

/// Schreibt den Stand, falls er sich seit dem letzten Mal geändert hat.
pub fn save(text: &str) {
    if !text.is_empty() && SAVED.with_borrow(|saved| saved != text) {
        files::save_state(text);
        SAVED.set(text.to_string());
    }
}

/// Beim Schließen: letzter Stand auf die Platte, die Uhr läuft in der Datei weiter.
pub fn save_all() {
    save(&snapshot());
    if LOG.peek().running().is_some() && SYNC.peek().mode != Mode::Demo {
        files::save_alive(system::now());
    }
}
