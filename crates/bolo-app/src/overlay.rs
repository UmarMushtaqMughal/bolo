//! What shows above the other windows that Bolo listens and works. The user
//! chooses one of two designs, and only that one is ever seen: the bar, which is
//! a page like Bolo's own window, or the mini, which Bolo draws itself. Where it
//! cannot do that yet, the page shows the mini as well.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bolo_core::config::{InterfaceConfig, OverlayDesign, OverlayPosition};
use bolo_platform::pane;
use bolo_runtime::dictation::{Stage, Update};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::mini::{Look, Mini, Place};
use crate::state::{lock, AppState};
use crate::windows;

const PAGE: &str = "overlay";
/// Room for the bar, a message of a few lines and the shadow. Empty parts are
/// invisible and let clicks through.
const SIZE: (f64, f64) = (460.0, 140.0);
/// The bar needs this long to leave; see overlay.css.
const LEAVE: Duration = Duration::from_millis(260);
/// The text is in place already, so it gets out of the way.
const DONE: Duration = Duration::from_millis(420);
/// A message stays this long.
const READING: Duration = Duration::from_millis(3_600);
/// As long as `demonstrate` in overlay.js.
const DEMONSTRATION: Duration = Duration::from_millis(4_000);

pub struct Overlay {
    mini: Mini,
    /// Counts what the page is told to show, so only the latest one sends it away.
    turn: AtomicU64,
    is_loaded: AtomicBool,
    /// The page is to demonstrate itself as soon as it has loaded.
    is_awaited: AtomicBool,
    on_screen: Mutex<OnScreen>,
}

/// After a change of the design, both can be there for a moment.
#[derive(Default)]
struct OnScreen {
    page: bool,
    mini: bool,
}

impl Overlay {
    pub fn new(app: &AppHandle) -> Self {
        let app = app.clone();
        Self {
            mini: Mini::start(move |is_shown| {
                set_on_screen(&app.state::<Arc<AppState>>(), |on_screen| {
                    on_screen.mini = is_shown
                });
            }),
            turn: AtomicU64::new(0),
            is_loaded: AtomicBool::new(false),
            is_awaited: AtomicBool::new(false),
            on_screen: Mutex::default(),
        }
    }
}

/// Escape sends the overlay away, so Bolo needs that key as long as it is there.
fn set_on_screen(state: &AppState, change: impl FnOnce(&mut OnScreen)) {
    let mut on_screen = lock(&state.overlay.on_screen);
    change(&mut on_screen);
    state.watch_escape(on_screen.page || on_screen.mini);
}

/// Whether Bolo draws the chosen design itself, without a page.
fn is_drawn(interface: &InterfaceConfig) -> bool {
    pane::IS_AVAILABLE && interface.overlay_design == OverlayDesign::Mini
}

fn place(interface: &InterfaceConfig) -> Place {
    Place {
        at_bottom: interface.overlay == OverlayPosition::Bottom,
        is_clear: interface.glass,
    }
}

/// Get the page ready, if there has to be one. It takes a moment to load, so
/// that cannot wait until somebody speaks.
pub fn prepare(state: &Arc<AppState>) -> tauri::Result<()> {
    if is_drawn(&state.interface()) || state.app.get_webview_window(PAGE).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(&state.app, PAGE, WebviewUrl::App("overlay.html".into()))
        .title("Bolo status")
        .inner_size(SIZE.0, SIZE.1)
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
        .data_directory(windows::browser_data(state))
        .additional_browser_args(windows::BROWSER_ARGUMENTS)
        .build()?;
    #[cfg(windows)]
    if let Ok(handle) = window.hwnd() {
        bolo_platform::overlay::prepare(handle.0);
    }
    let _ = window.set_ignore_cursor_events(true);
    Ok(())
}

/// The user has chosen another design: the other one goes at once.
pub fn change_design(state: &Arc<AppState>) {
    if is_drawn(&state.interface()) {
        state.overlay.is_loaded.store(false, Ordering::SeqCst);
        if let Some(page) = state.app.get_webview_window(PAGE) {
            let _ = page.destroy();
        }
        set_on_screen(state, |on_screen| on_screen.page = false);
    } else {
        state.overlay.mini.vanish();
        let _ = prepare(state);
        state.adopt_helpers();
    }
}

/// The page is there and hears what it is told.
pub fn on_loaded(state: &Arc<AppState>) {
    state.overlay.is_loaded.store(true, Ordering::SeqCst);
    if state.overlay.is_awaited.swap(false, Ordering::SeqCst) {
        demonstrate(state);
    }
}

/// Follow a dictation. Runs on its thread, so nothing here may wait for a window.
pub fn follow(state: &Arc<AppState>, update: &Update) {
    let interface = state.interface();
    if is_drawn(&interface) {
        draw(&state.overlay.mini, update, place(&interface));
    } else if let Update::Stage { stage, message, .. } = update {
        // The page hears for itself what happens. It only has to be seen.
        let (owner, stage, has_message) = (Arc::clone(state), *stage, !message.is_empty());
        let _ = state
            .app
            .run_on_main_thread(move || follow_with_page(&owner, stage, has_message));
    }
}

