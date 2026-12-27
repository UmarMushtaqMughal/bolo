//! Reads the text selected in the focused app.
//!
//! UI Automation is asked first because it changes nothing. Programs that do
//! not support it get a copy key press, with the clipboard restored after.

use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
};

use super::clipboard;
use crate::{AppInfo, Result};

const MAX_CHARACTERS: i32 = 20_000;

enum Answer {
    Selected(String),
    Nothing,
    /// The app does not describe its text to other programs.
    Unsupported,
    /// Never read a password, by any means.
    Password,
}

pub fn selected_text(app: Option<&AppInfo>) -> Result<Option<String>> {
    // An unresponsive program can block this call for seconds, so it runs on a
    // thread that is simply left behind when it takes too long.
    let (answer, result) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: COM is initialised and released on this thread only.
        let found = unsafe {
            let initialised = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let found = ask_focused_element().unwrap_or(Answer::Unsupported);
            if initialised {
                CoUninitialize();
            }
            found
        };
        let _ = answer.send(found);
    });
    match result
        .recv_timeout(Duration::from_millis(450))
        .unwrap_or(Answer::Unsupported)
    {
        Answer::Selected(text) => Ok(Some(text)),
        Answer::Nothing | Answer::Password => Ok(None),
        Answer::Unsupported if app.is_some_and(|app| app.elevated) => Ok(None),
        Answer::Unsupported => {
            let copied = clipboard::copy_selection()?;
            Ok(copied.filter(|text| !is_line_without_selection(app, text)))
        }
    }
}

unsafe fn ask_focused_element() -> windows::core::Result<Answer> {
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let mut element = automation.GetFocusedElement()?;
    if element
        .CurrentIsPassword()
        .is_ok_and(|password| password.as_bool())
    {
        return Ok(Answer::Password);
    }
    let parents = automation.ControlViewWalker()?;
    // The text is sometimes described by an enclosing element.
    for _ in 0..4 {
        let pattern = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId);
        if let Ok(pattern) = pattern {
            let ranges = pattern.GetSelection()?;
            let mut text = String::new();
            for index in 0..ranges.Length()? {
                text.push_str(&ranges.GetElement(index)?.GetText(MAX_CHARACTERS)?.to_string());
            }
            return Ok(if text.is_empty() {
                Answer::Nothing
            } else {
                Answer::Selected(text.replace("\r\n", "\n").replace('\r', "\n"))
            });
        }
        element = parents.GetParentElement(&element)?;
    }
    Ok(Answer::Unsupported)
}

/// Code editors copy the whole line when nothing is selected.
fn is_line_without_selection(app: Option<&AppInfo>, text: &str) -> bool {
    const EDITORS: [&str; 5] = [
        "code.exe",
        "cursor.exe",
        "windsurf.exe",
        "vscodium.exe",
        "devenv.exe",
    ];
    let in_editor = app.is_some_and(|app| {
        EDITORS
            .iter()
            .any(|editor| app.executable.eq_ignore_ascii_case(editor))
    });
    in_editor && text.ends_with('\n') && text.matches('\n').count() == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editor_line_is_not_a_selection() {
        let editor = AppInfo {
            executable: "Code.exe".into(),
            ..AppInfo::default()
        };
        assert!(is_line_without_selection(Some(&editor), "let x = 1;\n"));
        assert!(!is_line_without_selection(Some(&editor), "let x = 1;"));
        assert!(!is_line_without_selection(Some(&editor), "a\nb\n"));
        assert!(!is_line_without_selection(None, "a line\n"));
    }
}
