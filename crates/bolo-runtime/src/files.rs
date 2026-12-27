//! Queue of audio and video files waiting to be transcribed.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::Duration;

use bolo_core::config::Config;
use bolo_core::hardware::Hardware;
use bolo_core::history::{Entry, EntryKind, History};
use bolo_core::Paths;
use serde::Serialize;

use crate::batch::{Batch, BatchError, Control, Transcribed};
use crate::launcher::Launcher;

/// The model stays loaded this long after the last file.
const LINGER: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub state: JobState,
    pub progress: f32,
    /// The newest text while running, or what went wrong.
    pub message: String,
    pub entry_id: Option<i64>,
}

struct State {
    jobs: Vec<Job>,
    next_id: u64,
    running: Option<(u64, Arc<Control>)>,
    paused: bool,
    quit: bool,
}

struct Shared {
    launcher: Launcher,
    paths: Paths,
    config: Arc<RwLock<Config>>,
    hardware: Mutex<Hardware>,
    history: Arc<Mutex<History>>,
    on_change: Box<dyn Fn(Vec<Job>) + Send + Sync>,
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Clone)]
pub struct FileQueue {
    shared: Arc<Shared>,
}

impl FileQueue {
    pub fn new(
        launcher: Launcher,
        paths: Paths,
        config: Arc<RwLock<Config>>,
        hardware: Hardware,
        history: Arc<Mutex<History>>,
        on_change: impl Fn(Vec<Job>) + Send + Sync + 'static,
    ) -> Self {
        let queue = Self {
            shared: Arc::new(Shared {
                launcher,
                paths,
                config,
                hardware: Mutex::new(hardware),
                history,
                on_change: Box::new(on_change),
                state: Mutex::new(State {
                    jobs: Vec::new(),
                    next_id: 1,
                    running: None,
                    paused: false,
                    quit: false,
                }),
                wake: Condvar::new(),
            }),
        };
        let runner = queue.clone();
        let _ = std::thread::Builder::new()
            .name("bolo-files".into())
            .spawn(move || runner.run());
        queue
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.lock().jobs.clone()
    }

    pub fn set_hardware(&self, hardware: Hardware) {
        *self
            .shared
            .hardware
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = hardware;
    }

    fn changed(&self) {
        (self.shared.on_change)(self.jobs());
    }

    pub fn add(&self, files: impl IntoIterator<Item = PathBuf>) {
        {
            let mut state = self.lock();
            for path in files {
                let id = state.next_id;
                state.next_id += 1;
                state.jobs.push(Job {
                    id,
                    name: file_name(&path),
                    path,
                    state: JobState::Waiting,
                    progress: 0.0,
                    message: String::new(),
                    entry_id: None,
                });
            }
        }
        self.shared.wake.notify_all();
        self.changed();
    }

    pub fn cancel(&self, id: u64) {
        {
            let mut state = self.lock();
            if let Some((running, control)) = &state.running {
                if *running == id {
                    control.cancel.store(true, Ordering::Relaxed);
                }
            }
            if let Some(job) = state
                .jobs
                .iter_mut()
                .find(|job| job.id == id && job.state == JobState::Waiting)
            {
                job.state = JobState::Cancelled;
            }
        }
        self.changed();
    }

    /// Try a failed or cancelled file again.
    pub fn retry(&self, id: u64) {
        {
            let mut state = self.lock();
            if let Some(job) = state
                .jobs
                .iter_mut()
                .find(|job| job.id == id && matches!(job.state, JobState::Failed | JobState::Cancelled))
            {
                job.state = JobState::Waiting;
                job.progress = 0.0;
                job.message.clear();
            }
        }
        self.shared.wake.notify_all();
        self.changed();
    }

    /// Remove everything that is no longer waiting or running.
    pub fn clear_finished(&self) {
        self.lock()
            .jobs
            .retain(|job| matches!(job.state, JobState::Waiting | JobState::Running));
        self.changed();
    }

