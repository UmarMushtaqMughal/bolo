//! Bolo installed as a Windows package (MSIX).
//!
//! Such a program has an identity. Windows keeps its files where nobody can
//! change them, gives it a folder for its data that disappears together with
//! it, and hides its registry entries from everything else. So a few things have
//! to be done in the way made for packages.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::core::{h, HSTRING, PWSTR};
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::Foundation::Uri;
use windows::Management::Deployment::{DeploymentOptions, PackageManager};
use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::Recovery::{
    RegisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT,
};
use windows_collections::IIterable;

use crate::{PermissionState, PlatformError, Result};

/// The same as in packaging/AppxManifest.xml.
const STARTUP_TASK: &HSTRING = h!("BoloStartup");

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

/// Replace this package by the one in `file`. Windows ends every process of Bolo
/// to do so, so this usually returns only when it failed. With `restart`, the
/// new version is then started with these arguments.
pub fn install(file: &Path, restart: Option<&str>) -> Result<()> {
    let failed =
        |reason: String| PlatformError::Other(format!("Windows did not install the new version: {reason}"));
    let deploy = || {
        if let Some(arguments) = restart {
            // SAFETY: the string outlives the call, which copies it.
            unsafe {
                RegisterApplicationRestart(
                    &HSTRING::from(arguments),
                    RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT,
                )?;
            }
        }
        PackageManager::new()?
            .AddPackageAsync(
                &Uri::CreateUri(&HSTRING::from(file_address(file)))?,
                None::<&IIterable<Uri>>,
                DeploymentOptions::ForceTargetApplicationShutdown,
            )?
            .join()
    };
    let result = deploy().map_err(|error| failed(error.message()))?;
    let text = result.ErrorText().unwrap_or_default().to_string_lossy();
    match result.ExtendedErrorCode() {
        Ok(code) if code.is_err() && text.trim().is_empty() => Err(failed(code.message())),
        Ok(code) if code.is_err() => Err(failed(text.trim().to_owned())),
        _ => Ok(()),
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
