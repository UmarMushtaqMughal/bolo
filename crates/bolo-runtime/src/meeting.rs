//! Meetings without a bot: records the microphone and what the computer plays,
//! then writes a transcript and notes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bolo_audio::capture::{Capture, Source};
use bolo_audio::recorder::TrackRecorder;
use bolo_core::config::MeetingConfig;
use bolo_core::history::{now_ms, Entry, EntryKind, TimedText};
use bolo_core::llm::LlmClient;
use bolo_core::{notes, Paths};
use bolo_engine::SpeakerTurn;
use serde::Serialize;

use crate::batch::{Batch, BatchError, Control};

pub const ME: &str = "Me";
pub const THEM: &str = "Them";

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Levels {
    pub seconds: f32,
    pub microphone: f32,
    pub system: f32,
}

struct Track {
    capture: Capture,
    recorder: Arc<Mutex<Option<TrackRecorder>>>,
    level: Arc<Mutex<f32>>,
    path: PathBuf,
}

impl Track {
    fn start(source: Source, path: PathBuf, started: Instant) -> Result<Self, String> {
        let recorder = TrackRecorder::create(&path, started).map_err(|error| error.to_string())?;
        let recorder = Arc::new(Mutex::new(Some(recorder)));
        let level = Arc::new(Mutex::new(0.0f32));
        let target = Arc::clone(&recorder);
        let meter = Arc::clone(&level);
        let capture = Capture::open(
            source,
            move |block| {
                if let Ok(mut meter) = meter.lock() {
                    *meter = bolo_audio::rms(block.samples).max(*meter * 0.8);
                }
                if let Ok(mut target) = target.lock() {
                    if let Some(recorder) = target.as_mut() {
                        let _ = recorder.write(&block);
                    }
                }
            },
            |_| {},
        )
        .and_then(|capture| capture.play().map(|()| capture))
        .map_err(|error| {
            let _ = std::fs::remove_file(&path);
            error.to_string()
        })?;
        Ok(Self {
            capture,
            recorder,
            level,
            path,
        })
    }

    fn level(&self) -> f32 {
        let mut level = self.level.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = *level;
        // Falls back to zero when nothing arrives, as system audio does in silence.
        *level *= 0.6;
        (current * 9.0).min(1.0).powf(0.6)
    }

    fn finish(self, ended: Instant) -> Result<(PathBuf, i64), String> {
        self.capture.pause();
        drop(self.capture);
        let recorder = self
            .recorder
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
            .ok_or("the recording was already closed")?;
        let duration = recorder.finish(ended).map_err(|error| error.to_string())?;
        Ok((self.path, duration))
    }
}

pub struct MeetingRecorder {
    folder: PathBuf,
    started: Instant,
    created_ms: i64,
    microphone: Option<Track>,
    system: Option<Track>,
    /// What could not be recorded, for the user.
    pub notice: Option<String>,
}

/// A finished recording on disk.
#[derive(Debug, Clone, Serialize)]
pub struct Recording {
    pub folder: PathBuf,
    pub microphone: Option<PathBuf>,
    pub system: Option<PathBuf>,
    pub created_ms: i64,
    pub duration_ms: i64,
}

impl MeetingRecorder {
    pub fn start(paths: &Paths, config: &MeetingConfig, microphone: Option<String>) -> Result<Self, String> {
        let created_ms = now_ms();
        let folder = paths.recordings().join(format!("meeting-{created_ms}"));
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let started = Instant::now();
        let mut problems = Vec::new();
        let mut keep = |name: &str, track: Result<Track, String>| match track {
            Ok(track) => Some(track),
            Err(problem) => {
                problems.push(format!("{name}: {problem}"));
                None
            }
        };
        let microphone = keep(
            "Your microphone is not recorded",
            Track::start(Source::Microphone(microphone), folder.join("me.wav"), started),
        );
        let system = config
            .capture_system_audio
            .then(|| {
                keep(
                    "The other side is not recorded",
                    Track::start(Source::SystemOutput, folder.join("them.wav"), started),
                )
            })
            .flatten();
        if microphone.is_none() && system.is_none() {
            let _ = std::fs::remove_dir(&folder);
            return Err(problems.join(" "));
        }
        Ok(Self {
            folder,
            started,
            created_ms,
            microphone,
            system,
            notice: (!problems.is_empty()).then(|| problems.join(" ")),
        })
    }

