//! Windows that leave the keyboard to the program in front.

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

/// Make a window that never activates, is not in Alt+Tab and lets clicks through.
pub fn prepare(window: *mut c_void) {
    let window = HWND(window);
    let flags = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT;
    // SAFETY: the caller passes a live window that belongs to this process.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        SetWindowLongPtrW(window, GWL_EXSTYLE, style | flags.0 as isize);
    }
}

/// Show a window above all others without giving it the keyboard.
pub fn show(window: *mut c_void) {
    let window = HWND(window);
    // SAFETY: as above.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // Another topmost window may have been opened in the meantime.
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn hide(window: *mut c_void) {
    // SAFETY: as above.
    unsafe {
        let _ = ShowWindow(HWND(window), SW_HIDE);
    }
}
