//! Recording a meeting and working on it afterwards.
//!
//! The two are independent: the next meeting can be recorded while the last one
//! is still being transcribed.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bolo_core::history::TimedText;
use bolo_runtime::batch::{BatchError, Control};
use bolo_runtime::meeting::{self, MeetingRecorder, Recording};
use serde::Serialize;
use tauri::Emitter;

use crate::state::{lock, AppState};

#[derive(Debug, Clone, Default, Serialize)]
pub struct MeetingStatus {
    /// Set while a meeting is being recorded.
    recording: Option<Live>,
    /// What happens to the recordings made before.
    work: Work,
}

impl MeetingStatus {
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn is_working(&self) -> bool {
        matches!(self.work, Work::Working { .. })
    }
}

#[derive(Debug, Clone, Serialize)]
struct Live {
    id: i64,
    microphone: bool,
    system: bool,
    title: String,
    /// Moments the user marked, in milliseconds.
    marks: Vec<i64>,
    /// For example that only the microphone could be recorded.
    notice: Option<String>,
}

impl Live {
    fn of(recorder: &MeetingRecorder) -> Self {
        let about = recorder.about().clone();
        Self {
            id: recorder.id(),
            microphone: recorder.has_microphone(),
            system: recorder.has_system(),
            title: about.title,
            marks: about.marks,
            notice: recorder.notice.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Work {
    #[default]
    Idle,
    Working {
        /// Of the meeting.
        title: String,
        step: String,
        share: f32,
    },
    Done {
        entry_id: i64,
        /// Set when the transcript is there but the notes are not.
        notice: Option<String>,
    },
    Failed {
        message: String,
    },
}

#[derive(Default)]
pub struct Meetings {
    recorder: Mutex<Option<MeetingRecorder>>,
    control: Mutex<Option<Arc<Control>>>,
    /// Held while a recording is worked on, so they are done one by one.
    turn: Mutex<()>,
    status: Mutex<MeetingStatus>,
    paused: AtomicBool,
}

impl Meetings {
    pub fn status(&self) -> MeetingStatus {
        lock(&self.status).clone()
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
        if let Some(control) = lock(&self.control).as_ref() {
            control.pause.store(paused, Ordering::Relaxed);
        }
    }

    pub fn cancel(&self) {
        if let Some(control) = lock(&self.control).as_ref() {
            control.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// The loudest moment of both sides in every second of the running meeting.
    pub fn so_far(&self) -> Vec<(f32, f32)> {
        lock(&self.recorder)
            .as_ref()
            .map(MeetingRecorder::so_far)
            .unwrap_or_default()
    }

    /// Close the files properly when Bolo quits during a meeting. The recording
    /// is offered again at the next start.
    pub fn shutdown(&self) {
        self.cancel();
        if let Some(recorder) = lock(&self.recorder).take() {
            let _ = recorder.stop();
        }
    }
}

fn update(state: &AppState, change: impl FnOnce(&mut MeetingStatus)) {
    let status = {
        let mut status = lock(&state.meetings.status);
        change(&mut status);
        status.clone()
    };
    let _ = state.app.emit("meeting", status);
}

fn set_work(state: &AppState, work: Work) {
    update(state, |status| status.work = work);
}

pub fn start(state: &Arc<AppState>, title: String) -> Result<(), String> {
    state.stop_microphone_test();
    let live = {
        let mut slot = lock(&state.meetings.recorder);
        if slot.is_some() {
            return Err("A meeting is already being recorded.".into());
        }
        let recorder = MeetingRecorder::start(&state.paths, &state.config(), &title)?;
        let live = Live::of(&recorder);
        *slot = Some(recorder);
        live
    };
    let id = live.id;
    update(state, |status| status.recording = Some(live));
    let weak = Arc::downgrade(state);
    std::thread::spawn(move || loop {
        std::thread::sleep(meeting::LEVEL_INTERVAL);
        let Some(state) = weak.upgrade() else { return };
        let levels = lock(&state.meetings.recorder)
            .as_mut()
            .filter(|recorder| recorder.id() == id)
            .map(MeetingRecorder::levels);
        let Some(levels) = levels else { return };
        let _ = state.app.emit("meeting-level", levels);
    });
    Ok(())
}

/// Keep a reopened window or a different page in sync with the live recorder.
fn change<T>(state: &AppState, change: impl FnOnce(&mut MeetingRecorder) -> T) -> Result<T, String> {
    let mut slot = lock(&state.meetings.recorder);
    let recorder = slot.as_mut().ok_or("No meeting is being recorded.")?;
    let result = change(recorder);
    let live = Live::of(recorder);
    update(state, |status| status.recording = Some(live));
    Ok(result)
}

pub fn set_title(state: &AppState, title: &str) -> Result<(), String> {
    change(state, |recorder| recorder.set_title(title))
}

pub fn mark(state: &AppState) -> Result<i64, String> {
    change(state, MeetingRecorder::mark)
}

pub fn stop(state: &Arc<AppState>) -> Result<(), String> {
    let recorder = lock(&state.meetings.recorder)
        .take()
        .ok_or("No meeting is being recorded.")?;
    let recording = recorder.stop();
    update(state, |status| status.recording = None);
    process(state, recording?);
    Ok(())
}

/// Transcribe a recording and write notes, in the background.
pub fn process(state: &Arc<AppState>, recording: Recording) {
    let state = Arc::clone(state);
    std::thread::spawn(move || {
        let _turn = lock(&state.meetings.turn);
        let control = Arc::new(Control::default());
        control
            .pause
            .store(state.meetings.paused.load(Ordering::Relaxed), Ordering::Relaxed);
        *lock(&state.meetings.control) = Some(Arc::clone(&control));
        set_work(
            &state,
            Work::Working {
                title: recording.about.title.clone(),
                step: "Loading the speech model".into(),
                share: 0.0,
            },
        );
        let folder = recording.folder.display();
        let work = match work(&state, &recording, &control) {
            Ok((entry_id, notice)) => Work::Done { entry_id, notice },
            Err(BatchError::Cancelled) => Work::Failed {
                message: format!("Stopped. The recording is kept in {folder} and can be transcribed later."),
            },
            Err(BatchError::Failed(message)) => Work::Failed {
                message: format!("{message} The recording is kept in {folder}."),
            },
        };
        *lock(&state.meetings.control) = None;
        set_work(&state, work);
        let _ = state.app.emit("history", ());
    });
}

fn work(
    state: &AppState,
    recording: &Recording,
    control: &Control,
) -> Result<(i64, Option<String>), BatchError> {
    let config = state.config();
    let report = |step: String, share| {
        let title = recording.about.title.clone();
        set_work(state, Work::Working { title, step, share });
    };
    let (entry, segments) = meeting::transcribe(
        recording,
        &state.launcher,
        &state.paths,
        &config,
        &state.hardware(),
        control,
        |progress| report(progress.step, progress.share),
    )?;
    // Saved before the notes: whatever happens to them, the transcript is safe.
    let id = {
        let mut history = lock(&state.history);
        history
            .add(&entry, &segments)
            .and_then(|id| history.add_marks(id, &recording.about.marks).map(|()| id))
            .map_err(|error| BatchError::Failed(format!("The transcript could not be saved: {error}")))?
    };
    meeting::mark_done(recording, config.meetings.keep_audio);
    let _ = state.app.emit("history", ());
    if !config.meetings.summarize {
        return Ok((id, None));
    }
    let report = |share| report("Writing notes".into(), share);
    Ok((id, write_notes(state, id, &segments, report).err()))
}

/// Write or rewrite the notes of a stored transcript.
pub fn write_notes(
    state: &AppState,
    id: i64,
    segments: &[TimedText],
    report: impl Fn(f32),
) -> Result<(), String> {
    report(0.0);
    let config = state.config();
    // A long meeting can take longer than the time after which an idle model
    // is unloaded.
    let _hold = state.language.hold(false);
    let client = state
        .language
        .start(Duration::from_secs(150))
        .map_err(|problem| format!("Notes were not written: {problem}."))?;
    let report = |share| {
        // Somebody who dictates goes first.
        while state.dictating.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        report(share);
    };
    let notes = meeting::write_notes(segments, &config.meetings, &client, report)
        .map_err(|problem| format!("Notes were not written: {problem}."))?;
    lock(&state.history)
        .set_notes(id, &notes)
        .map_err(|error| error.to_string())
}

/// Recordings left over from a crash or a cancelled run.
pub fn unfinished(state: &AppState) -> Vec<Recording> {
    let active = lock(&state.meetings.recorder).is_some() || lock(&state.meetings.control).is_some();
    if active {
        return Vec::new();
    }
    meeting::unfinished(&state.paths)
}

pub fn resume(state: &Arc<AppState>, folder: &PathBuf) -> Result<(), String> {
    let recording = meeting::unfinished(&state.paths)
        .into_iter()
        .find(|recording| &recording.folder == folder)
        .ok_or("That recording no longer exists.")?;
    process(state, recording);
    Ok(())
}
