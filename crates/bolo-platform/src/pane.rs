//! What Bolo draws above the other windows by itself, without a page. Only on
//! Windows so far; elsewhere a page shows the same.

/// Whether there is a [`Pane`] on this system.
pub const IS_AVAILABLE: bool = cfg!(windows);

/// A screen without its taskbar, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// Pixels for each unit of a design; 1.25 at 125 %.
    pub scale: f32,
}

/// How much of each pixel the letters of a text cover, from 0 to 255, row by row
/// from the top.
#[derive(Debug, Clone, Default)]
pub struct Letters {
    pub width: usize,
    pub height: usize,
    pub cover: Vec<u8>,
}

#[cfg(not(windows))]
pub use crate::portable::pane::{letters, pixels, prefers_calm, screen_in_use, Pane};
#[cfg(windows)]
pub use crate::windows::{
    pane::{letters, prefers_calm, Pane},
    screen::{pixels, screen_in_use},
};
