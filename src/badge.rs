//! Die kleine Anzeige am Bildschirm: eine Pille, die über allen Fenstern schwebt und bleibt, wenn das Fenster von Takt zu ist.
//! Läuft die Uhr, zeigt sie die Zeit in der Farbe des Projekts. Unter der Maus klappt sie auf und nennt die Aufgabe,
//! ein Klick holt das Fenster zurück, ein Rechtsklick bietet Pause und Beenden. Mit der Maus lässt sie sich verschieben.
//!
//! Sie ist ein eigenes kleines Fenster von Windows ohne Browseransicht und wird hier Punkt für Punkt gezeichnet.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC,
    GetMonitorInfoW, GetTextExtentPoint32W, HDC, MONITORINFO, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetCursorPos, HWND_TOPMOST, IDC_ARROW,
    IsWindowVisible, LoadCursorW, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetMenuDefaultItem, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON,
    TrackPopupMenu, UpdateLayeredWindow, WM_COMMAND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NULL, WM_RBUTTONUP,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::{files, system};

/// Die Farben der Projekte als 0xRRGGBB, in der Reihenfolge von „Farbe je Projekt“ in assets/tailwind.css.
/// Auf jeder ist weiße Schrift gut zu lesen.
pub const HUE_COLOURS: [u32; 6] = [0x21_41f5, 0x04_7857, 0xbd_5406, 0xbe_185d, 0x7c_3aed, 0x0e_7490];

/// Was die Anzeige zeigt
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub running: bool,
    /// Die laufende Zeit, etwa „1:07“. Läuft keine Uhr: was heute schon gestoppt ist.
    pub time: String,
    /// Farbe des Projekts als 0xRRGGBB
    pub colour: u32,
    /// Was unter der Maus dazukommt: Ticket, Titel und eine leisere Angabe wie „seit 09:00“
    pub ticket: String,
    pub title: String,
    pub note: String,
    /// Womit „Weitermachen“ weitermachen würde. Leer, wenn noch nichts gestoppt wurde.
    pub resume: String,
}

/// Was die Anzeige von Takt will
pub enum Command {
    /// Das Fenster zurückholen
    Open,
    /// Uhr anhalten oder weitermachen
    Toggle,
    Quit,
}

/// Die Maus hält die Anzeige: wo sie zugriff und wo die Anzeige da stand
struct Grab {
    cursor: POINT,
    at: POINT,
    dragging: bool,
}

struct Badge {
    window: HWND,
    /// Linke obere Ecke der zugeklappten Pille auf dem Bildschirm
    at: POINT,
    status: Status,
    /// Soll sie zu sehen sein? Aus, wenn Takt beim Schließen nicht weiterlaufen soll.
    wanted: bool,
    hovered: bool,
    grab: Option<Grab>,
    /// Was zuletzt gezeichnet wurde, damit nur Neues gezeichnet wird
    painted: Option<(Status, bool, bool)>,
}

thread_local! {
    static BADGE: RefCell<Option<Badge>> = const { RefCell::new(None) };
}
static COMMANDS: OnceLock<UnboundedSender<Command>> = OnceLock::new();

/// Die Klasse des Fensters. Daran findet ein zweiter Start von Takt das laufende.
pub const CLASS: &str = "Takt.Anzeige";
/// Auch ein zweiter Start von Takt schickt das: Das laufende holt dann sein Fenster nach vorn.
pub const OPEN: usize = 1;
const TOGGLE: usize = 2;
pub const QUIT: usize = 3;
/// Windows meldet damit, dass die Maus die Anzeige verlassen hat.
const WM_MOUSELEAVE: u32 = 0x02a3;
const MA_NOACTIVATE: LRESULT = 3;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Wie viele Bildpunkte ein Punkt bei der Skalierung von Windows hat: 1.0 bei 100 %, 1.5 bei 150 %
fn scale() -> f64 {
    // SAFETY: nur eine Zahl von Windows
    f64::from(unsafe { GetDpiForSystem() }.max(96)) / 96.0
}

/// Der Bildschirm, auf dem der Punkt liegt, sonst der nächste: ganze Fläche und Fläche ohne Taskleiste
fn screen(at: POINT) -> (RECT, RECT) {
    // SAFETY: MONITORINFO aus lauter Nullen ist gültig, und seine Größe steht drin.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(at, 2), &mut info);
        (info.rcMonitor, info.rcWork)
    }
}

