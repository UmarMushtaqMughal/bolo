//! Meetings without a bot: records the microphone and what the computer plays,
//! then writes a transcript and notes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bolo_audio::boost::Booster;
use bolo_audio::capture::{Block, Capture, Source};
use bolo_audio::playback;
use bolo_audio::recorder::TrackRecorder;
use bolo_core::config::{Config, MeetingConfig};
use bolo_core::hardware::Hardware;
use bolo_core::history::{now_ms, Entry, EntryKind, TimedText};
use bolo_core::llm::LlmClient;
use bolo_core::notes::{self, ME, THEM};
use bolo_core::Paths;
use bolo_engine::SpeakerTurn;
use serde::{Deserialize, Serialize};

use crate::batch::{self, Batch, BatchError, Control};
use crate::launcher::Launcher;

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Levels {
    pub seconds: f32,
    pub microphone: f32,
    pub system: f32,
    /// Decibels that are added to a quiet microphone.
    pub boost: f32,
}

#[derive(Default)]
struct Meter {
    level: f32,
    boost_db: f32,
}

struct Track {
    capture: Capture,
    recorder: Arc<Mutex<Option<TrackRecorder>>>,
    meter: Arc<Mutex<Meter>>,
    path: PathBuf,
}

impl Track {
    /// With `is_boosted`, quiet voices are recorded louder.
    fn start(source: Source, path: PathBuf, started: Instant, is_boosted: bool) -> Result<Self, String> {
        let recorder = TrackRecorder::create(&path, started).map_err(|error| error.to_string())?;
        let recorder = Arc::new(Mutex::new(Some(recorder)));
        let meter = Arc::new(Mutex::new(Meter::default()));
        let target = Arc::clone(&recorder);
        let shown = Arc::clone(&meter);
        let mut booster = is_boosted.then(Booster::default);
        let mut samples = Vec::new();
        let capture = Capture::open(
            source,
            move |block| {
                samples.clear();
                samples.extend_from_slice(block.samples);
                if let Some(booster) = &mut booster {
                    booster.process(&mut samples);
                }
                if let Ok(mut meter) = shown.lock() {
                    meter.level = bolo_audio::rms(&samples).max(meter.level * 0.8);
                    meter.boost_db = booster.as_ref().map_or(0.0, Booster::boost_db);
                }
                if let Ok(mut target) = target.lock() {
                    if let Some(recorder) = target.as_mut() {
                        let _ = recorder.write(&Block {
                            samples: &samples,
                            captured_at: block.captured_at,
                        });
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
            meter,
            path,
        })
    }

    /// The loudness, and the boost in decibels.
    fn level(&self) -> (f32, f32) {
        let mut meter = self.meter.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = meter.level;
        // Falls back to zero when nothing arrives, as system audio does in silence.
        meter.level *= 0.6;
        ((current * 9.0).min(1.0).powf(0.6), meter.boost_db)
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

/// What is known about a recording besides its sound. It lies next to it, so that
/// it is not lost if the computer is switched off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    pub title: String,
    /// Moments the user marked, in milliseconds.
    pub marks: Vec<i64>,
}

impl About {
    const FILE: &str = "about.json";

    fn load(folder: &Path) -> Self {
        if !regular(&folder.join(Self::FILE), false) {
            return Self::default();
        }
        std::fs::read(folder.join(Self::FILE))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    /// Without it there is still the recording, so nobody hears about a failure.
    fn save(&self, folder: &Path) {
        if let Ok(text) = serde_json::to_vec(self) {
            let _ = std::fs::write(folder.join(Self::FILE), text);
        }
    }
}

pub struct MeetingRecorder {
    folder: PathBuf,
    started: Instant,
    created_ms: i64,
    microphone: Option<Track>,
    system: Option<Track>,
    /// The loudest moment of both sides in every second.
    so_far: Vec<(f32, f32)>,
    about: About,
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
    pub about: About,
}

impl MeetingRecorder {
    pub fn start(paths: &Paths, config: &Config, title: &str) -> Result<Self, String> {
        let created_ms = now_ms();
        let folder = paths.recordings().join(format!("meeting-{created_ms}"));
        std::fs::create_dir_all(paths.recordings()).map_err(|error| error.to_string())?;
        // Never reuse an existing folder, even after a clock correction.
        std::fs::create_dir(&folder).map_err(|error| error.to_string())?;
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
            Track::start(
                Source::Microphone(config.audio.microphone.clone()),
                folder.join("me.wav"),
                started,
                config.audio.boost,
            ),
        );
        let system = config
            .meetings
            .capture_system_audio
            .then(|| {
                keep(
                    "The other side is not recorded",
                    Track::start(Source::SystemOutput, folder.join("them.wav"), started, false),
                )
            })
            .flatten();
        if microphone.is_none() && system.is_none() {
            let _ = std::fs::remove_dir(&folder);
            return Err(problems.join(" "));
        }
        let about = About {
            title: title.trim().to_owned(),
            marks: Vec::new(),
        };
        about.save(&folder);
        Ok(Self {
            folder,
            started,
            created_ms,
            microphone,
            system,
            so_far: Vec::new(),
            about,
            notice: (!problems.is_empty()).then(|| problems.join(" ")),
        })
    }

    /// Meant to be called every [`LEVEL_INTERVAL`].
    pub fn levels(&mut self) -> Levels {
        let seconds = self.started.elapsed().as_secs_f32();
        let (microphone, boost) = self.microphone.as_ref().map_or((0.0, 0.0), Track::level);
        let (system, _) = self.system.as_ref().map_or((0.0, 0.0), Track::level);
        let second = seconds as usize;
        if self.so_far.len() <= second {
            self.so_far.resize(second + 1, (0.0, 0.0));
        }
        let loudest = &mut self.so_far[second];
        *loudest = (loudest.0.max(microphone), loudest.1.max(system));
        Levels {
            seconds,
            microphone,
            system,
            boost,
        }
    }

    /// The loudest moment of the microphone and of the others in every second, for
    /// a window that is opened during a meeting.
    pub fn so_far(&self) -> Vec<(f32, f32)> {
        self.so_far.clone()
    }

    pub fn id(&self) -> i64 {
        self.created_ms
    }

    pub fn has_microphone(&self) -> bool {
        self.microphone.is_some()
    }

    pub fn has_system(&self) -> bool {
        self.system.is_some()
    }

    pub fn about(&self) -> &About {
        &self.about
    }

    pub fn set_title(&mut self, title: &str) {
        self.about.title = title.trim().to_owned();
        self.about.save(&self.folder);
    }

    /// Remember this moment. Returns it in milliseconds.
    pub fn mark(&mut self) -> i64 {
        let at_ms = self.started.elapsed().as_millis() as i64;
        self.about.marks.push(at_ms);
        self.about.save(&self.folder);
        at_ms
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
            about: self.about,
        })
    }
}

/// Recordings that were never turned into a transcript, for example because
/// the computer was switched off.
pub fn unfinished(paths: &Paths) -> Vec<Recording> {
    if !regular(&paths.recordings(), true) {
        return Vec::new();
    }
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
            if folder != paths.recordings().join(format!("meeting-{created_ms}"))
                || !regular(&folder, true)
                || folder.join(DONE).exists()
            {
                return None;
            }
            let (microphone, system) = tracks(&folder);
            // 16-bit mono at 16 kHz is 32 bytes per millisecond.
            let length = |path: &Option<PathBuf>| {
                path.as_ref()
                    .and_then(|path| std::fs::metadata(path).ok())
                    .map_or(0, |file| file.len() as i64 / 32)
            };
            let duration_ms = length(&microphone).max(length(&system));
            (duration_ms > 1_000).then(|| Recording {
                about: About::load(&folder),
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

/// Do not follow a symlink or a Windows junction when replaying or forgetting audio.
fn regular(path: &Path, directory: bool) -> bool {
    let Ok(info) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if info.file_attributes() & REPARSE_POINT != 0 {
            return false;
        }
    }
    if directory {
        info.is_dir()
    } else {
        info.is_file()
    }
}

fn tracks(folder: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let track = |name: &str| Some(folder.join(name)).filter(|path| regular(path, false));
    (track("me.wav"), track("them.wav"))
}

/// Only a completed, locally recorded meeting can own a recording. Never trust a
/// file import's source path, or a path supplied by the webview.
fn folder_for(paths: &Paths, entry: &Entry) -> Option<PathBuf> {
    let folder = paths.recordings().join(format!("meeting-{}", entry.created_ms));
    (entry.kind == EntryKind::Meeting
        && folder == Path::new(&entry.source)
        && regular(&paths.recordings(), true)
        && regular(&folder, true)
        && regular(&folder.join(DONE), false))
    .then_some(folder)
}

pub fn has_recording(paths: &Paths, entry: &Entry) -> bool {
    folder_for(paths, entry).is_some_and(|folder| {
        let (mine, theirs) = tracks(&folder);
        mine.is_some() || theirs.is_some()
    })
}

/// Both sides as one file to listen to.
pub fn listen(paths: &Paths, entry: &Entry) -> Option<playback::Mix> {
    let (mine, theirs) = tracks(&folder_for(paths, entry)?);
    playback::Mix::open([mine.as_deref(), theirs.as_deref()].into_iter().flatten()).ok()
}

/// How loud each side was over time, from 0 to 255.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Loudness {
    pub microphone: Vec<u8>,
    pub system: Vec<u8>,
}

pub fn loudness(paths: &Paths, entry: &Entry) -> Option<Loudness> {
    /// More than a screen has room for.
    const PIECES: usize = 1_200;
    let (mine, theirs) = tracks(&folder_for(paths, entry)?);
    let of = |side: Option<PathBuf>| {
        side.and_then(|path| playback::loudness(&path, PIECES).ok())
            .unwrap_or_default()
    };
    Some(Loudness {
        microphone: of(mine),
        system: of(theirs),
    })
}

/// Do not recurse: a user may have placed other files alongside a recording.
fn forget(folder: &Path) {
    if !regular(folder, true) {
        return;
    }
    for name in ["me.wav", "them.wav", About::FILE, DONE] {
        let path = folder.join(name);
        if regular(&path, false) {
            let _ = std::fs::remove_file(path);
        }
    }
    let _ = std::fs::remove_dir(folder);
}

pub fn delete(paths: &Paths, entry: &Entry) {
    if let Some(folder) = folder_for(paths, entry) {
        forget(&folder);
    }
}

pub fn mark_done(recording: &Recording, keep_audio: bool) {
    if keep_audio {
        let _ = std::fs::File::create_new(recording.folder.join(DONE));
    } else {
        forget(&recording.folder);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingProgress {
    pub step: String,
    pub share: f32,
}

/// Transcribe both tracks and join them into one conversation. The models are
/// loaded one after the other and are gone when this returns.
pub fn transcribe(
    recording: &Recording,
    launcher: &Launcher,
    paths: &Paths,
    config: &Config,
    hardware: &Hardware,
    control: &Control,
    mut progress: impl FnMut(MeetingProgress),
) -> Result<(Entry, Vec<TimedText>), BatchError> {
    let mut report = |step: &str, share: f32| {
        progress(MeetingProgress {
            step: step.to_owned(),
            share,
        });
    };
    let mut turns = Vec::new();
    if let Some(path) = recording
        .system
        .as_ref()
        .filter(|_| config.meetings.detect_speakers)
    {
        report("Telling speakers apart", 0.0);
        let threads = hardware.background_threads();
        turns = match batch::find_speakers(launcher, path, paths, threads, control) {
            Err(BatchError::Cancelled) => return Err(BatchError::Cancelled),
            // Without speaker names the transcript is still complete.
            found => found.unwrap_or_default(),
        };
    }
    report("Loading the speech model", 0.0);
    let mut batch = Batch::start(launcher, paths, config, hardware, control)?;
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
        let result = batch.transcribe_turns(path, handovers(&turns), control, |share, _| {
            report("Transcribing the others", share)
        })?;
        compute_ms += result.compute_ms;
        theirs = result.segments;
        name_speakers(&mut theirs, &turns);
    }
    let segments = join(mine, theirs);
    let text = segments
        .iter()
        .map(|segment| segment.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let mut entry = Entry::new(EntryKind::Meeting);
    entry.created_ms = recording.created_ms;
    entry.title = match recording.about.title.as_str() {
        "" => "Meeting".into(),
        title => title.into(),
    };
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
    let me = notes::own_name(&config.my_name);
    notes::write(segments, &config.notes_prompt, &me, client, progress).map_err(|error| error.to_string())
}

/// When another person takes over, in milliseconds.
fn handovers(turns: &[SpeakerTurn]) -> Vec<i64> {
    /// A "haan" in between stays with whoever is talking: one word alone is not
    /// enough for the speech model to go by.
    const SHORTEST_MS: i64 = 900;
    /// People breathe.
    const LONGEST_BREATH_MS: i64 = 800;
    let mut sorted = turns.to_vec();
    sorted.sort_by_key(|turn| (turn.start_ms, turn.end_ms));
    let mut whole: Vec<SpeakerTurn> = Vec::new();
    for turn in sorted {
        let before = whole
            .iter_mut()
            .rev()
            .find(|before| before.speaker == turn.speaker);
        match before {
            Some(before) if turn.start_ms - before.end_ms <= LONGEST_BREATH_MS => {
                before.end_ms = before.end_ms.max(turn.end_ms);
            }
            _ => whole.push(turn),
        }
    }
    whole.retain(|turn| turn.end_ms - turn.start_ms >= SHORTEST_MS);

    let mut handovers = Vec::new();
    let mut talking: Option<SpeakerTurn> = None;
    for turn in whole {
        if let Some(before) = &talking {
            // Who only talks into someone else's turn does not take over.
            if turn.end_ms <= before.end_ms {
                continue;
            }
            if turn.speaker != before.speaker {
                // The middle of the pause, or of the moment when both talk.
                handovers.push((before.end_ms + turn.start_ms) / 2);
            }
        }
        talking = Some(turn);
    }
    handovers
}

/// Give each segment the speaker who talks most during it. They are numbered in
/// the order in which they first speak.
fn name_speakers(segments: &mut [TimedText], turns: &[SpeakerTurn]) {
    let mut known: Vec<i32> = Vec::new();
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
            let number = known
                .iter()
                .position(|other| *other == speaker)
                .unwrap_or_else(|| {
                    known.push(speaker);
                    known.len() - 1
                });
            segment.speaker = format!("Speaker {}", number + 1);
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
    fn a_recording_keeps_its_title_marks_and_only_owns_its_tracks() {
        let root = std::env::temp_dir().join(format!("bolo-replay-{}-{}", std::process::id(), now_ms()));
        let paths = Paths::at(root.clone());
        let mut config = Config::default();
        let speech = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/audio/roman-urdu.flac");
        config.audio.microphone = Some(format!("file:{speech}"));
        config.meetings.capture_system_audio = false;
        let mut recorder = MeetingRecorder::start(&paths, &config, "Standup").unwrap();
        assert!(recorder.has_microphone() && !recorder.has_system());
        recorder.set_title("Changes");
        let mark = recorder.mark();
        std::thread::sleep(Duration::from_millis(1150));
        assert!(recorder.levels().seconds >= 1.0);
        assert!(recorder.so_far().len() >= 2);
        let recording = recorder.stop().unwrap();
        let recovered = unfinished(&paths);
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].about.title, "Changes");
        assert_eq!(recovered[0].about.marks, vec![mark]);
        let mut entry = Entry::new(EntryKind::Meeting);
        entry.created_ms = recording.created_ms;
        entry.source = recording.folder.display().to_string();
        assert!(!has_recording(&paths, &entry));
        mark_done(&recording, true);
        assert!(unfinished(&paths).is_empty());
        assert!(has_recording(&paths, &entry));
        let levels = loudness(&paths, &entry).unwrap();
        assert!(!levels.microphone.is_empty() && levels.system.is_empty());
        assert_eq!(&listen(&paths, &entry).unwrap().read(0, 4).unwrap(), b"RIFF");

        let extra = recording.folder.join("notes.txt");
        std::fs::write(&extra, "Not part of the recording").unwrap();
        let mut import = entry.clone();
        import.kind = EntryKind::File;
        assert!(listen(&paths, &import).is_none());
        delete(&paths, &import);
        let mut other = entry.clone();
        other.created_ms += 1;
        delete(&paths, &other);
        assert!(has_recording(&paths, &entry));
        delete(&paths, &entry);
        assert!(!has_recording(&paths, &entry));
        assert!(extra.is_file());
        std::fs::remove_dir_all(root).unwrap();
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

    fn turn(start_ms: i64, end_ms: i64, speaker: i32) -> SpeakerTurn {
        SpeakerTurn {
            start_ms,
            end_ms,
            speaker,
        }
    }

    #[test]
    fn another_person_takes_over_between_two_turns() {
        let turns = [
            turn(0, 3_000, 0),
            // A breath, not a new turn.
            turn(3_400, 5_000, 0),
            // "Haan" while the other one goes on.
            turn(4_000, 4_300, 1),
            turn(5_600, 9_000, 1),
            // Both talk for a moment.
            turn(8_600, 12_000, 0),
            // Talks into the turn of someone else.
            turn(9_500, 11_000, 2),
            turn(14_000, 14_500, 2),
        ];
        assert_eq!(handovers(&turns), [5_300, 8_800]);
        assert!(handovers(&turns[..2]).is_empty(), "one person");
        assert!(handovers(&[]).is_empty());
    }

    #[test]
    fn speakers_are_named_by_who_talks_most() {
        let mut segments = vec![
            said(0, 4_000, "pehla"),
            said(4_000, 8_000, "doosra"),
            said(8_000, 9_000, "phir pehla"),
            said(20_000, 21_000, "?"),
        ];
        let turns = [turn(0, 3_900, 2), turn(3_900, 8_000, 1), turn(8_000, 9_000, 2)];
        name_speakers(&mut segments, &turns);
        let speakers: Vec<&str> = segments.iter().map(|segment| segment.speaker.as_str()).collect();
        assert_eq!(speakers, ["Speaker 1", "Speaker 2", "Speaker 1", ""]);
    }
}
