//! The screen the user is working on, and a part of it as a few soft pixels, for
//! the glass of the mini.

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HALFTONE, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, SRCCOPY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::pane::Screen;

/// The one with the window that has the keyboard, or else the main one.
pub fn screen_in_use() -> Option<Screen> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut dpi = 96;
    // SAFETY: plain queries, for which a window that is gone is no problem.
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info).ok().ok()?;
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut 0);
    }
    let area = info.rcWork;
    Some(Screen {
        left: area.left,
        top: area.top,
        width: area.right - area.left,
        height: area.bottom - area.top,
        scale: dpi as f32 / 96.0,
    })
}

/// `area` is left, top, width and height in physical pixels. It comes back
/// squeezed to `width` by `height`, row by row from the top; every pixel is the
/// average of those it stands for. Bolo's own overlay is in it too.
pub fn pixels(area: (i32, i32, i32, i32), width: u32, height: u32) -> Option<Vec<[u8; 3]>> {
    let (left, top, area_width, area_height) = area;
    let (columns, rows) = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: columns,
            // Negative means that the first row is the top one.
            biHeight: -rows,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: everything created here is released again, and the pixels are read
    // before the bitmap they belong to is deleted. It has 4 bytes for each.
    unsafe {
        let screen = GetDC(None);
        let copy = CreateCompatibleDC(Some(screen));
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(copy), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let result = bitmap.filter(|_| !bits.is_null()).and_then(|bitmap| {
            let before = SelectObject(copy, bitmap.into());
            SetStretchBltMode(copy, HALFTONE);
            let is_copied = StretchBlt(
                copy,
                0,
                0,
                columns,
                rows,
                Some(screen),
                left,
                top,
                area_width,
                area_height,
                SRCCOPY,
            )
            .as_bool();
            let _ = GdiFlush();
            let pixels = is_copied.then(|| {
                std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), (width * height) as usize)
                    .iter()
                    .map(|[blue, green, red, _]| [*red, *green, *blue])
                    .collect()
            });
            SelectObject(copy, before);
            let _ = DeleteObject(bitmap.into());
            pixels
        });
        let _ = DeleteDC(copy);
        ReleaseDC(None, screen);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_screen_and_it_has_colours() {
        let screen = screen_in_use().expect("a screen");
        assert!(screen.width > 0 && screen.height > 0 && screen.scale >= 1.0);
        let area = (
            screen.left,
            screen.top,
            screen.width.min(200),
            screen.height.min(40),
        );
        let pixels = pixels(area, 10, 4).expect("pixels");
        assert_eq!(pixels.len(), 40);
    }
}
