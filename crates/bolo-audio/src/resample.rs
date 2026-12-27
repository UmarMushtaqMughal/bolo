//! Streaming polyphase resampler.
//!
//! Capture devices run at 44.1 or 48 kHz and media files at anything, while
//! the speech models need 16 kHz. The rate ratio is reduced to `up/down` and
//! one windowed-sinc filter is stored per output phase, so each output sample
//! is a single dot product.

use std::f64::consts::PI;

/// Zero crossings kept on each side of the filter centre.
const ZERO_CROSSINGS: f64 = 16.0;
/// Fraction of the output Nyquist band that is passed.
const PASSBAND: f64 = 0.94;

pub struct Resampler {
    up: usize,
    down: usize,
    /// Samples on each side of the centre.
    half: usize,
    /// `up` filters of `2 * half` taps each.
    taps: Vec<f32>,
    history: Vec<f32>,
    /// Index into `history` of the first tap of the next output sample.
    start: usize,
    phase: usize,
}

impl Resampler {
    pub fn new(input_rate: u32, output_rate: u32) -> Self {
        assert!(input_rate > 0 && output_rate > 0, "sample rates must be positive");
        let divisor = gcd(input_rate, output_rate);
        let up = (output_rate / divisor) as usize;
        let down = (input_rate / divisor) as usize;
        if up == down {
            return Self {
                up,
                down,
                half: 0,
                taps: Vec::new(),
                history: Vec::new(),
                start: 0,
                phase: 0,
            };
        }

        // Cut off below the lower of the two Nyquist frequencies.
        let cutoff = (f64::from(output_rate) / f64::from(input_rate)).min(1.0) * PASSBAND;
        let half = (ZERO_CROSSINGS / cutoff).ceil() as usize;
        let mut taps = Vec::with_capacity(up * half * 2);
        for phase in 0..up {
            let offset = phase as f64 / up as f64;
            let filter: Vec<f64> = (0..half * 2)
                .map(|tap| {
                    let distance = tap as f64 - (half as f64 - 1.0) - offset;
                    let window = (PI * distance / (2.0 * half as f64)).cos().powi(2);
                    sinc(cutoff * distance) * window
                })
                .collect();
            let gain: f64 = filter.iter().sum();
            taps.extend(filter.iter().map(|value| (value / gain) as f32));
        }

        Self {
            up,
            down,
            half,
            taps,
            // Leading silence so the first output lines up with the first input.
            history: vec![0.0; half - 1],
            start: 0,
            phase: 0,
        }
    }

    /// Resample `input`, appending to `output`. Call repeatedly for a stream.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        if self.up == self.down {
            output.extend_from_slice(input);
            return;
        }
        self.history.extend_from_slice(input);
        self.drain(output);
    }

    /// Emit the samples still held back by the filter at the end of a stream.
    pub fn finish(&mut self, output: &mut Vec<f32>) {
        if self.up == self.down {
            return;
        }
        self.history.extend(std::iter::repeat_n(0.0, self.half));
        self.drain(output);
    }

    fn drain(&mut self, output: &mut Vec<f32>) {
        let width = self.half * 2;
        while self.start + width <= self.history.len() {
            let window = &self.history[self.start..self.start + width];
            let filter = &self.taps[self.phase * width..(self.phase + 1) * width];
            output.push(dot(window, filter));
            self.phase += self.down;
            self.start += self.phase / self.up;
            self.phase %= self.up;
        }
        let consumed = self.start.min(self.history.len());
        self.history.drain(..consumed);
        self.start -= consumed;
    }
}

/// Written with fixed-width lanes so the compiler vectorises it.
fn dot(left: &[f32], right: &[f32]) -> f32 {
    const LANES: usize = 8;
    let mut sums = [0.0f32; LANES];
    let (left_chunks, left_rest) = left.as_chunks::<LANES>();
    let (right_chunks, right_rest) = right.as_chunks::<LANES>();
    let tail: f32 = left_rest.iter().zip(right_rest).map(|(a, b)| a * b).sum();
    for (a, b) in left_chunks.iter().zip(right_chunks) {
        for lane in 0..LANES {
            sums[lane] += a[lane] * b[lane];
        }
    }
    sums.iter().sum::<f32>() + tail
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Resample a complete buffer.
pub fn resample(input: &[f32], input_rate: u32, output_rate: u32) -> Vec<f32> {
    let mut resampler = Resampler::new(input_rate, output_rate);
    let mut output = Vec::with_capacity(input.len() * output_rate as usize / input_rate as usize + 16);
    resampler.process(input, &mut output);
    resampler.finish(&mut output);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f64, rate: u32, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|n| (2.0 * PI * frequency * n as f64 / f64::from(rate)).sin() as f32)
            .collect()
    }

    fn rms_middle(samples: &[f32]) -> f32 {
        let edge = samples.len() / 8;
        crate::rms(&samples[edge..samples.len() - edge])
    }

    #[test]
    fn speech_band_tone_survives_and_stays_aligned() {
        for rate in [8_000, 22_050, 44_100, 48_000, 96_000] {
            let output = resample(&tone(440.0, rate, 1.0), rate, 16_000);
            let expected = tone(440.0, 16_000, 1.0);
            assert!(
                (output.len() as i64 - 16_000).abs() <= 2,
                "{rate}: {}",
                output.len()
            );
            let worst = output[200..15_800]
                .iter()
                .zip(&expected[200..15_800])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(worst < 0.01, "{rate} Hz: error {worst}");
        }
    }

    #[test]
    fn content_above_the_new_nyquist_is_removed() {
        let output = resample(&tone(11_000.0, 48_000, 1.0), 48_000, 16_000);
        assert!(rms_middle(&output) < 0.002, "aliasing: {}", rms_middle(&output));
    }

    #[test]
    fn streaming_in_uneven_blocks_equals_one_pass() {
        let input = tone(1_000.0, 44_100, 0.5);
        let whole = resample(&input, 44_100, 16_000);
        let mut resampler = Resampler::new(44_100, 16_000);
        let mut pieces = Vec::new();
        for block in input.chunks(441 + 37) {
            resampler.process(block, &mut pieces);
        }
        resampler.finish(&mut pieces);
        assert_eq!(whole, pieces);
    }

    #[test]
    fn matching_rates_pass_through() {
        let input = tone(300.0, 16_000, 0.1);
        assert_eq!(resample(&input, 16_000, 16_000), input);
    }
}