    /// Hold the queue while the user dictates.
    pub fn set_paused(&self, paused: bool) {
        let mut state = self.lock();
        state.paused = paused;
        if let Some((_, control)) = &state.running {
            control.pause.store(paused, Ordering::Relaxed);
        }
        drop(state);
        self.shared.wake.notify_all();
    }

    pub fn shutdown(&self) {
        let mut state = self.lock();
        state.quit = true;
        if let Some((_, control)) = &state.running {
            control.cancel.store(true, Ordering::Relaxed);
        }
        drop(state);
        self.shared.wake.notify_all();
    }

    fn run(&self) {
        let mut batch: Option<Batch> = None;
        loop {
            let next = {
                let mut state = self.lock();
                loop {
                    if state.quit {
                        return;
                    }
                    let waiting = state.jobs.iter().find(|job| job.state == JobState::Waiting);
                    if let Some(job) = waiting.filter(|_| !state.paused) {
                        break Some((job.id, job.path.clone()));
                    }
                    let (guard, timeout) = self
                        .shared
                        .wake
                        .wait_timeout(state, LINGER)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state = guard;
                    if timeout.timed_out() && batch.is_some() {
                        break None;
                    }
                }
            };
            let Some((id, path)) = next else {
                // Nothing left to do: give the memory back.
                batch = None;
                continue;
            };

            let control = Arc::new(Control::default());
            {
                let mut state = self.lock();
                control.pause.store(state.paused, Ordering::Relaxed);
                state.running = Some((id, Arc::clone(&control)));
            }
            self.update(id, |job| {
                job.state = JobState::Running;
                job.message = "Loading the speech model…".into();
            });
            let result = self.transcribe(&mut batch, id, &path, &control);
            self.lock().running = None;
            if result.is_err() {
                // Whatever state the worker is in, the next file gets a new one.
                batch = None;
            }
            self.update(id, |job| match result {
                Ok(entry_id) => {
                    job.state = JobState::Done;
                    job.progress = 1.0;
                    job.message.clear();
                    job.entry_id = Some(entry_id);
                }
                Err(BatchError::Cancelled) => {
                    job.state = JobState::Cancelled;
                    job.message.clear();
                }
                Err(BatchError::Failed(message)) => {
                    job.state = JobState::Failed;
                    job.message = message;
                }
            });
        }
    }

    fn update(&self, id: u64, change: impl FnOnce(&mut Job)) {
        {
            let mut state = self.lock();
            if let Some(job) = state.jobs.iter_mut().find(|job| job.id == id) {
                change(job);
            }
        }
        self.changed();
    }

    fn transcribe(
        &self,
        batch: &mut Option<Batch>,
        id: u64,
        path: &Path,
        control: &Control,
    ) -> Result<i64, BatchError> {
        let shared = &self.shared;
        if !path.is_file() {
            return Err(BatchError::Failed("The file no longer exists.".into()));
        }
        if batch.is_none() {
            let config = shared
                .config
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            let hardware = shared
                .hardware
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            *batch = Some(Batch::start(
                &shared.launcher,
                &shared.paths,
                &config,
                &hardware,
                control,
            )?);
        }
        let Some(batch) = batch.as_mut() else {
            return Err(BatchError::Failed("The speech worker did not start.".into()));
        };
        let transcribed = batch.transcribe_file(path, control, |share, text| {
            self.update(id, |job| {
                job.progress = share;
                job.message = text.to_owned();
            });
        })?;
        let entry = file_entry(path, batch.model_name(), &transcribed);
        shared
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .add(&entry, &transcribed.segments)
            .map_err(|error| BatchError::Failed(format!("The transcript could not be saved: {error}")))
    }
}

pub fn file_entry(path: &Path, model: &str, transcribed: &Transcribed) -> Entry {
    let text = transcribed
        .segments
        .iter()
        .map(|segment| segment.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let mut entry = Entry::new(EntryKind::File);
    entry.title = file_name(path);
    entry.raw_text = text.clone();
    entry.final_text = text;
    entry.model = model.to_owned();
    entry.duration_ms = transcribed.duration_ms;
    entry.speech_ms = transcribed.compute_ms;
    entry.source = path.display().to_string();
    entry
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
