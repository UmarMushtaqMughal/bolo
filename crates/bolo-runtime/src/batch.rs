//! Transcribes long audio in a worker of its own, at low priority.

use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use bolo_audio::{decode, samples_to_ms, SAMPLE_RATE};
use bolo_core::catalog::{self, Component};
use bolo_core::config::Config;
use bolo_core::hardware::Hardware;
use bolo_core::history::TimedText;
use bolo_core::Paths;
use bolo_engine::client::Worker;
use bolo_engine::protocol::{Event, LoadRequest, Request};
use bolo_engine::{RunOptions, Segment, SpeakerTurn};

use crate::launcher::Launcher;
use crate::speech::{choose_model, load_request, run_options, SpeechModel};

/// Stop sending audio while this much is still waiting.
const MAX_BACKLOG_MS: i64 = 75_000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BatchError {
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

type Result<T> = std::result::Result<T, BatchError>;

fn failed(error: impl std::fmt::Display) -> BatchError {
    BatchError::Failed(error.to_string())
}

/// Signals shared with whoever started the work.
#[derive(Debug, Default)]
pub struct Control {
    pub cancel: AtomicBool,
    /// Set while the user is dictating, so that stays fast.
    pub pause: AtomicBool,
}

/// A worker process that takes its time.
struct Helper {
    worker: Worker,
    events: Receiver<Event>,
    paused: bool,
}

impl Helper {
    fn start(launcher: &Launcher) -> Result<Self> {
        let (sender, events) = mpsc::channel();
        let worker = launcher
            .speech_worker(true, false, move |event| {
                let _ = sender.send(event);
            })
            .map_err(failed)?;
        Ok(Self {
            worker,
            events,
            paused: false,
        })
    }

    fn send(&self, request: &Request, samples: &[f32]) -> Result<()> {
        self.worker.send(request, samples).map_err(failed)
    }

    /// Wait briefly for an event, passing on pause and cancel.
    fn next_event(&mut self, control: &Control) -> Result<Option<Event>> {
        if control.cancel.load(Ordering::Relaxed) {
            return Err(BatchError::Cancelled);
        }
        let pause = control.pause.load(Ordering::Relaxed);
        if pause != self.paused {
            self.paused = pause;
            let _ = self.send(&Request::Pause { paused: pause }, &[]);
        }
        match self.events.recv_timeout(Duration::from_millis(120)) {
            Ok(Event::Exited { .. }) | Err(RecvTimeoutError::Disconnected) => Err(BatchError::Failed(
                "The speech worker stopped unexpectedly. The computer may be out of memory.".into(),
            )),
            Ok(event) => Ok(Some(event)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
        }
    }
}

/// Who speaks when in one of Bolo's own recordings. This has a process of its
/// own, so whatever happens to it, there is still a transcript.
pub fn find_speakers(
    launcher: &Launcher,
    audio: &Path,
    paths: &Paths,
    threads: usize,
    control: &Control,
) -> Result<Vec<SpeakerTurn>> {
    let model = catalog::find(catalog::SPEAKERS)
        .filter(|spec| spec.is_installed(paths))
        .ok_or_else(|| failed("Speaker detection is not downloaded yet. Get it in Models."))?;
    let engine = catalog::engine(Component::Speech).ok_or_else(|| failed("no speech engine"))?;
    let mut helper = Helper::start(launcher)?;
    let request = Request::Speakers {
        id: 1,
        engine: engine.folder(paths),
        model: model.path(paths),
        audio: audio.to_path_buf(),
        threads,
    };
    helper.send(&request, &[])?;
    loop {
        match helper.next_event(control)? {
            Some(Event::Speakers { turns, .. }) => return Ok(turns),
            Some(Event::Failed { message, .. }) => return Err(BatchError::Failed(message)),
            _ => {}
        }
    }
}

/// Transcribes long audio with one speech model, kept loaded between files.
pub struct Batch {
    helper: Helper,
    model: SpeechModel,
    options: RunOptions,
    next_id: u64,
    /// Which device is used, for display.
    pub device: String,
}

#[derive(Debug, Clone, Default)]
pub struct Transcribed {
    pub segments: Vec<TimedText>,
    pub duration_ms: i64,
    pub compute_ms: i64,
}

impl Batch {
    /// Start the worker and wait until its model is loaded.
    pub fn start(
        launcher: &Launcher,
        paths: &Paths,
        config: &Config,
        hardware: &Hardware,
        control: &Control,
    ) -> Result<Self> {
        let model = choose_model(&config.speech, paths, hardware).map_err(failed)?;
        let request = load_request(&config.speech, &model, paths, hardware, false).map_err(failed)?;
        let options = run_options(&config.speech, &model, &config.vocabulary, true);
        Self::with_request(launcher, model, request, options, control)
    }

    fn with_request(
        launcher: &Launcher,
        model: SpeechModel,
        request: LoadRequest,
        options: RunOptions,
        control: &Control,
    ) -> Result<Self> {
        let helper = Helper::start(launcher)?;
        helper.send(&Request::Load(request), &[])?;
        let mut batch = Self {
            helper,
            model,
            options,
            next_id: 1,
            device: String::new(),
        };
        loop {
            match batch.helper.next_event(control)? {
                Some(Event::Loaded { device, .. }) => {
                    batch.device = device;
                    return Ok(batch);
                }
                Some(Event::Failed { message, .. }) => return Err(BatchError::Failed(message)),
                _ => {}
            }
        }
    }

    pub fn model_name(&self) -> &str {
        &self.model.name
    }

    /// Transcribe a media file. `progress` receives the finished share from 0
    /// to 1 and the newest text.
    pub fn transcribe_file(
        &mut self,
        path: &Path,
        control: &Control,
        progress: impl FnMut(f32, &str),
    ) -> Result<Transcribed> {
        self.transcribe_turns(path, Vec::new(), control, progress)
    }

    /// As `transcribe_file`, but no segment has the words of two people.
    /// `turns` are the times in milliseconds at which another one takes over.
    pub fn transcribe_turns(
        &mut self,
        path: &Path,
        turns: Vec<i64>,
        control: &Control,
        mut progress: impl FnMut(f32, &str),
    ) -> Result<Transcribed> {
        let id = self.next_id;
        self.next_id += 1;
        let begin = Request::Begin {
            id,
            live: false,
            drafts: false,
            options: self.options.clone(),
            turns,
        };
        self.helper.send(&begin, &[])?;

        let mut buffer: Vec<f32> = Vec::with_capacity(SAMPLE_RATE as usize * 2);
        let mut total_ms = 0i64;
        let mut waiting_ms = 0i64;
        let mut problem = None;
        let info = decode::decode_stream(path, |block, stated_duration| {
            buffer.extend_from_slice(block);
            if let Some(duration) = stated_duration {
                total_ms = duration;
            }
            if buffer.len() < SAMPLE_RATE as usize {
                return ControlFlow::Continue(());
            }
            let sent = self.helper.send(&Request::Audio { id }, &buffer);
            waiting_ms += samples_to_ms(buffer.len());
            buffer.clear();
            if let Err(error) = sent {
                problem = Some(error);
                return ControlFlow::Break(());
            }
            loop {
                // Take what is there; only wait when far ahead.
                if waiting_ms < MAX_BACKLOG_MS && !control.cancel.load(Ordering::Relaxed) {
                    match self.helper.events.try_recv() {
                        Ok(event) => {
                            if let Err(error) = note(&event, id, total_ms, &mut waiting_ms, &mut progress) {
                                problem = Some(error);
                                return ControlFlow::Break(());
                            }
                            continue;
                        }
                        Err(_) => return ControlFlow::Continue(()),
                    }
                }
                match self.helper.next_event(control) {
                    Ok(Some(event)) => {
                        if let Err(error) = note(&event, id, total_ms, &mut waiting_ms, &mut progress) {
                            problem = Some(error);
                            return ControlFlow::Break(());
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        problem = Some(error);
                        return ControlFlow::Break(());
                    }
                }
            }
        });
        if let Some(problem) = problem {
            let _ = self.helper.send(&Request::Cancel { id }, &[]);
            return Err(problem);
        }
        let info = info.map_err(|error| {
            let _ = self.helper.send(&Request::Cancel { id }, &[]);
            failed(error)
        })?;
        if !buffer.is_empty() {
            self.helper.send(&Request::Audio { id }, &buffer)?;
        }
        self.helper.send(&Request::Finish { id }, &[])?;
        let total_ms = info.duration_ms;
        loop {
            let event = match self.helper.next_event(control) {
                Ok(Some(event)) => event,
                Ok(None) => continue,
                Err(error) => {
                    let _ = self.helper.send(&Request::Cancel { id }, &[]);
                    return Err(error);
                }
            };
            if let Event::Done {
                id: done,
                segments,
                compute_ms,
                ..
            } = event
            {
                if done == id {
                    progress(1.0, "");
                    return Ok(Transcribed {
                        segments: segments.into_iter().map(timed).collect(),
                        duration_ms: total_ms,
                        compute_ms: compute_ms as i64,
                    });
                }
                continue;
            }
            note(&event, id, total_ms, &mut waiting_ms, &mut progress)?;
        }
    }
}

fn note(
    event: &Event,
    id: u64,
    total_ms: i64,
    waiting_ms: &mut i64,
    progress: &mut impl FnMut(f32, &str),
) -> Result<()> {
    match event {
        Event::Backlog {
            id: about,
            waiting_ms: waiting,
        } if *about == id => *waiting_ms = *waiting,
        Event::Piece {
            id: about,
            segments,
            processed_ms,
        } if *about == id => {
            let share = if total_ms > 0 {
                (*processed_ms as f32 / total_ms as f32).clamp(0.0, 0.99)
            } else {
                0.0
            };
            progress(share, segments.last().map_or("", |segment| segment.text.as_str()));
        }
        Event::Failed { message, .. } => return Err(BatchError::Failed(message.clone())),
        _ => {}
    }
    Ok(())
}

fn timed(segment: Segment) -> TimedText {
    TimedText {
        start_ms: segment.start_ms,
        end_ms: segment.end_ms,
        speaker: String::new(),
        text: segment.text,
    }
}