fn draw(mini: &Mini, update: &Update, place: Place) {
    let (stage, message) = match update {
        Update::Level { level, .. } => return mini.level(*level),
        Update::Stage { stage, message, .. } => (*stage, message.as_str()),
        _ => return,
    };
    let say = |look, time| {
        if !message.is_empty() {
            mini.say(message, look, time, place);
        }
    };
    match stage {
        Stage::Starting | Stage::Recording => mini.appear(place),
        Stage::Transcribing | Stage::Rewriting => {
            mini.change(Look::Working);
            say(Look::Note, READING);
        }
        Stage::Done => {
            say(Look::Note, READING);
            mini.finish(DONE);
        }
        Stage::Dismissed | Stage::Idle => {
            say(Look::Note, READING / 2);
            mini.finish(Duration::ZERO);
        }
        Stage::Failed => {
            say(Look::Problem, READING * 2);
            mini.finish(Duration::ZERO);
        }
    }
}

/// Runs on the main thread, like everything that shows or hides the page.
fn follow_with_page(state: &AppState, stage: Stage, has_message: bool) {
    state.overlay.turn.fetch_add(1, Ordering::SeqCst);
    match stage {
        Stage::Starting | Stage::Recording => show(state),
        Stage::Transcribing | Stage::Rewriting => {}
        Stage::Done => hide_after(state, if has_message { READING } else { DONE }),
        Stage::Dismissed => hide_after(state, if has_message { READING / 2 } else { Duration::ZERO }),
        Stage::Failed => {
            show(state);
            hide_after(state, READING * 2);
        }
        Stage::Idle => hide_after(state, Duration::ZERO),
    }
}

/// A few words without a dictation.
pub fn note(state: &Arc<AppState>, text: String, time: Duration) {
    let interface = state.interface();
    if is_drawn(&interface) {
        state.overlay.mini.say(&text, Look::Note, time, place(&interface));
        return;
    }
    let owner = Arc::clone(state);
    let _ = state.app.run_on_main_thread(move || {
        owner.overlay.turn.fetch_add(1, Ordering::SeqCst);
        let _ = owner.app.emit_to(PAGE, "note", text);
        show(&owner);
        // Somebody who speaks wants to see that Bolo still listens.
        if !owner.dictating.load(Ordering::SeqCst) {
            hide_after(&owner, time);
        }
    });
}

/// What the chosen design looks like at work, for the settings.
pub fn demonstrate(state: &AppState) {
    let interface = state.interface();
    if is_drawn(&interface) {
        state.overlay.mini.demonstrate(place(&interface));
    } else if state.overlay.is_loaded.load(Ordering::SeqCst) {
        state.overlay.turn.fetch_add(1, Ordering::SeqCst);
        let _ = state.app.emit_to(PAGE, "demonstrate", ());
        show(state);
        hide_after(state, DEMONSTRATION);
    } else {
        state.overlay.is_awaited.store(true, Ordering::SeqCst);
    }
}

/// Escape was pressed: gone, whatever it shows.
pub fn dismiss(state: &Arc<AppState>) {
    state.overlay.mini.vanish();
    let owner = Arc::clone(state);
    let _ = state.app.run_on_main_thread(move || {
        owner.overlay.turn.fetch_add(1, Ordering::SeqCst);
        hide_after(&owner, Duration::ZERO);
    });
}

fn show(state: &AppState) {
    let Some(page) = state.app.get_webview_window(PAGE) else {
        return;
    };
    set_on_screen(state, |on_screen| on_screen.page = true);
    move_into_place(&page, state);
    #[cfg(windows)]
    if let Ok(handle) = page.hwnd() {
        bolo_platform::overlay::show(handle.0);
    }
    #[cfg(not(windows))]
    let _ = page.show();
}

fn hide_after(state: &AppState, delay: Duration) {
    let turn = state.overlay.turn.load(Ordering::SeqCst);
    let app = state.app.clone();
    std::thread::spawn(move || {
        let state = Arc::clone(&app.state::<Arc<AppState>>());
        let is_latest = move || state.overlay.turn.load(Ordering::SeqCst) == turn;
        std::thread::sleep(delay);
        if !is_latest() {
            return;
        }
        let _ = app.emit_to(PAGE, "leave", ());
        std::thread::sleep(LEAVE);
        let owner = app.clone();
        // It is shown on the main thread too, so nothing can come in between.
        let _ = app.run_on_main_thread(move || {
            if is_latest() {
                hide(&owner);
            }
        });
    });
}

fn hide(app: &AppHandle) {
    if let Some(page) = app.get_webview_window(PAGE) {
        #[cfg(windows)]
        if let Ok(handle) = page.hwnd() {
            bolo_platform::overlay::hide(handle.0);
        }
        #[cfg(not(windows))]
        let _ = page.hide();
    }
    set_on_screen(&app.state::<Arc<AppState>>(), |on_screen| on_screen.page = false);
}

/// The middle of the top edge, right below a laptop's camera, on the screen the
/// user is working on. Or the middle of the bottom edge.
fn move_into_place(page: &WebviewWindow, state: &AppState) {
    let (Some(monitor), Ok(size)) = (windows::current_monitor(page, state), page.outer_size()) else {
        return;
    };
    // Without the taskbar, wherever that is.
    let area = monitor.work_area();
    let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
    let y = match state.interface().overlay {
        OverlayPosition::Top => area.position.y,
        OverlayPosition::Bottom => area.position.y + area.size.height as i32 - size.height as i32,
    };
    let _ = page.set_position(PhysicalPosition::new(x, y));
}
