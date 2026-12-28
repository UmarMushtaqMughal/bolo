//! Bolo's entry in the Start menu, which is also how Windows Search finds it.
//!
//! The Windows package gets its entry from Windows. A copy installed from the zip
//! file has a shortcut in the Start menu instead, and keeps it in order whenever
//! it starts: it makes one where there is none, points it here if the copy it
//! started is gone, and gives it Bolo's application ID. Windows lists a shortcut
//! with an ID as an app of its own; one without is merely a link to some file.
//! The taskbar puts the windows of a program with that ID under it as well.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{w, Interface, Result as ComResult, BSTR, GUID, HSTRING};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READWRITE,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PSCoerceToCanonicalValue};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, FOLDERID_UserPinned, IShellLinkW, SHChangeNotify, SHGetKnownFolderPath,
    SetCurrentProcessExplicitAppUserModelID, ShellLink, KF_FLAG_DEFAULT, SHCNE_CREATE, SHCNE_UPDATEITEM,
    SHCNF_FLUSHNOWAIT, SHCNF_PATHW,
};

use super::package;
use crate::{PlatformError, Result, StartMenuEntry};

/// The same as in install.ps1. The Windows package has an ID of its own.
pub const APP_ID: &str = "therajpoots.Bolo";
const LINK: &str = "Bolo.lnk";
const DESCRIPTION: &str = "Speak Roman Urdu or English into any app";
/// Where `install.ps1 -NoShortcut` leaves `NoShortcut`.
const SETTINGS: &str = r"Software\Bolo";

/// Call before the first window opens, so that the taskbar puts Bolo's windows
/// under its entry in the Start menu.
pub fn claim_app_id() {
    if !package::is_package() {
        // SAFETY: the string outlives the call.
        let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID)) };
    }
}

/// Make sure that the Start menu has an entry that starts `program`.
pub fn keep_entry(program: &Path) -> Result<StartMenuEntry> {
    if package::is_package() || is_left_out() || is_built_here(program) {
        return Ok(StartMenuEntry::NotWanted);
    }
    let failed = |error: windows::core::Error| PlatformError::Other(error.message());
    let link = known_folder(&FOLDERID_Programs).map_err(failed)?.join(LINK);
    with_com(|| {
        let entry = keep(&link, program)?;
        mend_pins(program);
        Ok(entry)
    })
    .map_err(failed)
}

fn keep(link: &Path, program: &Path) -> ComResult<StartMenuEntry> {
    let existed = link.exists();
    // SAFETY: COM is open on this thread, and every string outlives its call.
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = shortcut.cast()?;
        // A damaged one is replaced.
        let loaded = existed && file.Load(&HSTRING::from(link), STGM_READWRITE).is_ok();
        let mut starts_this = false;
        if loaded {
            match target(&shortcut) {
                Some(target) if is_same_file(&target, program) => starts_this = true,
                Some(target) if target.exists() => return Ok(StartMenuEntry::OtherCopy(target)),
                _ => {}
            }
        }
        if starts_this && app_id(&shortcut).as_deref() == Some(APP_ID) {
            return Ok(StartMenuEntry::InOrder);
        }
        if !starts_this {
            shortcut.SetPath(&HSTRING::from(program))?;
            if let Some(folder) = program.parent() {
                shortcut.SetWorkingDirectory(&HSTRING::from(folder))?;
            }
            shortcut.SetIconLocation(&HSTRING::from(program), 0)?;
        }
        if !loaded {
            shortcut.SetDescription(&HSTRING::from(DESCRIPTION))?;
        }
        set_app_id(&shortcut)?;
        file.Save(&HSTRING::from(link), true)?;
        let path = HSTRING::from(link);
        let event = if existed { SHCNE_UPDATEITEM } else { SHCNE_CREATE };
        SHChangeNotify(
            event,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(path.as_ptr().cast::<c_void>()),
            None,
        );
    }
    Ok(if existed {
        StartMenuEntry::Mended
    } else {
        StartMenuEntry::Made
    })
}

/// A shortcut pinned to the taskbar before Bolo had its ID would stand next to
/// its window instead of holding it.
fn mend_pins(program: &Path) {
    let Ok(pinned) = known_folder(&FOLDERID_UserPinned) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(pinned.join("TaskBar")) else {
        return;
    };
    for link in entries.flatten().map(|entry| entry.path()) {
        if link
            .extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("lnk"))
        {
            let _ = mend_pin(&link, program);
        }
    }
}

fn mend_pin(link: &Path, program: &Path) -> ComResult<()> {
    // SAFETY: as in `keep`.
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = shortcut.cast()?;
        file.Load(&HSTRING::from(link), STGM_READWRITE)?;
        let starts_this = target(&shortcut).is_some_and(|target| is_same_file(&target, program));
        if starts_this && app_id(&shortcut).as_deref() != Some(APP_ID) {
            set_app_id(&shortcut)?;
            file.Save(&HSTRING::from(link), true)?;
        }
    }
    Ok(())
}

/// What the shortcut starts, if it is a file.
fn target(shortcut: &IShellLinkW) -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    // SAFETY: the buffer outlives the call, which writes no more than its length.
    unsafe { shortcut.GetPath(&mut path, std::ptr::null_mut(), 0) }.ok()?;
    let length = path.iter().position(|&letter| letter == 0).unwrap_or(path.len());
    (length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..length])))
}

