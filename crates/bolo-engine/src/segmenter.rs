//! Decides which part of a stream to transcribe, and when.
//!
//! Waiting until the speaker is done would make a long dictation slow at the
//! end. Instead, speech is transcribed for good at natural pauses, and the
//! current sentence is transcribed ahead of time ("draft") whenever the speaker
//! hesitates. If nothing more is said, that draft is already the answer.

use std::collections::VecDeque;
use std::ops::Range;

/// Samples per voice-detection frame (32 ms at 16 kHz).
pub const FRAME: usize = 512;
const SAMPLES_PER_MS: usize = 16;

/// A frame counts as speech from here up…
const SPEECH: f32 = 0.5;
/// …and speech goes on until the probability falls below this.
const SILENCE: f32 = 0.35;
/// Less speech than this in total is a click or a breath, not a word.
const MIN_SPEECH_FRAMES: usize = 4;
/// Kept around speech so soft consonants are not cut off.
const PADDING: usize = 250 * SAMPLES_PER_MS;
/// Silence between two stretches of speech, in frames.
const STRETCH_GAP: usize = 500 * SAMPLES_PER_MS / FRAME;
/// How far from the stated time the pause between two people may be, in frames.
const TURN_SLACK: usize = 350 * SAMPLES_PER_MS / FRAME;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Longest piece the model can take in one go.
    pub max_samples: usize,
    /// Do not finalise less than this; short pieces lose context.
    pub min_samples: usize,
    /// Silence that ends a piece.
    pub pause_samples: usize,
    /// A longer silence ends a piece of at least `short_samples`. Whisper likes
    /// to stop at such a pause and leave out what comes after it.
    pub long_pause_samples: usize,
    pub short_samples: usize,
    /// Silence that triggers a draft, or `None` for no drafts.
    pub draft_pause_samples: Option<usize>,
}

impl Settings {
    /// `window` is the model's encoder window in seconds.
    pub fn live(window: u32, drafts: bool) -> Self {
        let max_samples = usable(window);
        Self {
            max_samples,
            min_samples: max_samples / 2,
            pause_samples: 550 * SAMPLES_PER_MS,
            long_pause_samples: 900 * SAMPLES_PER_MS,
            short_samples: 1_000 * SAMPLES_PER_MS,
            draft_pause_samples: drafts.then_some(260 * SAMPLES_PER_MS),
        }
    }

    /// Files and meetings: longer pieces for better context, no drafts.
    pub fn batch(window: u32) -> Self {
        let max_samples = usable(window);
        Self {
            max_samples,
            min_samples: max_samples * 6 / 10,
            pause_samples: 300 * SAMPLES_PER_MS,
            long_pause_samples: 1_000 * SAMPLES_PER_MS,
            short_samples: 8_000 * SAMPLES_PER_MS,
            draft_pause_samples: None,
        }
    }
}

/// The window minus a little silence, which Whisper needs to stop cleanly.
fn usable(window: u32) -> usize {
    (window.max(5) as usize * 1_000 - 800) * SAMPLES_PER_MS
}

/// Speech to transcribe for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub audio: Range<usize>,
    /// Where the last stretch of speech in it begins. A transcript that ends
    /// before this is incomplete.
    pub last_stretch: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    /// The stream continues after `next`.
    Commit { piece: Piece, next: usize },
    /// Transcribe ahead of time.
    Draft { audio: Range<usize> },
}

pub struct Segmenter {
    settings: Settings,
    /// Where another person takes over, in samples.
    turns: VecDeque<usize>,
    /// Finished pieces nobody has asked for yet.
    ready: VecDeque<Work>,
    /// Speech probability of every frame since `start`.
    frames: Vec<f32>,
    /// First sample not yet finalised. Always a multiple of `FRAME`.
    start: usize,
    in_speech: bool,
    first_speech: Option<usize>,
    last_speech_end: usize,
    speech_frames: usize,
    /// End of speech covered by the latest draft.
    drafted_until: usize,
}

