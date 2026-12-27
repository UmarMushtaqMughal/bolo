//! Short start and stop tones.

use std::f32::consts::TAU;
use std::sync::mpsc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Start,
    Stop,
    Problem,
}

impl Cue {
    /// Frequency and length of each note.
    fn notes(self) -> &'static [(f32, f32)] {
        match self {
            Self::Start => &[(587.3, 0.055), (880.0, 0.075)],
            Self::Stop => &[(880.0, 0.055), (587.3, 0.075)],
            Self::Problem => &[(311.1, 0.09), (233.1, 0.13)],
        }
    }

    fn samples(self, rate: f32) -> Vec<f32> {
        const LOUDNESS: f32 = 0.055;
        let mut samples = Vec::new();
        for (frequency, seconds) in self.notes() {
            let count = (rate * seconds) as usize;
            samples.extend((0..count).map(|n| {
                let position = n as f32 / count as f32;
                // A smooth rise and fall avoids clicks.
                let envelope = (position * std::f32::consts::PI).sin().powf(0.7);
                (TAU * frequency * n as f32 / rate).sin() * envelope * LOUDNESS
            }));
        }
        samples
    }
}

/// Play a tone without waiting for it. No sound device is not an error.
pub fn play(cue: Cue) {
    let _ = std::thread::Builder::new()
        .name("bolo-cue".into())
        .spawn(move || {
            let _ = play_now(cue);
        });
}

fn play_now(cue: Cue) -> Option<()> {
    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?;
    match config.sample_format() {
        SampleFormat::F32 => run::<f32>(&device, config.config(), cue),
        SampleFormat::I16 => run::<i16>(&device, config.config(), cue),
        SampleFormat::I32 => run::<i32>(&device, config.config(), cue),
        _ => None,
    }
}

fn run<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    cue: Cue,
) -> Option<()> {
    let channels = usize::from(config.channels).max(1);
    let samples = cue.samples(config.sample_rate as f32);
    let length = Duration::from_secs_f32(samples.len() as f32 / config.sample_rate as f32);
    let mut position = 0;
    let (finished, done) = mpsc::channel();
    let stream = device
        .build_output_stream(
            config,
            move |output: &mut [T], _| {
                for frame in output.chunks_mut(channels) {
                    let value = samples.get(position).copied().unwrap_or(0.0);
                    position += 1;
                    frame.fill(T::from_sample_(value));
                }
                if position >= samples.len() {
                    let _ = finished.send(());
                }
            },
            |_| {},
            None,
        )
        .ok()?;
    stream.play().ok()?;
    let _ = done.recv_timeout(length + Duration::from_millis(400));
    // Let the device play what it has buffered.
    std::thread::sleep(Duration::from_millis(60));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_are_quiet_and_start_and_end_at_zero() {
        for cue in [Cue::Start, Cue::Stop, Cue::Problem] {
            let samples = cue.samples(48_000.0);
            assert!(samples.len() < 12_000, "short");
            assert!(samples.iter().all(|sample| sample.abs() < 0.06));
            assert!(samples[0].abs() < 0.001 && samples.last().unwrap().abs() < 0.002);
        }
    }
}
