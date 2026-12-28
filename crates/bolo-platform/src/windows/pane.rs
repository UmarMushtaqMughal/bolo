//! A small picture above all other windows, drawn by Bolo itself. It has no
//! frame, leaves the keyboard to the program in front and lets clicks through.
//!
//! A page could show the same, but a browser engine behind a few moving bars
//! costs more than everything else Bolo does while somebody speaks.

use std::ffi::c_void;
use std::sync::Once;
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WAIT_FAILED, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush,
    SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS,
    DRAW_TEXT_FORMAT, DT_CALCRECT, DT_NOPREFIX, DT_RIGHT, DT_RTLREADING, DT_WORDBREAK, HBITMAP, HDC, HGDIOBJ,
    OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MsgWaitForMultipleObjectsEx,
    PeekMessageW, RegisterClassW, SystemParametersInfoW, UpdateLayeredWindow, MSG, MWMO_INPUTAVAILABLE,
    PM_REMOVE, QS_ALLINPUT, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::overlay;
use crate::pane::Letters;

const CLASS: PCWSTR = w!("BoloPane");

/// Whether the user has asked Windows for less movement.
pub fn prefers_calm() -> bool {
    let mut animates = windows::core::BOOL(1);
    // SAFETY: this setting is a BOOL.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animates).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    !animates.as_bool()
}

/// Exists only while there is something to see. It belongs to the thread that
/// made it, which has to call `rest` between two pictures.
pub struct Pane {
    window: HWND,
    timer: HANDLE,
    canvas: Option<Canvas>,
    is_visible: bool,
}

