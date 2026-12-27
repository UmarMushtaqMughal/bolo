//! Sets how much audio a Whisper model encodes at a time.
//!
//! Whisper always encodes a 30-second window, even for a two-second sentence,
//! and that is nearly all of the waiting time. transcribe.cpp reads the window
//! from two numbers in the GGUF header, so a shorter window only needs those
//! eight bytes changed. On clean speech a 15-second window was as accurate as
//! 30 seconds in Bolo's tests and took half the time (docs/BENCHMARKS.md).

use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub const FULL_WINDOW_SECONDS: u32 = 30;

const SAMPLES_KEY: &str = "stt.frontend.n_samples";
const FRAMES_KEY: &str = "stt.frontend.nb_max_frames";
const TYPE_U32: u32 = 4;
const TYPE_STRING: u32 = 8;
const TYPE_ARRAY: u32 = 9;

/// Where the two window values are in a model file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WindowFields {
    samples_at: u64,
    frames_at: u64,
    frames: u32,
}

/// The window a model is set to, or `None` if it has no adjustable window
/// (Parakeet, or a whisper.cpp `.bin`, which always uses 30 seconds).
pub fn window_seconds(path: &Path) -> io::Result<Option<u32>> {
    Ok(find_fields(path)?.map(|fields| fields.frames / 100))
}

/// Set the window. Returns the window now in effect, or `None` if the model has
/// none. Fails if another process has the file open for reading only.
pub fn set_window(path: &Path, seconds: u32) -> io::Result<Option<u32>> {
    let seconds = seconds.clamp(5, FULL_WINDOW_SECONDS);
    let Some(fields) = find_fields(path)? else {
        return Ok(None);
    };
    if fields.frames != seconds * 100 {
        let mut file = OpenOptions::new().write(true).open(path)?;
        for (offset, value) in window_bytes(fields, seconds) {
            file.seek(SeekFrom::Start(offset))?;
            file.write_all(&value)?;
        }
        file.sync_data()?;
    }
    Ok(Some(seconds))
}

/// The bytes that restore the file as it was downloaded, for checksums.
pub fn original_bytes(path: &Path) -> io::Result<Vec<(u64, [u8; 4])>> {
    Ok(find_fields(path)?
        .map(|fields| window_bytes(fields, FULL_WINDOW_SECONDS).to_vec())
        .unwrap_or_default())
}

fn window_bytes(fields: WindowFields, seconds: u32) -> [(u64, [u8; 4]); 2] {
    [
        (fields.samples_at, (seconds * 16_000).to_le_bytes()),
        (fields.frames_at, (seconds * 100).to_le_bytes()),
    ]
}

fn find_fields(path: &Path) -> io::Result<Option<WindowFields>> {
    let mut reader = Header {
        inner: BufReader::new(File::open(path)?),
        position: 0,
    };
    if &reader.take::<4>()? != b"GGUF" {
        return Ok(None);
    }
    let _version = reader.u32()?;
    let _tensors = reader.u64()?;
    let count = reader.u64()?;
    let (mut samples_at, mut frames) = (None, None);
    for _ in 0..count {
        let key = reader.string()?;
        let kind = reader.u32()?;
        let value_at = reader.position;
        if kind == TYPE_U32 && key == SAMPLES_KEY {
            samples_at = Some(value_at);
        }
        if kind == TYPE_U32 && key == FRAMES_KEY {
            frames = Some((value_at, reader.u32()?));
        } else {
            reader.skip_value(kind)?;
        }
        if let (Some(samples_at), Some((frames_at, frames))) = (samples_at, frames) {
            return Ok(Some(WindowFields {
                samples_at,
                frames_at,
                frames,
            }));
        }
    }
    Ok(None)
}

struct Header {
    inner: BufReader<File>,
    position: u64,
}

