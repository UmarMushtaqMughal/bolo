//! Notification area icon.

use std::sync::Arc;

use bolo_core::config::HotkeyBehavior;
use bolo_core::Config;
use bolo_platform::Shortcut;
use bolo_runtime::dictation::Stage;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::windows;

const ID: &str = "bolo";
const MODE: &str = "mode:";

pub fn create(app: &AppHandle, state: &Arc<AppState>) -> tauri::Result<()> {
    let config = state.config();
    let mut builder = TrayIconBuilder::with_id(ID)
        .menu(&menu(app, &config)?)
        .show_menu_on_left_click(false)
        .tooltip(tooltip(&config))
        .on_menu_event(|app, event| {
            let state = app.state::<Arc<AppState>>();
            match event.id().as_ref() {
                "dictate" => state.dictation().toggle(),
                "open" => windows::show_main(app),
                "quit" => app.exit(0),
                other => {
                    if let Some(mode) = other.strip_prefix(MODE) {
                        let _ = state.set_mode(mode);
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                windows::show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn tooltip(config: &Config) -> String {
    let verb = match config.hotkeys.behavior {
        HotkeyBehavior::Toggle => "press",
        _ => "hold",
    };
    let key = Shortcut::parse(&config.hotkeys.dictate).map(|shortcut| shortcut.label());
    format!(
        "Bolo: {verb} {} to speak ({})",
        key.unwrap_or_default(),
        config.mode_for_app(None).name
    )
}

fn menu(app: &AppHandle, config: &Config) -> tauri::Result<Menu<tauri::Wry>> {
    let modes = Submenu::new(app, "Mode", true)?;
    for mode in &config.modes {
        modes.append(&CheckMenuItem::with_id(
            app,
            format!("{MODE}{}", mode.id),
            &mode.name,
            true,
            mode.id == config.active_mode,
            None::<&str>,
        )?)?;
    }
    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "dictate", "Start or stop dictation", true, None::<&str>)?,
            &modes,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "open", "Open Bolo", true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )
}

/// Show changed modes or shortcuts.
pub fn refresh(app: &AppHandle, config: &Config) {
    if let Some(tray) = app.tray_by_id(ID) {
        if let Ok(menu) = menu(app, config) {
            let _ = tray.set_menu(Some(menu));
        }
        let _ = tray.set_tooltip(Some(tooltip(config)));
    }
}

pub fn show_stage(app: &AppHandle, stage: Stage) {
    if let Some(tray) = app.tray_by_id(ID) {
        let text = match stage {
            Stage::Recording => "Bolo: listening".to_owned(),
            Stage::Transcribing | Stage::Rewriting => "Bolo: writing".to_owned(),
            _ => tooltip(&app.state::<Arc<AppState>>().config()),
        };
        let _ = tray.set_tooltip(Some(text));
    }
}
