//! Checks installed models against their published checksums.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use bolo_engine::gguf;
use sha2::{Digest, Sha256};

/// Whether `path` has the published content. The speech window that Bolo sets
/// in a model's header is put back to its original value for the comparison.
pub fn matches(path: &Path, sha256: &str) -> io::Result<bool> {
    let original = gguf::original_bytes(path)?;
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut position = 0u64;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        for (offset, bytes) in &original {
            for (index, byte) in bytes.iter().enumerate() {
                let at = offset + index as u64;
                if (position..position + count as u64).contains(&at) {
                    buffer[(at - position) as usize] = *byte;
                }
            }
        }
        hasher.update(&buffer[..count]);
        position += count as u64;
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(actual == sha256)
}
