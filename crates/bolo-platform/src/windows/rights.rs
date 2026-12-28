//! Programs that run as administrator.
//!
//! Windows keeps them apart from normal ones. While such a program is in front,
//! Bolo hears no key and may not type, unless it runs as administrator too.

use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, MessageBoxW, MB_ICONINFORMATION, MB_SETFOREGROUND, SW_SHOWNORMAL,
};

use super::{ask_the_shell, jobs, package};
use crate::{PlatformError, Result};

/// Followed by the process that the new one takes over from.
const REPLACE: &str = "--replace";
/// How long that process may take to finish. It may have a meeting to save.
const HANDOVER_MS: u32 = 20_000;

pub fn is_administrator() -> bool {
    // SAFETY: the pseudo handle of this process needs no closing.
    unsafe { is_elevated(GetCurrentProcess()) }.unwrap_or(false)
}

/// Executable name, and whether the process runs as administrator.
pub fn describe_process(process_id: u32) -> (String, bool) {
    // SAFETY: the buffer outlives the call, and the handle is closed again.
    unsafe {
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

/// Start this program again as administrator. Windows asks the user, and this
/// waits for the answer. The new process then waits for this one to end.
pub fn start_as_administrator() -> Result<()> {
    let failed = |message: String| PlatformError::Other(message);
    let program = this_program()?;
    let program = HSTRING::from(program.as_path());
    let arguments = HSTRING::from(format!("{REPLACE} {}", std::process::id()));
    // SAFETY: the strings outlive the call. The result is a number, not a handle.
    let answer = ask_the_shell(move || unsafe {
        ShellExecuteW(None, w!("runas"), &program, &arguments, None, SW_SHOWNORMAL).0 as usize
    })
    .join()
    .unwrap_or_default();
    // Everything up to 32 is an error; most often the user said no.
    if answer > 32 {
        Ok(())
    } else {
        Err(failed("Bolo still runs without administrator rights.".into()))
    }
}

/// Start the program at this path again, which may be a newer version by now.
/// This process must then quit; the new one waits for that.
pub fn start_successor(arguments: &[&str]) -> Result<()> {
    let process_id = std::process::id().to_string();
    let arguments: Vec<String> = [REPLACE, &process_id]
        .iter()
        .chain(arguments)
        .map(|argument| (*argument).to_owned())
        .collect();
    jobs::start_outside(&this_program()?, &arguments)
        .map_err(|error| PlatformError::Other(format!("Bolo could not start again: {error}")))
}

/// Windows only starts the program of a package through the name it has given it.
fn this_program() -> Result<PathBuf> {
    match package::entrance() {
        Some(entrance) => Ok(entrance),
        None => std::env::current_exe().map_err(|error| PlatformError::Other(error.to_string())),
    }
}

fn predecessor(mut arguments: impl Iterator<Item = String>) -> Option<u32> {
    arguments.find(|argument| argument == REPLACE)?;
    arguments.next()?.parse().ok()
}

/// After such a restart, let the old process save its work and let go of the
/// shortcuts, the microphone and the models.
pub fn wait_for_predecessor() {
    let Some(process_id) = predecessor(std::env::args()) else {
        return;
    };
    // SAFETY: the handle is closed again. If it cannot be opened, the process is gone.
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) {
            WaitForSingleObject(process, HANDOVER_MS);
            let _ = CloseHandle(process);
        }
    }
}

/// Whether a window of this class belongs to a program that runs as administrator
/// while this one does not. The usual check for a second start misses that one,
/// because its lock cannot be opened from here.
pub fn has_privileged_twin(window_class: &str) -> bool {
    let mut process_id = 0u32;
    // SAFETY: plain queries.
    unsafe {
        let Ok(window) = FindWindowW(&HSTRING::from(window_class), None) else {
            return false;
        };
        GetWindowThreadProcessId(window, Some(&mut process_id));
    }
    !is_administrator() && describe_process(process_id).1
}

/// A plain message, for when Bolo has no window of its own.
pub fn show_message(text: &str) {
    // SAFETY: the strings outlive the call, which returns when the user closes it.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Bolo"),
            MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_can_be_described() {
        let (name, elevated) = describe_process(std::process::id());
        assert!(name.starts_with("bolo_platform"), "{name}");
        assert_eq!(elevated, is_administrator());
        assert_eq!(describe_process(0), (String::new(), false));
    }

    #[test]
    fn the_process_to_replace_is_read_from_the_arguments() {
        let find = |arguments: &[&str]| predecessor(arguments.iter().map(|part| (*part).to_owned()));
        assert_eq!(find(&["bolo.exe", "--replace", "4711"]), Some(4711));
        assert_eq!(find(&["bolo.exe", "--hidden"]), None);
        assert_eq!(find(&["bolo.exe", "--replace"]), None);
        assert_eq!(find(&["bolo.exe", "--replace", "x"]), None);
    }
}