impl Segmenter {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            turns: VecDeque::new(),
            ready: VecDeque::new(),
            frames: Vec::new(),
            start: 0,
            in_speech: false,
            first_speech: None,
            last_speech_end: 0,
            speech_frames: 0,
            drafted_until: 0,
        }
    }

    /// Nobody's words end up in the same piece as someone else's. `turns` are
    /// the times in milliseconds at which another person takes over, in order.
    pub fn with_turns(mut self, turns: &[i64]) -> Self {
        self.turns = turns
            .iter()
            .map(|at| usize::try_from(*at).unwrap_or(0) * SAMPLES_PER_MS)
            .collect();
        self
    }

    fn end(&self) -> usize {
        self.start + self.frames.len() * FRAME
    }

    /// Record the speech probability of the next frame. Pieces are cut here, so
    /// they do not depend on how fast the audio arrives.
    pub fn push(&mut self, probability: f32) {
        let frame_start = self.end();
        self.frames.push(probability);
        let is_speech = probability >= SPEECH || (self.in_speech && probability >= SILENCE);
        self.in_speech = is_speech;
        if is_speech {
            self.first_speech.get_or_insert(frame_start);
            self.last_speech_end = frame_start + FRAME;
            self.speech_frames += 1;
        }
        if let Some(cut) = self.turn_end().or_else(|| self.due()) {
            self.commit(cut);
        }
    }

    /// Where the person who has been speaking stops, once another has begun.
    fn turn_end(&mut self) -> Option<usize> {
        while let Some(at) = self.turns.front().copied() {
            if self.end() < at + TURN_SLACK * FRAME {
                return None;
            }
            self.turns.pop_front();
            // The last piece may have ended in the same pause.
            if at <= self.start {
                continue;
            }
            let frame = (at - self.start) / FRAME;
            let cut = self.quietest(frame.saturating_sub(TURN_SLACK), frame + TURN_SLACK);
            let said = self.frames[..(cut - self.start) / FRAME]
                .iter()
                .filter(|probability| **probability >= SPEECH)
                .count();
            if said >= MIN_SPEECH_FRAMES {
                return Some(cut);
            }
        }
        None
    }

    /// Where to end the current piece, once it is time to.
    fn due(&self) -> Option<usize> {
        let first = self.first_speech.filter(|_| self.has_speech())?;
        let spoken = self.last_speech_end - first;
        let silence = self.trailing_silence();
        let Settings {
            max_samples,
            min_samples,
            pause_samples,
            long_pause_samples,
            short_samples,
            ..
        } = self.settings;
        if (silence >= pause_samples && spoken >= min_samples)
            || (silence >= long_pause_samples && spoken >= short_samples)
        {
            // Cut in the middle of the pause.
            return Some(self.last_speech_end + silence / 2);
        }
        // Speech without a pause: cut at the quietest moment before the limit.
        (self.end() - self.padded_start(first) >= max_samples).then(|| self.quietest_moment(first))
    }

    /// Whether a piece is final but not transcribed yet.
    pub fn has_ready(&self) -> bool {
        !self.ready.is_empty()
    }

    /// Whether anything worth transcribing is waiting.
    pub fn has_speech(&self) -> bool {
        self.first_speech.is_some() && self.speech_frames >= MIN_SPEECH_FRAMES
    }

    /// Silence since the last speech, in samples.
    pub fn trailing_silence(&self) -> usize {
        self.end().saturating_sub(self.last_speech_end)
    }

    /// End of the last speech heard. A draft that reaches this far is complete.
    pub fn speech_end(&self) -> usize {
        self.last_speech_end
    }

    /// What to do now, if anything.
    pub fn next_work(&mut self) -> Option<Work> {
        if let Some(work) = self.ready.pop_front() {
            return Some(work);
        }
        if !self.has_speech() {
            self.trim_silence();
            return None;
        }
        let first = self.first_speech?;
        let draft_pause = self.settings.draft_pause_samples?;
        if self.trailing_silence() >= draft_pause && self.last_speech_end > self.drafted_until {
            self.drafted_until = self.last_speech_end;
            return Some(Work::Draft {
                audio: self.padded_start(first)..self.padded_end(self.end()),
            });
        }
        None
    }

    /// Everything left at the end of the stream, after `next_work` returned `None`.
    pub fn finish(&mut self) -> Option<Piece> {
        if !self.has_speech() {
            return None;
        }
        let first = self.first_speech?;
        Some(Piece {
            audio: self.padded_start(first)..self.padded_end(self.end()),
            last_stretch: self.last_stretch(self.end()),
        })
    }

    /// Where the last stretch of speech before `cut` begins.
    fn last_stretch(&self, cut: usize) -> usize {
        let mut begin = (cut - self.start) / FRAME;
        let mut silent = 0;
        for index in (0..begin).rev() {
            if self.frames[index] >= SPEECH {
                begin = index;
                silent = 0;
            } else {
                silent += 1;
                if silent >= STRETCH_GAP && begin * FRAME < cut - self.start {
                    break;
                }
            }
        }
        self.start + begin * FRAME
    }

    fn padded_start(&self, first: usize) -> usize {
        first.saturating_sub(PADDING).max(self.start)
    }

    fn padded_end(&self, limit: usize) -> usize {
        (self.last_speech_end + PADDING).min(limit)
    }

    /// End the current piece at `cut` and go on with what comes after it.
    fn commit(&mut self, cut: usize) {
        let cut = (cut / FRAME * FRAME).clamp(self.start + FRAME, self.end());
        let first = self.first_speech.unwrap_or(self.start);
        let piece = Piece {
            audio: self.padded_start(first)..self.padded_end(cut).max(first + FRAME),
            last_stretch: self.last_stretch(cut),
        };
        self.ready.push_back(Work::Commit { piece, next: cut });
        let rest = self.frames.split_off((cut - self.start) / FRAME);
        self.restart(cut, &rest);
    }

    fn restart(&mut self, start: usize, frames: &[f32]) {
        self.frames.clear();
        self.start = start;
        self.in_speech = false;
        self.first_speech = None;
        self.last_speech_end = start;
        self.speech_frames = 0;
        for probability in frames {
            self.push(*probability);
        }
    }

    /// Silence before speech is not kept, however long it lasts.
    pub fn trim_silence(&mut self) {
        let keep = PADDING / FRAME + 1;
        if self.first_speech.is_none() && self.frames.len() > keep * 4 {
            let start = self.end() - keep * FRAME;
            let rest = self.frames.split_off(self.frames.len() - keep);
            self.restart(start, &rest);
        }
    }

    /// First sample that may still be needed.
    pub fn keep_from(&self) -> usize {
        match self.ready.front() {
            Some(Work::Commit { piece, .. }) => piece.audio.start,
            _ => self.start,
        }
    }

    fn quietest_moment(&self, first: usize) -> usize {
        let earliest = (first - self.start) / FRAME + self.settings.max_samples / FRAME / 2;
        self.quietest(earliest, self.frames.len())
    }

    /// The middle of the quietest quarter of a second between two frames.
    fn quietest(&self, earliest: usize, latest: usize) -> usize {
        const SPAN: usize = 7;
        let latest = latest.min(self.frames.len()).saturating_sub(SPAN);
        (earliest.min(latest)..=latest)
            .min_by(|a, b| {
                let level = |at: usize| {
                    let end = (at + SPAN).min(self.frames.len());
                    self.frames[at..end].iter().sum::<f32>()
                };
                level(*a).total_cmp(&level(*b))
            })
            .map_or(self.end(), |frame| self.start + (frame + SPAN / 2) * FRAME)
    }
}

