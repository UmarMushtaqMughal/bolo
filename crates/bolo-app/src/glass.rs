//! The main window looks like a pane of glass in front of the wallpaper.
//!
//! Windows can blur what is behind a window, but falls back to a flat colour
//! whenever it likes: for windows that are not active, in energy saver, on some
//! graphics drivers. Bolo therefore paints its own glass from a tiny copy of the
//! wallpaper. Stretching a few pixels over the screen is the blur, and costs
//! nothing while the window moves.

use base64::Engine as _;
use bolo_platform::Desktop;

const WIDTH: usize = 72;
const HEIGHT: usize = 44;

/// The picture for the page to stretch over the screen, as a data URL.
pub fn backdrop(desktop: &dyn Desktop, dark: bool) -> Option<String> {
    let mut pixels = desktop.wallpaper(WIDTH as u32, HEIGHT as u32)?;
    if pixels.len() != WIDTH * HEIGHT {
        return None;
    }
    for _ in 0..3 {
        pixels = softened(&pixels);
    }
    for pixel in &mut pixels {
        *pixel = toned(*pixel, dark);
    }
    let picture = base64::engine::general_purpose::STANDARD.encode(bitmap(&pixels));
    Some(format!("data:image/bmp;base64,{picture}"))
}

/// Average every pixel with its neighbours.
fn softened(pixels: &[[u8; 3]]) -> Vec<[u8; 3]> {
    const REACH: usize = 2;
    let mut result = Vec::with_capacity(pixels.len());
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let mut sum = [0u32; 3];
            let mut count = 0;
            for row in y.saturating_sub(REACH)..=(y + REACH).min(HEIGHT - 1) {
                for column in x.saturating_sub(REACH)..=(x + REACH).min(WIDTH - 1) {
                    let pixel = pixels[row * WIDTH + column];
                    for (total, value) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(value);
                    }
                    count += 1;
                }
            }
            result.push(sum.map(|total| (total / count) as u8));
        }
    }
    result
}

/// Squeeze the brightness into a band that text stays readable on, whatever the
/// wallpaper looks like, and keep the colour.
fn toned(pixel: [u8; 3], dark: bool) -> [u8; 3] {
    let [red, green, blue] = pixel.map(f32::from);
    let brightness = 0.299 * red + 0.587 * green + 0.114 * blue;
    let (darkest, range, colour) = if dark {
        (16.0, 42.0, 0.46)
    } else {
        (212.0, 32.0, 0.34)
    };
    let target = darkest + brightness / 255.0 * range;
    pixel.map(|value| (target + (f32::from(value) - brightness) * colour).clamp(0.0, 255.0) as u8)
}

/// A 24-bit BMP file: a header, then rows from the bottom up in blue, green, red.
fn bitmap(pixels: &[[u8; 3]]) -> Vec<u8> {
    const HEADER: u32 = 54;
    let size = HEADER + (pixels.len() * 3) as u32;
    let mut file = Vec::with_capacity(size as usize);
    file.extend(b"BM");
    for value in [size, 0, HEADER, 40, WIDTH as u32, HEIGHT as u32] {
        file.extend(value.to_le_bytes());
    }
    for value in [1u16, 24] {
        file.extend(value.to_le_bytes());
    }
    file.extend([0u8; 24]);
    // WIDTH is a multiple of four, so rows need no padding.
    for row in pixels.as_chunks::<WIDTH>().0.iter().rev() {
        file.extend(row.iter().flat_map(|[red, green, blue]| [*blue, *green, *red]));
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(colour: [f32; 3]) -> f32 {
        let linear = colour.map(|value| {
            let value = value / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    }

    /// Contrast of the page's secondary text, which is partly transparent.
    fn contrast(background: [u8; 3], text: [f32; 3], opacity: f32) -> f32 {
        let background = background.map(f32::from);
        let blended: [f32; 3] = std::array::from_fn(|i| text[i] * opacity + background[i] * (1.0 - opacity));
        let (a, b) = (luminance(background), luminance(blended));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_on_any_wallpaper() {
        let steps = [0u8, 64, 128, 192, 255];
        for red in steps {
            for green in steps {
                for blue in steps {
                    let pixel = [red, green, blue];
                    let on_dark = contrast(toned(pixel, true), [244.0, 241.0, 232.0], 0.72);
                    let on_light = contrast(toned(pixel, false), [14.0, 42.0, 43.0], 0.74);
                    assert!(on_dark >= 4.5, "{pixel:?} in dark: {on_dark:.2}");
                    assert!(on_light >= 4.5, "{pixel:?} in light: {on_light:.2}");
                }
            }
        }
    }

    #[test]
    fn the_picture_is_a_valid_bitmap() {
        let file = bitmap(&vec![[10, 20, 30]; WIDTH * HEIGHT]);
        assert_eq!(&file[..2], b"BM");
        assert_eq!(file.len(), 54 + WIDTH * HEIGHT * 3);
        assert_eq!(
            u32::from_le_bytes(file[2..6].try_into().unwrap()) as usize,
            file.len()
        );
        assert_eq!(&file[54..57], [30, 20, 10]);
        assert_eq!(WIDTH % 4, 0);
    }

    #[test]
    fn softening_keeps_even_colours() {
        let even = vec![[90, 120, 200]; WIDTH * HEIGHT];
        assert_eq!(softened(&even), even);
    }
}
