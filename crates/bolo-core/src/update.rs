//! New versions of Bolo, from its releases on GitHub.
//!
//! Looking for one sends GitHub nothing but the request itself. A package is
//! checked against the SHA-256 that is published with it, and replaces the
//! running program only after the user has agreed.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::download::{self, DownloadError, Progress};
use crate::net::{self, Reach};
use crate::paths::Paths;

/// The newest release is described in a file of its own. GitHub answers its API
/// only 60 times an hour for each internet address, and many providers let all
/// their customers share a few.
const DESCRIPTION: &str = "https://github.com/UmarMushtaqMughal/bolo/releases/latest/download/latest.json";
/// The same from the API, if something is wrong with that file.
const API: &str = "https://api.github.com/repos/UmarMushtaqMughal/bolo/releases/latest";
/// Where the packages of all releases are.
const PACKAGES: &str = "https://github.com/UmarMushtaqMughal/bolo/releases/download/";
/// Ends the name of a file that made room for a newer one.
const OLD: &str = "old";
/// A copy of the program that replaces the package it came from.
pub const INSTALLER: &str = "bolo-installer.exe";
/// Everything a release may put next to the program.
const PROGRAM_FILES: &[&str] = &[
    "bolo.exe",
    "bolo-cli.exe",
    "WebView2Loader.dll",
    "LICENSE",
    "LICENCES.md",
];

/// How this copy of Bolo was installed, and so what can replace it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Packaging {
    /// Files in a folder, from the zip archive.
    Files,
    /// A Windows package. Windows itself replaces it.
    Msix,
}

impl Packaging {
    fn asset(self) -> &'static str {
        match self {
            Self::Files => "bolo-windows-x64.zip",
            Self::Msix => "bolo-windows-x64.msix",
        }
    }
}

/// Whether there are releases for this kind of computer at all.
pub const fn is_supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

/// The version that is running.
pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo checks it")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
    pub version: String,
    /// What is new, as Markdown.
    pub notes: String,
    /// Such as `2026-12-28T01:09:47Z`.
    pub published: String,
    /// Its page on GitHub.
    pub page: String,
    pub bytes: u64,
    #[serde(skip)]
    package: Package,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    name: String,
    url: String,
    sha256: String,
}

