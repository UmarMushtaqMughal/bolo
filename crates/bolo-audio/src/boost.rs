//! Makes a quiet voice loud enough.
//!
//! A microphone that is turned down or far away gives the speech model so little
//! that words get lost, and the voice detector may hear nothing at all. A
//! [`Booster`] measures how loud the voice is, without the pauses and the noise
//! around it, and lifts everything by what is missing. A voice that is loud
//! enough is passed on unchanged, bit by bit.
//!
//! It works on a stream and adds no delay: what it learns about one moment is
//! used for the next. Only the very first words come before anything is known;
//! whoever can wait for a moment gives them to [`Booster::make_up`].

use std::collections::VecDeque;

use crate::{rms, SAMPLE_RATE};

/// How loud a voice should be: the level of its louder syllables, in decibels
/// below the loudest possible sound. Leaves room for the peaks of speech.
pub const TARGET_DB: f32 = -20.0;
/// A voice that is quieter than the target by less than this is good enough. Also
/// the marked part of the scale in ui/styles/app.css.
const GOOD_ENOUGH_DB: f32 = 8.0;
/// More would mostly make noise louder.
pub const MOST_DB: f32 = 30.0;

/// Between two looks at the sound, 16 ms.
const HOP: usize = SAMPLE_RATE as usize / 1_000 * 16;
/// Voices are looked for at a quarter of the sample rate, which is enough for
/// their pitch and four times less work.
const THINNING: usize = 4;
/// The piece in which something has to repeat itself, 32 ms.
const WINDOW: usize = 128;
/// A voice repeats itself 70 to 400 times a second.
const SHORTEST: usize = SAMPLE_RATE as usize / THINNING / 400;
const LONGEST: usize = SAMPLE_RATE as usize / THINNING / 70;
/// How well it has to repeat itself. Noise gets to about 0.3.
const LIKENESS: f32 = 0.55;
/// A voice stands out from the noise by this much. A hum repeats itself as well,
/// but never gets louder.
const ABOVE_NOISE_DB: f32 = 6.0;
/// Who whispers does not use the vocal cords. What stands out clearly and is not
/// over as quickly as a click counts too: this much, for so many looks.
const WHISPER_DB: f32 = 12.0;
const WHISPER_LOOKS: usize = 5;
/// The quietest moment in this many looks is the noise, about 1.5 seconds.
const NOISE_LOOKS: usize = 96;
/// The voice is judged by its last 2.4 seconds, without the pauses.
const VOICE_LOOKS: usize = 150;
/// Before this much voice, about 130 ms, nothing is boosted: every syllable begins
/// quietly, also a loud one.
const FIRST_LOOKS: usize = 8;
/// After this much its level is known, about half a second.
const KNOWN_LOOKS: usize = 30;
/// Decibels from one look to the next: until the level is known, and afterwards,
/// when nobody should hear a change. Down is always quick.
const QUICK_DB: f32 = 5.0;
const GENTLE_DB: f32 = 0.15;
/// Nothing is quieter than this.
const SILENCE_DB: f32 = -120.0;
/// From here up, peaks are bent instead of cut off.
const KNEE: f32 = 0.8;

pub fn decibels(level: f32) -> f32 {
    (20.0 * level.max(1e-6).log10()).max(SILENCE_DB)
}

fn factor(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.0)
}

pub struct Booster {
    /// Decibels that are added now.
    boost_db: f32,
    /// Levels of the last looks, and of those among them with a voice.
    looks: VecDeque<f32>,
    voice: VecDeque<f32>,
    /// For how many looks the sound has been standing out.
    standing_out: usize,
    ear: Ear,
}

impl Default for Booster {
    fn default() -> Self {
        Self {
            boost_db: 0.0,
            looks: VecDeque::with_capacity(NOISE_LOOKS),
            voice: VecDeque::with_capacity(VOICE_LOOKS),
            standing_out: 0,
            ear: Ear::default(),
        }
    }
}

