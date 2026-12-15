//! Das Fenster: ohne den Rahmen von Windows, dafür mit eigenen Knöpfen, und es merkt sich seinen Platz.

use dioxus::desktop::tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use dioxus::desktop::tao::event::{Event, WindowEvent};
use dioxus::desktop::tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use dioxus::desktop::tao::window::{Icon, ResizeDirection, Window};
use dioxus::desktop::{Config, WindowBuilder, WindowCloseBehaviour, use_wry_event_handler};
use dioxus::prelude::*;
use std::sync::atomic::{AtomicIsize, Ordering};
use takt_core::types::Theme;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowPlacement, IsWindowVisible, SW_HIDE, SetWindowPlacement, WINDOWPLACEMENT,
};

use crate::files::{self, Place};
use crate::store::STATE;
use crate::{badge, store, system};

/// Die Nummer, unter der Windows das Fenster von Takt führt. Sie steht fest, bevor die Oberfläche das Fenster kennt.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// So zeigt Windows ein maximiertes Fenster an (`SW_SHOWMAXIMIZED`), auch wenn es gerade minimiert ist (`WPF_RESTORETOMAXIMIZED`).
const SHOWN_MAXIMIZED: u32 = 3;
const RESTORE_TO_MAXIMIZED: u32 = 2;

/// Die Farbe hinter der Seite, dieselbe wie in der Seite, damit beim Öffnen nichts aufblitzt
fn backdrop() -> (u8, u8, u8, u8) {
    if system::dark() { (12, 12, 14, 255) } else { (255, 255, 255, 255) }
}

/// Stellt Fenster und Anzeige am Bildschirm auf hell oder dunkel. Die Seite blendet dabei weich über.
pub fn set_theme(theme: Theme) {
    if theme == system::theme() {
        return;
    }
    system::set_theme(theme);
    let desktop = dioxus::desktop::window();
    let _ = desktop.webview.set_background_color(backdrop());
    let _ = desktop.webview.evaluate_script(&format!(
        "document.startViewTransition(() => {{ document.documentElement.style.colorScheme = '{}' }})",
        theme.scheme()
    ));
    store::show_badge();
}

pub fn config(page: String) -> Config {
    let window = WindowBuilder::new()
        .with_title("Takt")
        .with_inner_size(LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1000.0, 560.0))
        .with_decorations(false)
        .with_visible(!system::hidden())
        // Ohne Rahmen, aber mit Schatten, runden Ecken und den Rändern zum Ziehen der Größe
        .with_undecorated_shadow(true)
        .with_window_classname(system::WINDOW_CLASS);
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_custom_index(page)
        .with_background_color(backdrop())
        .with_data_directory(system::webview_folder())
        .with_disable_context_menu(!cfg!(debug_assertions))
        .with_on_window(|window, dom| {
            WINDOW.store(window.hwnd(), Ordering::Relaxed);
            restore(&window);
            dom.in_scope(ScopeId::ROOT, store::boot);
        });
    // Das Symbol steckt als Ressource 1 im Programm, siehe build.rs.
    match Icon::from_resource(1, None) {
        Ok(icon) => config.with_icon(icon),
        Err(_) => config,
    }
}

/// Das Fenster zum Einrichten: klein, fest und in der Mitte. Es hat einen eigenen Namen bei Windows,
/// damit es sich beim Beenden eines laufenden Takt nicht selbst trifft.
pub fn setup_config(page: String) -> Config {
    let window = WindowBuilder::new()
        .with_title("Takt einrichten")
        .with_inner_size(LogicalSize::new(880.0, 580.0))
        .with_resizable(false)
        .with_maximizable(false)
        .with_decorations(false)
        .with_visible(!system::hidden())
        .with_undecorated_shadow(true)
        .with_window_classname("Takt.Einrichtung");
    let config = Config::new()
        .with_window(window)
        .with_menu(None)
        .with_custom_index(page)
        .with_background_color(backdrop())
        .with_data_directory(crate::setup::webview_folder())
        .with_disable_context_menu(!cfg!(debug_assertions))
        .with_on_window(|window, _| center(&window));
    match Icon::from_resource(1, None) {
        Ok(icon) => config.with_icon(icon),
        Err(_) => config,
    }
}

fn placement(window: &Window) -> Option<WINDOWPLACEMENT> {
    // SAFETY: WINDOWPLACEMENT besteht nur aus Zahlen, lauter Nullen sind ein gültiger Wert.
    let mut placement: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    // SAFETY: Das Fenster lebt, solange `window` lebt, und `placement` ist richtig groß angegeben.
    let found = unsafe { GetWindowPlacement(window.hwnd() as _, &mut placement) };
    (found != 0).then_some(placement)
}

/// Stellt das noch unsichtbare Fenster dorthin, wo es zuletzt stand, sonst in die Mitte.
fn restore(window: &Window) {
    let saved = files::load_place().filter(|place| place.right - place.left >= 400 && place.bottom - place.top >= 300);
    let Some((place, mut placement)) = saved.zip(placement(window)) else { return center(window) };
    placement.flags = 0;
    placement.showCmd = SW_HIDE as _;
    placement.rcNormalPosition = RECT { left: place.left, top: place.top, right: place.right, bottom: place.bottom };
    // SAFETY: wie oben. Windows rückt die Lage selbst zurecht, falls der Bildschirm von damals fehlt.
    unsafe { SetWindowPlacement(window.hwnd() as _, &placement) };
}

