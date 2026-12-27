//! The main window, and the orb that drops from the top of the screen.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bolo_core::config::{InterfaceConfig, OverlayPosition, Theme};
use bolo_runtime::dictation::Stage;
use serde::Serialize;
use tauri::window::Color;
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use crate::state::AppState;

const MAIN: &str = "main";
const OVERLAY: &str = "overlay";
/// Room for the orb, its glow and two lines of text. Empty parts are invisible
/// and let clicks through.
const OVERLAY_SIZE: (f64, f64) = (460.0, 184.0);
/// The orb needs this long to leave; see `leave` in overlay.css.
const LEAVE: Duration = Duration::from_millis(260);
/// A message stays this long before the orb leaves.
const READING: Duration = Duration::from_millis(3_600);

/// WebView2 is a whole browser and contacts Microsoft by itself: safety lists,
/// experiments, component updates, and with `OneAuth` the account Windows is
/// signed in with. Bolo's pages are part of the program, so all of that is
/// switched off. These switches are not a promise from Microsoft; what would
/// still get past them is stopped by `Desktop::close_network`.
const BROWSER_ARGUMENTS: &str = "\
--host-resolver-rules=\"MAP * ~NOTFOUND, EXCLUDE *.localhost, EXCLUDE localhost\" \
--disable-background-networking --disable-component-update --disable-domain-reliability \
--disable-sync --no-pings --no-first-run --disable-breakpad --metrics-recording-only \
--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,OptimizationHints,MediaRouter,Translate,\
msOneAuthWAM,msLazyLoadOneAuthInWebView,msLoadOneAuthInBackground,msForceOneAuthWAM \
--proxy-server=\"direct://\"";

/// Counts what the orb is told to show, so only the latest one sends it away.
static OVERLAY_TURN: AtomicU64 = AtomicU64::new(0);

pub fn create(app: &AppHandle, state: &Arc<AppState>, hidden: bool) -> tauri::Result<()> {
    let interface = state.config().interface;
    let browser_data = state.paths.root().join("webview");

    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Bolo")
        .inner_size(1060.0, 720.0)
        .min_inner_size(820.0, 560.0)
        .center()
        .decorations(false)
        .shadow(true)
        .visible(false)
        .theme(theme(interface.theme))
        .data_directory(browser_data.clone())
        .additional_browser_args(BROWSER_ARGUMENTS);
    // macOS has a dependable blur of its own; elsewhere the page paints the
    // glass, see `glass.rs`.
    #[cfg(target_os = "macos")]
    let builder = builder.transparent(true);
    let main = builder.build()?;
    let weak = Arc::downgrade(state);
    let window = main.clone();
    main.on_window_event(move |event| match event {
        // Closing the window keeps the shortcut working; quit from the tray.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let _ = window.hide();
        }
        WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(placement) = placement(&window) {
                let _ = window.emit_to(MAIN, "placed", placement);
            }
        }
        WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => {
            let _ = window.emit("drag", true);
        }
        WindowEvent::DragDrop(DragDropEvent::Leave) => {
            let _ = window.emit("drag", false);
        }
        WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
            let _ = window.emit("drag", false);
            if let Some(state) = weak.upgrade() {
                state
                    .files
                    .add(paths.iter().filter(|path| path.is_file()).cloned());
                let _ = window.emit("show-page", "files");
            }
        }
        WindowEvent::ThemeChanged(_) => {
            if let Some(state) = weak.upgrade() {
                apply_appearance(&state.app, &state.config().interface);
            }
        }
        _ => {}
    });

    let overlay = WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App("overlay.html".into()))
        .title("Bolo status")
        .inner_size(OVERLAY_SIZE.0, OVERLAY_SIZE.1)
        .resizable(false)
        .decorations(false)
        .shadow(false)
        .transparent(true)
        // Otherwise Windows 11 fills the transparent parts with white.
        .background_color(Color(0, 0, 0, 0))
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .data_directory(browser_data)
        .additional_browser_args(BROWSER_ARGUMENTS)
        .build()?;
    #[cfg(windows)]
    if let Ok(handle) = overlay.hwnd() {
        bolo_platform::overlay::prepare(handle.0);
    }
    let _ = overlay.set_ignore_cursor_events(true);

    apply_appearance(app, &interface);
    if !hidden {
        show_main(app);
    }
    Ok(())
}

