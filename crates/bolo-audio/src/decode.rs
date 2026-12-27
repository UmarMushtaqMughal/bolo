//! Decode audio and video files to mono 16 kHz.
//!
//! Handles WAV, FLAC, MP3, AAC/M4A, OGG Vorbis, ALAC, CAF, and the audio tracks
//! of MP4, MOV, MKV and WebM. Opus goes through libopus, so WhatsApp voice
//! notes (`.ogg`/`.opus`) work without ffmpeg.

use std::fs::File;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::OnceLock;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::resample::Resampler;
use crate::{samples_to_ms, AudioError, Result, SAMPLE_RATE};

/// Extensions offered in file pickers. Anything else is still tried.
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "wav", "mp3", "m4a", "aac", "flac", "ogg", "oga", "opus", "aif", "aiff", "caf", "mp4", "m4v", "mov",
    "mkv", "webm", "mka",
];

#[derive(Debug, Clone, Copy, Default)]
pub struct MediaInfo {
    pub duration_ms: i64,
}

fn codecs() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        registry
    })
}

/// Decode `path`, passing mono 16 kHz blocks to `sink` as they are produced so
/// a two-hour recording never has to fit in memory. `sink` also receives the
/// container's stated duration when it has one, and can stop the decode early.
pub fn decode_stream(
    path: &Path,
    mut sink: impl FnMut(&[f32], Option<i64>) -> ControlFlow<()>,
) -> Result<MediaInfo> {
    let label = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let open_error = |message: String| AudioError::Open {
        path: label.clone(),
        message,
    };

    let file = File::open(path).map_err(|error| open_error(error.to_string()))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        hint.with_extension(extension);
    }

    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| open_error(error.to_string()))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| AudioError::NoAudioTrack(label.clone()))?;
    let track_id = track.id;
    let stated_duration_ms = track
        .duration
        .zip(track.time_base)
        .and_then(|(duration, base)| base.calc_duration(duration))
        .map(|time| time.as_millis() as i64);
    let parameters = track
        .codec_params
        .as_ref()
        .and_then(|parameters| parameters.audio())
        .ok_or_else(|| AudioError::NoAudioTrack(label.clone()))?;
    let mut decoder = codecs()
        .make_audio_decoder(parameters, &AudioDecoderOptions::default())
        .map_err(|error| AudioError::Unsupported(format!("{label}: {error}")))?;

    let mut interleaved: Vec<f32> = Vec::new();
    let mut mono: Vec<f32> = Vec::new();
    let mut converted: Vec<f32> = Vec::new();
    let mut resampler: Option<(u32, Resampler)> = None;
    let mut total = 0usize;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            // Chained streams start over with new tracks; treat that as the end.
            Ok(None) | Err(SymphoniaError::ResetRequired) => break,
            // A truncated download should still give what is there.
            Err(_) if total > 0 => break,
            Err(error) => return Err(open_error(error.to_string())),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buffer = match decoder.decode(&packet) {
            Ok(buffer) => buffer,
            Err(SymphoniaError::DecodeError(_) | SymphoniaError::IoError(_)) => continue,
            Err(error) => return Err(open_error(error.to_string())),
        };

        let rate = buffer.spec().rate();
        let channels = buffer.spec().channels().count().max(1);
        buffer.copy_to_vec_interleaved(&mut interleaved);
        downmix(&interleaved, channels, &mut mono);

        if resampler.as_ref().is_none_or(|(current, _)| *current != rate) {
            resampler = Some((rate, Resampler::new(rate, SAMPLE_RATE)));
        }
        converted.clear();
        if let Some((_, resampler)) = resampler.as_mut() {
            resampler.process(&mono, &mut converted);
        }
        total += converted.len();
        if !converted.is_empty() && sink(&converted, stated_duration_ms).is_break() {
            return Ok(MediaInfo {
                duration_ms: samples_to_ms(total),
            });
        }
    }

    if let Some((_, resampler)) = resampler.as_mut() {
        converted.clear();
        resampler.finish(&mut converted);
        total += converted.len();
        if !converted.is_empty() {
            let _ = sink(&converted, stated_duration_ms);
        }
    }
    if total == 0 {
        return Err(AudioError::NoAudioTrack(label));
    }
    Ok(MediaInfo {
        duration_ms: samples_to_ms(total),
    })
}

/// Decode a whole file into memory. Meant for short clips and tests.
pub fn decode_file(path: &Path) -> Result<Vec<f32>> {
    let mut samples = Vec::new();
    decode_stream(path, |block, _| {
        samples.extend_from_slice(block);
        ControlFlow::Continue(())
    })?;
    Ok(samples)
}

/// Average interleaved channels into `mono`.
pub fn downmix(interleaved: &[f32], channels: usize, mono: &mut Vec<f32>) {
    mono.clear();
    if channels <= 1 {
        mono.extend_from_slice(interleaved);
        return;
    }
    let scale = 1.0 / channels as f32;
    mono.extend(
        interleaved
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() * scale),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_is_averaged() {
        let mut mono = Vec::new();
        downmix(&[1.0, 0.0, 0.5, 0.5], 2, &mut mono);
        assert_eq!(mono, vec![0.5, 0.5]);
    }

    #[test]
    fn wav_is_decoded_to_sixteen_kilohertz_mono() {
        let path = std::env::temp_dir().join(format!("bolo-decode-{}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for n in 0..48_000 {
            let value = (n as f32 * 0.05).sin() * 12_000.0;
            writer.write_sample(value as i16).unwrap();
            writer.write_sample(value as i16).unwrap();
        }
        writer.finalize().unwrap();

        let samples = decode_file(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!((samples.len() as i64 - 16_000).abs() < 8, "{}", samples.len());
        assert!((crate::rms(&samples) - 0.26).abs() < 0.02);
    }

    #[test]
    fn a_text_file_is_rejected_with_its_name() {
        let path = std::env::temp_dir().join(format!("bolo-not-audio-{}.mp3", std::process::id()));
        std::fs::write(&path, "this is not audio").unwrap();
        let error = decode_file(&path).unwrap_err().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(error.contains("bolo-not-audio"), "{error}");
    }
}
