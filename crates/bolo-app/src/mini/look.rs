//! What the mini looks like: an oval of dark glass with a bright edge, a few
//! bars in it, and sometimes words beside them. The settings show the same with
//! `.mini` in ui/styles/designs.css.
//!
//! Everything follows from the distance to the edge, so it is sharp at any
//! scale. Lengths are in units of the design, which are pixels at 100 %.

use bolo_platform::pane::Letters;

pub type Colour = [f32; 3];

const WHITE: Colour = [1.0; 3];
const BLACK: Colour = [0.0; 3];

/// Of the oval without words.
const WIDTH: f32 = 96.0;
const HEIGHT: f32 = 27.0;
/// Its corners are never rounder than this.
const ROUND: f32 = 16.0;
/// Room for the shadow around it.
const SIDE: f32 = 18.0;
const ABOVE: f32 = 7.0;
const BELOW: f32 = 28.0;

pub const BARS: usize = 7;
/// So many are left beside words.
pub const BARS_BESIDE_WORDS: usize = 5;
/// The width of a bar, and of the gap between two.
const BAR: f32 = 3.0;

/// Around the words and the bars beside them.
const BEFORE_BARS: f32 = 16.0;
const BEFORE_WORDS: f32 = BEFORE_BARS + (2 * BARS_BESIDE_WORDS - 1) as f32 * BAR + 11.0;
const AFTER_WORDS: f32 = 18.0;
const OVER_WORDS: f32 = 13.0;
pub const FONT_SIZE: f32 = 12.5;
/// The greatest width of the words.
pub const ROOM_FOR_WORDS: f32 = 320.0;

/// How finely the colours beside the oval are told apart from top to bottom.
pub const ROWS: usize = 8;

/// The colours of the screen left and right of the oval, from top to bottom.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Behind {
    pub left: [Colour; ROWS],
    pub right: [Colour; ROWS],
}

impl Behind {
    /// `down` is 0 at the top of the oval and 1 at its bottom.
    fn at(&self, down: f32) -> (Colour, Colour) {
        let place = (down * ROWS as f32 - 0.5).clamp(0.0, (ROWS - 1) as f32);
        let row = (place as usize).min(ROWS - 2);
        let share = place - row as f32;
        let between = |rows: &[Colour; ROWS]| mixed(rows[row], rows[row + 1], share);
        (between(&self.left), between(&self.right))
    }
}

/// What the glass does to one pixel.
#[derive(Clone, Copy)]
struct Layer {
    /// Light of its own.
    light: Colour,
    /// How much of the light from behind comes through.
    through: f32,
    /// How much of the screen it covers. Below 1 only at the edge and outside.
    cover: f32,
}

impl Layer {
    const GLASS: Self = Self {
        light: BLACK,
        through: 1.0,
        cover: 1.0,
    };
    const AIR: Self = Self {
        light: BLACK,
        through: 0.0,
        cover: 0.0,
    };

    fn paint(&mut self, colour: Colour, opacity: f32) {
        self.light = mixed(self.light, colour, opacity);
        self.through *= 1.0 - opacity;
        self.cover += (1.0 - self.cover) * opacity;
    }
}

/// A box with round corners that begins at 0, 0.
#[derive(Debug, Clone, Copy)]
struct Shape {
    width: f32,
    height: f32,
    round: f32,
}

impl Shape {
    /// To the edge, and negative inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let (middle_x, middle_y) = (self.width / 2.0, self.height / 2.0);
        let dx = (x - middle_x).abs() - (middle_x - self.round);
        let dy = (y - middle_y).abs() - (middle_y - self.round);
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - self.round
    }
}

/// The oval at one size, ready to be drawn again and again.
pub struct Oval {
    /// Of the whole picture, in pixels.
    pub width: usize,
    pub height: usize,
    /// Where the oval begins in it.
    pub left: usize,
    pub top: usize,
    scale: f32,
    shape: Shape,
    bars: usize,
    glass: Vec<Layer>,
    /// Everything but the bars.
    still: Vec<(Colour, f32)>,
    pixels: Vec<u32>,
}

