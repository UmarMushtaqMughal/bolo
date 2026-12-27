//! Functions the pages can call.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use bolo_audio::capture::{self, InputDevice};
use bolo_audio::decode::MEDIA_EXTENSIONS;
use bolo_core::catalog::{self, ModelSpec};
use bolo_core::export::{self, Format};
use bolo_core::hardware::{self, Hardware, Recommendation};
use bolo_core::history::{Entry, EntryKind, Statistics, TimedText};
use bolo_core::modes::{self, Mode, ModeKind};
use bolo_core::rewrite::{self, Outcome};
use bolo_core::{prompt, Config};
use bolo_platform::{Permission, Shortcut};
use bolo_runtime::files::Job;
use bolo_runtime::language::{LanguageService, LanguageStatus};
use bolo_runtime::meeting::Recording;
use bolo_runtime::setup::{self, Item};
use bolo_runtime::speech::SpeechStatus;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::meetings::{self, MeetingStatus};
use crate::state::{lock, AppState};
use crate::windows::Placement;
use crate::{glass, windows};

type App<'a> = State<'a, Arc<AppState>>;
type Answer<T> = Result<T, String>;

fn sentence(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        snapshot,
        save_config,
        set_mode,
        default_mode,
        check_shortcut,
        pause_shortcuts,
        toggle_dictation,
        cancel_dictation,
        try_mode,
        list_history,
        open_entry,
        delete_entry,
        clear_history,
        statistics,
        copy_text,
        export_entry,
        reveal,
        open_data_folder,
        pick_files,
        cancel_job,
        retry_job,
        clear_jobs,
        start_meeting,
        stop_meeting,
        cancel_meeting,
        resume_meeting,
        unfinished_meetings,
        rewrite_notes,
        models,
        install_model,
        cancel_install,
        remove_model,
        microphones,
        permissions,
        open_permission,
        restart_as_administrator,
        ollama_models,
        network_report,
        backdrop,
        window_action,
    ]
}

#[derive(Serialize)]
struct Snapshot {
    version: &'static str,
    config: Config,
    hardware: Hardware,
    speech: SpeechStatus,
    language: LanguageStatus,
    jobs: Vec<Job>,
    meeting: MeetingStatus,
    models: Vec<ModelView>,
    permissions: Vec<Permission>,
    problems: Vec<String>,
    out_of_reach: Option<String>,
    data_folder: String,
    recommendation: Recommendation,
}

#[derive(Serialize)]
struct ModelView {
    #[serde(flatten)]
    spec: &'static ModelSpec,
    installed: bool,
    recommended: bool,
}

fn model_views(state: &AppState) -> Vec<ModelView> {
    let recommendation = state.hardware().recommend();
    catalog::MODELS
        .iter()
        .map(|spec| ModelView {
            installed: spec.is_installed(&state.paths),
            recommended: [recommendation.speech_model, recommendation.language_model].contains(&spec.id),
            spec,
        })
        .collect()
}

#[tauri::command(async)]
fn snapshot(state: App) -> Snapshot {
    let hardware = state.hardware();
    Snapshot {
        version: env!("CARGO_PKG_VERSION"),
        config: state.config(),
        recommendation: hardware.recommend(),
        hardware,
        speech: state.dictation().speech().status(),
        language: state.language.status(),
        jobs: state.files.jobs(),
        meeting: state.meetings.status(),
        models: model_views(&state),
        permissions: state.desktop.permissions(),
        problems: state.problems(),
        out_of_reach: state.out_of_reach(),
        data_folder: state.paths.root().display().to_string(),
    }
}

#[tauri::command(async)]
fn save_config(state: App, config: Config) -> Answer<Config> {
    state.save_config(config)
}

#[tauri::command(async)]
fn set_mode(state: App, id: String) -> Answer<()> {
    state.set_mode(&id)
}

/// The original version of a built-in mode, for "Reset".
#[tauri::command]
fn default_mode(id: String) -> Option<Mode> {
    modes::built_in().into_iter().find(|mode| mode.id == id)
}

/// The normal spelling of a shortcut, or why it cannot be used.
#[tauri::command]
fn check_shortcut(text: String) -> Answer<String> {
    Shortcut::parse(&text)
        .map(|shortcut| shortcut.to_string())
        .map_err(sentence)
}

/// While the user chooses a new key, Bolo's own shortcuts must not react.
#[tauri::command(async)]
fn pause_shortcuts(state: App, paused: bool) {
    if paused {
        state.release_shortcuts();
    } else {
        state.bind_shortcuts();
    }
}

#[tauri::command]
fn toggle_dictation(state: App) {
    state.dictation().toggle();
}

#[tauri::command]
fn cancel_dictation(state: App) {
    state.dictation().cancel();
}