fn theme(theme: Theme) -> Option<tauri::Theme> {
    match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

pub fn apply_appearance(app: &AppHandle, interface: &InterfaceConfig) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let _ = window.set_theme(theme(interface.theme));
    #[cfg(target_os = "macos")]
    {
        use tauri::window::{Effect, EffectsBuilder};
        let effects = interface
            .glass
            .then(|| EffectsBuilder::new().effect(Effect::HudWindow).build());
        let _ = window.set_effects(effects);
    }
    // Shown until the page has drawn itself; the same as --solid in base.css.
    #[cfg(not(target_os = "macos"))]
    {
        let dark = window.theme().is_ok_and(|theme| theme == tauri::Theme::Dark);
        let plain = if dark {
            Color(16, 32, 31, 255)
        } else {
            Color(230, 238, 235, 255)
        };
        let _ = window.set_background_color(Some(plain));
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Where the page lies on its screen, in the page's own units. The wallpaper
/// behind the glass stays in place while the window moves over it.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Placement {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

fn placement(window: &WebviewWindow) -> Option<Placement> {
    let position = window.inner_position().ok()?;
    let monitor = window.current_monitor().ok()??;
    let scale = window.scale_factor().ok()?;
    let (origin, size) = (monitor.position(), monitor.size());
    Some(Placement {
        x: f64::from(position.x - origin.x) / scale,
        y: f64::from(position.y - origin.y) / scale,
        width: f64::from(size.width) / scale,
        height: f64::from(size.height) / scale,
    })
}

pub fn main_placement(app: &AppHandle) -> Option<Placement> {
    placement(&app.get_webview_window(MAIN)?)
}

/// Follow a dictation. Runs on the main thread, so it never delays recording.
pub fn update_overlay(state: &AppState, stage: Stage, has_message: bool) {
    OVERLAY_TURN.fetch_add(1, Ordering::SeqCst);
    match stage {
        Stage::Starting | Stage::Recording => show_overlay(state),
        Stage::Transcribing | Stage::Rewriting => {}
        // The text is in place already, so the orb gets out of the way.
        Stage::Done => hide_overlay_after(
            state,
            if has_message {
                READING
            } else {
                Duration::from_millis(420)
            },
        ),
        Stage::Dismissed => hide_overlay_after(state, if has_message { READING / 2 } else { Duration::ZERO }),
        Stage::Failed => {
            show_overlay(state);
            hide_overlay_after(state, READING * 2);
        }
        Stage::Idle => hide_overlay_after(state, Duration::ZERO),
    }
}

/// Tell the user which mode the shortcut switched to.
pub fn flash_mode(state: &AppState, name: &str) {
    OVERLAY_TURN.fetch_add(1, Ordering::SeqCst);
    let _ = state.app.emit_to(OVERLAY, "mode", name);
    show_overlay(state);
    hide_overlay_after(state, Duration::from_millis(1_200));
}

fn show_overlay(state: &AppState) {
    let Some(overlay) = state.app.get_webview_window(OVERLAY) else {
        return;
    };
    place(&overlay, state);
    #[cfg(windows)]
    if let Ok(handle) = overlay.hwnd() {
        bolo_platform::overlay::show(handle.0);
    }
    #[cfg(not(windows))]
    let _ = overlay.show();
}

fn hide_overlay_after(state: &AppState, delay: Duration) {
    let turn = OVERLAY_TURN.load(Ordering::SeqCst);
    let app = state.app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        if OVERLAY_TURN.load(Ordering::SeqCst) != turn {
            return;
        }
        let _ = app.emit_to(OVERLAY, "leave", ());
        std::thread::sleep(LEAVE);
        if OVERLAY_TURN.load(Ordering::SeqCst) != turn {
            return;
        }
        if let Some(overlay) = app.get_webview_window(OVERLAY) {
            #[cfg(windows)]
            if let Ok(handle) = overlay.hwnd() {
                bolo_platform::overlay::hide(handle.0);
            }
            #[cfg(not(windows))]
            let _ = overlay.hide();
        }
    });
}

/// The middle of the top edge, right below a laptop's camera, on the screen the
/// user is working on. Or the middle of the bottom edge.
fn place(overlay: &WebviewWindow, state: &AppState) {
    let monitors = overlay.available_monitors().unwrap_or_default();
    let centre = state.desktop.foreground_app().map(|app| {
        let (left, top, width, height) = app.bounds;
        (left + width / 2, top + height / 2)
    });
    let monitor = centre
        .and_then(|(x, y)| {
            monitors.iter().find(|monitor| {
                let (origin, size) = (monitor.position(), monitor.size());
                (origin.x..origin.x + size.width as i32).contains(&x)
                    && (origin.y..origin.y + size.height as i32).contains(&y)
            })
        })
        .cloned()
        .or_else(|| overlay.primary_monitor().ok().flatten());
    let (Some(monitor), Ok(size)) = (monitor, overlay.outer_size()) else {
        return;
    };
    // Without the taskbar, wherever that is.
    let area = monitor.work_area();
    let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
    let y = match state.config().interface.overlay {
        OverlayPosition::Top => area.position.y,
        OverlayPosition::Bottom => area.position.y + area.size.height as i32 - size.height as i32,
    };
    let _ = overlay.set_position(PhysicalPosition::new(x, y));
}