/// Hält die Anzeige ganz auf dem Bildschirm, auf dem `near` liegt.
fn kept(at: POINT, near: POINT) -> POINT {
    let (monitor, _) = screen(near);
    let reach = height();
    POINT { x: at.x.clamp(monitor.left, monitor.right - 2 * reach), y: at.y.clamp(monitor.top, monitor.bottom - reach) }
}

/// Stellt die Anzeige auf den Bildschirm. Liefert, was sie von Takt will. Unsichtbare Testläufe bekommen keine.
pub fn install() -> Option<UnboundedReceiver<Command>> {
    if system::hidden() {
        return None;
    }
    let (sender, receiver) = unbounded_channel();
    COMMANDS.set(sender).ok()?;
    let (class, title) = (wide(CLASS), wide("Takt"));
    // SAFETY: Die Zeiger zeigen auf nullterminierte Texte, die bis zum Ende der Aufrufe leben. `handle` lebt so lange wie
    // das Programm. Ein WNDCLASSW aus lauter Nullen ist gültig.
    let window = unsafe {
        let instance = GetModuleHandleW(null());
        let mut kind: WNDCLASSW = std::mem::zeroed();
        kind.lpfnWndProc = Some(handle);
        kind.hInstance = instance;
        kind.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        kind.lpszClassName = class.as_ptr();
        RegisterClassW(&kind);
        // Über allen Fenstern, ohne Knopf in der Taskleiste, und ein Klick darauf nimmt niemandem den Fokus weg.
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        CreateWindowExW(style, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, null())
    };
    if window.is_null() {
        return None;
    }
    // Beim ersten Mal sitzt sie unten links, knapp über der Taskleiste.
    // Ein gemerkter Platz kann auf einem Bildschirm liegen, den es nicht mehr gibt.
    let at = files::load_badge().map(|(x, y)| kept(POINT { x, y }, POINT { x, y })).unwrap_or_else(|| {
        let (_, work) = screen(POINT { x: 0, y: 0 });
        let margin = (12.0 * scale()) as i32;
        POINT { x: work.left + margin, y: work.bottom - height() - margin }
    });
    BADGE.set(Some(Badge { window, at, status: Status::default(), wanted: false, hovered: false, grab: None, painted: None }));
    Some(receiver)
}

/// Gibt es die Anzeige? Nur dann kann Takt ohne Fenster weiterlaufen.
pub fn installed() -> bool {
    BADGE.with_borrow(Option::is_some)
}