    pub fn levels(&self) -> Levels {
        Levels {
            seconds: self.started.elapsed().as_secs_f32(),
            microphone: self.microphone.as_ref().map_or(0.0, Track::level),
            system: self.system.as_ref().map_or(0.0, Track::level),
        }
    }

    pub fn stop(self) -> Result<Recording, String> {
        let ended = Instant::now();
        let mut duration_ms = 0;
        let mut finish = |track: Option<Track>| -> Result<Option<PathBuf>, String> {
            let Some(track) = track else { return Ok(None) };
            let (path, length) = track.finish(ended)?;
            duration_ms = duration_ms.max(length);
            Ok(Some(path))
        };
        let microphone = finish(self.microphone)?;
        let system = finish(self.system)?;
        Ok(Recording {
            folder: self.folder,
            microphone,
            system,
            created_ms: self.created_ms,
            duration_ms,
        })
    }
}

/// Recordings that were never turned into a transcript, for example because
/// the computer was switched off.
pub fn unfinished(paths: &Paths) -> Vec<Recording> {
    let Ok(folders) = std::fs::read_dir(paths.recordings()) else {
        return Vec::new();
    };
    folders
        .flatten()
        .filter_map(|folder| {
            let created_ms = folder
                .file_name()
                .to_str()?
                .strip_prefix("meeting-")?
                .parse::<i64>()
                .ok()?;
            let folder = folder.path();
            if folder.join(DONE).exists() {
                return None;
            }
            let track = |name: &str| Some(folder.join(name)).filter(|path| path.is_file());
            let (microphone, system) = (track("me.wav"), track("them.wav"));
            // 16-bit mono at 16 kHz is 32 bytes per millisecond.
            let length = |path: &Option<PathBuf>| {
                path.as_ref()
                    .and_then(|path| std::fs::metadata(path).ok())
                    .map_or(0, |file| file.len() as i64 / 32)
            };
            let duration_ms = length(&microphone).max(length(&system));
            (duration_ms > 1_000).then_some(Recording {
                folder,
                microphone,
                system,
                created_ms,
                duration_ms,
            })
        })
        .collect()
}

/// Marks a recording whose transcript is in the history.
const DONE: &str = "transcribed";

