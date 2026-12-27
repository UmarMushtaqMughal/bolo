#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod glass;
mod meetings;
mod state;
mod tray;
mod windows;

use std::sync::Arc;

use bolo_platform::{Action, HotkeyEvent, Hotkeys, Shortcut};
use bolo_runtime::launcher;
use tauri::{Manager, RunEvent};

use state::AppState;

fn main() {
    // The same program also serves as the speech worker.
    if launcher::run_as_helper() {
        return;
    }
    let hidden = std::env::args().any(|argument| argument == "--hidden");
    let app = tauri::Builder::default()
        // Must be the first plugin: a second start only shows the window.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            windows::show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(commands::handler())
        .setup(move |app| {
            let state = AppState::start(app.handle())?;
            let start_hidden = hidden || state.config().interface.start_hidden;
            app.manage(Arc::clone(&state));
            windows::create(app.handle(), &state, start_hidden)?;
            tray::create(app.handle(), &state)?;
            start_hotkeys(&state);
            state.load_in_background();
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Bolo could not start: {error}");
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            app.state::<Arc<AppState>>().shutdown();
        }
    });
}

fn start_hotkeys(state: &Arc<AppState>) {
    let to_dictation = state.dictation().hotkey_sender();
    let weak = Arc::downgrade(state);
    let hotkeys = Hotkeys::start(move |event| match event {
        HotkeyEvent::Pressed(Action::NextMode) => {
            if let Some(state) = weak.upgrade() {
                // Settings are written to disk; keep that off the key thread.
                std::thread::spawn(move || state.next_mode());
            }
        }
        other => to_dictation(other),
    });
    match hotkeys {
        Ok(hotkeys) => {
            state.set_hotkeys(hotkeys);
            state.bind_shortcuts();
        }
        Err(problem) => state.report_shortcut_problem(problem.to_string()),
    }
}

/// The key that cancels a dictation, bound only while there is one.
fn escape() -> Shortcut {
    Shortcut::Combination {
        modifiers: Default::default(),
        key: "Escape".into(),
    }
}
