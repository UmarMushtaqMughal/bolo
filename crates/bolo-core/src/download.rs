//! Downloads models and engines when the user asks for them, and new versions
//! of Bolo. Only the hosts listed in [`crate::net`] can be reached.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component as PathPart, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::catalog::{Archive, EngineSpec, ModelSpec};
use crate::hardware::free_space;
use crate::net::{self, Reach};
use crate::paths::Paths;

/// Left free on the disk after a download.
const DISK_MARGIN: u64 = 300 << 20;
const ATTEMPTS: u32 = 6;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("cancelled")]
    Cancelled,
    #[error("Not enough disk space: {needed_mb} MB needed, {free_mb} MB free on that drive.")]
    DiskFull { needed_mb: u64, free_mb: u64 },
    #[error(
        "The download failed: {0}. Check the connection and try again; it will continue where it stopped."
    )]
    Network(String),
    #[error("{0} did not match its published checksum and was deleted. Please download it again.")]
    Corrupt(String),
    #[error("{0}")]
    Blocked(String),
    #[error("Could not write {path}: {message}")]
    Disk { path: String, message: String },
    #[error("No build of this engine exists for this computer yet.")]
    UnsupportedPlatform,
}

type Result<T> = std::result::Result<T, DownloadError>;

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
}

/// Download a model unless it is already there. Returns its path.
pub fn model(
    spec: &ModelSpec,
    paths: &Paths,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    let target = spec.path(paths);
    if !spec.is_installed(paths) {
        fetch(&spec.url(), &target, spec.bytes, spec.sha256, cancel, progress)?;
    }
    Ok(target)
}

/// Download and unpack an engine unless it is already there. Returns the
/// library or program to use.
pub fn engine(
    spec: &EngineSpec,
    paths: &Paths,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    if let Some(installed) = spec.installed(paths) {
        return Ok(installed);
    }
    let name = spec.url.rsplit('/').next().unwrap_or("engine");
    let archive = paths.engines().join(name);
    fetch(spec.url, &archive, spec.bytes, spec.sha256, cancel, progress)?;

    // Unpack beside the target, then rename: a half-unpacked engine is never used.
    let folder = spec.folder(paths);
    let staging = folder.with_extension("unpacking");
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&folder);
    unpack(spec, &archive, &staging).map_err(|error| disk_error(&staging, error))?;
    fs::rename(&staging, &folder).map_err(|error| disk_error(&folder, error))?;
    let _ = fs::remove_file(&archive);
    for old in spec.other_versions(paths) {
        let _ = fs::remove_dir_all(old);
    }
    spec.installed(paths)
        .ok_or_else(|| DownloadError::Corrupt(name.to_owned()))
}

pub(crate) fn fetch(
    url: &str,
    target: &Path,
    bytes: u64,
    sha256: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder).map_err(|error| disk_error(folder, error))?;
    }
    let partial = partial_path(target);
    let present = fs::metadata(&partial).map_or(0, |file| file.len());
    let needed = bytes.saturating_sub(present) + DISK_MARGIN;
    let free = free_space(target);
    if free > 0 && free < needed {
        return Err(DownloadError::DiskFull {
            needed_mb: needed >> 20,
            free_mb: free >> 20,
        });
    }

    let mut failure = String::new();
    let mut complete = false;
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(u64::from(attempt) * 2));
        }
        match transfer(url, &partial, bytes, cancel, &mut progress) {
            Ok(()) => {
                complete = true;
                break;
            }
            Err(DownloadError::Network(message)) => failure = message,
            Err(other) => return Err(other),
        }
    }
    if !complete {
        return Err(DownloadError::Network(failure));
    }

    let label = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let actual = hash_file(&partial).map_err(|error| disk_error(&partial, error))?;
    if actual != sha256 {
        let _ = fs::remove_file(&partial);
        return Err(DownloadError::Corrupt(label));
    }
    fs::rename(&partial, target).map_err(|error| disk_error(target, error))
}

/// One attempt, continuing after whatever is already on disk.
fn transfer(
    url: &str,
    partial: &Path,
    total: u64,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(Progress),
) -> Result<()> {
    let mut received = fs::metadata(partial).map_or(0, |file| file.len());
    if received > total {
        let _ = fs::remove_file(partial);
        received = 0;
    }
    progress(Progress { received, total });
    if received == total {
        return Ok(());
    }

    let mut request = net::client(Reach::Downloads, None).get(url);
    if received > 0 {
        request = request.header("Range", format!("bytes={received}-"));
    }
    let response = request
        .call()
        .map_err(|error| match net::blocked_reason(&error) {
            Some(blocked) => DownloadError::Blocked(blocked.to_string()),
            None => DownloadError::Network(error.to_string()),
        })?;
    let mut file = match response.status().as_u16() {
        206 => OpenOptions::new().append(true).open(partial),
        // The server ignored the range and sends the whole file again.
        200 => {
            received = 0;
            File::create(partial)
        }
        416 => {
            let _ = fs::remove_file(partial);
            return Err(DownloadError::Network("the partial file was out of date".into()));
        }
        status => return Err(DownloadError::Network(format!("the server answered {status}"))),
    }
    .map_err(|error| disk_error(partial, error))?;

    let mut body = response.into_body().into_reader();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        let count = body
            .read(&mut buffer)
            .map_err(|error| DownloadError::Network(error.to_string()))?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count])
            .map_err(|error| disk_error(partial, error))?;
        received += count as u64;
        progress(Progress { received, total });
    }
    file.flush().map_err(|error| disk_error(partial, error))?;
    if received < total {
        return Err(DownloadError::Network("the connection was cut off".into()));
    }
    Ok(())
}