/// Stand-in for the voice model when it is not installed: compares each frame's
/// loudness with the background noise.
pub struct LoudnessDetector {
    floor: f32,
    pending: Vec<f32>,
}

impl Default for LoudnessDetector {
    fn default() -> Self {
        Self {
            floor: 0.004,
            pending: Vec::new(),
        }
    }
}

impl LoudnessDetector {
    pub fn feed(&mut self, samples: &[f32]) -> Vec<f32> {
        self.pending.extend_from_slice(samples);
        let mut probabilities = Vec::new();
        while self.pending.len() >= FRAME {
            let energy: f32 = self.pending.drain(..FRAME).map(|sample| sample * sample).sum();
            let level = (energy / FRAME as f32).sqrt();
            // Follow the noise down quickly and up slowly.
            let rate = if level < self.floor { 0.2 } else { 0.002 };
            self.floor = (self.floor + (level - self.floor) * rate).clamp(0.0005, 0.05);
            let ratio = level / (self.floor * 3.0);
            probabilities.push((ratio / (1.0 + ratio)).clamp(0.0, 1.0));
        }
        probabilities
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: usize = 16_000;

    fn feed(segmenter: &mut Segmenter, seconds: f32, probability: f32) -> Vec<Work> {
        let frames = (seconds * SECOND as f32) as usize / FRAME;
        (0..frames)
            .filter_map(|_| {
                segmenter.push(probability);
                segmenter.next_work()
            })
            .collect()
    }

    #[test]
    fn a_sentence_is_drafted_in_the_pause_and_final_when_it_lasts() {
        let mut segmenter = Segmenter::new(Settings::live(15, true));
        assert!(feed(&mut segmenter, 1.0, 0.05).is_empty());
        assert!(feed(&mut segmenter, 3.0, 0.95).is_empty());
        let work = feed(&mut segmenter, 2.0, 0.05);
        let [Work::Draft { audio }, Work::Commit { piece, .. }] = work.as_slice() else {
            panic!("{work:?}")
        };
        assert_eq!(*audio, piece.audio, "the draft can be used as it is");
        // Starts just before the speech and includes all of it.
        assert!(audio.start < SECOND && audio.start > SECOND / 2, "{audio:?}");
        assert!(audio.end >= 4 * SECOND - 2 * FRAME, "{audio:?}");
    }

    #[test]
    fn long_speech_is_finalised_at_pauses() {
        let mut segmenter = Segmenter::new(Settings::live(15, true));
        assert!(feed(&mut segmenter, 9.0, 0.9).is_empty());
        let work = feed(&mut segmenter, 1.0, 0.05);
        assert!(matches!(work.last(), Some(Work::Commit { .. })), "{work:?}");
        assert!(!segmenter.has_speech(), "nothing is left over");
        feed(&mut segmenter, 2.0, 0.9);
        let rest = segmenter.finish().unwrap().audio;
        assert!(rest.start >= 9 * SECOND, "{rest:?}");
    }

    #[test]
    fn pieces_do_not_depend_on_how_fast_audio_arrives() {
        let shape = [
            (0.6, 0.1),
            (24.8, 0.9),
            (1.4, 0.02),
            (4.1, 0.9),
            (1.4, 0.02),
            (5.0, 0.9),
        ];
        let mut stepwise = Segmenter::new(Settings::batch(30));
        let mut expected = Vec::new();
        for (seconds, probability) in shape {
            expected.extend(feed(&mut stepwise, seconds, probability));
        }
        let mut at_once = Segmenter::new(Settings::batch(30));
        for (seconds, probability) in shape {
            for _ in 0..(seconds * SECOND as f32) as usize / FRAME {
                at_once.push(probability);
            }
        }
        assert!(at_once.keep_from() < SECOND, "waiting pieces keep their audio");
        let pieces: Vec<Work> = std::iter::from_fn(|| at_once.next_work()).collect();
        assert_eq!(pieces, expected);
        let Work::Commit { next, .. } = &pieces[0] else {
            panic!("{pieces:?}")
        };
        // In the pause after 25.4 s, not at the limit in the middle of a word.
        assert!((25 * SECOND..27 * SECOND).contains(next), "cut at {next}");
        assert_eq!(at_once.finish(), stepwise.finish());
    }

    #[test]
    fn the_last_stretch_of_speech_is_known() {
        let mut segmenter = Segmenter::new(Settings::batch(30));
        feed(&mut segmenter, 3.0, 0.9);
        feed(&mut segmenter, 0.9, 0.02);
        feed(&mut segmenter, 2.0, 0.9);
        feed(&mut segmenter, 0.2, 0.02);
        feed(&mut segmenter, 1.0, 0.9);
        let begin = segmenter.finish().unwrap().last_stretch as f32 / SECOND as f32;
        assert!((3.7..4.0).contains(&begin), "began at {begin}");
    }

    #[test]
    fn speech_without_a_pause_is_cut_at_the_quietest_moment() {
        let mut segmenter = Segmenter::new(Settings::live(15, true));
        let mut work = feed(&mut segmenter, 10.0, 0.9);
        work.extend(feed(&mut segmenter, 0.2, 0.55));
        work.extend(feed(&mut segmenter, 6.0, 0.9));
        let Some(Work::Commit { piece, next }) = work.first() else {
            panic!("{work:?}")
        };
        assert!(
            (10 * SECOND..=10 * SECOND + SECOND / 2).contains(next),
            "cut at {next}"
        );
        assert!(piece.audio.len() <= Settings::live(15, true).max_samples);
    }

    #[test]
    fn a_piece_ends_where_another_person_takes_over() {
        // Two people, a short pause between them that ends no piece by itself.
        let talk = |segmenter: &mut Segmenter| {
            let mut work = Vec::new();
            for (seconds, probability) in [(3.0, 0.9), (0.3, 0.02), (2.5, 0.9), (0.3, 0.02), (4.0, 0.9)] {
                work.extend(feed(segmenter, seconds, probability));
            }
            work
        };
        assert!(talk(&mut Segmenter::new(Settings::batch(30))).is_empty());

        // The times are a little off, as they are in practice.
        let mut segmenter = Segmenter::new(Settings::batch(30)).with_turns(&[0, 2_950, 6_150, 90_000]);
        let work = talk(&mut segmenter);
        let cuts: Vec<f32> = work
            .iter()
            .map(|work| match work {
                Work::Commit { next, .. } => *next as f32 / SECOND as f32,
                Work::Draft { .. } => panic!("{work:?}"),
            })
            .collect();
        assert!(
            matches!(cuts.as_slice(), [first, second]
                if (2.9..3.35).contains(first) && (5.7..6.15).contains(second)),
            "cut at {cuts:?}"
        );
        let last = segmenter.finish().unwrap().audio;
        assert!(last.start >= (cuts[1] * SECOND as f32) as usize, "{last:?}");
    }

    #[test]
    fn a_turn_without_words_makes_no_piece() {
        let mut segmenter = Segmenter::new(Settings::batch(30)).with_turns(&[500, 1_000, 1_000, 5_000]);
        assert!(feed(&mut segmenter, 2.0, 0.02).is_empty());
        assert!(feed(&mut segmenter, 2.0, 0.9).is_empty());
        assert_eq!(feed(&mut segmenter, 4.0, 0.02).len(), 1);
        assert!(segmenter.finish().is_none());
    }

    #[test]
    fn no_audio_is_lost_or_repeated_between_pieces() {
        let settings = Settings::batch(30);
        let mut segmenter = Segmenter::new(settings);
        let mut pieces = Vec::new();
        for round in 0..40 {
            for (seconds, probability) in [(3.7, 0.9), (0.4, 0.02), (6.1, 0.8), (0.7, 0.02)] {
                for work in feed(&mut segmenter, seconds + round as f32 * 0.01, probability) {
                    match work {
                        Work::Commit { piece, next } => pieces.push((piece.audio, next)),
                        Work::Draft { .. } => panic!("batch never drafts"),
                    }
                }
            }
        }
        assert!(pieces.len() > 10);
        for pair in pieces.windows(2) {
            assert!(pair[1].0.start >= pair[0].1, "pieces must not overlap: {pair:?}");
            assert!(
                pair[1].0.start - pair[0].1 < SECOND,
                "speech must not be skipped: {pair:?}"
            );
        }
        assert!(pieces
            .iter()
            .all(|(audio, _)| audio.len() <= settings.max_samples));
    }

    #[test]
    fn silence_and_clicks_are_ignored() {
        let mut segmenter = Segmenter::new(Settings::live(15, true));
        feed(&mut segmenter, 60.0, 0.03);
        assert!(segmenter.finish().is_none());
        assert!(segmenter.keep_from() > 55 * SECOND, "old silence is dropped");
        segmenter.push(0.9);
        segmenter.push(0.9);
        feed(&mut segmenter, 1.0, 0.03);
        assert!(segmenter.finish().is_none(), "a click is not speech");
    }

    #[test]
    fn the_loudness_fallback_separates_speech_from_noise() {
        let mut detector = LoudnessDetector::default();
        let noise: Vec<f32> = (0..SECOND * 2)
            .map(|n| if n % 2 == 0 { 0.002 } else { -0.002 })
            .collect();
        let voice: Vec<f32> = (0..SECOND).map(|n| (n as f32 * 0.08).sin() * 0.15).collect();
        let quiet = detector.feed(&noise);
        let loud = detector.feed(&voice);
        assert!(quiet.iter().skip(10).all(|probability| *probability < SILENCE));
        assert!(loud.iter().all(|probability| *probability > SPEECH));
    }
}
