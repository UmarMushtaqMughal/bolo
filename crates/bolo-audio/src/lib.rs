//! Audio for Bolo: capture from the microphone or system output, decode media
//! files, and convert everything to the mono 16 kHz `f32` the speech engine
//! expects.

pub mod boost;
pub mod capture;
pub mod decode;
pub mod playback;
pub mod recorder;
pub mod resample;

/// Sample rate used everywhere after capture or decoding.
pub const SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("no microphone was found. Connect one, or choose another input in Settings.")]
    NoMicrophone,
    #[error("no speaker or headphone output was found, so system audio cannot be captured.")]
    NoOutputDevice,
    #[error("microphone access is blocked by the operating system's privacy settings.")]
    PermissionDenied,
    #[error("the audio device is in use by another app in exclusive mode.")]
    DeviceBusy,
    #[error("audio device: {0}")]
    Device(String),
    #[error("could not open {path}: {message}")]
    Open { path: String, message: String },
    #[error("{0} has no audio track Bolo can read.")]
    NoAudioTrack(String),
    #[error("unsupported audio format: {0}")]
    Unsupported(String),
    #[error("writing audio: {0}")]
    Write(String),
}

pub type Result<T> = std::result::Result<T, AudioError>;

/// Convert a sample count at [`SAMPLE_RATE`] to milliseconds.
pub fn samples_to_ms(samples: usize) -> i64 {
    (samples as i64 * 1000) / i64::from(SAMPLE_RATE)
}

/// Convert milliseconds to a sample count at [`SAMPLE_RATE`].
pub fn ms_to_samples(ms: i64) -> usize {
    (ms.max(0) * i64::from(SAMPLE_RATE) / 1000) as usize
}

/// Root-mean-square level of a block, from 0.0 to 1.0.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let energy: f32 = samples.iter().map(|sample| sample * sample).sum();
    (energy / samples.len() as f32).sqrt()
}