/// Run sample text through a mode that may not be saved yet.
#[tauri::command(async)]
fn try_mode(state: App, mode: Mode, text: String, context: Option<String>) -> Outcome {
    let config = state.config();
    let _hold = state.language.hold(true);
    let client = if mode.kind == ModeKind::Raw {
        Err(bolo_core::llm::LlmError::Loading)
    } else {
        state
            .language
            .prepare(prompt::preamble(&mode, &config.vocabulary, config.llm.strict));
        state.language.client(Duration::from_secs(60))
    };
    rewrite::finish(
        &text,
        context.as_deref(),
        &mode,
        &config.vocabulary,
        &config.llm,
        client.as_ref().map_err(Clone::clone),
    )
}

#[tauri::command(async)]
fn list_history(
    state: App,
    search: String,
    kind: Option<EntryKind>,
    limit: u32,
    offset: u32,
) -> Answer<Vec<Entry>> {
    lock(&state.history)
        .list(&search, kind, limit.min(200), offset)
        .map_err(sentence)
}

#[derive(Serialize)]
struct OpenEntry {
    entry: Entry,
    segments: Vec<TimedText>,
}

#[tauri::command(async)]
fn open_entry(state: App, id: i64) -> Answer<OpenEntry> {
    let history = lock(&state.history);
    let entry = history
        .get(id)
        .map_err(sentence)?
        .ok_or("That entry was deleted.")?;
    let segments = history.segments(id).map_err(sentence)?;
    Ok(OpenEntry { entry, segments })
}

#[tauri::command(async)]
fn delete_entry(state: App, id: i64) -> Answer<()> {
    lock(&state.history).delete(id).map_err(sentence)
}

#[tauri::command(async)]
fn clear_history(state: App) -> Answer<()> {
    lock(&state.history).clear().map_err(sentence)
}

#[tauri::command(async)]
fn statistics(state: App) -> Answer<Statistics> {
    lock(&state.history).statistics().map_err(sentence)
}

#[tauri::command(async)]
fn copy_text(state: App, text: String) -> Answer<()> {
    state.desktop.copy(&text).map_err(sentence)
}

/// Write a transcript to the exports folder and return the file's path.
#[tauri::command(async)]
fn export_entry(state: App, id: i64, format: String) -> Answer<String> {
    let format = Format::parse(&format).ok_or("Unknown format.")?;
    let (entry, segments) = {
        let history = lock(&state.history);
        let entry = history
            .get(id)
            .map_err(sentence)?
            .ok_or("That entry was deleted.")?;
        (entry, history.segments(id).map_err(sentence)?)
    };
    let folder = state.export_folder();
    std::fs::create_dir_all(&folder).map_err(sentence)?;
    let name: String = std::path::Path::new(&entry.title)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    let name = if name.trim().is_empty() {
        "transcript"
    } else {
        name.trim()
    };
    let path = folder.join(format!("{name} {id}.{}", format.extension()));
    std::fs::write(&path, export::render(&entry, &segments, format)).map_err(sentence)?;
    Ok(path.display().to_string())
}

#[tauri::command(async)]
fn reveal(state: App, path: PathBuf) -> Answer<()> {
    if !path.exists() {
        return Err("The file is no longer there.".into());
    }
    state.desktop.reveal(&path);
    Ok(())
}

#[tauri::command(async)]
fn open_data_folder(state: App) {
    state.desktop.reveal(&state.paths.config());
}

#[tauri::command(async)]
fn pick_files(app: AppHandle, state: App) {
    let files = app
        .dialog()
        .file()
        .set_title("Choose audio or video files")
        .add_filter("Audio and video", MEDIA_EXTENSIONS)
        .add_filter("All files", &["*"])
        .blocking_pick_files()
        .unwrap_or_default();
    state
        .files
        .add(files.into_iter().filter_map(|file| file.into_path().ok()));
}

#[tauri::command]
fn cancel_job(state: App, id: u64) {
    state.files.cancel(id);
}

#[tauri::command]
fn retry_job(state: App, id: u64) {
    state.files.retry(id);
}

#[tauri::command]
fn clear_jobs(state: App) {
    state.files.clear_finished();
}

#[tauri::command(async)]
fn start_meeting(state: App, title: String) -> Answer<()> {
    meetings::start(&state, title)
}

#[tauri::command(async)]
fn stop_meeting(state: App) -> Answer<()> {
    meetings::stop(&state)
}

#[tauri::command]
fn cancel_meeting(state: App) {
    state.meetings.cancel();
}

#[tauri::command(async)]
fn resume_meeting(state: App, folder: PathBuf) -> Answer<()> {
    meetings::resume(&state, &folder)
}

#[tauri::command(async)]
fn unfinished_meetings(state: App) -> Vec<Recording> {
    meetings::unfinished(&state)
}

#[tauri::command(async)]
fn rewrite_notes(state: App, id: i64) -> Answer<()> {
    let segments = lock(&state.history).segments(id).map_err(sentence)?;
    meetings::write_notes(&state, id, &segments, |_| {})
}

#[tauri::command(async)]
fn models(state: App) -> Vec<ModelView> {
    model_views(&state)
}

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum InstallEvent {
    Progress {
        /// What the user asked for. `progress.id` can be something it needs.
        wanted: String,
        #[serde(flatten)]
        progress: setup::InstallProgress,
    },
    Done {
        id: String,
    },
    Failed {
        id: String,
        message: String,
    },
}