impl Oval {
    /// `scale` is pixels per unit. The words are drawn at that scale already.
    pub fn new(scale: f32, words: &Letters) -> Self {
        let has_words = words.width > 0;
        let (width, height) = if has_words {
            (
                BEFORE_WORDS + words.width as f32 / scale + AFTER_WORDS,
                (words.height as f32 / scale + OVER_WORDS).max(HEIGHT),
            )
        } else {
            (WIDTH, HEIGHT)
        };
        // Whole pixels, so that the straight parts of the edge are sharp.
        let pixels = |units: f32| (units * scale).round();
        let shape = Shape {
            width: pixels(width) / scale,
            height: pixels(height) / scale,
            round: (height / 2.0).min(ROUND),
        };
        let (left, top) = (pixels(SIDE) as usize, pixels(ABOVE) as usize);
        let mut oval = Self {
            width: 2 * left + pixels(width) as usize,
            height: top + (pixels(height) + pixels(BELOW)) as usize,
            left,
            top,
            scale,
            shape,
            bars: if has_words { BARS_BESIDE_WORDS } else { BARS },
            glass: Vec::new(),
            still: Vec::new(),
            pixels: Vec::new(),
        };
        let first_column = left + pixels(BEFORE_WORDS) as usize;
        let first_row = top + (pixels(height) as usize - words.height) / 2;
        let letter = |column: usize, row: usize| -> f32 {
            let column = column.wrapping_sub(first_column);
            let row = row.wrapping_sub(first_row);
            if column < words.width && row < words.height {
                f32::from(words.cover[row * words.width + column]) / 255.0
            } else {
                0.0
            }
        };
        for row in 0..oval.height {
            for column in 0..oval.width {
                let (x, y) = oval.unit(column, row);
                let mut layer = oval.shape.glass(x, y);
                if has_words {
                    layer.paint(BLACK, 0.35 * letter(column, row.wrapping_sub(1)));
                    layer.paint([0.965, 0.969, 0.973], 0.95 * letter(column, row));
                }
                let inside = oval.cover(oval.shape.distance(x, y));
                let air = oval.shape.surroundings(x, y);
                oval.glass.push(Layer {
                    light: mixed(air.light, layer.light, inside),
                    through: layer.through * inside,
                    cover: air.cover + (layer.cover - air.cover) * inside,
                });
            }
        }
        oval.place(&Behind::default());
        oval
    }

    /// Of the oval without its surroundings, in pixels.
    pub fn size(&self) -> (usize, usize) {
        let pixels = |units: f32| (units * self.scale).round() as usize;
        (pixels(self.shape.width), pixels(self.shape.height))
    }

    /// The middle of a pixel, counted from where the oval begins.
    fn unit(&self, column: usize, row: usize) -> (f32, f32) {
        (
            (column as f32 + 0.5 - self.left as f32) / self.scale,
            (row as f32 + 0.5 - self.top as f32) / self.scale,
        )
    }

    /// How much of a pixel lies inside an edge that is so far away.
    fn cover(&self, distance: f32) -> f32 {
        (0.5 - distance * self.scale).clamp(0.0, 1.0)
    }

    /// Put the glass in front of these colours.
    pub fn place(&mut self, behind: &Behind) {
        self.still.clear();
        for (row, layers) in self.glass.chunks_exact(self.width).enumerate() {
            let (left, right) = behind.at(self.unit(0, row).1 / self.shape.height);
            for (column, layer) in layers.iter().enumerate() {
                let across = (self.unit(column, row).0 / self.shape.width).clamp(0.0, 1.0);
                let light = mixed(left, right, across);
                let seen = std::array::from_fn(|i| layer.light[i] + light[i] * layer.through);
                self.still.push((seen, layer.cover));
            }
        }
        self.pixels = self
            .still
            .iter()
            .map(|(colour, cover)| packed(*colour, *cover))
            .collect();
    }

