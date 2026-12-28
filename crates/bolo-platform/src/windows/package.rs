//! Bolo installed as a Windows package (MSIX).
//!
//! Such a program has an identity. Windows keeps its files where nobody can
//! change them, gives it a folder for its data that disappears together with
//! it, and hides its registry entries from everything else. So a few things have
//! to be done in the way made for packages.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::Duration;

use bolo_core::update::INSTALLER;
use windows::core::{h, HSTRING, PWSTR};
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::Foundation::Uri;
use windows::Management::Deployment::{DeploymentOptions, PackageManager};
use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows_collections::IIterable;

use super::jobs;
use crate::{PermissionState, PlatformError, Result};

/// The same as in packaging/AppxManifest.xml.
const STARTUP_TASK: &HSTRING = h!("BoloStartup");
/// Followed by the new package and, if it should be started, its entrance and
/// arguments.
const INSTALL: &str = "--install-package";

/// The name Windows knows the package by, such as `therajpoots.Bolo_ab12cd34ef56g`.
fn family() -> Option<&'static str> {
    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let mut name = [0u16; 128];
            let mut length = name.len() as u32;
            // SAFETY: the buffer holds `length` characters and outlives the call.
            let result = unsafe { GetCurrentPackageFamilyName(&mut length, Some(PWSTR(name.as_mut_ptr()))) };
            (result == ERROR_SUCCESS)
                .then(|| String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]))
        })
        .as_deref()
}

pub fn is_package() -> bool {
    family().is_some()
}

fn local_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Where Windows wants the data of this package.
pub fn data_folder() -> Option<PathBuf> {
    Some(
        local_folder()?
            .join("Packages")
            .join(family()?)
            .join("LocalState"),
    )
}

/// The path that starts this package. The program itself cannot be started
/// directly.
pub fn entrance() -> Option<PathBuf> {
    Some(
        local_folder()?
            .join(r"Microsoft\WindowsApps")
            .join(family()?)
            .join("bolo.exe"),
    )
}

/// Whether Windows started Bolo at sign-in, when nobody asked for its window.
pub fn started_with_system() -> bool {
    is_package()
        && AppInstance::GetActivatedEventArgs()
            .and_then(|activation| activation.Kind())
            .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

/// Replace this package by the one in `file`. With `start`, the new version is
/// then started with these arguments.
///
/// Windows ends every process of the package to do so, and starts none again,
/// whatever its documentation says. So a copy of this program that does not belong
/// to the package does the work. This only returns when it failed.
pub fn install(file: &Path, start: Option<&[&str]>) -> Result<()> {
    let failed =
        |reason: String| PlatformError::Other(format!("The new version was not installed: {reason}"));
    let run = || -> io::Result<Output> {
        let installer = file.with_file_name(INSTALLER);
        fs::copy(std::env::current_exe()?, &installer)?;
        let mut arguments: Vec<OsString> = vec![INSTALL.into(), file.into()];
        if let (Some(start), Some(entrance)) = (start, entrance()) {
            arguments.push(entrance.into());
            arguments.extend(start.iter().map(OsString::from));
        }
        jobs::run_outside(&installer, &arguments)
    };
    let output = run().map_err(|error| failed(error.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(failed(if reason.is_empty() {
        output.status.to_string()
    } else {
        reason
    }))
}

/// Call first in `main`. Does the work of [`install`] when this process was
/// started for that, and returns how it ended.
pub fn run_as_installer() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != INSTALL {
        return None;
    }
    let file = PathBuf::from(arguments.next()?);
    let result = deploy(&file).and_then(|()| match arguments.next() {
        Some(entrance) => start_new(Path::new(&entrance), &arguments.collect::<Vec<_>>()),
        None => Ok(()),
    });
    Some(match result {
        Ok(()) => 0,
        Err(reason) => {
            // Nobody may be there any more to read it.
            let _ = writeln!(io::stderr(), "{reason}");
            1
        }
    })
}

fn deploy(file: &Path) -> std::result::Result<(), String> {
    let deploy = || {
        PackageManager::new()?
            .AddPackageAsync(
                &Uri::CreateUri(&HSTRING::from(file_address(file)))?,
                None::<&IIterable<Uri>>,
                DeploymentOptions::ForceTargetApplicationShutdown,
            )?
            .join()
    };
    let result = deploy().map_err(|error| error.message())?;
    let text = result.ErrorText().unwrap_or_default().to_string_lossy();
    match result.ExtendedErrorCode() {
        Ok(code) if code.is_err() && text.trim().is_empty() => Err(code.message()),
        Ok(code) if code.is_err() => Err(text.trim().to_owned()),
        _ => Ok(()),
    }
}

/// The entrance is made anew with every version and can take a moment.
fn start_new(entrance: &Path, arguments: &[OsString]) -> std::result::Result<(), String> {
    let mut attempts = 0;
    loop {
        match Command::new(entrance).args(arguments).spawn() {
            Ok(_) => return Ok(()),
            Err(error) if attempts >= 40 => return Err(error.to_string()),
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
        attempts += 1;
    }
}

fn file_address(file: &Path) -> String {
    let mut address = String::from("file:///");
    for byte in file.to_string_lossy().bytes() {
        match byte {
            b'\\' => address.push('/'),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' | b'/' => {
                address.push(byte as char);
            }
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address
}

/// Start with Windows, or no longer.
pub fn set_start_with_system(enabled: bool) -> Result<()> {
    let change = || -> windows::core::Result<bool> {
        let task = StartupTask::GetAsync(STARTUP_TASK)?.join()?;
        if !enabled {
            task.Disable()?;
            return Ok(true);
        }
        let state = task.RequestEnableAsync()?.join()?;
        Ok([StartupTaskState::Enabled, StartupTaskState::EnabledByPolicy].contains(&state))
    };
    match change() {
        Ok(true) => Ok(()),
        Ok(false) => Err(PlatformError::Other(
            "Bolo was switched off under Settings → Apps → Startup, and only you can switch it on there again."
                .into(),
        )),
        Err(error) => Err(PlatformError::Other(error.message())),
    }
}

/// Windows has a switch for each package that declares the microphone.
pub fn microphone_access() -> PermissionState {
    let status = AppCapability::Create(h!("microphone")).and_then(|microphone| microphone.CheckAccess());
    match status {
        Ok(AppCapabilityAccessStatus::Allowed) => PermissionState::Granted,
        // Windows asks when the microphone is used for the first time.
        Ok(AppCapabilityAccessStatus::UserPromptRequired) | Err(_) => PermissionState::Unknown,
        Ok(_) => PermissionState::Denied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_do_not_run_in_a_package() {
        assert!(!is_package());
        assert_eq!(data_folder(), None);
        assert_eq!(entrance(), None);
    }

    #[test]
    fn a_path_becomes_an_address() {
        assert_eq!(
            file_address(Path::new(r"C:\Users\Ayesha Khan\updates\bolo-0.2.0#1.msix")),
            "file:///C:/Users/Ayesha%20Khan/updates/bolo-0.2.0%231.msix"
        );
    }
}