impl Booster {
    /// Make `samples` louder if the voice in them is too quiet.
    pub fn process(&mut self, samples: &mut [f32]) {
        for piece in samples.chunks_mut(HOP / 4) {
            let before = self.boost_db;
            self.listen(piece);
            amplify(piece, factor(before), factor(self.boost_db));
        }
    }

    /// Only learn from `samples`.
    pub fn listen(&mut self, mut samples: &[f32]) {
        while !samples.is_empty() {
            let length = samples.len().min(HOP - self.ear.fresh.len());
            let (piece, rest) = samples.split_at(length);
            if let Some((level, repeats_itself)) = self.ear.listen(piece) {
                self.learn(level, repeats_itself);
            }
            samples = rest;
        }
    }

    /// Give `samples` that it has listened to what the voice needs, and go on from
    /// there. `more_db` is for sound from before the microphone was turned up.
    pub fn make_up(&mut self, samples: &mut [f32], more_db: f32) {
        self.boost_db = self.wanted_db();
        let factor = factor(self.boost_db + more_db);
        amplify(samples, factor, factor);
    }

    /// Decibels that are being added.
    pub fn boost_db(&self) -> f32 {
        self.boost_db
    }

    /// How loud the voice is that comes in, once there was one.
    pub fn voice_db(&self) -> Option<f32> {
        // A click or a cough does not count, and neither do soft syllables.
        let len = self.voice.len();
        if len < FIRST_LOOKS {
            return None;
        }
        // Avoid a heap allocation in the audio callback on each hop.
        let mut levels = [0.0; VOICE_LOOKS];
        let (front, back) = self.voice.as_slices();
        levels[..front.len()].copy_from_slice(front);
        levels[front.len()..len].copy_from_slice(back);
        Some(
            *levels[..len]
                .select_nth_unstable_by(len * 4 / 5, f32::total_cmp)
                .1,
        )
    }

    /// From now on everything comes in louder by `decibels`, or quieter if that is
    /// negative, because the microphone's own volume was changed. What was learned
    /// stays right, and the boost is right from the first sound.
    pub fn volume_changed(&mut self, decibels: f32) {
        for level in self.looks.iter_mut().chain(&mut self.voice) {
            *level += decibels;
        }
        self.boost_db = self.wanted_db();
    }

    fn learn(&mut self, level: f32, repeats_itself: bool) {
        push(&mut self.looks, level, NOISE_LOOKS);
        // Digital zero (e.g. a muted input) is not the noise floor of a room.
        let noise = self
            .looks
            .iter()
            .copied()
            .filter(|db| *db > -100.0)
            .fold(f32::INFINITY, f32::min);
        self.standing_out = if level > noise + WHISPER_DB {
            self.standing_out + 1
        } else {
            0
        };
        let is_spoken = repeats_itself && level > noise + ABOVE_NOISE_DB;
        if is_spoken || self.standing_out >= WHISPER_LOOKS {
            push(&mut self.voice, level, VOICE_LOOKS);
        }
        let step = if self.voice.len() < KNOWN_LOOKS {
            QUICK_DB
        } else {
            GENTLE_DB
        };
        let missing = self.wanted_db() - self.boost_db;
        self.boost_db += missing.clamp(-QUICK_DB, step);
    }

    /// Decibels that the voice needs.
    pub fn wanted_db(&self) -> f32 {
        let missing = TARGET_DB - self.voice_db().unwrap_or(TARGET_DB);
        // From nothing to everything without a step.
        let boost = (missing - GOOD_ENOUGH_DB) * 2.0;
        boost.min(missing).clamp(0.0, MOST_DB)
    }
}

fn push(levels: &mut VecDeque<f32>, level: f32, most: usize) {
    if levels.len() == most {
        levels.pop_front();
    }
    levels.push_back(level);
}

