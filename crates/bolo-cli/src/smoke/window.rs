//! A small window with a text field, as a target for the insertion tests.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bolo_platform::{AppInfo, Connection, Desktop, InsertOptions, NativeDesktop, Permission, PlatformError};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, PostMessageW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetForegroundWindow, ShowWindow, TranslateMessage, CW_USEDEFAULT, ES_AUTOVSCROLL,
    ES_MULTILINE, GUITHREADINFO, MSG, SW_SHOW, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_GETTEXT,
    WM_GETTEXTLENGTH, WM_SETTEXT, WNDCLASSW, WS_BORDER, WS_CHILD, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE,
};

const TITLE: &str = "Bolo insertion test";
/// Asks the window's thread to come to the front…
const WM_COME_FORWARD: u32 = WM_APP + 1;
/// …and then to put the cursor into the text field.
const WM_FOCUS_FIELD: u32 = WM_APP + 2;

pub struct TestWindow {
    window: isize,
    field: isize,
}

impl TestWindow {
    pub fn open() -> Result<Self> {
        let (sender, handles) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: a standard window and message loop, all on this thread.
            let created = unsafe { create() };
            let ok = created.is_ok();
            let _ = sender.send(created.map(|(window, field)| (window.0 as isize, field.0 as isize)));
            if ok {
                unsafe {
                    let mut message = MSG::default();
                    while GetMessageW(&mut message, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        });
        let (window, field) = handles
            .recv_timeout(Duration::from_secs(5))
            .context("the test window did not open")??;
        std::thread::sleep(Duration::from_millis(150));
        Ok(Self { window, field })
    }

    fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    fn field(&self) -> HWND {
        HWND(self.field as *mut _)
    }

    /// Bring the window to the front. False if the system refuses.
    pub fn focus(&self) -> bool {
        for _ in 0..12 {
            // SAFETY: messages to a window of this process.
            unsafe {
                SendMessageW(self.window(), WM_COME_FORWARD, None, None);
                std::thread::sleep(Duration::from_millis(30));
                SendMessageW(self.window(), WM_FOCUS_FIELD, None, Some(LPARAM(self.field)));
                let mut state = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                let known = GetGUIThreadInfo(0, &mut state).is_ok();
                if known && state.hwndActive == self.window() && state.hwndFocus == self.field() {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        false
    }

    pub fn text(&self) -> String {
        // SAFETY: the buffer is as long as announced to the control.
        unsafe {
            let length = SendMessageW(self.field(), WM_GETTEXTLENGTH, None, None).0 as usize;
            let mut buffer = vec![0u16; length + 1];
            let copied = SendMessageW(
                self.field(),
                WM_GETTEXT,
                Some(WPARAM(buffer.len())),
                Some(LPARAM(buffer.as_mut_ptr() as isize)),
            );
            String::from_utf16_lossy(&buffer[..copied.0 as usize]).replace("\r\n", "\n")
        }
    }

    pub fn clear(&self) {
        let empty = [0u16];
        // SAFETY: the string outlives the synchronous call.
        unsafe {
            SendMessageW(
                self.field(),
                WM_SETTEXT,
                None,
                Some(LPARAM(empty.as_ptr() as isize)),
            );
        }
    }

    pub fn wait_for(&self, text: &str, patience: Duration) -> bool {
        let deadline = Instant::now() + patience;
        while Instant::now() < deadline {
            if self.text().contains(text) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

/// The real desktop, except that it only ever types into the test window. If
/// the user goes on working somewhere else, a test sentence must not land there.
pub struct OnlyTestWindow(pub NativeDesktop);

impl Desktop for OnlyTestWindow {
    fn insert(&self, text: &str, options: &InsertOptions) -> bolo_platform::Result<()> {
        if self.0.foreground_app().is_some_and(|app| app.title == TITLE) {
            return self.0.insert(text, options);
        }
        Err(PlatformError::Other(
            "The test window lost the keyboard focus.".into(),
        ))
    }

    fn copy(&self, _text: &str) -> bolo_platform::Result<()> {
        Ok(())
    }

    fn foreground_app(&self) -> Option<AppInfo> {
        self.0.foreground_app()
    }

    fn selected_text(&self) -> bolo_platform::Result<Option<String>> {
        Ok(None)
    }

    fn clipboard_text(&self) -> Option<String> {
        None
    }

    fn permissions(&self) -> Vec<Permission> {
        self.0.permissions()
    }

    fn open_permission_settings(&self, _id: &str) {}

    fn adopt(&self, process_id: u32) {
        self.0.adopt(process_id);
    }

    fn may_go_first(&self, card: &str) -> bool {
        self.0.may_go_first(card)
    }

    fn go_first(&self, process_id: u32, first: bool) {
        self.0.go_first(process_id, first);
    }

    fn graphics_memory_in_use(&self, card: &str) -> Option<u64> {
        self.0.graphics_memory_in_use(card)
    }

    fn graphics_memory_moved_off(&self, card: &str, process_id: u32) -> Option<u64> {
        self.0.graphics_memory_moved_off(card, process_id)
    }

    fn set_start_with_system(&self, _enabled: bool) -> bolo_platform::Result<()> {
        Ok(())
    }

    fn reveal(&self, _path: &Path) {}

    fn open_page(&self, _address: &str) {}

    fn connections(&self) -> Option<Vec<Connection>> {
        self.0.connections()
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: asks the window's own thread to close it.
        unsafe {
            let _ = PostMessageW(Some(self.window()), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe fn create() -> Result<(HWND, HWND)> {
    let instance = GetModuleHandleW(None)?.into();
    let class = w!("BoloInsertionTest");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(on_message),
        hInstance: instance,
        lpszClassName: class,
        ..Default::default()
    });
    let window = CreateWindowExW(
        WS_EX_TOPMOST,
        class,
        &HSTRING::from(TITLE),
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        460,
        200,
        None,
        None,
        Some(instance),
        None,
    )?;
    let field = CreateWindowExW(
        Default::default(),
        w!("EDIT"),
        None,
        WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32),
        10,
        10,
        420,
        130,
        Some(window),
        None,
        Some(instance),
        None,
    )?;
    let _ = ShowWindow(window, SW_SHOW);
    Ok((window, field))
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_COME_FORWARD => {
            // Windows only lets the active program hand over the foreground, so
            // join its input queue for a moment.
            let active = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let own = GetCurrentThreadId();
            let joined = active != own && AttachThreadInput(own, active, true).as_bool();
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            if joined {
                let _ = AttachThreadInput(own, active, false);
            }
            LRESULT(0)
        }
        WM_FOCUS_FIELD => {
            let _ = SetFocus(Some(HWND(lparam.0 as *mut _)));
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(window);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