fn unpack(spec: &EngineSpec, archive: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    let file = File::open(archive)?;
    match spec.archive {
        Archive::TarGz => {
            let mut entries = tar::Archive::new(flate2::read::GzDecoder::new(file));
            for entry in entries.entries()? {
                let mut entry = entry?;
                let path = entry.path()?.into_owned();
                let kind = entry.header().entry_type();
                if let Some(output) = flattened(&path, target).filter(|_| spec.wants(&path)) {
                    if kind.is_file() {
                        entry.unpack(output)?;
                    } else if kind.is_symlink() {
                        // `libggml.so -> libggml.so.0`; all files share one folder.
                        relink(&entry, &output)?;
                    }
                }
            }
        }
        Archive::Zip => {
            let mut entries = zip::ZipArchive::new(file).map_err(io::Error::other)?;
            for index in 0..entries.len() {
                let mut entry = entries.by_index(index).map_err(io::Error::other)?;
                let Some(path) = entry.enclosed_name() else {
                    continue;
                };
                if !entry.is_file() || !spec.wants(&path) {
                    continue;
                }
                if let Some(output) = flattened(&path, target) {
                    io::copy(&mut entry, &mut File::create(output)?)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn relink<R: Read>(entry: &tar::Entry<'_, R>, output: &Path) -> io::Result<()> {
    if let Some(name) = entry
        .link_name()?
        .and_then(|link| link.file_name().map(|name| name.to_owned()))
    {
        let _ = fs::remove_file(output);
        std::os::unix::fs::symlink(name, output)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn relink<R: Read>(_entry: &tar::Entry<'_, R>, _output: &Path) -> io::Result<()> {
    Ok(())
}

/// Archives wrap everything in one folder; keep only the file name, except for
/// licences, which stay in their subfolder. Paths that try to escape are dropped.
fn flattened(path: &Path, target: &Path) -> Option<PathBuf> {
    if path
        .components()
        .any(|part| !matches!(part, PathPart::Normal(_) | PathPart::CurDir))
    {
        return None;
    }
    let name = path.file_name()?;
    let in_licenses = path.components().any(|part| part.as_os_str() == "licenses");
    if in_licenses {
        let folder = target.join("licenses");
        fs::create_dir_all(&folder).ok()?;
        let owner = path.parent()?.file_name()?.to_string_lossy().into_owned();
        return Some(folder.join(format!("{owner}-{}", name.to_string_lossy())));
    }
    Some(target.join(name))
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn partial_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

fn disk_error(path: &Path, error: io::Error) -> DownloadError {
    DownloadError::Disk {
        path: path.display().to_string(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("bolo-download-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn only_known_hosts_are_contacted() {
        let folder = folder("hosts");
        let error = fetch(
            "https://example.com/model.gguf",
            &folder.join("model.gguf"),
            10,
            "",
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap_err();
        assert!(matches!(error, DownloadError::Blocked(_)), "{error}");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_wrong_checksum_deletes_the_file() {
        let folder = folder("checksum");
        let target = folder.join("model.gguf");
        // Everything is "already received", so no connection is made.
        fs::write(partial_path(&target), b"tampered!!").unwrap();
        let cancel = AtomicBool::new(false);
        let error = fetch("https://huggingface.co/x", &target, 10, "00", &cancel, |_| {}).unwrap_err();
        assert!(matches!(error, DownloadError::Corrupt(_)), "{error}");
        assert!(!target.exists() && !partial_path(&target).exists());

        fs::write(partial_path(&target), b"hello").unwrap();
        let expected = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        fetch("https://huggingface.co/x", &target, 5, expected, &cancel, |_| {}).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"hello");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn archive_paths_cannot_escape() {
        let target = Path::new("/engines/x");
        assert_eq!(
            flattened(Path::new("a/b/lib.dll"), target),
            Some(target.join("lib.dll"))
        );
        assert_eq!(flattened(Path::new("../evil.dll"), target), None);
        assert_eq!(flattened(Path::new("/etc/passwd"), target), None);
    }
}
