//! Windows 10 and 11.

mod clipboard;
mod hotkeys;
mod input;
mod jobs;
mod microphone;
mod network;
pub mod overlay;
mod selection;
mod wallpaper;

use std::ffi::c_void;
use std::path::Path;

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, RECT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, SW_SHOWNORMAL,
};

use bolo_core::config::InsertMethod;

use crate::{
    AppInfo, Connection, Desktop, InsertOptions, Permission, PermissionState, PlatformError, Result,
};

pub use hotkeys::Hotkeys;

#[derive(Debug, Default)]
pub struct WindowsDesktop;

impl Desktop for WindowsDesktop {
    fn foreground_app(&self) -> Option<AppInfo> {
        // SAFETY: plain queries; every handle opened here is closed again.
        unsafe {
            let window = GetForegroundWindow();
            if window.is_invalid() {
                return None;
            }
            let mut process_id = 0u32;
            GetWindowThreadProcessId(window, Some(&mut process_id));
            let mut title = [0u16; 512];
            let length = GetWindowTextW(window, &mut title).max(0) as usize;
            let mut bounds = RECT::default();
            let _ = GetWindowRect(window, &mut bounds);
            let title = String::from_utf16_lossy(&title[..length]);
            let (executable, elevated) = describe_process(process_id);
            Some(AppInfo {
                executable,
                elevated: elevated && !is_elevated(GetCurrentProcess()).unwrap_or(false),
                is_bolo: process_id == std::process::id() && title == "Bolo",
                title,
                bounds: (
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                ),
            })
        }
    }

    fn insert(&self, text: &str, options: &InsertOptions) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if options.method == InsertMethod::CopyOnly {
            return self.copy(text);
        }
        // Windows silently drops input sent to a program with higher rights.
        if let Some(app) = self.foreground_app().filter(|app| app.elevated) {
            self.copy(text)?;
            return Err(PlatformError::ElevatedTarget { app: app.executable });
        }
        input::release_modifiers();
        match options.method {
            InsertMethod::Type => input::type_text(text),
            _ => clipboard::paste(text, options),
        }
    }

    fn selected_text(&self) -> Result<Option<String>> {
        selection::selected_text(self.foreground_app().as_ref())
    }

    fn clipboard_text(&self) -> Option<String> {
        clipboard::text()
    }

    fn copy(&self, text: &str) -> Result<()> {
        clipboard::set_text(text, false)
    }

    fn permissions(&self) -> Vec<Permission> {
        let microphone = microphone_access();
        let level = microphone::default_level();
        let silenced = level.is_some_and(|level| level.muted || level.volume < 0.02);
        vec![
            Permission {
                id: "microphone",
                name: "Microphone access",
                state: microphone,
                explanation: if microphone == PermissionState::Denied {
                    "Windows is blocking the microphone. Open Settings, then turn on \"Microphone \
                     access\" and \"Let desktop apps access your microphone\"."
                        .into()
                } else {
                    "Desktop apps may use the microphone.".into()
                },
                has_settings: true,
            },
            Permission {
                id: "microphone-level",
                name: "Microphone level",
                state: match level {
                    None => PermissionState::Unknown,
                    Some(_) if silenced => PermissionState::Denied,
                    Some(_) => PermissionState::Granted,
                },
                explanation: match level {
                    None => "No microphone is connected.".into(),
                    Some(level) if level.muted => "The microphone is muted in Windows. Press the \
                                                   mute key on your keyboard, or unmute it in \
                                                   Settings → System → Sound."
                        .into(),
                    Some(level) if silenced => format!(
                        "The input volume is {:.0}%. Raise it in Settings → System → Sound.",
                        level.volume * 100.0
                    ),
                    Some(level) => format!("Not muted, input volume {:.0}%.", level.volume * 100.0),
                },
                has_settings: true,
            },
            Permission {
                id: "insert",
                name: "Typing into other apps",
                state: PermissionState::Granted,
                explanation: "Windows needs no permission for this. Apps running as administrator \
                              are the exception: for those the text stays on the clipboard."
                    .into(),
                has_settings: false,
            },
        ]
    }

    fn open_permission_settings(&self, id: &str) {
        match id {
            "microphone" => open("ms-settings:privacy-microphone"),
            "microphone-level" => open("ms-settings:sound"),
            _ => {}
        }
    }

    fn adopt(&self, process_id: u32) {
        jobs::adopt(process_id);
    }

    fn close_network(&self, closed: bool) -> bool {
        jobs::close_network(closed)
    }

    fn set_start_with_system(&self, enabled: bool) -> Result<()> {
        const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
        const NAME: PCWSTR = w!("Bolo");
        let failed = |message: String| PlatformError::Other(message);
        // SAFETY: the buffers outlive the calls.
        unsafe {
            if !enabled {
                // Deleting a value that is not there is fine.
                let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
                return Ok(());
            }
            let program = std::env::current_exe().map_err(|error| failed(error.to_string()))?;
            let command: Vec<u16> = format!("\"{}\" --hidden\0", program.display())
                .encode_utf16()
                .collect();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(command.as_ptr().cast::<c_void>()),
                (command.len() * 2) as u32,
            )
            .ok()
            .map_err(|error| failed(error.message()))
        }
    }

    fn reveal(&self, path: &Path) {
        let path = HSTRING::from(path);
        ask_the_shell(move || {
            // SAFETY: the item list is freed after its last use.
            unsafe {
                let item = ILCreateFromPathW(&path);
                if !item.is_null() {
                    let _ = SHOpenFolderAndSelectItems(item, None, 0);
                    ILFree(Some(item));
                }
            }
        });
    }

    fn connections(&self) -> Option<Vec<Connection>> {
        Some(network::connections())
    }

    fn wallpaper(&self, width: u32, height: u32) -> Option<Vec<[u8; 3]>> {
        wallpaper::pixels(width, height)
    }
}

