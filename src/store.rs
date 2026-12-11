//! Der Zustand der App und alles, was ihn ändert: Eingriffe in den Plan, die Uhr, das Lesen aus YouTrack.
//! Jede Änderung lässt sich zurücknehmen.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, TimeDelta, TimeZone, Timelike};
use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use takt_core::demo;
use takt_core::planner::{Interval, Plan, build_plan};
use takt_core::time::{clock, duration, moment_of};
use takt_core::track::{TimeLog, Work};
use takt_core::types::{Adjust, Clock, Column, Minute, Moment, PlanState, Settings};
use takt_core::update::{self, Release};
use takt_core::view::{stopwatch, tracked};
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

/// Die zwei Gesichter der App: was gemacht wurde und was geplant ist
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    #[default]
    Done,
    Plan,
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
    pub face: Face,
    pub span: Span,
    /// Angezeigter Tag im Plan; `None` = automatisch (heute, nach Feierabend der nächste Arbeitstag)
    pub cursor: Option<NaiveDate>,
    /// Angezeigter Tag der Done-Liste; `None` = heute
    pub done_cursor: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Time,
    Tickets,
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

pub fn moment() -> Moment {
    moment_of(system::now())
}

pub static STATE: GlobalSignal<PlanState> = Signal::global(|| PlanState::new(Vec::new(), Settings::default(), Adjust::default()));
/// Der Plan entsteht neu, wenn sich Tickets, Einstellungen oder die gestoppten Zeiten ändern, und einmal je Minute.
pub static PLAN: GlobalMemo<Plan> = Memo::global(|| build_plan(&STATE.read(), &clock_of(&LOG.read()), NOW()));
pub static LOG: GlobalSignal<TimeLog> = Signal::global(TimeLog::default);
/// Tag und Minute, ändert sich einmal je Minute
pub static NOW: GlobalSignal<Moment> = Signal::global(moment);
/// Die Uhrzeit auf die Sekunde, für die laufende Uhr
pub static TIME: GlobalSignal<DateTime<Local>> = Signal::global(system::now);
pub static SYNC: GlobalSignal<Sync> = Signal::global(Sync::default);
pub static VIEW: GlobalSignal<View> = Signal::global(View::default);
pub static SELECTED: GlobalSignal<Option<Selected>> = Signal::global(|| None);
pub static PANEL: GlobalSignal<Option<Panel>> = Signal::global(|| None);
pub static TOAST: GlobalSignal<Option<Toast>> = Signal::global(|| None);
pub static CUT: GlobalSignal<Option<Cut>> = Signal::global(|| None);
pub static UPDATE: GlobalSignal<Update> = Signal::global(Update::default);

