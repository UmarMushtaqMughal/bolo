//! The recordings of a meeting, to be heard and to be seen.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::{AudioError, Result, SAMPLE_RATE};

/// Size of the header that [`Mix`] puts in front.
const HEADER: u64 = 44;
const BYTES: u64 = size_of::<i16>() as u64;

/// One recording of Bolo's own, opened behind its header.
struct Track {
    file: BufReader<File>,
    begins_at: u64,
    samples: u64,
}

impl Track {
    fn open(path: &Path) -> Result<Self> {
        let failed = |message: String| AudioError::Open {
            path: path.display().to_string(),
            message,
        };
        let reader = hound::WavReader::open(path).map_err(|error| failed(error.to_string()))?;
        let spec = reader.spec();
        if (spec.channels, spec.sample_rate, spec.bits_per_sample) != (1, SAMPLE_RATE, 16) {
            return Err(AudioError::Unsupported("this is not a recording of Bolo".into()));
        }
        let samples = u64::from(reader.duration());
        let mut file = reader.into_inner();
        let begins_at = file
            .stream_position()
            .map_err(|error| failed(error.to_string()))?;
        Ok(Self {
            file,
            begins_at,
            samples,
        })
    }

    /// Samples from `first` on. After the end there is silence.
    fn read(&mut self, first: u64, count: usize) -> std::io::Result<Vec<i16>> {
        let there = self.samples.saturating_sub(first).min(count as u64) as usize;
        let mut bytes = vec![0u8; count * BYTES as usize];
        self.file.seek(SeekFrom::Start(self.begins_at + first * BYTES))?;
        self.file.read_exact(&mut bytes[..there * BYTES as usize])?;
        let (pairs, _) = bytes.as_chunks::<2>();
        Ok(pairs.iter().map(|pair| i16::from_le_bytes(*pair)).collect())
    }
}

/// Both sides of a meeting as one WAV file, which is only put together where
/// somebody reads it. An hour of it would be 115 MB.
pub struct Mix {
    tracks: Vec<Track>,
    samples: u64,
}

impl Mix {
    pub fn open<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Result<Self> {
        let tracks = paths.into_iter().map(Track::open).collect::<Result<Vec<_>>>()?;
        let samples = tracks.iter().map(|track| track.samples).max().unwrap_or(0);
        Ok(Self { tracks, samples })
    }

    /// Of the whole file, in bytes.
    pub fn size(&self) -> u64 {
        HEADER + self.samples * BYTES
    }

    /// Bytes of the file from `start` on, at most `count` of them.
    pub fn read(&mut self, start: u64, count: usize) -> Result<Vec<u8>> {
        let end = (start + count as u64).min(self.size());
        let mut bytes = Vec::with_capacity(end.saturating_sub(start) as usize + 2);
        if start < HEADER {
            let header = self.header();
            bytes.extend(&header[start as usize..end.min(HEADER) as usize]);
        }
        let (from, to) = (start.max(HEADER) - HEADER, end.max(HEADER) - HEADER);
        if from < to {
            let first = from / BYTES;
            let samples = (to.div_ceil(BYTES) - first) as usize;
            let sound = self.sound(first, samples).map_err(|error| AudioError::Open {
                path: "the recording".into(),
                message: error.to_string(),
            })?;
            let sound: Vec<u8> = sound.into_iter().flat_map(i16::to_le_bytes).collect();
            let skipped = (from - first * BYTES) as usize;
            bytes.extend(&sound[skipped..skipped + (to - from) as usize]);
        }
        Ok(bytes)
    }

    fn sound(&mut self, first: u64, count: usize) -> std::io::Result<Vec<i16>> {
        let mut sum = vec![0i16; count];
        for track in &mut self.tracks {
            for (total, sample) in sum.iter_mut().zip(track.read(first, count)?) {
                *total = total.saturating_add(sample);
            }
        }
        Ok(sum)
    }