fn open(target: &str) {
    let target = HSTRING::from(target);
    // SAFETY: the strings outlive the call.
    ask_the_shell(move || unsafe {
        ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL);
    });
}

/// Have the desktop open something. Starting `explorer.exe` instead would make it
/// one of Bolo's helpers: without network, and closed together with Bolo.
fn ask_the_shell(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        // SAFETY: COM is initialised for this thread, which ends right after.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        work();
    });
}

/// Executable name, and whether the process runs with higher rights.
unsafe fn describe_process(process_id: u32) -> (String, bool) {
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) else {
        return (String::new(), false);
    };
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let path = QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        PWSTR(buffer.as_mut_ptr()),
        &mut length,
    )
    .map(|()| String::from_utf16_lossy(&buffer[..length as usize]))
    .unwrap_or_default();
    // Being refused the token is itself the sign of a more privileged process.
    let elevated = is_elevated(process).unwrap_or(true);
    let _ = CloseHandle(process);
    let name = path.rsplit('\\').next().unwrap_or_default().to_owned();
    (name, elevated)
}

unsafe fn is_elevated(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0u32;
    let result = GetTokenInformation(
        token,
        TokenElevation,
        Some((&raw mut elevation).cast::<c_void>()),
        std::mem::size_of::<TOKEN_ELEVATION>() as u32,
        &mut size,
    );
    let _ = CloseHandle(token);
    result.ok()?;
    Some(elevation.TokenIsElevated != 0)
}

fn registry_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let mut buffer = [0u16; 64];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    // SAFETY: `buffer` is large enough for `size` bytes and outlives the call.
    unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    let length = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// Windows has three switches: the device, this user, and desktop apps.
fn microphone_access() -> PermissionState {
    const STORE: &str =
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    let switches = [
        registry_text(HKEY_LOCAL_MACHINE, STORE, "Value"),
        registry_text(HKEY_CURRENT_USER, STORE, "Value"),
        registry_text(HKEY_CURRENT_USER, &format!(r"{STORE}\NonPackaged"), "Value"),
    ];
    if switches
        .iter()
        .flatten()
        .any(|value| value.eq_ignore_ascii_case("deny"))
    {
        PermissionState::Denied
    } else if switches.iter().any(Option::is_some) {
        PermissionState::Granted
    } else {
        PermissionState::Unknown
    }
}