    /// The picture with bars of these heights, pixel by pixel as `Pane` takes it.
    pub fn draw(&mut self, heights: &[f32], tone: Colour) -> &[u32] {
        /// The light of a bar reaches so far.
        const REACH: f32 = 6.0;
        const BLUR: f32 = 2.5;
        let count = self.bars.min(heights.len());
        let room = (2 * count - 1) as f32 * BAR;
        let start = if self.bars == BARS {
            (self.shape.width - room) / 2.0
        } else {
            BEFORE_BARS
        };
        let middle = self.shape.height / 2.0;
        let columns = self.span(self.left, start - REACH, start + room + REACH);
        // Inside the edge, which shines by itself.
        let rows = self.span(self.top, 3.0, self.shape.height - 3.0);
        // For each of these pixels: what the light of the bars leaves of the
        // glass, and how much of it is a bar.
        let mut lit = vec![(1.0f32, 0.0f32); columns.len() * rows.len()];
        for (index, height) in heights[..count].iter().enumerate() {
            let left = start + (2 * index) as f32 * BAR;
            let top = middle - height / 2.0;
            let bar = Shape {
                width: BAR,
                height: *height,
                round: BAR / 2.0,
            };
            let near = self.span(self.left, left - REACH, left + BAR + REACH);
            let across: Vec<f32> = near
                .clone()
                .map(|column| between(self.unit(column, 0).0, left, left + BAR, BLUR))
                .collect();
            for (row, line) in rows.clone().zip(lit.chunks_exact_mut(columns.len())) {
                let y = self.unit(0, row).1;
                let down = 0.65 * between(y, top, top + height, BLUR);
                let line = &mut line[near.start - columns.start..];
                for ((column, across), (rest, solid)) in near.clone().zip(&across).zip(line) {
                    let distance = bar.distance(self.unit(column, 0).0 - left, y - top);
                    *rest *= 1.0 - across * down;
                    *solid = solid.max(self.cover(distance));
                }
            }
        }
        for (row, line) in rows.zip(lit.chunks_exact(columns.len())) {
            let begin = row * self.width + columns.start;
            for (index, (rest, solid)) in (begin..).zip(line) {
                let (still, cover) = self.still[index];
                self.pixels[index] = packed(mixed(mixed(still, tone, 1.0 - rest), tone, *solid), cover);
            }
        }
        &self.pixels
    }

    /// The pixels between two places inside the oval, which are counted in units
    /// from its pixel `origin`.
    fn span(&self, origin: usize, from: f32, to: f32) -> std::ops::Range<usize> {
        let pixel = |units: f32| origin as f32 + units * self.scale;
        pixel(from) as usize..pixel(to).ceil() as usize
    }
}

impl Shape {
    /// The glass at a place inside.
    fn glass(&self, x: f32, y: f32) -> Layer {
        let edge = self.distance(x, y);
        let down = (y / self.height).clamp(0.0, 1.0);
        let mut layer = Layer::GLASS;
        // Black glass, a little clearer at the top.
        layer.paint(mixed([0.043, 0.047, 0.059], BLACK, down), 0.77 + 0.11 * down);

        // The edge shines into it, most of all from above.
        for (dx, dy, light) in [
            (0.0, 4.0, 0.36),
            (0.0, -3.0, 0.20),
            (4.0, 0.0, 0.24),
            (-4.0, 0.0, 0.24),
        ] {
            let away = self.distance(x - dx, y - dy) - 3.0;
            layer.paint(WHITE, light * (1.0 - soft(away, 3.0)));
        }

        // A glint where each curve begins.
        let begin = self.round.min(13.5) * 0.58;
        let near = |radius: f32, from_edge: f32| {
            let across = (x - begin).abs().min((x - self.width + begin).abs());
            let above = across.hypot(y - from_edge) / radius;
            let below = across.hypot(y - self.height + from_edge) / (radius * 0.85);
            (1.0 - above, 1.0 - below)
        };
        let (above, below) = near(6.5, 3.0);
        layer.paint(WHITE, 0.32 * above.max(0.0));
        layer.paint(WHITE, 0.20 * below.max(0.0));

        // The bright edge, …
        let (above, below) = near(6.0, 2.0);
        let glint = (above.max(below) / 0.75).clamp(0.0, 1.0);
        let shine = curve(down, 0.64, 0.34, 0.54);
        layer.paint(WHITE, line(edge, 0.0, 1.0) * (shine + (1.0 - shine) * glint));
        // … and its reflection on the inner side of the glass.
        layer.paint(WHITE, line(edge, 2.0, 3.0) * curve(down, 0.34, 0.09, 0.20));
        layer
    }

    /// The screen around it: a shadow, a faint shine, and a dark line, so that
    /// the bright edge is seen on white as well.
    fn surroundings(&self, x: f32, y: f32) -> Layer {
        const LOWER: f32 = 8.0;
        const SMALLER: f32 = 7.0;
        const BLUR: f32 = 10.0;
        let edge = self.distance(x, y);
        let shadow = between(x, SMALLER, self.width - SMALLER, BLUR)
            * between(y - LOWER, SMALLER, self.height - SMALLER, BLUR);
        let mut layer = Layer::AIR;
        layer.paint(BLACK, 0.62 * shadow);
        layer.paint(WHITE, 0.09 * soft(edge, 4.5));
        layer.paint(BLACK, 0.42 * (1.5 - edge).clamp(0.0, 1.0));
        layer
    }
}