impl Pane {
    pub fn new() -> Option<Self> {
        static REGISTERED: Once = Once::new();
        // SAFETY: the class and its procedure live as long as the program.
        unsafe {
            REGISTERED.call_once(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    lpszClassName: CLASS,
                    ..Default::default()
                });
            });
            let window = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("Bolo status"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            let timer = CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            );
            Some(Self {
                window,
                timer: timer.unwrap_or_default(),
                canvas: None,
                is_visible: false,
            })
        }
    }

    /// Show `pixels`, row by row from the top, with the left upper corner at
    /// `place`. Each is opacity, red, green and blue from the highest byte down,
    /// and the colours are multiplied by the opacity. `opacity` is that of the
    /// whole picture, from 0 to 1.
    pub fn show(&mut self, pixels: &[u32], width: usize, place: (i32, i32), opacity: f32) {
        let size = SIZE {
            cx: width as i32,
            cy: (pixels.len() / width.max(1)) as i32,
        };
        if self.canvas.as_ref().is_none_or(|canvas| canvas.size != size) {
            self.canvas = Canvas::new(size);
        }
        let Some(canvas) = &mut self.canvas else {
            return;
        };
        canvas
            .pixels()
            .copy_from_slice(&pixels[..(size.cx * size.cy) as usize]);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: window and canvas belong to this object, and the structures
        // live until the call returns.
        unsafe {
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&POINT {
                    x: place.0,
                    y: place.1,
                }),
                Some(&size),
                Some(canvas.context),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
        if !self.is_visible {
            self.is_visible = true;
            overlay::show(self.window.0);
        }
    }

    /// Wait, and meanwhile answer Windows, which now and then has a word with
    /// every window.
    pub fn rest(&self, time: Duration) {
        let due = -(time.as_nanos() as i64 / 100).max(1);
        // SAFETY: the timer belongs to this object. The message is written
        // before it is read.
        unsafe {
            if SetWaitableTimer(self.timer, &due, 0, None, None, false).is_err() {
                std::thread::sleep(time);
                self.answer();
                return;
            }
            loop {
                let woken = MsgWaitForMultipleObjectsEx(
                    Some(&[self.timer]),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                self.answer();
                if woken == WAIT_OBJECT_0 || woken == WAIT_FAILED {
                    return;
                }
            }
        }
    }

    fn answer(&self) {
        let mut message = MSG::default();
        // SAFETY: as above.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // SAFETY: both belong to this object and are not used any more.
        unsafe {
            let _ = DestroyWindow(self.window);
            if !self.timer.is_invalid() {
                let _ = CloseHandle(self.timer);
            }
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    DefWindowProcW(window, message, wide, long)
}

/// Pixels that Windows can draw on and copy from.
struct Canvas {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u32,
    size: SIZE,
}

impl Canvas {
    fn new(size: SIZE) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                // Negative means that the first row is the top one.
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: everything made here is let go in `drop`.
        unsafe {
            let context = CreateCompatibleDC(None);
            let Ok(bitmap) = CreateDIBSection(Some(context), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(context);
                return None;
            };
            Some(Self {
                context,
                bitmap,
                before: SelectObject(context, bitmap.into()),
                bits: bits.cast(),
                size,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the bitmap has 4 bytes for each pixel and lives as long as
        // `self`. What Windows has drawn on it is finished first.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.size.cx * self.size.cy) as usize)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: they belong to this object and are not used any more.
        unsafe {
            SelectObject(self.context, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.context);
        }
    }
}

/// `size` is the font size and `room` the greatest width, in pixels. Longer text
/// goes on in the next line.
pub fn letters(text: &str, size: f32, room: usize) -> Letters {
    let mut characters: Vec<u16> = text.encode_utf16().collect();
    if characters.is_empty() {
        return Letters::default();
    }
    let mut format = DT_WORDBREAK | DT_NOPREFIX;
    if is_right_to_left(text) {
        format |= DT_RIGHT | DT_RTLREADING;
    }
    // SAFETY: everything made here is let go again, and the text and rectangles
    // live until the calls return.
    unsafe {
        let font = CreateFontW(
            -(size.round() as i32),
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let context = CreateCompatibleDC(None);
        let before = SelectObject(context, font.into());
        let (width, height) = lay_out(context, &mut characters, format, room as i32);
        SelectObject(context, before);
        let _ = DeleteDC(context);

        let mut letters = Letters::default();
        if let Some(mut canvas) = Canvas::new(SIZE {
            cx: width,
            cy: height,
        }) {
            let before = SelectObject(canvas.context, font.into());
            SetBkMode(canvas.context, TRANSPARENT);
            SetTextColor(canvas.context, COLORREF(0x00ff_ffff));
            let mut area = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            DrawTextW(canvas.context, &mut characters, &mut area, format);
            SelectObject(canvas.context, before);
            letters = Letters {
                width: width as usize,
                height: height as usize,
                // White on black, so any colour says how much is covered.
                cover: canvas.pixels().iter().map(|pixel| (pixel >> 8) as u8).collect(),
            };
        }
        let _ = DeleteObject(font.into());
        letters
    }
}

/// The size of a text that may be `room` wide. Its lines get about the same
/// length, so that no single word is left for the last one.
unsafe fn lay_out(context: HDC, text: &mut [u16], format: DRAW_TEXT_FORMAT, room: i32) -> (i32, i32) {
    let mut measure = |width: i32| {
        let mut area = RECT {
            right: width,
            ..Default::default()
        };
        DrawTextW(context, text, &mut area, format | DT_CALCRECT);
        (area.right.max(1), area.bottom.max(1))
    };
    let (mut best, height) = measure(room);
    // As narrow as it gets without needing another line.
    let mut too_narrow = 0;
    while best - too_narrow > 1 {
        let (width, needed) = measure(too_narrow.midpoint(best));
        if needed > height || width > too_narrow.midpoint(best) {
            too_narrow = too_narrow.midpoint(best);
        } else {
            best = width;
        }
    }
    (best, height)
}

/// By the first letter that belongs to a direction, as browsers do it.
fn is_right_to_left(text: &str) -> bool {
    text.chars()
        .find(|character| character.is_alphabetic())
        .is_some_and(|character| {
            matches!(character, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_fill_the_room_and_go_on_below() {
        let short = letters("No speech was heard.", 16.0, 400);
        assert!((90..200).contains(&short.width), "{}", short.width);
        assert!((16..30).contains(&short.height), "{}", short.height);
        assert_eq!(short.cover.len(), short.width * short.height);
        // Something is drawn, and most of it stays empty.
        let drawn = short.cover.iter().filter(|cover| **cover > 128).count();
        assert!(drawn > 100 && drawn < short.cover.len() / 2, "{drawn}");

        let long =
            "The key does nothing in Taskmgr, because it runs as administrator. Open Bolo to change that.";
        let long = letters(long, 16.0, 400);
        assert!(long.width <= 400);
        assert_eq!(long.height, short.height * 2);
        assert!(long.width > 300, "both lines are about as long: {}", long.width);

        assert!(letters("", 16.0, 400).cover.is_empty());
    }

    #[test]
    fn the_direction_comes_from_the_first_letter() {
        assert!(is_right_to_left("آواز نہیں ملی"));
        assert!(is_right_to_left("12. آواز"));
        assert!(!is_right_to_left("Next mode: اردو"));
        assert!(!is_right_to_left("…"));
    }

    #[test]
    fn a_pane_can_be_shown_and_goes_away_again() {
        let mut pane = Pane::new().expect("a window");
        // Nothing to see: all of it is transparent.
        pane.show(&[0; 12], 4, (0, 0), 0.0);
        assert!(pane.is_visible);
        let begun = std::time::Instant::now();
        pane.rest(Duration::from_millis(20));
        assert!(begun.elapsed() >= Duration::from_millis(19));
        pane.show(&[0; 40], 8, (0, 0), 1.0);
    }
}
