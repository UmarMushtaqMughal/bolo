//! Crash-safe WAV recording for meetings.
//!
//! Each source goes to its own mono 16 kHz file. The header is refreshed every
//! few seconds, so a recording survives a crash or a flat battery.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::capture::Block;
use crate::{samples_to_ms, AudioError, Result, SAMPLE_RATE};

/// Gaps shorter than this are scheduling jitter, not missing audio.
const GAP_TOLERANCE: Duration = Duration::from_millis(150);
const FLUSH_EVERY_SAMPLES: u64 = SAMPLE_RATE as u64 * 5;

pub struct TrackRecorder {
    writer: hound::WavWriter<BufWriter<File>>,
    started: Instant,
    written: u64,
    unflushed: u64,
}

impl TrackRecorder {
    /// `started` is shared by all tracks of a meeting so they stay in step.
    pub fn create(path: &Path, started: Instant) -> Result<Self> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let writer = hound::WavWriter::create(path, spec).map_err(write_error)?;
        Ok(Self {
            writer,
            started,
            written: 0,
            unflushed: 0,
        })
    }

    /// Append a block. System audio stops arriving while nothing is playing, so
    /// any gap before the block is filled with silence.
    pub fn write(&mut self, block: &Block<'_>) -> Result<()> {
        self.pad_until(block.captured_at)?;
        for sample in block.samples {
            self.writer
                .write_sample((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
                .map_err(write_error)?;
        }
        self.written += block.samples.len() as u64;
        self.unflushed += block.samples.len() as u64;
        if self.unflushed >= FLUSH_EVERY_SAMPLES {
            self.unflushed = 0;
            self.writer.flush().map_err(write_error)?;
        }
        Ok(())
    }

    fn pad_until(&mut self, moment: Instant) -> Result<()> {
        let target = moment.saturating_duration_since(self.started);
        let position = Duration::from_secs_f64(self.written as f64 / f64::from(SAMPLE_RATE));
        if target > position + GAP_TOLERANCE {
            let missing = ((target - position).as_secs_f64() * f64::from(SAMPLE_RATE)) as u64;
            for _ in 0..missing {
                self.writer.write_sample(0i16).map_err(write_error)?;
            }
            self.written += missing;
        }
        Ok(())
    }

    /// Pad to `ended` and close the file. Returns its duration in milliseconds.
    pub fn finish(mut self, ended: Instant) -> Result<i64> {
        self.pad_until(ended)?;
        let duration = samples_to_ms(self.written as usize);
        self.writer.finalize().map_err(write_error)?;
        Ok(duration)
    }
}

/// Save a finished recording in one go.
pub fn save_wav(path: &Path, samples: &[f32]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| AudioError::Write(error.to_string()))?;
    }
    let started = Instant::now();
    let mut recorder = TrackRecorder::create(path, started)?;
    recorder.write(&Block {
        samples,
        captured_at: started,
    })?;
    recorder.finish(started).map(|_| ())
}

fn write_error(error: hound::Error) -> AudioError {
    AudioError::Write(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_become_silence_so_tracks_stay_aligned() {
        let path = std::env::temp_dir().join(format!("bolo-track-{}.wav", std::process::id()));
        let started = Instant::now();
        let mut recorder = TrackRecorder::create(&path, started).unwrap();
        let tone = vec![0.5f32; SAMPLE_RATE as usize / 2];
        for offset_ms in [0u64, 2_000] {
            let block = Block {
                samples: &tone,
                captured_at: started + Duration::from_millis(offset_ms),
            };
            recorder.write(&block).unwrap();
        }
        let duration = recorder.finish(started + Duration::from_millis(4_000)).unwrap();
        assert!((duration - 4_000).abs() < 5, "{duration}");

        let samples: Vec<i16> = hound::WavReader::open(&path)
            .unwrap()
            .samples::<i16>()
            .map(|sample| sample.unwrap())
            .collect();
        std::fs::remove_file(&path).unwrap();
        let at = |ms: usize| samples[ms * 16];
        assert!(at(250) > 10_000, "first block is audible");
        assert_eq!(at(1_000), 0, "the gap is silent");
        assert!(at(2_250) > 10_000, "second block starts at two seconds");
        assert_eq!(at(3_500), 0, "the tail is padded");
    }
}