fn mixed(from: Colour, to: Colour, share: f32) -> Colour {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

/// A blurred edge: 1 far inside, a half on it, 0 far outside.
fn soft(distance: f32, blur: f32) -> f32 {
    1.0 / (1.0 + (1.7 * distance / blur).exp())
}

/// The same for a stripe between two edges.
fn between(place: f32, from: f32, to: f32, blur: f32) -> f32 {
    soft(from - place, blur) - soft(to - place, blur)
}

/// A line along the edge, from one depth inside it to another.
fn line(edge: f32, from: f32, to: f32) -> f32 {
    let depth = -edge;
    (depth - from + 0.5).clamp(0.0, 1.0) * (to - depth + 0.5).clamp(0.0, 1.0)
}

/// Three values from top to bottom.
fn curve(down: f32, top: f32, middle: f32, bottom: f32) -> f32 {
    if down < 0.5 {
        top + (middle - top) * down * 2.0
    } else {
        middle + (bottom - middle) * (down * 2.0 - 1.0)
    }
}

fn packed(colour: Colour, cover: f32) -> u32 {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    // The colour cannot be brighter than its opacity allows.
    let cover = byte(cover);
    let [red, green, blue] = colour.map(|value| byte(value).min(cover));
    cover << 24 | red << 16 | green << 8 | blue
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: Colour = [0.08, 0.5, 0.24];

    /// Opacity, red, green and blue of a pixel, counted from where the oval begins.
    fn pixel(oval: &Oval, pixels: &[u32], x: usize, y: usize) -> [u32; 4] {
        let pixel = pixels[(oval.top + y) * oval.width + oval.left + x];
        [pixel >> 24, pixel >> 16 & 255, pixel >> 8 & 255, pixel & 255]
    }

    #[test]
    fn the_oval_covers_and_what_is_around_it_does_not() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let mut oval = Oval::new(scale, &Letters::default());
            let (width, height) = oval.size();
            assert_eq!(width, (WIDTH * scale).round() as usize);
            let pixels = oval.draw(&[3.0; BARS], GREEN).to_vec();
            assert_eq!(pixels.len(), oval.width * oval.height);
            assert_eq!(pixel(&oval, &pixels, width / 2, height / 2)[0], 255);
            assert_eq!(pixels[0] >> 24, 0, "nothing in the corner of the picture");
            // The corners are round.
            assert!(pixel(&oval, &pixels, 0, 0)[0] < 128);
        }
    }

    #[test]
    fn dark_glass_lets_a_little_of_the_colour_through() {
        let mut oval = Oval::new(1.25, &Letters::default());
        let (width, height) = oval.size();
        let brightness = |oval: &mut Oval| {
            let pixels = oval.draw(&[3.0; BARS], GREEN).to_vec();
            pixel(oval, &pixels, width / 5, height / 2)
        };
        let [_, red, green, blue] = brightness(&mut oval);
        assert!(red < 30 && green < 30 && blue < 30, "black in front of nothing");
        oval.place(&Behind {
            left: [WHITE; ROWS],
            right: [WHITE; ROWS],
        });
        let [_, red, ..] = brightness(&mut oval);
        assert!((35..80).contains(&red), "smoke in front of white: {red}");
        oval.place(&Behind {
            left: [[1.0, 0.0, 0.0]; ROWS],
            right: [[0.0, 0.0, 1.0]; ROWS],
        });
        let [_, red, _, blue] = brightness(&mut oval);
        assert!(
            red > blue + 15,
            "the left side has the colour of the left: {red} {blue}"
        );
    }

    #[test]
    fn only_the_bars_are_drawn_anew() {
        let mut oval = Oval::new(1.25, &Letters::default());
        let quiet = oval.draw(&[3.0; BARS], GREEN).to_vec();
        let loud = oval.draw(&[17.0; BARS], GREEN).to_vec();
        let changed: Vec<usize> = (0..quiet.len()).filter(|i| quiet[*i] != loud[*i]).collect();
        assert!(changed.len() > 100 && changed.len() < quiet.len() / 4);
        // And nothing of the loud ones is left behind.
        assert_eq!(oval.draw(&[3.0; BARS], GREEN), quiet);
    }

    #[test]
    fn words_make_it_wider() {
        let words = Letters {
            width: 200,
            height: 21,
            cover: vec![255; 200 * 21],
        };
        let mut oval = Oval::new(1.25, &words);
        let (width, height) = oval.size();
        assert!(width > 200 + 70 && height >= 21 + 16);
        let pixels = oval.draw(&[3.0; BARS], GREEN).to_vec();
        let [_, red, ..] = pixel(&oval, &pixels, width / 2, height / 2);
        assert!(red > 200, "white letters: {red}");
    }
}
