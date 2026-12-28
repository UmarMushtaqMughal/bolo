//! A short, in-app comparison of raw and boosted levels. The test never writes
//! audio to disk or changes the system input volume.

use bolo_audio::boost::{decibels, Booster};
use bolo_audio::capture::{Capture, Source};
use bolo_audio::{ms_to_samples, rms};
use bolo_core::config::AudioConfig;
use serde::Serialize;

const INTERVAL_MS: i64 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Loudness {
    pub before_db: f32,
    pub after_db: f32,
    /// What is added, or would be if the boost is off.
    pub boost_db: f32,
    pub heard: bool,
}

/// Dropping the test stops the capture. Only one meter can be active at a time.
pub struct MicrophoneTest {
    pub id: u64,
    _capture: Capture,
}

impl MicrophoneTest {
    pub fn start(
        id: u64,
        config: &AudioConfig,
        show: impl Fn(Loudness) + Send + 'static,
    ) -> Result<Self, String> {
        let mut scale = Scale::default();
        let enabled = config.boost;
        let capture = Capture::open(
            Source::Microphone(config.microphone.clone()),
            move |block| {
                if let Some(loudness) = scale.look(block.samples, enabled) {
                    show(loudness);
                }
            },
            |_| {},
        )
        .map_err(|error| error.to_string())?;
        capture.play().map_err(|error| error.to_string())?;
        Ok(Self {
            id,
            _capture: capture,
        })
    }
}

#[derive(Default)]
struct Scale {
    boost: Booster,
    before: Vec<f32>,
    after: Vec<f32>,
}

impl Scale {
    fn look(&mut self, samples: &[f32], enabled: bool) -> Option<Loudness> {
        self.before.extend_from_slice(samples);
        let begin = self.after.len();
        self.after.extend_from_slice(samples);
        self.boost.process(&mut self.after[begin..]);
        if self.before.len() < ms_to_samples(INTERVAL_MS) {
            return None;
        }
        let before_db = decibels(rms(&self.before));
        let loudness = Loudness {
            before_db,
            after_db: if enabled {
                decibels(rms(&self.after))
            } else {
                before_db
            },
            boost_db: self.boost.boost_db(),
            heard: self.boost.voice_db().is_some(),
        };
        self.before.clear();
        self.after.clear();
        Some(loudness)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_off_meter_is_raw_even_when_a_boost_is_available() {
        let mut scale = Scale::default();
        let samples: Vec<f32> = (0..16000)
            .map(|index| {
                let time = index as f32 / 16000.0;
                (time * 900.0).sin() * (time * 17.0).sin().abs() * 0.004
            })
            .collect();
        let off = scale.look(&samples, false).unwrap();
        assert!(off.heard && off.boost_db > 10.0);
        assert_eq!(off.before_db, off.after_db);
        let on = scale.look(&samples, true).unwrap();
        assert!(on.after_db > on.before_db + 10.0);
    }
}