    fn header(&self) -> [u8; HEADER as usize] {
        let data = u32::try_from(self.samples * BYTES).unwrap_or(u32::MAX - 64);
        let mut header = [0u8; HEADER as usize];
        let mut place = 0;
        let mut put = |bytes: &[u8]| {
            header[place..place + bytes.len()].copy_from_slice(bytes);
            place += bytes.len();
        };
        put(b"RIFF");
        put(&(data + HEADER as u32 - 8).to_le_bytes());
        put(b"WAVEfmt ");
        put(&16u32.to_le_bytes());
        // Plain samples, one channel.
        put(&1u16.to_le_bytes());
        put(&1u16.to_le_bytes());
        put(&SAMPLE_RATE.to_le_bytes());
        put(&(SAMPLE_RATE * BYTES as u32).to_le_bytes());
        put(&(BYTES as u16).to_le_bytes());
        put(&16u16.to_le_bytes());
        put(b"data");
        put(&data.to_le_bytes());
        header
    }
}

/// The loudest moment in each of `pieces` equal parts of a recording, from 0 to 255.
pub fn loudness(path: &Path, pieces: usize) -> Result<Vec<u8>> {
    /// Every fourth sample shows a peak as well as all of them.
    const STEP: usize = 4;
    let mut track = Track::open(path)?;
    let mut levels = Vec::with_capacity(pieces);
    let begin = |piece: usize| track_place(track.samples, piece, pieces);
    let places: Vec<(u64, u64)> = (0..pieces)
        .map(|piece| (begin(piece), begin(piece + 1)))
        .collect();
    for (from, to) in places {
        let samples = track
            .read(from, (to - from) as usize)
            .map_err(|error| AudioError::Open {
                path: path.display().to_string(),
                message: error.to_string(),
            })?;
        let peak = samples
            .iter()
            .step_by(STEP)
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap_or(0);
        levels.push((peak >> 7).min(255) as u8);
    }
    Ok(levels)
}

fn track_place(samples: u64, piece: usize, pieces: usize) -> u64 {
    samples * piece as u64 / pieces as u64
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::recorder::save_wav;

    fn recording(name: &str, samples: &[f32]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("bolo-playback-{}-{name}.wav", std::process::id()));
        save_wav(&path, samples).unwrap();
        path
    }

    #[test]
    fn two_recordings_sound_like_one() {
        let mine = recording("mine", &[0.25; 1_000]);
        let theirs = recording("theirs", &[0.5; 400]);
        let mut mix = Mix::open([mine.as_path(), theirs.as_path()]).unwrap();
        assert_eq!(mix.size(), 44 + 2_000);
        let whole = mix.read(0, 10_000).unwrap();
        assert_eq!(whole.len() as u64, mix.size());

        // Any part of it is the same as that part of the whole.
        for (start, count) in [
            (0, 10),
            (3, 60),
            (43, 2),
            (44, 7),
            (1_001, 333),
            (2_040, 99),
            (2_044, 5),
        ] {
            let end = (start + count).min(whole.len());
            assert_eq!(
                mix.read(start as u64, count).unwrap(),
                whole[start..end],
                "{start}"
            );
        }

        let path = std::env::temp_dir().join(format!("bolo-playback-{}-mix.wav", std::process::id()));
        std::fs::write(&path, &whole).unwrap();
        let samples: Vec<i16> = hound::WavReader::open(&path)
            .unwrap()
            .samples::<i16>()
            .map(|sample| sample.unwrap())
            .collect();
        assert_eq!(samples.len(), 1_000);
        assert!((samples[10] - 24_575).abs() < 3, "both: {}", samples[10]);
        assert!((samples[900] - 8_191).abs() < 3, "one: {}", samples[900]);
        for path in [mine, theirs, path] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn loudness_is_seen_where_it_is_heard() {
        let mut samples = vec![0.0f32; 1_000];
        samples[500..600].fill(0.5);
        let path = recording("loudness", &samples);
        let levels = loudness(&path, 10).unwrap();
        assert_eq!(levels.iter().position(|level| *level > 0), Some(5));
        assert!((i16::from(levels[5]) - 127).abs() <= 1, "{levels:?}");
        // More pieces than samples.
        assert_eq!(loudness(&path, 3_000).unwrap().len(), 3_000);
        std::fs::remove_file(path).unwrap();
    }
}