impl Header {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0u8; N];
        self.inner.read_exact(&mut bytes)?;
        self.position += N as u64;
        Ok(bytes)
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take()?))
    }

    fn skip(&mut self, bytes: u64) -> io::Result<()> {
        let distance = i64::try_from(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "damaged model header"))?;
        self.inner.seek_relative(distance)?;
        self.position += bytes;
        Ok(())
    }

    fn string(&mut self) -> io::Result<String> {
        let length = self.u64()?;
        // Keys are short; anything else means the file is not what it claims.
        if length > 1 << 16 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "damaged model header"));
        }
        let mut bytes = vec![0u8; length as usize];
        self.inner.read_exact(&mut bytes)?;
        self.position += length;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn skip_value(&mut self, kind: u32) -> io::Result<()> {
        match kind {
            TYPE_STRING => {
                let length = self.u64()?;
                self.skip(length)
            }
            TYPE_ARRAY => {
                let inner = self.u32()?;
                let count = self.u64()?;
                if inner == TYPE_STRING || inner == TYPE_ARRAY {
                    (0..count).try_for_each(|_| self.skip_value(inner))
                } else {
                    self.skip(scalar_size(inner)?.saturating_mul(count))
                }
            }
            scalar => self.skip(scalar_size(scalar)?),
        }
    }
}

fn scalar_size(kind: u32) -> io::Result<u64> {
    match kind {
        0 | 1 | 7 => Ok(1),
        2 | 3 => Ok(2),
        4..=6 => Ok(4),
        10..=12 => Ok(8),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "damaged model header")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn string(text: &str) -> Vec<u8> {
        let mut bytes = (text.len() as u64).to_le_bytes().to_vec();
        bytes.extend(text.as_bytes());
        bytes
    }

    /// A header with values of several kinds around the two that matter.
    fn model(name: &str, with_window: bool) -> PathBuf {
        let mut entries: Vec<Vec<u8>> = vec![
            [
                string("general.architecture"),
                8u32.to_le_bytes().to_vec(),
                string("whisper"),
            ]
            .concat(),
            [
                string("tokens"),
                9u32.to_le_bytes().to_vec(),
                8u32.to_le_bytes().to_vec(),
                2u64.to_le_bytes().to_vec(),
                string("a"),
                string("bcd"),
            ]
            .concat(),
            [string("flag"), 7u32.to_le_bytes().to_vec(), vec![1]].concat(),
        ];
        if with_window {
            for (key, value) in [(SAMPLES_KEY, 480_000u32), (FRAMES_KEY, 3_000)] {
                entries.push(
                    [
                        string(key),
                        4u32.to_le_bytes().to_vec(),
                        value.to_le_bytes().to_vec(),
                    ]
                    .concat(),
                );
            }
        }
        let mut bytes = b"GGUF".to_vec();
        bytes.extend(3u32.to_le_bytes());
        bytes.extend(0u64.to_le_bytes());
        bytes.extend((entries.len() as u64).to_le_bytes());
        bytes.extend(entries.concat());
        bytes.extend([7u8; 64]);
        let path = std::env::temp_dir().join(format!("bolo-gguf-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_window_changes_and_can_be_restored_exactly() {
        let path = model("window", true);
        let original = std::fs::read(&path).unwrap();
        assert_eq!(window_seconds(&path).unwrap(), Some(30));
        assert_eq!(set_window(&path, 15).unwrap(), Some(15));
        assert_eq!(window_seconds(&path).unwrap(), Some(15));

        let changed = std::fs::read(&path).unwrap();
        let differing = original.iter().zip(&changed).filter(|(a, b)| a != b).count();
        assert!(changed.len() == original.len() && (1..=8).contains(&differing));

        let mut restored = changed;
        for (offset, bytes) in original_bytes(&path).unwrap() {
            restored[offset as usize..offset as usize + 4].copy_from_slice(&bytes);
        }
        assert_eq!(restored, original);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn models_without_a_window_are_left_alone() {
        let path = model("none", false);
        let before = std::fs::read(&path).unwrap();
        assert_eq!(set_window(&path, 15).unwrap(), None);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::write(&path, b"ggml\0\0\0\0not a gguf file").unwrap();
        assert_eq!(set_window(&path, 15).unwrap(), None);
        std::fs::remove_file(path).unwrap();
    }
}