fn app_id(shortcut: &IShellLinkW) -> Option<String> {
    // SAFETY: a plain query of a loaded shortcut.
    let value = unsafe {
        shortcut
            .cast::<IPropertyStore>()
            .ok()?
            .GetValue(&PKEY_AppUserModel_ID)
    }
    .ok()?;
    if value.is_empty() {
        return None;
    }
    BSTR::try_from(&value).ok().map(|id| id.to_string())
}

fn set_app_id(shortcut: &IShellLinkW) -> ComResult<()> {
    let store: IPropertyStore = shortcut.cast()?;
    let mut value = PROPVARIANT::from(APP_ID);
    // SAFETY: `value` is a valid PROPVARIANT that Windows may replace.
    unsafe {
        // Windows keeps the ID as a plain string, not as the BSTR made here.
        PSCoerceToCanonicalValue(&PKEY_AppUserModel_ID, &mut value)?;
        store.SetValue(&PKEY_AppUserModel_ID, &value)?;
        store.Commit()
    }
}

fn is_same_file(one: &Path, other: &Path) -> bool {
    match (std::fs::canonicalize(one), std::fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one.as_os_str().eq_ignore_ascii_case(other.as_os_str()),
        _ => false,
    }
}

/// `install.ps1 -NoShortcut` was used.
fn is_left_out() -> bool {
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` holds `size` bytes and outlives the call.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(SETTINGS),
            w!("NoShortcut"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast::<c_void>()),
            Some(&mut size),
        )
    };
    found.ok().is_ok() && value != 0
}

/// A program just built from the source, in `target\release` or `target\debug`,
/// gets no entry: that is where its next build goes.
fn is_built_here(program: &Path) -> bool {
    let named = |folder: Option<&Path>, names: &[&str]| {
        folder
            .and_then(Path::file_name)
            .is_some_and(|name| names.iter().any(|wanted| name.eq_ignore_ascii_case(wanted)))
    };
    let folder = program.parent();
    named(folder, &["release", "debug"])
        && program
            .ancestors()
            .skip(2)
            .any(|above| named(Some(above), &["target"]))
}

fn known_folder(id: &GUID) -> ComResult<PathBuf> {
    // SAFETY: Windows allocates the path, and it is freed after it was copied.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let folder = path.to_string().unwrap_or_default();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(PathBuf::from(folder))
    }
}

fn with_com<T>(work: impl FnOnce() -> ComResult<T>) -> ComResult<T> {
    // SAFETY: COM is balanced on this thread, and `work` has released its
    // interfaces before it is closed.
    unsafe {
        let is_open = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = work();
        if is_open {
            CoUninitialize();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("bolo-start-menu-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A program of its own, so that the tests never point at anything real.
    fn program_in(folder: &Folder, name: &str) -> PathBuf {
        let program = folder.0.join(name);
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        program
    }

    fn read(link: &Path) -> (Option<PathBuf>, Option<String>) {
        with_com(|| unsafe {
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut
                .cast::<IPersistFile>()?
                .Load(&HSTRING::from(link), STGM_READWRITE)?;
            Ok((target(&shortcut), app_id(&shortcut)))
        })
        .unwrap()
    }

    #[test]
    fn an_entry_is_made_once_with_the_id_of_bolo() {
        let folder = Folder::new("made");
        let program = program_in(&folder, "bolo.exe");
        let link = folder.0.join(LINK);
        assert_eq!(with_com(|| keep(&link, &program)).unwrap(), StartMenuEntry::Made);
        let (target, id) = read(&link);
        assert!(is_same_file(&target.unwrap(), &program));
        assert_eq!(id.as_deref(), Some(APP_ID));
        assert_eq!(
            with_com(|| keep(&link, &program)).unwrap(),
            StartMenuEntry::InOrder
        );
    }

    #[test]
    fn an_entry_of_a_copy_that_is_gone_is_taken_over() {
        let folder = Folder::new("gone");
        let program = program_in(&folder, "bolo.exe");
        let old = program_in(&folder, "old.exe");
        let link = folder.0.join(LINK);
        with_com(|| keep(&link, &old)).unwrap();
        std::fs::remove_file(&old).unwrap();
        assert_eq!(
            with_com(|| keep(&link, &program)).unwrap(),
            StartMenuEntry::Mended
        );
        assert!(is_same_file(&read(&link).0.unwrap(), &program));
    }

    #[test]
    fn an_entry_of_another_copy_that_is_there_is_left_alone() {
        let folder = Folder::new("other");
        let program = program_in(&folder, "bolo.exe");
        let other = program_in(&folder, "other.exe");
        let link = folder.0.join(LINK);
        with_com(|| keep(&link, &other)).unwrap();
        assert!(matches!(
            with_com(|| keep(&link, &program)).unwrap(),
            StartMenuEntry::OtherCopy(target) if is_same_file(&target, &other)
        ));
    }

    #[test]
    fn a_build_of_the_source_gets_no_entry() {
        assert!(is_built_here(Path::new(r"C:\code\bolo\target\release\bolo.exe")));
        assert!(is_built_here(Path::new(
            r"C:\code\bolo\target\x86_64-pc-windows-gnu\debug\bolo.exe"
        )));
        assert!(!is_built_here(Path::new(
            r"C:\Users\Ayesha\AppData\Local\Programs\Bolo\bolo.exe"
        )));
        assert!(!is_built_here(Path::new(r"E:\code\bolo\dist\Bolo\bolo.exe")));
        assert!(!is_built_here(Path::new(r"D:\release\bolo.exe")));
    }
}