/// Multiply by a factor that goes evenly from one value to another.
fn amplify(samples: &mut [f32], from: f32, to: f32) {
    if from == 1.0 && to == 1.0 {
        return;
    }
    let step = (to - from) / samples.len().max(1) as f32;
    let mut factor = from;
    for sample in samples {
        factor += step;
        *sample = bent(*sample * factor);
    }
}

/// Peaks that do not fit are rounded off, which is hardly heard.
fn bent(sample: f32) -> f32 {
    let height = sample.abs();
    if height <= KNEE {
        return sample;
    }
    let room = 1.0 - KNEE;
    (KNEE + room * ((height - KNEE) / room).tanh()).copysign(sample)
}

/// Tells spoken words from other sounds: they repeat themselves, as often as vocal
/// cords swing.
#[derive(Default)]
struct Ear {
    /// Two steps that let everything below a voice's pitch pass, to take it away.
    rumble: [f32; 2],
    /// Samples since the last look, without rumble.
    fresh: Vec<f32>,
    /// The newest sound at a quarter of the sample rate.
    thin: VecDeque<f32>,
}

impl Ear {
    /// The loudness and whether it is spoken, each time there is enough new sound.
    fn listen(&mut self, samples: &[f32]) -> Option<(f32, bool)> {
        /// One minus e to the power of minus 2π · 90 Hz / 16 kHz.
        const FOLLOW: f32 = 0.034_72;
        for sample in samples {
            let mut rest = *sample;
            for low in &mut self.rumble {
                *low += (rest - *low) * FOLLOW;
                rest -= *low;
            }
            self.fresh.push(rest);
        }
        if self.fresh.len() < HOP {
            return None;
        }
        let level = decibels(rms(&self.fresh));
        for group in self.fresh.chunks(THINNING) {
            if self.thin.len() == WINDOW + LONGEST {
                self.thin.pop_front();
            }
            self.thin
                .push_back(group.iter().sum::<f32>() / group.len() as f32);
        }
        self.fresh.clear();
        Some((level, self.repeats_itself()))
    }