#[tauri::command(async)]
fn install_model(state: App, id: String) -> Answer<()> {
    let item = Item::find(&id).ok_or("There is no such model for this computer.")?;
    let items = setup::with_requirements(item).map_err(sentence)?;
    if state.installing.swap(true, Ordering::SeqCst) {
        return Err("Another download is still running.".into());
    }
    state.cancel_install.store(false, Ordering::SeqCst);
    let state = Arc::clone(&state);
    std::thread::spawn(move || {
        state.guard_network();
        let result = setup::install(&items, &state.paths, &state.cancel_install, |progress| {
            let wanted = id.clone();
            let _ = state
                .app
                .emit("install", InstallEvent::Progress { wanted, progress });
        });
        state.installing.store(false, Ordering::SeqCst);
        state.guard_network();
        let event = match result {
            Ok(()) => InstallEvent::Done { id },
            Err(problem) => InstallEvent::Failed {
                id,
                message: problem.to_string(),
            },
        };
        let _ = state.app.emit("install", event);
        // A new engine shows the GPUs, and a new model can be used at once.
        state.load_in_background();
    });
    Ok(())
}

#[tauri::command]
fn cancel_install(state: App) {
    state.cancel_install.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
fn remove_model(state: App, id: String) -> Answer<()> {
    let spec = catalog::find(&id).ok_or("There is no such model.")?;
    let path = spec.path(&state.paths);
    // A model that is loaded cannot be deleted.
    match spec.role {
        catalog::Role::Language => state.language.stop(),
        catalog::Role::Speech | catalog::Role::Voice => state.dictation().speech().unload(),
        catalog::Role::Speakers => {}
    }
    std::fs::remove_file(&path).map_err(|error| format!("{} could not be deleted: {error}", spec.name))?;
    let mut config = state.config();
    if config.speech.model == id {
        config.speech.model.clear();
    }
    if config.llm.model == id {
        config.llm.model.clear();
    }
    state.save_config(config).map(|_| ())
}

#[tauri::command(async)]
fn microphones() -> Answer<Vec<InputDevice>> {
    capture::microphones().map_err(sentence)
}

#[tauri::command(async)]
fn permissions(state: App) -> Vec<Permission> {
    state.desktop.permissions()
}

#[tauri::command(async)]
fn open_permission(state: App, id: String) {
    state.desktop.open_permission_settings(&id);
}

/// The new Bolo waits until this one is gone.
#[tauri::command(async)]
fn restart_as_administrator(app: AppHandle, state: App) -> Answer<()> {
    state.desktop.start_as_administrator().map_err(sentence)?;
    app.exit(0);
    Ok(())
}

#[tauri::command(async)]
fn ollama_models(state: App, url: String) -> Answer<Vec<String>> {
    LanguageService::list_models(&url, &state.config().network).map_err(sentence)
}

#[derive(Serialize)]
struct NetworkReport {
    /// Whether the system tells which program owns a connection.
    known: bool,
    /// The system itself stops anything that would leave this computer.
    enforced: bool,
    processes: usize,
    local: usize,
    /// Connections that leave this computer. Only a download may cause any.
    outside: Vec<String>,
    downloading: bool,
}

/// Bolo's own connections right now, including its helper processes.
#[tauri::command(async)]
fn network_report(state: App) -> NetworkReport {
    let processes = hardware::process_tree();
    let connections = state.desktop.connections();
    let ours: Vec<_> = connections
        .iter()
        .flatten()
        .filter(|connection| processes.contains(&connection.process))
        .collect();
    let outside: Vec<String> = ours
        .iter()
        .filter(|connection| !connection.stays_on_this_computer())
        .map(|connection| {
            connection
                .remote
                .map_or_else(|| connection.local.to_string(), |remote| remote.to_string())
        })
        .collect();
    NetworkReport {
        known: connections.is_some(),
        enforced: state.network_closed.load(Ordering::SeqCst),
        processes: processes.len(),
        local: ours.len() - outside.len(),
        outside,
        downloading: state.installing.load(Ordering::Relaxed),
    }
}

#[derive(Serialize)]
struct Backdrop {
    /// The system blurs what is behind the window, so there is no picture.
    native: bool,
    picture: Option<String>,
    placement: Option<Placement>,
}

/// What shines through the glass of the main window.
#[tauri::command(async)]
fn backdrop(state: App, dark: bool) -> Backdrop {
    Backdrop {
        native: cfg!(target_os = "macos"),
        picture: glass::backdrop(state.desktop.as_ref(), dark),
        placement: windows::main_placement(&state.app),
    }
}

#[tauri::command]
fn window_action(app: AppHandle, action: String) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = match action.as_str() {
        "minimize" => window.minimize(),
        "maximize" if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        "maximize" => window.maximize(),
        "hide" => window.hide(),
        "quit" => {
            app.exit(0);
            Ok(())
        }
        _ => Ok(()),
    };
}