/// Was vor einer Änderung galt
struct Past {
    plan: Option<Adjust>,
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

fn remember(plan: Option<Adjust>, log: Option<TimeLog>) {
    PAST.with_borrow_mut(|past| {
        if past.len() >= 30 {
            past.remove(0);
        }
        past.push(Past { plan, log });
    });
}

fn plan_now() -> Adjust {
    STATE.peek().adjust.clone()
}

/// Was der Plan von der Uhr erfährt. Auf die volle Minute gerechnet, damit Blöcke zwischen zwei Minuten nicht springen.
pub fn clock_of(log: &TimeLog) -> Clock {
    let time = system::now();
    log.clock(time.with_second(0).and_then(|time| time.with_nanosecond(0)).unwrap_or(time))
}

pub fn undo() {
    let Some(last) = PAST.with_borrow_mut(Vec::pop) else { return };
    dismiss_toast();
    if let Some(adjust) = last.plan {
        STATE.write().adjust = adjust;
    }
    if let Some(log) = last.log {
        *LOG.write() = log;
        save_log();
    }
    close_pop();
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

// ── Eingriffe in den Plan ───────────────────────────────────────────────────

fn act(message: String, change: impl FnOnce(&mut PlanState, Moment)) {
    let now = moment();
    let before = plan_now();
    change(&mut STATE.write(), now);
    set_now(now);
    remember(Some(before), None);
    toast(message, true);
}

fn set_now(now: Moment) {
    if *NOW.peek() != now {
        *NOW.write() = now;
    }
}

/// Hakt ein Ticket ab. Läuft die Uhr gerade dafür, hält sie an.
pub fn complete(id: &str) {
    let time = system::now();
    let before = plan_now();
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

pub fn hide(id: &str) {
    act(format!("{id} wird nicht eingeplant"), |state, _| state.hide(id));
}

pub fn unhide(id: &str) {
    act(format!("{id} wieder eingeplant"), |state, _| state.unhide(id));
}

pub fn front(id: &str) {
    act(format!("{id} kommt als Nächstes"), |state, _| state.move_to_front(id));
}

pub fn unpin(id: &str) {
    act(format!("{id} wird wieder automatisch geplant"), |state, _| state.unpin(id));
}

pub fn pin(id: &str, date: NaiveDate, start: Minute) {
    let at = system::now().timestamp_millis();
    act(format!("{id} verschoben"), |state, now| state.pin(id, date, start, now, at));
}

pub fn set_planned(id: &str, minutes: Minute) {
    let clock = clock_of(&LOG.peek());
    act(format!("Planzeit für {id} geändert"), |state, _| state.set_planned(id, minutes, &clock));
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

// ── Die Uhr: Done-Liste ─────────────────────────────────────────────────────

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
    STATE.write().tickets = snapshot.tickets;
    settle_hues();
    let mut sync = SYNC.write();
    sync.columns = snapshot.columns;
    sync.board_name = snapshot.name;
    sync.last_scan = Some(time);
    sync.problem = None;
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
        Err(problem) => return SYNC.write().problem = Some(problem),
    };
    SYNC.write().busy = true;
    spawn_forever(async move {
        let result = read(board, key).await;
        match result {
            Ok(snapshot) => apply(snapshot),
            Err(problem) => SYNC.write().problem = Some(problem),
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
    reset_view();
    toast(format!("Verbunden mit {}", SYNC.peek().board_name), false);
    Ok(())
}

fn reset_view() {
    let view = *VIEW.peek();
    *VIEW.write() = View { cursor: None, done_cursor: None, ..view };
    close_pop();
    close_panel();
}

fn reset_plan(tickets: Vec<takt_core::types::Ticket>) {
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
    reset_plan(Vec::new());
    *SYNC.write() = Sync::default();
    reset_view();
}

pub fn start_demo() {
    let time = system::now();
    reset_plan(demo::tickets(time.date_naive()));
    *LOG.write() = demo::log(time, &STATE.peek().settings);
    *CUT.write() = None;
    *SYNC.write() = Sync { mode: Mode::Demo, columns: demo::columns(), board_name: "Beispiel".into(), ..Sync::default() };
    settle_hues();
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

fn load_log() {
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
    *VIEW.write() = View { face: saved.face, span: saved.view, ..View::default() };
    SAVED.set(snapshot());

    if saved.mode == Mode::Demo && same_day {
        // Am selben Tag bleiben die Beispiele so, wie man sie verlassen hat. Nur die Uhr dazu entsteht neu.
        *LOG.write() = demo::log(time, &STATE.peek().settings);
    } else if saved.mode == Mode::Demo {
        // Beispiele sollen zu heute passen, nicht zu dem Tag, an dem man sie zuerst ansah.
        start_demo();
        *VIEW.write() = View { face: saved.face, span: saved.view, ..View::default() };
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
    // Beim Öffnen immer frisch lesen; die Uhr übernimmt danach die regelmäßigen Abgleiche.
    scan();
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

fn tick() {
    let time = system::now();
    let now = moment_of(time);
    *TIME.write() = time;
    check_alive(time);
    show_badge();
    if *NOW.peek() != now {
        if NOW.peek().date != now.date {
            STATE.write().start_day(now.date);
            PAST.with_borrow_mut(Vec::clear);
            let view = *VIEW.peek();
            *VIEW.write() = View { cursor: None, done_cursor: None, ..view };
        }
        *NOW.write() = now;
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
}

/// Alles, was zwischen zwei Starts erhalten bleibt, als Text der Datei
pub fn snapshot() -> String {
    let (state, sync, view) = (STATE.read(), SYNC.read(), VIEW.read());
    let saved = files::Saved {
        version: 2,
        mode: sync.mode,
        view: view.span,
        face: view.face,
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