    fn repeats_itself(&mut self) -> bool {
        if self.thin.len() < WINDOW + LONGEST {
            return false;
        }
        let sound = self.thin.make_contiguous();
        let now = &sound[LONGEST..];
        let energy: f32 = now.iter().map(|sample| sample * sample).sum();
        if energy <= f32::MIN_POSITIVE {
            return false;
        }
        let likeness = |lag: usize| {
            let before = &sound[LONGEST - lag..][..WINDOW];
            let both: f32 = now.iter().zip(before).map(|(a, b)| a * b).sum();
            let other: f32 = before.iter().map(|sample| sample * sample).sum();
            both / (energy * other).sqrt().max(f32::MIN_POSITIVE)
        };
        // At the shortest distance even noise is like itself. A voice becomes less
        // like itself first and then more again.
        let mut before = likeness(SHORTEST - 1);
        let mut rises = false;
        for lag in SHORTEST..=LONGEST {
            let next = likeness(lag);
            rises |= next > before;
            if rises && next > LIKENESS {
                return true;
            }
            before = next;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    const RATE: f32 = SAMPLE_RATE as f32;

    fn at(decibels: f32) -> f32 {
        10f32.powf(decibels / 20.0)
    }

    /// The same numbers every time, evenly spread from -1 to 1.
    fn noise(count: usize) -> Vec<f32> {
        let mut state = 0x2545_f491u32;
        (0..count)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect()
    }

    /// Something like speech: vowels with overtones at a changing pitch, with
    /// hissing sounds and pauses between them. Its vowels have the level `decibels`.
    fn speech(seconds: f32, decibels: f32) -> Vec<f32> {
        let count = (seconds * RATE) as usize;
        let hiss = noise(count);
        let mut phase = 0.0f32;
        let mut samples: Vec<f32> = (0..count)
            .map(|index| {
                let time = index as f32 / RATE;
                let pitch = 125.0 + 25.0 * (time * 2.1).sin();
                phase = (phase + pitch / RATE).fract();
                // Four syllables a second, and a pause after every fourth.
                let syllable = time * 4.0;
                let place = syllable.fract();
                if syllable as usize % 5 == 4 {
                    return 0.0;
                }
                if place < 0.25 {
                    return 0.12 * hiss[index];
                }
                let swell = ((place - 0.25) / 0.75 * TAU / 2.0).sin();
                let tones: f32 = (1..=12)
                    .map(|tone| (phase * tone as f32 * TAU).sin() / tone as f32)
                    .sum();
                swell * tones
            })
            .collect();
        // The loudest eighth of the 16 ms pieces are the vowels.
        let mut levels: Vec<f32> = samples.chunks(HOP).map(rms).collect();
        levels.sort_by(f32::total_cmp);
        let loud = levels[levels.len() * 7 / 8];
        samples
            .iter_mut()
            .for_each(|sample| *sample *= at(decibels) / loud);
        samples
    }

    fn with_noise(mut samples: Vec<f32>, decibels: f32) -> Vec<f32> {
        // Evenly spread numbers have a level of one over the root of three.
        let height = at(decibels) * 3f32.sqrt();
        let hiss = noise(samples.len());
        for (sample, hiss) in samples.iter_mut().zip(hiss) {
            *sample += hiss * height;
        }
        samples
    }

    /// Play it as a microphone would, 10 ms at a time.
    fn boosted(booster: &mut Booster, samples: &[f32]) -> Vec<f32> {
        let mut result = samples.to_vec();
        for block in result.chunks_mut(160) {
            booster.process(block);
        }
        result
    }

    fn vowels(samples: &[f32]) -> f32 {
        let mut levels: Vec<f32> = samples.chunks(HOP).map(|piece| decibels(rms(piece))).collect();
        levels.sort_by(f32::total_cmp);
        levels[levels.len() * 7 / 8]
    }

    #[test]
    fn a_voice_that_is_loud_enough_is_not_touched() {
        for level in [-14.0, -20.0, -24.0] {
            let samples = with_noise(speech(4.0, level), level - 40.0);
            let mut booster = Booster::default();
            assert!(boosted(&mut booster, &samples) == samples, "{level} dB");
            assert_eq!(booster.boost_db(), 0.0);
        }
    }

    #[test]
    fn a_quiet_voice_comes_to_a_normal_level() {
        for level in [-34.0, -42.0, -50.0] {
            let samples = with_noise(speech(5.0, level), level - 30.0);
            let mut booster = Booster::default();
            let result = boosted(&mut booster, &samples);
            let late = vowels(&result[RATE as usize * 2..]);
            assert!((late - TARGET_DB).abs() < 3.5, "{level} dB became {late} dB");
        }
    }

    #[test]
    fn the_first_words_are_boosted_already() {
        let samples = with_noise(speech(3.0, -45.0), -75.0);
        let mut booster = Booster::default();
        let result = boosted(&mut booster, &samples);
        let early = vowels(&result[RATE as usize / 2..RATE as usize]);
        assert!(early > -28.0, "{early} dB in the first second");
    }

    #[test]
    fn what_came_before_the_voice_was_known_is_made_up_for() {
        let mut samples = with_noise(speech(2.0, -50.0), -80.0);
        let mut booster = Booster::default();
        let known = samples
            .chunks(160)
            .position(|block| {
                booster.listen(block);
                booster.voice_db().is_some()
            })
            .unwrap();
        assert!(known < 60, "it took {known} blocks");
        let begin = &mut samples[..(known + 1) * 160];
        booster.make_up(begin, 0.0);
        let first = vowels(begin);
        assert!(first > -30.0, "{first} dB");
    }

    #[test]
    fn noise_alone_is_never_boosted() {
        for level in [-70.0, -55.0, -40.0] {
            let mut booster = Booster::default();
            boosted(&mut booster, &with_noise(vec![0.0; RATE as usize * 4], level));
            assert_eq!(booster.boost_db(), 0.0, "{level} dB");
        }
        // The hum of the mains repeats itself like a voice, but does not swell.
        let hum: Vec<f32> = (0..RATE as usize * 4)
            .map(|index| (index as f32 / RATE * 100.0 * TAU).sin() * at(-45.0))
            .collect();
        let mut booster = Booster::default();
        boosted(&mut booster, &with_noise(hum, -70.0));
        assert_eq!(booster.boost_db(), 0.0, "hum");
        let mut booster = Booster::default();
        boosted(&mut booster, &vec![0.0; RATE as usize]);
        assert_eq!(booster.boost_db(), 0.0, "silence");
        // A microphone driver switches from silence to ordinary room noise.
        boosted(&mut booster, &with_noise(vec![0.0; RATE as usize * 3], -55.0));
        assert_eq!(booster.boost_db(), 0.0, "room after silence");
        // Somebody types on a keyboard.
        let mut keys = with_noise(vec![0.0; RATE as usize * 4], -75.0);
        for stroke in keys.chunks_mut(RATE as usize / 6) {
            let hiss = noise(stroke.len());
            for (index, (sample, hiss)) in stroke.iter_mut().zip(hiss).enumerate().take(640) {
                *sample += hiss * at(-35.0) * (-(index as f32) / 160.0).exp();
            }
        }
        let mut booster = Booster::default();
        boosted(&mut booster, &keys);
        assert_eq!(booster.boost_db(), 0.0, "keyboard");
    }

    #[test]
    fn whispering_is_boosted_as_well() {
        let mut samples = with_noise(vec![0.0; RATE as usize * 4], -78.0);
        for (index, (sample, hiss)) in samples.iter_mut().zip(noise(RATE as usize * 4)).enumerate() {
            // Three syllables a second.
            let swell = (index as f32 / RATE * 3.0 * TAU / 2.0).sin().abs();
            *sample += hiss * swell * at(-46.0);
        }
        let mut booster = Booster::default();
        boosted(&mut booster, &samples);
        assert!(booster.boost_db() > 20.0, "{} dB", booster.boost_db());
    }

    #[test]
    fn a_click_does_not_end_the_boost() {
        let mut samples = with_noise(speech(6.0, -45.0), -75.0);
        for sample in &mut samples[RATE as usize * 3..][..80] {
            *sample = 0.9;
        }
        let mut booster = Booster::default();
        boosted(&mut booster, &samples);
        assert!(booster.boost_db() > 20.0, "{} dB", booster.boost_db());
    }

    #[test]
    fn somebody_who_gets_loud_is_not_cut_off() {
        let mut samples = with_noise(speech(3.0, -48.0), -78.0);
        samples.extend(with_noise(speech(3.0, -12.0), -78.0));
        let mut booster = Booster::default();
        let result = boosted(&mut booster, &samples);
        assert!(result.iter().all(|sample| sample.abs() <= 1.0));
        assert!(booster.boost_db() < 1.0, "{} dB", booster.boost_db());
    }

    #[test]
    fn the_boost_follows_the_volume_of_the_microphone() {
        let samples = with_noise(speech(4.0, -45.0), -75.0);
        let mut booster = Booster::default();
        boosted(&mut booster, &samples);
        let before = booster.boost_db();
        booster.volume_changed(12.0);
        assert!((before - booster.boost_db() - 12.0).abs() < 2.0);
        // Loud enough by itself now.
        booster.volume_changed(12.0);
        assert_eq!(booster.boost_db(), 0.0);
    }

    #[test]
    fn it_does_not_matter_how_the_sound_is_cut() {
        let samples = with_noise(speech(3.0, -42.0), -72.0);
        let at_once = {
            let mut booster = Booster::default();
            boosted(&mut booster, &samples);
            booster.boost_db()
        };
        let mut booster = Booster::default();
        for block in samples.clone().chunks_mut(441) {
            booster.process(block);
        }
        assert!((at_once - booster.boost_db()).abs() < 1.5);
    }
}