/// Zeigt den neuen Stand, einmal je Sekunde. Dabei bleibt sie über den anderen Fenstern, und einem Film oder Spiel
/// im Vollbild geht sie aus dem Weg.
pub fn show(status: Status, wanted: bool) {
    BADGE.with_borrow_mut(|badge| {
        let Some(badge) = badge else { return };
        badge.status = status;
        badge.wanted = wanted;
        let mut state = 0;
        // SAFETY: Windows schreibt eine Zahl in `state`. Die Aufrufe danach prüfen das Fenster selbst.
        unsafe {
            SHQueryUserNotificationState(&mut state);
            // 2 bis 4: ein Programm im Vollbild oder eine Präsentation
            let visible = wanted && !(2..=4).contains(&state);
            if !visible {
                ShowWindow(badge.window, SW_HIDE);
                return;
            }
            refresh(badge);
            if IsWindowVisible(badge.window) == 0 {
                ShowWindow(badge.window, SW_SHOWNOACTIVATE);
            }
            // Die Taskleiste und andere Fenster, die oben bleiben wollen, schieben sich sonst davor.
            SetWindowPos(badge.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    });
}

/// Nimmt die Anzeige weg, bevor Takt endet.
pub fn remove() {
    if let Some(badge) = BADGE.take() {
        // SAFETY: Das Fenster haben wir selbst erzeugt.
        unsafe { DestroyWindow(badge.window) };
    }
}

fn send(command: Command) {
    if let Some(commands) = COMMANDS.get() {
        let _ = commands.send(command);
    }
}

/// Zeichnet neu, falls sich etwas geändert hat, und stellt das Bild an seinen Platz.
fn refresh(badge: &mut Badge) {
    let dark = system::dark_theme();
    let wanted = (badge.status.clone(), badge.hovered, dark);
    let moved = badge.grab.as_ref().is_some_and(|grab| grab.dragging);
    if badge.painted.as_ref() == Some(&wanted) && !moved {
        return;
    }
    let scale = scale();
    let small = paint(&badge.status, false, dark, scale);
    let picture = if badge.hovered { paint(&badge.status, true, dark, scale) } else { small.clone() };
    // In der rechten Hälfte des Bildschirms klappt sie nach links auf, damit sie nicht über den Rand wächst.
    let (monitor, _) = screen(badge.at);
    let right = badge.at.x + small.width / 2 > (monitor.left + monitor.right) / 2;
    let origin = POINT { x: if right { badge.at.x + small.width - picture.width } else { badge.at.x }, y: badge.at.y };
    present(badge.window, &picture, origin);
    badge.painted = Some(wanted);
}

/// Das Menü beim Rechtsklick. Solange es offen ist, laufen andere Meldungen weiter, deshalb hält es nichts fest.
/// Was gewählt wird, kommt als `WM_COMMAND` bei `handle` an.
fn menu(window: HWND) {
    let (running, resume) =
        BADGE.with_borrow(|badge| badge.as_ref().map(|badge| (badge.status.running, badge.status.resume.clone())).unwrap_or_default());
    let toggle = if running { "Pause".to_string() } else { format!("Weitermachen mit {resume}") };
    let (open, toggle, quit) = (wide("Takt öffnen"), wide(&toggle), wide("Takt beenden"));
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: Das Menü lebt nur in diesem Block, die Texte bis zu seinem Ende. Ohne `SetForegroundWindow` ginge das Menü
    // bei einem Klick daneben nicht zu, und die leere Meldung danach gehört nach Windows-Brauch dazu.
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, open.as_ptr());
        if running || !resume.is_empty() {
            AppendMenuW(menu, MF_STRING, TOGGLE, toggle.as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, QUIT, quit.as_ptr());
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        GetCursorPos(&mut at);
        SetForegroundWindow(window);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, at.x, at.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

fn cursor() -> POINT {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: Windows schreibt zwei Zahlen in `at`.
    unsafe { GetCursorPos(&mut at) };
    at
}

/// Nimmt Maus und Menü entgegen. Wer hier die Anzeige festhält, ruft nichts auf, was neue Meldungen auslöst und sie
/// noch einmal festhalten wollte: Verschieben und Zeichnen melden sich nur bei Windows selbst zurück.
unsafe extern "system" fn handle(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE,
        WM_LBUTTONDOWN => {
            // SAFETY: unser eigenes Fenster. So kommen die Bewegungen auch an, wenn die Maus beim Ziehen hinausläuft.
            unsafe { SetCapture(window) };
            BADGE.with_borrow_mut(|badge| {
                if let Some(badge) = badge {
                    badge.grab = Some(Grab { cursor: cursor(), at: badge.at, dragging: false });
                }
            });
        }
        WM_MOUSEMOVE => BADGE.with_borrow_mut(|badge| {
            let Some(badge) = badge else { return };
            let now = cursor();
            if let Some(grab) = &mut badge.grab {
                let (dx, dy) = (now.x - grab.cursor.x, now.y - grab.cursor.y);
                // Ein Klick wackelt immer ein wenig. Erst ab ein paar Punkten ist es ein Verschieben.
                grab.dragging |= dx.abs().max(dy.abs()) > (4.0 * scale()) as i32;
                if grab.dragging {
                    badge.at = kept(POINT { x: grab.at.x + dx, y: grab.at.y + dy }, now);
                    refresh(badge);
                }
            } else if !badge.hovered {
                badge.hovered = true;
                let mut watch =
                    TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                // SAFETY: `watch` ist vollständig ausgefüllt.
                unsafe { TrackMouseEvent(&mut watch) };
                refresh(badge);
            }
        }),
        WM_MOUSELEAVE => BADGE.with_borrow_mut(|badge| {
            if let Some(badge) = badge.as_mut().filter(|badge| badge.grab.is_none()) {
                badge.hovered = false;
                refresh(badge);
            }
        }),
        WM_LBUTTONUP => {
            let grab = BADGE.with_borrow_mut(|badge| {
                let badge = badge.as_mut()?;
                let grab = badge.grab.take()?;
                if grab.dragging {
                    files::save_badge(badge.at.x, badge.at.y);
                    // Nach dem Ablegen steht die Maus noch darüber, oder sie meldet gleich, dass sie weg ist.
                    badge.painted = None;
                    refresh(badge);
                }
                Some(grab)
            });
            // SAFETY: gibt die Maus wieder frei
            unsafe { ReleaseCapture() };
            if grab.is_some_and(|grab| !grab.dragging) {
                send(Command::Open);
            }
        }
        WM_RBUTTONUP => menu(window),
        WM_COMMAND => match wparam & 0xffff {
            OPEN => send(Command::Open),
            TOGGLE => send(Command::Toggle),
            QUIT => send(Command::Quit),
            _ => {}
        },
        // SAFETY: Alles andere erledigt Windows selbst, mit genau den Werten, die es geschickt hat.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

// ── Das Bild ────────────────────────────────────────────────────────────────

/// Ein fertig gezeichnetes Bild: Bildpunkte als 0xAARRGGBB, die Farben schon mit der Deckkraft verrechnet
#[derive(Clone)]
struct Picture {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}

/// Ein Stück Text in der Pille
struct Run {
    text: Vec<u16>,
    bold: bool,
    colour: u32,
    /// Wie kräftig die Farbe aufgetragen wird, 0 bis 1
    strength: f64,
    /// Abstand zum Stück davor
    gap: i32,
    left: i32,
    width: i32,
}

/// Höhe der Pille in Bildpunkten
fn height() -> i32 {
    (30.0 * scale()).round() as i32
}

fn mix(from: u32, to: u32, amount: f64) -> u32 {
    let part = |shift: u32| {
        let (a, b) = (f64::from(from >> shift & 0xff), f64::from(to >> shift & 0xff));
        ((a + (b - a) * amount.clamp(0.0, 1.0)).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

/// Abstand eines Punktes vom Rand eines Rechtecks mit runden Ecken: innen negativ, außen positiv
fn distance(x: f64, y: f64, width: f64, height: f64, radius: f64) -> f64 {
    let (qx, qy) = ((x - width / 2.0).abs() - (width / 2.0 - radius), (y - height / 2.0).abs() - (height / 2.0 - radius));
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

/// Zeichnet die Pille. Zugeklappt: nur die Zeit. `open`: dazu Ticket, Titel und die leisere Angabe.
/// Läuft die Uhr, trägt sie die Farbe des Projekts, sonst die Farbe der Karten in Takt mit einem Pausenzeichen.
fn paint(status: &Status, open: bool, dark: bool, scale: f64) -> Picture {
    let px = |points: f64| (points * scale).round() as i32;
    let (card, ink, soft, line) =
        if dark { (0x1c_1c1f, 0xf4_f4f5, 0xa2_a2ad, 0x3a_3a40) } else { (0xff_ffff, 0x12_1214, 0x5d_5d67, 0xd9_d9de) };
    let (back, text, quiet) = if status.running { (status.colour, 0xff_ffff, 0xff_ffff) } else { (card, ink, soft) };
    let height = px(30.0);
    let pad = px(12.0);
    // Vor der Zeit steht ohne laufende Uhr ein Pausenzeichen: zwei Balken.
    let (bar, bar_gap, bar_height) = (px(3.0), px(3.0), px(10.0));
    let sign = if status.running { 0 } else { 2 * bar + bar_gap + px(7.0) };

    let run = |text: &str, bold: bool, colour: u32, strength: f64, gap: f64| Run {
        text: text.encode_utf16().collect(),
        bold,
        colour,
        strength,
        gap: px(gap),
        left: 0,
        width: 0,
    };
    let mut runs = vec![run(&status.time, true, text, 1.0, 0.0)];
    if open {
        if !status.ticket.is_empty() {
            runs.push(run(&status.ticket, true, text, 1.0, 12.0));
        }
        if !status.title.is_empty() {
            runs.push(run(&status.title, false, text, 1.0, if status.ticket.is_empty() { 12.0 } else { 7.0 }));
        }
        if !status.note.is_empty() {
            runs.push(run(&status.note, false, quiet, if status.running { 0.72 } else { 1.0 }, 12.0));
        }
    }

    let face = wide("Segoe UI");
    // SAFETY: Jedes GDI-Objekt wird am Ende wieder freigegeben. Die Bildpunkte gehören zur Bitmap und werden gelesen,
    // bevor sie verschwindet. BITMAPINFO aus lauter Nullen ist gültig.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let size = -px(13.5);
        // Halbfett für Zeit und Ticket, normal für den Rest. 4 = geglättet ohne Farbsäume.
        let (bold, plain) = (
            CreateFontW(size, 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, 4, 0, face.as_ptr()),
            CreateFontW(size, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 4, 0, face.as_ptr()),
        );
        let before = SelectObject(dc, bold);
        let measure = |dc: HDC, run: &Run| {
            let mut extent = SIZE { cx: 0, cy: 0 };
            SelectObject(dc, if run.bold { bold } else { plain });
            GetTextExtentPoint32W(dc, run.text.as_ptr(), run.text.len() as i32, &mut extent);
            extent
        };
        // Ein langer Titel endet mit „…“, damit die Pille handlich bleibt.
        let room = px(300.0);
        let mut line_height = 0;
        let mut left = pad + sign;
        for run in &mut runs {
            let mut extent = measure(dc, run);
            if !run.bold && extent.cx > room {
                while run.text.len() > 2 && extent.cx > room {
                    run.text.truncate(run.text.len() - 2);
                    run.text.push(0x2026);
                    extent = measure(dc, run);
                }
            }
            left += run.gap;
            (run.left, run.width) = (left, extent.cx);
            left += extent.cx;
            line_height = line_height.max(extent.cy);
        }
        let width = left + pad;

        // Der Text entsteht weiß auf schwarz. Wie hell ein Punkt ist, sagt danach, wie stark dort Schrift liegt.
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let count = (width * height) as usize;
        let mut letters = vec![0u32; count];
        if !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, 1);
            SetTextColor(dc, 0x00ff_ffff);
            for run in &runs {
                SelectObject(dc, if run.bold { bold } else { plain });
                TextOutW(dc, run.left, (height - line_height) / 2 - px(0.5), run.text.as_ptr(), run.text.len() as i32);
            }
            GdiFlush();
            letters.copy_from_slice(std::slice::from_raw_parts(bits.cast::<u32>(), count));
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        SelectObject(dc, before);
        DeleteObject(bold);
        DeleteObject(plain);
        DeleteDC(dc);

        let (w, h) = (f64::from(width), f64::from(height));
        let pixels = (0..count as i32)
            .map(|at| {
                let (x, y) = (at % width, at / width);
                let edge = distance(f64::from(x) + 0.5, f64::from(y) + 0.5, w, h, h / 2.0);
                let cover = (0.5 - edge).clamp(0.0, 1.0);
                // Ohne laufende Uhr hält ein feiner Rand die Pille auf jedem Hintergrund zusammen.
                let mut colour = if status.running { back } else { mix(line, back, -edge - scale + 0.5) };
                let in_bar =
                    |from: i32| (from..from + bar).contains(&x) && ((height - bar_height) / 2..(height + bar_height) / 2).contains(&y);
                if !status.running && (in_bar(pad) || in_bar(pad + bar + bar_gap)) {
                    colour = quiet;
                }
                if let Some(run) = runs.iter().find(|run| (run.left..run.left + run.width).contains(&x)) {
                    colour = mix(colour, run.colour, f64::from(letters[at as usize] >> 8 & 0xff) / 255.0 * run.strength);
                }
                // Windows erwartet die Farben schon mit der Deckkraft verrechnet.
                ((cover * 255.0).round() as u32) << 24 | mix(0, colour, cover)
            })
            .collect();
        Picture { width, height, pixels }
    }
}

/// Bringt das Bild auf den Bildschirm: Die Deckkraft jedes Punktes gilt, ringsum scheint durch, was dahinter liegt.
fn present(window: HWND, picture: &Picture, origin: POINT) {
    // SAFETY: Die Bitmap ist so groß wie das Bild, und alles Erzeugte wird wieder freigegeben.
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = picture.width;
        info.bmiHeader.biHeight = -picture.height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bitmap.is_null() && !bits.is_null() {
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), picture.pixels.len()).copy_from_slice(&picture.pixels);
            let old = SelectObject(dc, bitmap);
            let size = SIZE { cx: picture.width, cy: picture.height };
            // Jeder Punkt bringt seine eigene Deckkraft mit (AC_SRC_ALPHA), das Fenster als Ganzes ist voll deckend.
            let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
            UpdateLayeredWindow(window, screen, &origin, &size, dc, &POINT { x: 0, y: 0 }, 0, &blend, 2);
            SelectObject(dc, old);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> Status {
        Status {
            running: true,
            time: "1:07".into(),
            colour: HUE_COLOURS[1],
            ticket: "WEB-412".into(),
            title: "Sitzung läuft mitten im Formular ab".into(),
            note: "seit 09:00".into(),
            resume: "WEB-412".into(),
        }
    }

    fn idle() -> Status {
        Status {
            time: "5:20".into(),
            title: "heute gestoppt".into(),
            note: "zuletzt WEB-412".into(),
            resume: "WEB-412".into(),
            ..Status::default()
        }
    }

    #[test]
    fn the_pill_carries_the_project_colour_and_opens_under_the_mouse() {
        // Zum Ansehen beim Entwickeln: TAKT_ANZEIGE=Ordner schreibt die Bilder als BMP dorthin.
        if let Some(folder) = std::env::var_os("TAKT_ANZEIGE") {
            let long = Status {
                title: "Ein sehr langer Titel, der in der Anzeige ganz sicher nicht mehr in eine Zeile passt und endet".into(),
                ..running()
            };
            let blue = Status { colour: HUE_COLOURS[0], time: "0:42".into(), ..running() };
            let cases = [
                ("a-laeuft", running(), false, true, 1.0),
                ("b-laeuft-offen", running(), true, true, 1.0),
                ("c-pause", idle(), false, true, 1.0),
            ];
            let more = [
                ("d-pause-offen", idle(), true, true, 1.0),
                ("e-pause-hell", idle(), true, false, 1.0),
                ("f-lang", long, true, false, 1.0),
            ];
            let big = [("g-blau", blue.clone(), false, false, 1.0), ("h-gross", blue, true, true, 1.5)];
            for (name, status, open, dark, scale) in cases.into_iter().chain(more).chain(big) {
                let picture = paint(&status, open, dark, scale);
                let mut file = vec![b'B', b'M'];
                let header: [u32; 13] = [
                    54 + picture.pixels.len() as u32 * 4,
                    0,
                    54,
                    40,
                    picture.width as u32,
                    (-picture.height) as u32,
                    1 | 32 << 16,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ];
                file.extend(header.iter().flat_map(|value| value.to_le_bytes()));
                file.extend(picture.pixels.iter().flat_map(|pixel| pixel.to_le_bytes()));
                std::fs::write(std::path::Path::new(&folder).join(format!("{name}.bmp")), file).unwrap();
            }
        }
        let (small, open) = (paint(&running(), false, true, 1.0), paint(&running(), true, true, 1.0));
        assert_eq!((small.height, open.height), (30, 30));
        assert!(small.width < 80 && open.width > small.width + 100, "{} und {}", small.width, open.width);
        let at = |picture: &Picture, x: i32, y: i32| picture.pixels[(y * picture.width + x) as usize];
        // Die Ecken sind frei, die Mitte des Randes trägt deckend die Farbe des Projekts.
        assert_eq!(at(&small, 0, 0), 0);
        assert_eq!(at(&small, small.width / 2, 1), 0xff00_0000 | HUE_COLOURS[1]);
        // Die Zeit steht weiß darauf.
        assert!(small.pixels.iter().filter(|pixel| **pixel == 0xffff_ffff).count() > 20);
        // Zugeklappt steht die Zeit an derselben Stelle wie aufgeklappt: Beim Aufklappen springt nichts.
        assert!((0..small.width / 2).all(|x| at(&small, x, 15) == at(&open, x, 15)));
    }

    #[test]
    fn a_long_title_is_cut_and_without_a_clock_the_pill_is_quiet() {
        let long = Status { title: "Titel ".repeat(40), ..running() };
        assert!(paint(&long, true, true, 1.0).width < 520);
        let quiet = paint(&idle(), false, true, 1.0);
        // Die Farbe der Karten in Takt, kein Projekt
        assert_eq!(quiet.pixels[(15 * quiet.width + quiet.width - 8) as usize], 0xff1c_1c1f);
        assert!(paint(&idle(), false, false, 1.0).pixels.contains(&0xffff_ffff));
    }

    #[test]
    fn at_a_higher_scaling_everything_grows() {
        let (normal, large) = (paint(&running(), false, true, 1.0), paint(&running(), false, true, 1.5));
        assert_eq!(large.height, 45);
        assert!(large.width > normal.width * 4 / 3);
    }
}