/// A release as GitHub's API describes it, and as `latest.json` does.
#[derive(Deserialize)]
struct Published {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    /// `sha256:` and the checksum.
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

impl Published {
    /// This release, if it is newer than `current` and has what is needed.
    fn newer_than(self, current: &Version, packaging: Packaging) -> Option<Release> {
        let version = Version::parse(self.tag_name.trim_start_matches('v')).ok()?;
        if version <= *current {
            return None;
        }
        let asset = self.assets.into_iter().find(|asset| {
            asset.name == packaging.asset() && asset.browser_download_url.starts_with(PACKAGES)
        })?;
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        Some(Release {
            package: Package {
                // The version is part of the name, so an older package that is
                // still there is never mistaken for this one.
                name: asset.name.replacen("bolo-", &format!("bolo-{version}-"), 1),
                url: asset.browser_download_url,
                sha256,
            },
            version: version.to_string(),
            notes: news(&self.body.unwrap_or_default()),
            published: self.published_at.unwrap_or_default(),
            page: self.html_url,
            bytes: asset.size,
        })
    }
}

/// What is new. How to install Bolo comes after a line on the page of a release,
/// and is no news to somebody who has it.
fn news(body: &str) -> String {
    let body = body.replace("\r\n", "\n");
    let news = body.split("\n---\n").next().unwrap_or_default();
    news.trim().to_owned()
}

/// Ask GitHub for the newest release. `None` when this is it.
pub fn look(packaging: Packaging) -> Result<Option<Release>, DownloadError> {
    let newest = match ask(DESCRIPTION) {
        Ok(Some(newest)) => Some(newest),
        _ => ask(API)?,
    };
    Ok(newest.and_then(|newest| newest.newer_than(&current(), packaging)))
}

/// `None` if there is nothing at this address.
fn ask(address: &str) -> Result<Option<Published>, DownloadError> {
    let failed = |error: ureq::Error| match net::blocked_reason(&error) {
        Some(blocked) => DownloadError::Blocked(blocked.to_string()),
        None => DownloadError::Network(error.to_string()),
    };
    let mut answer = net::client(Reach::Downloads, Some(Duration::from_secs(30)))
        .get(address)
        .call()
        .map_err(failed)?;
    match answer.status().as_u16() {
        200 => answer.body_mut().read_json().map(Some).map_err(failed),
        404 => Ok(None),
        403 | 429 => Err(DownloadError::Network(
            "GitHub has had too many questions from this internet address".into(),
        )),
        status => Err(DownloadError::Network(format!("GitHub answered {status}"))),
    }
}

/// Download the package of `release`, unless it is already there.
pub fn fetch(
    release: &Release,
    paths: &Paths,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<PathBuf, DownloadError> {
    let package = &release.package;
    let file = paths.updates().join(&package.name);
    let is_there = fs::metadata(&file).is_ok_and(|found| found.len() == release.bytes)
        && download::hash_file(&file).is_ok_and(|sha256| sha256 == package.sha256);
    if !is_there {
        download::fetch(
            &package.url,
            &file,
            release.bytes,
            &package.sha256,
            cancel,
            progress,
        )?;
    }
    Ok(file)
}

/// Put the program files from `archive` into `folder`, where Bolo is running.
///
/// Windows does not let a running program be overwritten, but it may be
/// renamed. So the old files step aside first, and come back if anything fails.
pub fn replace_files(archive: &Path, folder: &Path) -> io::Result<()> {
    // What takes time or can run out of space comes first and touches nothing.
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let result = unpack(archive, folder).and_then(|names| {
        names.iter().try_for_each(|name| {
            let target = folder.join(name);
            let aside = target.exists().then(|| free_name(&target));
            if let Some(aside) = &aside {
                fs::rename(&target, aside)?;
            }
            done.push((target.clone(), aside));
            fs::rename(unpacked(&target), &target)
        })
    });
    if result.is_err() {
        for (target, aside) in done.into_iter().rev() {
            if let Some(aside) = aside {
                let _ = fs::rename(aside, target);
            } else {
                let _ = fs::remove_file(target);
            }
        }
        for name in PROGRAM_FILES {
            let _ = fs::remove_file(unpacked(&folder.join(name)));
        }
    }
    result
}

/// Unpack the files of the program beside the ones in use, as `bolo.exe.new`.
/// Returns their real names.
fn unpack(archive: &Path, folder: &Path) -> io::Result<Vec<String>> {
    let mut entries = zip::ZipArchive::new(File::open(archive)?).map_err(io::Error::other)?;
    let mut names = Vec::new();
    for index in 0..entries.len() {
        let mut entry = entries.by_index(index).map_err(io::Error::other)?;
        let name = entry.name().map_err(io::Error::other)?.into_owned();
        if PROGRAM_FILES.contains(&name.as_str()) {
            io::copy(&mut entry, &mut File::create(unpacked(&folder.join(&name)))?)?;
            names.push(name);
        }
    }
    if names.iter().any(|name| name == PROGRAM_FILES[0]) {
        Ok(names)
    } else {
        Err(io::Error::other("the package contains no program"))
    }
}

fn unpacked(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!("{name}.new"))
}

/// `bolo.exe.1.old`. An older one can still be running, so count on.
fn free_name(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|number| target.with_file_name(format!("{name}.{number}.{OLD}")))
        .find(|candidate| !candidate.exists() || fs::remove_file(candidate).is_ok())
        .expect("there is no end of numbers")
}

/// Remove what an update left behind: the old program files, and packages that
/// are not newer than this version.
pub fn tidy_up(folder: &Path, paths: &Paths) {
    let files = |folder: &Path| {
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| (entry.path(), entry.file_name().to_string_lossy().into_owned()))
    };
    for (path, name) in files(folder) {
        if is_set_aside(&name) {
            let _ = fs::remove_file(path);
        }
    }
    for (path, name) in files(&paths.updates()) {
        if name == INSTALLER || package_version(&name).is_some_and(|version| version <= current()) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Only names that [`free_name`] makes.
fn is_set_aside(name: &str) -> bool {
    name.strip_suffix(OLD)
        .and_then(|name| name.strip_suffix('.'))
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(name, number)| {
            PROGRAM_FILES.contains(&name) && !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
        })
}