pub fn mark_done(recording: &Recording, keep_audio: bool) {
    if keep_audio {
        let _ = std::fs::write(recording.folder.join(DONE), "");
    } else {
        let _ = std::fs::remove_dir_all(&recording.folder);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingProgress {
    pub step: String,
    pub share: f32,
}

/// Transcribe both tracks and join them into one conversation.
pub fn transcribe(
    recording: &Recording,
    batch: &mut Batch,
    paths: &Paths,
    config: &MeetingConfig,
    speaker_threads: usize,
    control: &Control,
    mut progress: impl FnMut(MeetingProgress),
) -> Result<(Entry, Vec<TimedText>), BatchError> {
    let mut report = |step: &str, share: f32| {
        progress(MeetingProgress {
            step: step.to_owned(),
            share,
        });
    };
    let mut compute_ms = 0;
    let mut mine = Vec::new();
    if let Some(path) = &recording.microphone {
        let result =
            batch.transcribe_file(path, control, |share, _| report("Transcribing your side", share))?;
        compute_ms += result.compute_ms;
        mine = result.segments;
    }
    let mut theirs = Vec::new();
    if let Some(path) = &recording.system {
        let result =
            batch.transcribe_file(path, control, |share, _| report("Transcribing the others", share))?;
        compute_ms += result.compute_ms;
        theirs = result.segments;
        if config.detect_speakers && !theirs.is_empty() {
            report("Telling speakers apart", 0.0);
            // Without speaker names the transcript is still complete.
            if let Ok(turns) = batch.speakers(path, paths, speaker_threads, control) {
                name_speakers(&mut theirs, &turns);
            }
        }
    }
    let segments = join(mine, theirs);
    let text = segments
        .iter()
        .map(|segment| segment.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let mut entry = Entry::new(EntryKind::Meeting);
    entry.created_ms = recording.created_ms;
    entry.title = "Meeting".into();
    entry.raw_text = text.clone();
    entry.final_text = text;
    entry.model = batch.model_name().to_owned();
    entry.duration_ms = recording.duration_ms;
    entry.speech_ms = compute_ms;
    entry.source = recording.folder.display().to_string();
    Ok((entry, segments))
}

pub fn write_notes(
    segments: &[TimedText],
    config: &MeetingConfig,
    client: &LlmClient,
    progress: impl FnMut(f32),
) -> Result<String, String> {
    if segments.is_empty() {
        return Err("Nothing was said, so there is nothing to summarise.".into());
    }
    notes::write(segments, &config.notes_prompt, client, progress).map_err(|error| error.to_string())
}

/// Give each segment the speaker who talks most during it.
fn name_speakers(segments: &mut [TimedText], turns: &[SpeakerTurn]) {
    for segment in segments {
        let mut talking: Vec<(i32, i64)> = Vec::new();
        for turn in turns {
            let overlap = segment.end_ms.min(turn.end_ms) - segment.start_ms.max(turn.start_ms);
            if overlap > 0 {
                match talking.iter_mut().find(|(speaker, _)| *speaker == turn.speaker) {
                    Some((_, total)) => *total += overlap,
                    None => talking.push((turn.speaker, overlap)),
                }
            }
        }
        if let Some((speaker, _)) = talking.into_iter().max_by_key(|(_, total)| *total) {
            segment.speaker = format!("Speaker {}", speaker + 1);
        }
    }
}

/// Merge the tracks by time. With loudspeakers the microphone also hears the
/// others; those echoes are left out.
fn join(mut mine: Vec<TimedText>, mut theirs: Vec<TimedText>) -> Vec<TimedText> {
    for segment in &mut theirs {
        if segment.speaker.is_empty() {
            segment.speaker = THEM.into();
        }
    }
    mine.retain(|segment| !is_echo(segment, &theirs));
    for segment in &mut mine {
        segment.speaker = ME.into();
    }
    mine.extend(theirs);
    mine.sort_by_key(|segment| (segment.start_ms, segment.end_ms));
    mine
}

fn is_echo(segment: &TimedText, theirs: &[TimedText]) -> bool {
    const SLACK_MS: i64 = 2_500;
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| word.len() > 1)
            .map(str::to_owned)
            .collect()
    };
    let spoken = words(&segment.text);
    // "Haan" and "ok" are said by everyone.
    if spoken.len() < 3 {
        return false;
    }
    let nearby: Vec<String> = theirs
        .iter()
        .filter(|other| {
            other.start_ms < segment.end_ms + SLACK_MS && other.end_ms > segment.start_ms - SLACK_MS
        })
        .flat_map(|other| words(&other.text))
        .collect();
    let shared = spoken.iter().filter(|word| nearby.contains(word)).count();
    shared * 10 >= spoken.len() * 7
}

/// How long to wait between level updates.
pub const LEVEL_INTERVAL: Duration = Duration::from_millis(100);

#[cfg(test)]
mod tests {
    use super::*;

    fn said(start_ms: i64, end_ms: i64, text: &str) -> TimedText {
        TimedText {
            start_ms,
            end_ms,
            speaker: String::new(),
            text: text.into(),
        }
    }

    #[test]
    fn tracks_are_joined_in_order_without_echoes() {
        let mine = vec![
            said(0, 1_500, "salam sab ko shuru karte hain"),
            said(5_100, 8_000, "deadline agle jumay tak hai na sir"),
            said(9_000, 9_800, "ji theek hai"),
        ];
        let theirs = vec![said(5_000, 7_900, "deadline agle jumay tak hai na sir")];
        let joined = join(mine, theirs);
        let speakers: Vec<&str> = joined.iter().map(|segment| segment.speaker.as_str()).collect();
        assert_eq!(speakers, [ME, THEM, ME]);
        assert_eq!(joined[1].text, "deadline agle jumay tak hai na sir");
        assert_eq!(joined[2].text, "ji theek hai", "short replies are kept");
    }

    #[test]
    fn the_same_words_at_another_time_are_not_an_echo() {
        let mine = vec![said(60_000, 62_000, "report kal tak bhej dena")];
        let theirs = vec![said(0, 2_000, "report kal tak bhej dena")];
        assert_eq!(join(mine, theirs).len(), 2);
    }

    #[test]
    fn speakers_are_named_by_who_talks_most() {
        let mut segments = vec![
            said(0, 4_000, "pehla"),
            said(4_000, 8_000, "doosra"),
            said(20_000, 21_000, "?"),
        ];
        let turn = |start_ms, end_ms, speaker| SpeakerTurn {
            start_ms,
            end_ms,
            speaker,
        };
        name_speakers(&mut segments, &[turn(0, 3_900, 0), turn(3_900, 8_000, 1)]);
        assert_eq!(segments[0].speaker, "Speaker 1");
        assert_eq!(segments[1].speaker, "Speaker 2");
        assert_eq!(segments[2].speaker, "", "nobody was detected");
    }
}