fn center(window: &Window) {
    let Some(monitor) = window.current_monitor() else { return };
    let (screen, origin, size) = (monitor.size(), monitor.position(), window.outer_size());
    // Unten bleibt Platz für die Taskleiste.
    let room = PhysicalSize::new(screen.width, screen.height.saturating_sub((56.0 * monitor.scale_factor()) as u32));
    let fitted = PhysicalSize::new(size.width.min(room.width), size.height.min(room.height));
    if fitted != size {
        window.set_inner_size(fitted);
    }
    let middle = |room: u32, size: u32| (room.saturating_sub(size) / 2) as i32;
    window.set_outer_position(PhysicalPosition::new(
        origin.x + middle(room.width, fitted.width),
        origin.y + middle(room.height, fitted.height),
    ));
}

fn remember(window: &Window) {
    let Some(placement) = placement(window) else { return };
    let rect = placement.rcNormalPosition;
    let maximized = placement.showCmd == SHOWN_MAXIMIZED || placement.flags & RESTORE_TO_MAXIMIZED != 0;
    files::save_place(Place { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, maximized });
}

/// Vor dem Schließen: Lage und Stand sichern. Bleibt Takt danach nicht als Anzeige am Bildschirm (`stays`), geht auch sie.
fn leave(window: &Window, stays: bool) {
    remember(window);
    store::save_all();
    if !stays {
        badge::remove();
    }
}

/// Steht das Fenster von Takt gerade vorn? Dann braucht es die Anzeige am Bildschirm nicht.
pub fn in_front() -> bool {
    let window = WINDOW.load(Ordering::Relaxed);
    // SAFETY: nur zwei Abfragen bei Windows, das die Nummer des Fensters selbst prüft
    unsafe { GetForegroundWindow() as isize == window && IsWindowVisible(window as _) != 0 }
}

/// Holt das Fenster zurück nach vorn. Sichtbar macht es die Fensterverwaltung selbst: Am ihr vorbei gezeigt, ließe es
/// sich danach nicht mehr schließen.
pub fn show() {
    let desktop = dioxus::desktop::window();
    desktop.window.set_visible(true);
    if desktop.window.is_minimized() {
        desktop.window.set_minimized(false);
    }
    desktop.window.set_focus();
    store::show_badge();
}

/// Beendet Takt ganz, auch wenn Schließen sonst nur das Fenster wegnimmt.
pub fn quit() {
    let desktop = dioxus::desktop::window();
    // Ein verstecktes Fenster hat seine Lage schon beim Schließen gesichert.
    if desktop.window.is_visible() {
        remember(&desktop.window);
    }
    store::save_all();
    badge::remove();
    desktop.set_close_behavior(WindowCloseBehaviour::WindowCloses);
    desktop.close();
}

/// Minimieren, Maximieren, Schließen und der obere Rand, an dem man die Höhe zieht.
/// `on_accent`: Die Knöpfe liegen auf der blauen Fläche der Startseite.
#[component]
pub fn Controls(on_accent: bool) -> Element {
    let desktop = dioxus::desktop::window();
    let mut maximized = use_signal(|| false);
    // Mit der Anzeige am Bildschirm nimmt Schließen nur das Fenster weg, die Uhr läuft weiter.
    let stays = use_memo(|| STATE.read().settings.keep_running && badge::installed());
    desktop.set_close_behavior(if stays() { WindowCloseBehaviour::WindowHides } else { WindowCloseBehaviour::WindowCloses });
    // Beim ersten Bild: War das Fenster zuletzt maximiert, ist es das wieder.
    use_hook({
        let desktop = desktop.clone();
        move || {
            if files::load_place().is_some_and(|place| place.maximized) {
                desktop.window.set_maximized(true);
                maximized.set(true);
            }
        }
    });
    use_wry_event_handler({
        let desktop = desktop.clone();
        move |event, _| match event {
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let now = desktop.window.is_maximized();
                if *maximized.peek() != now {
                    maximized.set(now);
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => leave(&desktop.window, *stays.peek()),
            // Die Anzeige am Bildschirm vertritt das Fenster: Sie kommt und geht, sobald es nach hinten oder vorn tritt.
            Event::WindowEvent { event: WindowEvent::Focused(_), .. } => store::show_badge(),
            _ => {}
        }
    });

    let grip = |direction: ResizeDirection| {
        let desktop = desktop.clone();
        move |_: MouseEvent| drop(desktop.window.drag_resize_window(direction))
    };
    let (minimize, toggle, close) = (desktop.clone(), desktop.clone(), desktop.clone());
    rsx! {
        if !maximized() {
            div { class: "edge left-0 w-2 cursor-nwse-resize", onmousedown: grip(ResizeDirection::NorthWest) }
            div { class: "edge right-2 left-2 cursor-ns-resize", onmousedown: grip(ResizeDirection::North) }
            div { class: "edge right-0 w-2 cursor-nesw-resize", onmousedown: grip(ResizeDirection::NorthEast) }
        }
        div { class: "caption", class: if on_accent { "on-accent" },
            button { tabindex: "-1", aria_label: "Minimieren", onclick: move |_| minimize.window.set_minimized(true), "\u{e921}" }
            button {
                tabindex: "-1",
                aria_label: if maximized() { "Verkleinern" } else { "Maximieren" },
                onclick: move |_| toggle.toggle_maximized(),
                if maximized() { "\u{e923}" } else { "\u{e922}" }
            }
            button {
                class: "close",
                tabindex: "-1",
                aria_label: "Schließen",
                onclick: move |_| {
                    leave(&close.window, *stays.peek());
                    close.close();
                    store::show_badge();
                },
                "\u{e8bb}"
            }
        }
    }
}