fn package_version(name: &str) -> Option<Version> {
    let (version, _) = name.strip_prefix("bolo-")?.split_once("-windows-")?;
    Version::parse(version).ok()
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("bolo-update-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// As GitHub writes it, without the parts Bolo ignores.
    fn published(tag: &str) -> Published {
        serde_json::from_value(serde_json::json!({
            "tag_name": tag,
            "name": "Bolo",
            "draft": false,
            "body": "**Faster.**\r\n\r\n- One\r\n- Two\r\n\r\n---\r\nInstall it like this.",
            "published_at": "2026-12-28T01:09:47Z",
            "html_url": "https://github.com/UmarMushtaqMughal/bolo/releases/tag/v9.1.0",
            "assets": [
                {
                    "name": "bolo-windows-x64.zip",
                    "size": 11400826,
                    "digest": "sha256:F6C3CE",
                    "browser_download_url": "https://github.com/UmarMushtaqMughal/bolo/releases/download/v9.1.0/bolo-windows-x64.zip"
                },
                {
                    "name": "bolo-windows-x64.msix",
                    "size": 5,
                    "browser_download_url": "https://github.com/UmarMushtaqMughal/bolo/releases/download/v9.1.0/bolo-windows-x64.msix"
                }
            ]
        }))
        .unwrap()
    }

    fn archive(folder: &Path, files: &[(&str, &str)]) -> PathBuf {
        let path = folder.join("bolo-9.1.0-windows-x64.zip");
        let mut writer = zip::ZipWriter::new(File::create(&path).unwrap());
        for (name, text) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    #[test]
    fn only_newer_releases_count() {
        let version = |text: &str| Version::parse(text).unwrap();
        let release = published("v9.1.0")
            .newer_than(&version("9.0.12"), Packaging::Files)
            .unwrap();
        assert_eq!(release.version, "9.1.0");
        assert_eq!(release.notes, "**Faster.**\n\n- One\n- Two");
        assert_eq!(release.package.name, "bolo-9.1.0-windows-x64.zip");
        assert_eq!(release.package.sha256, "f6c3ce");
        for (tag, running) in [("v9.1.0", "9.1.0"), ("v9.1.0", "9.10.0"), ("nightly", "0.1.0")] {
            assert_eq!(
                published(tag).newer_than(&version(running), Packaging::Files),
                None,
                "{tag} for {running}"
            );
        }
    }

    #[test]
    fn a_package_without_a_checksum_or_from_elsewhere_is_left_alone() {
        assert_eq!(published("v9.1.0").newer_than(&current(), Packaging::Msix), None);
        let mut elsewhere = published("v9.1.0");
        elsewhere.assets[0].browser_download_url = "https://github.com/somebody/else/bolo.zip".into();
        assert_eq!(elsewhere.newer_than(&current(), Packaging::Files), None);
    }

    #[test]
    fn files_are_replaced_and_the_old_ones_removed_later() {
        let folder = folder("replace");
        let program = folder.join("program");
        fs::create_dir_all(program.join("data")).unwrap();
        fs::write(program.join("bolo.exe"), "old").unwrap();
        // Left from the update before, and still running.
        fs::write(program.join("bolo.exe.1.old"), "older").unwrap();
        let package = archive(
            &folder,
            &[
                ("bolo.exe", "new"),
                ("bolo-cli.exe", "new cli"),
                ("../evil.exe", "x"),
            ],
        );
        replace_files(&package, &program).unwrap();
        let read = |name: &str| fs::read_to_string(program.join(name)).unwrap();
        assert_eq!(read("bolo.exe"), "new");
        assert_eq!(read("bolo-cli.exe"), "new cli");
        assert_eq!(read("bolo.exe.1.old"), "old");
        assert!(!folder.join("evil.exe").exists());

        let paths = Paths::at(program.join("data"));
        fs::create_dir_all(paths.updates()).unwrap();
        for name in [
            "bolo-0.0.1-windows-x64.zip",
            "bolo-99.0.0-windows-x64.zip",
            INSTALLER,
        ] {
            fs::write(paths.updates().join(name), "").unwrap();
        }
        fs::write(program.join("mine.1.old"), "keep").unwrap();
        tidy_up(&program, &paths);
        assert!(!program.join("bolo.exe.1.old").exists());
        assert!(program.join("mine.1.old").exists(), "not one of Bolo's files");
        assert!(!paths.updates().join("bolo-0.0.1-windows-x64.zip").exists());
        assert!(!paths.updates().join(INSTALLER).exists());
        assert!(paths.updates().join("bolo-99.0.0-windows-x64.zip").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_package_without_the_program_changes_nothing() {
        let folder = folder("incomplete");
        let program = folder.join("program");
        fs::create_dir_all(&program).unwrap();
        fs::write(program.join("bolo.exe"), "old").unwrap();
        let package = archive(&folder, &[("LICENSE", "text")]);
        assert!(replace_files(&package, &program).is_err());
        assert_eq!(fs::read_to_string(program.join("bolo.exe")).unwrap(), "old");
        assert_eq!(fs::read_dir(&program).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_file_somebody_holds_brings_the_old_program_back() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = folder("rollback");
        let program = folder.join("program");
        fs::create_dir_all(&program).unwrap();
        for name in ["bolo.exe", "bolo-cli.exe"] {
            fs::write(program.join(name), "old").unwrap();
        }
        let package = archive(
            &folder,
            &[("bolo.exe", "new"), ("LICENSE", "text"), ("bolo-cli.exe", "new")],
        );
        // As a virus scanner does.
        let holder = File::options()
            .read(true)
            .share_mode(0)
            .open(program.join("bolo-cli.exe"))
            .unwrap();
        assert!(replace_files(&package, &program).is_err());
        drop(holder);
        for name in ["bolo.exe", "bolo-cli.exe"] {
            assert_eq!(fs::read_to_string(program.join(name)).unwrap(), "old", "{name}");
        }
        assert_eq!(fs::read_dir(&program).unwrap().count(), 2, "and nothing else");
        fs::remove_dir_all(folder).unwrap();
    }
}
