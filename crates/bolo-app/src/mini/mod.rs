//! The mini, drawn by Bolo itself: a small oval of dark glass with a few bars
//! that go up and down with the voice. Their colour says the rest: green while
//! somebody speaks, blue while the words are being written, red when something
//! went wrong.
//!
//! It has a thread of its own, which sleeps while there is nothing to see. Its
//! window exists only while the mini is on the screen.

mod look;

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use bolo_platform::pane::{self, Letters, Pane, Screen};

use look::{Behind, Colour, Oval, BARS, BARS_BESIDE_WORDS};

/// Between two pictures. The voice is measured as often.
const FRAME: Duration = Duration::from_millis(33);
/// Between two looks at the colours beside it.
const LOOK_AGAIN: Duration = Duration::from_millis(300);
/// How long it takes to come and to go.
const FADE: Duration = Duration::from_millis(150);
/// From the edge of the screen, in units of the design.
const MARGIN: f32 = 7.0;
/// Heights of a bar: a dot, and as loud as it gets.
const REST: f32 = 3.0;
const FULL: f32 = 17.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Listening,
    Working,
    Problem,
    /// Something to know, and nothing wrong.
    Note,
}

impl Look {
    /// Dark colours, as in ui/styles/designs.css.
    fn tone(self) -> Colour {
        let colour: [u8; 3] = match self {
            Self::Listening => [21, 128, 61],
            Self::Working => [29, 78, 216],
            Self::Problem => [207, 32, 32],
            Self::Note => [139, 146, 154],
        };
        colour.map(|value| f32::from(value) / 255.0)
    }
}

/// How the user wants it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Place {
    pub at_bottom: bool,
    /// Let the colours of the screen through.
    pub is_clear: bool,
}

enum Command {
    Appear(Place),
    Change(Look),
    Finish(Duration),
    Say(Words, Place),
    Level(f32),
    Demonstrate(Place),
    Vanish,
}

struct Words {
    text: String,
    look: Look,
    until: Instant,
}

pub struct Mini {
    commands: Sender<Command>,
}

impl Mini {
    /// `on_screen` is told when it appears and when it is gone.
    pub fn start(on_screen: impl Fn(bool) + Send + 'static) -> Self {
        let (commands, inbox) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("bolo-mini".into())
            .spawn(move || {
                while let Ok(command) = inbox.recv() {
                    let mut scene = Scene::default();
                    scene.take(command);
                    if scene.is_wanted() {
                        on_screen(true);
                        perform(&mut scene, &inbox);
                        on_screen(false);
                    }
                }
            });
        Self { commands }
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Somebody is about to speak.
    pub fn appear(&self, place: Place) {
        self.send(Command::Appear(place));
    }

    /// How loud it is, from 0 to 1.
    pub fn level(&self, level: f32) {
        self.send(Command::Level(level));
    }

    /// The dictation goes on like this. If the user has sent the mini away, it
    /// stays away.
    pub fn change(&self, look: Look) {
        self.send(Command::Change(look));
    }

    /// The dictation is over. The bars come to rest and are gone after `delay`.
    pub fn finish(&self, delay: Duration) {
        self.send(Command::Finish(delay));
    }

    /// Words beside the bars for a while. A dictation is seen again afterwards.
    pub fn say(&self, text: &str, look: Look, time: Duration, place: Place) {
        let words = Words {
            text: text.to_owned(),
            look,
            until: Instant::now() + time,
        };
        self.send(Command::Say(words, place));
    }

    /// What it looks like at work, for the settings. Nobody is listening.
    pub fn demonstrate(&self, place: Place) {
        self.send(Command::Demonstrate(place));
    }

    /// Go away at once, whatever it shows.
    pub fn vanish(&self) {
        self.send(Command::Vanish);
    }
}

/// What it shows and for how long.
#[derive(Default)]
struct Scene {
    /// Until the dictation is over.
    dictation: Option<Look>,
    /// It is over, and gone at this moment.
    over: Option<Instant>,
    words: Option<Words>,
    demonstration: Option<Instant>,
    level: f32,
    place: Place,
}

impl Scene {
    fn take(&mut self, command: Command) {
        if !matches!(command, Command::Level(_)) {
            self.demonstration = None;
        }
        match command {
            Command::Appear(place) => {
                *self = Self {
                    dictation: Some(Look::Listening),
                    level: self.level,
                    place,
                    ..Self::default()
                };
            }
            Command::Demonstrate(place) => {
                self.take(Command::Appear(place));
                self.demonstration = Some(Instant::now());
            }
            Command::Change(look) => self.dictation = self.dictation.map(|_| look),
            Command::Finish(delay) => self.over = Some(Instant::now() + delay),
            Command::Say(words, place) => {
                self.words = Some(words);
                self.place = place;
            }
            Command::Level(level) => self.level = level,
            Command::Vanish => {
                self.dictation = None;
                self.words = None;
            }
        }
    }

    fn tick(&mut self, now: Instant) {
        /// The same as in ui/scripts/overlay.js.
        const SPEAKS: f32 = 2.5;
        const WORKS: f32 = 4.0;
        if let Some(begun) = self.demonstration {
            let seconds = now.duration_since(begun).as_secs_f32();
            self.level = loudness(seconds);
            self.dictation = match seconds {
                ..SPEAKS => Some(Look::Listening),
                ..WORKS => Some(Look::Working),
                _ => None,
            };
        }
        if self.over.is_some_and(|moment| now >= moment) {
            self.over = None;
            self.dictation = None;
        }
        if self.words.as_ref().is_some_and(|words| now >= words.until) {
            self.words = None;
        }
    }

    fn is_wanted(&self) -> bool {
        self.dictation.is_some() || self.words.is_some()
    }

    /// What the bars do, or nothing when they come to rest.
    fn look(&self) -> Option<Look> {
        match &self.words {
            Some(words) => Some(words.look),
            None => self.dictation.filter(|_| self.over.is_none()),
        }
    }
}

/// Loudness that rises and falls like speech; also in ui/scripts/voice.js.
fn loudness(seconds: f32) -> f32 {
    (0.55 + 0.35 * (seconds * 5.1).sin() + 0.25 * (seconds * 13.7).sin()).clamp(0.05, 1.0)
}

/// From the first picture until it is out of sight again.
fn perform(scene: &mut Scene, inbox: &Receiver<Command>) {
    let (Some(mut pane), Some(screen)) = (Pane::new(), pane::screen_in_use()) else {
        return;
    };
    let is_calm = pane::prefers_calm();
    let mut bars = Bars::new(scene.look(), is_calm);
    let mut oval = Oval::new(screen.scale, &Letters::default());
    let mut spoken = String::new();
    let mut behind = Behind::default();
    let mut looked: Option<Instant> = None;
    let mut drawn = None;
    let mut shown = 0.0f32;
    let mut last = Instant::now();
    loop {
        inbox.try_iter().for_each(|command| scene.take(command));
        let now = Instant::now();
        scene.tick(now);
        let step = now.duration_since(last).as_secs_f32().min(0.05);
        last = now;

        let is_wanted = scene.is_wanted();
        let change = step / FADE.as_secs_f32();
        shown = (shown + if is_wanted { change } else { -change }).clamp(0.0, 1.0);
        if !is_wanted && shown == 0.0 {
            return;
        }

        // On its way out it keeps its words.
        let words = scene.words.as_ref().map_or("", |words| &words.text);
        if is_wanted && words != spoken {
            words.clone_into(&mut spoken);
            oval = Oval::new(screen.scale, &written(words, screen.scale));
            oval.place(&behind);
            bars.count = if words.is_empty() { BARS } else { BARS_BESIDE_WORDS };
            drawn = None;
        }

        // Beside words the oval is wide, and there is less to see next to it.
        let is_due = looked.is_none_or(|moment| spoken.is_empty() && moment.elapsed() >= LOOK_AGAIN);
        if is_due {
            looked = Some(now);
            let seen = scene.place.is_clear.then(|| beside(&oval, &screen, scene.place));
            let seen = seen.flatten().unwrap_or_default();
            if seen != behind {
                behind = seen;
                oval.place(&behind);
                drawn = None;
            }
        }

        bars.move_on(step, scene.look(), scene.level);
        let opacity = shown * (2.0 - shown);
        let picture = (bars.picture(screen.scale), (opacity * 255.0) as u8);
        if drawn != Some(picture) {
            drawn = Some(picture);
            // It slides in from the edge of the screen.
            let slide = if is_calm { 0.0 } else { MARGIN * (opacity - 1.0) };
            let place = corner(&oval, &screen, scene.place, slide);
            let width = oval.width;
            pane.show(oval.draw(&bars.heights(), bars.tone), width, place, opacity);
        }
        pane.rest(FRAME);
    }
}

fn written(words: &str, scale: f32) -> Letters {
    pane::letters(
        words,
        look::FONT_SIZE * scale,
        (look::ROOM_FOR_WORDS * scale) as usize,
    )
}

/// Where the picture goes, in pixels. `slide` moves the oval away from the edge
/// of the screen, or towards it if it is negative.
fn corner(oval: &Oval, screen: &Screen, place: Place, slide: f32) -> (i32, i32) {
    let margin = ((MARGIN + slide) * screen.scale).round() as i32;
    let (width, height) = oval.size();
    let left = screen.left + (screen.width - width as i32) / 2;
    let top = if place.at_bottom {
        screen.top + screen.height - margin - height as i32
    } else {
        screen.top + margin
    };
    (left - oval.left as i32, top - oval.top as i32)
}

/// The colours left and right of the oval. What is right behind it, it hides
/// from Bolo as well. But most of what is on a screen goes on sideways, as title
/// bars, toolbars and text do.
fn beside(oval: &Oval, screen: &Screen, place: Place) -> Option<Behind> {
    /// How far to look, in units of the design. Next to the oval is its shadow.
    const REACH: f32 = 44.0;
    const COLUMN: f32 = 8.0;
    /// So many columns count on each side.
    const USED: usize = 3;
    let (width, height) = oval.size();
    let (left, top) = corner(oval, screen, place, 0.0);
    let reach = (REACH * screen.scale) as i32;
    let area = (
        left + oval.left as i32 - reach,
        top + oval.top as i32,
        width as i32 + 2 * reach,
        height as i32,
    );
    let columns = (area.2 as f32 / (COLUMN * screen.scale)).round() as usize;
    let pixels = pane::pixels(area, columns as u32, look::ROWS as u32)?;
    let mut behind = Behind::default();
    for (row, colours) in pixels.chunks_exact(columns).enumerate() {
        behind.left[row] = vivid(&colours[..USED]);
        behind.right[row] = vivid(&colours[columns - USED..]);
    }
    Some(behind)
}

/// The average, with stronger colours: most of them is lost behind dark glass.
fn vivid(pixels: &[[u8; 3]]) -> Colour {
    const SATURATION: f32 = 1.9;
    let sum = |i: usize| pixels.iter().map(|pixel| f32::from(pixel[i])).sum::<f32>();
    let colour: Colour = std::array::from_fn(|i| sum(i) / (255.0 * pixels.len() as f32));
    let brightness = 0.299 * colour[0] + 0.587 * colour[1] + 0.114 * colour[2];
    colour.map(|value| (brightness + (value - brightness) * SATURATION).clamp(0.0, 1.0))
}

/// The bars, which follow the voice; also in ui/scripts/mini.js.
struct Bars {
    count: usize,
    tone: Colour,
    is_calm: bool,
    time: f32,
    level: f32,
    /// How much is seen of the wave at work, and of the still picture for a
    /// problem.
    work: f32,
    alarm: f32,
}

impl Bars {
    fn new(look: Option<Look>, is_calm: bool) -> Self {
        Self {
            count: BARS,
            tone: look.unwrap_or(Look::Listening).tone(),
            is_calm,
            time: 0.0,
            level: 0.0,
            work: 0.0,
            alarm: 0.0,
        }
    }

    /// Without a `look` they come to rest in the colour they have.
    fn move_on(&mut self, step: f32, look: Option<Look>, level: f32) {
        /// The part of the way that is done in this step.
        fn part(step: f32, speed: f32) -> f32 {
            1.0 - (-step * speed).exp()
        }
        let is = |wanted: Look| if look == Some(wanted) { 1.0 } else { 0.0 };
        self.time += step;
        // Up at once and gently down, as an ear hears it.
        let goal = level * is(Look::Listening);
        self.level += (goal - self.level) * part(step, if goal > self.level { 30.0 } else { 9.0 });
        self.work += (is(Look::Working) - self.work) * part(step, 10.0);
        self.alarm += (is(Look::Problem) - self.alarm) * part(step, 12.0);
        if let Some(look) = look {
            for (now, goal) in self.tone.iter_mut().zip(look.tone()) {
                *now += (goal - *now) * part(step, 14.0);
            }
        }
    }

    /// In units of the design.
    fn heights(&self) -> [f32; BARS] {
        std::array::from_fn(|index| REST + (FULL - REST) * self.height(index as f32))
    }

    /// From 0 to 1.
    fn height(&self, index: f32) -> f32 {
        let middle = (self.count - 1) as f32 / 2.0;
        let place = (index - middle) / (middle + 1.0);
        // Every bar has a rhythm of its own, and those in the middle go highest.
        let rhythm = 0.66 + 0.34 * (self.time * (8.0 + (index * 5.0) % 7.0) + index * 2.4).sin();
        let voice = self.level.powf(0.8) * rhythm * (1.0 - 0.6 * place * place);
        // At work, one calm wave after the other goes from left to right.
        let wave = if self.is_calm {
            0.3
        } else {
            0.55 * (self.time * 6.0 - index * 0.7).sin().max(0.0).powi(2)
        };
        // A problem stands still.
        let still = 0.85 * (1.0 - place.abs() * 1.15).max(0.0);
        voice.max(wave * self.work).max(still * self.alarm)
    }

    /// What can be told apart on the screen: heights in quarters of a pixel, and
    /// the colour. While that stays the same, nothing has to be drawn.
    fn picture(&self, scale: f32) -> ([u16; BARS], [u8; 3]) {
        (
            self.heights().map(|height| (height * scale * 4.0).round() as u16),
            self.tone.map(|value| (value * 255.0).round() as u8),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place {
        at_bottom: false,
        is_clear: true,
    };

    fn words(time: Duration) -> Command {
        let words = Words {
            text: "Email".into(),
            look: Look::Note,
            until: Instant::now() + time,
        };
        Command::Say(words, PLACE)
    }

    #[test]
    fn a_dictation_is_seen_again_after_a_few_words() {
        let mut scene = Scene::default();
        scene.take(Command::Appear(PLACE));
        scene.take(words(Duration::from_secs(1)));
        scene.tick(Instant::now());
        assert_eq!(scene.look(), Some(Look::Note));
        scene.tick(Instant::now() + Duration::from_secs(2));
        assert_eq!(scene.look(), Some(Look::Listening));
    }

    #[test]
    fn it_comes_to_rest_before_it_leaves() {
        let mut scene = Scene::default();
        scene.take(Command::Appear(PLACE));
        scene.take(Command::Change(Look::Working));
        scene.take(Command::Finish(Duration::from_millis(400)));
        scene.tick(Instant::now());
        assert!(scene.is_wanted() && scene.look().is_none());
        scene.tick(Instant::now() + Duration::from_secs(1));
        assert!(!scene.is_wanted());
        // Words that belong to the end stay longer.
        scene.take(Command::Appear(PLACE));
        scene.take(words(Duration::from_secs(3)));
        scene.take(Command::Finish(Duration::ZERO));
        scene.tick(Instant::now() + Duration::from_secs(1));
        assert_eq!(scene.look(), Some(Look::Note));
        scene.tick(Instant::now() + Duration::from_secs(4));
        assert!(!scene.is_wanted());
    }

    #[test]
    fn once_sent_away_only_something_new_brings_it_back() {
        let mut scene = Scene::default();
        scene.take(Command::Appear(PLACE));
        scene.take(words(Duration::from_secs(3)));
        scene.take(Command::Vanish);
        // The dictation that was stopped goes on for a moment, unseen.
        scene.take(Command::Change(Look::Working));
        scene.take(Command::Level(0.5));
        scene.tick(Instant::now());
        assert!(!scene.is_wanted());
        scene.take(Command::Appear(PLACE));
        assert!(scene.is_wanted());
    }

    #[test]
    fn a_dictation_ends_a_demonstration() {
        let mut scene = Scene::default();
        scene.take(Command::Demonstrate(PLACE));
        scene.tick(Instant::now());
        assert!(scene.level > 0.0);
        scene.tick(Instant::now() + Duration::from_secs(3));
        assert_eq!(scene.look(), Some(Look::Working));
        scene.take(Command::Appear(PLACE));
        scene.tick(Instant::now() + Duration::from_secs(9));
        assert_eq!(scene.look(), Some(Look::Listening));
    }

    #[test]
    fn silence_needs_no_new_pictures() {
        let mut bars = Bars::new(Some(Look::Listening), false);
        let picture = bars.picture(1.25);
        for _ in 0..90 {
            bars.move_on(0.033, Some(Look::Listening), 0.0);
        }
        assert_eq!(picture, bars.picture(1.25));
        assert_eq!(bars.heights(), [REST; BARS]);
        bars.move_on(0.033, Some(Look::Listening), 0.8);
        assert_ne!(picture, bars.picture(1.25));
        assert!(bars.heights().iter().all(|height| (REST..=FULL).contains(height)));
    }

    #[test]
    fn colours_get_stronger_and_grey_stays_grey() {
        assert!(vivid(&[[128; 3], [126; 3]])
            .iter()
            .all(|value| (value - 0.498).abs() < 0.01));
        let [red, green, blue] = vivid(&[[200, 120, 60]]);
        assert!(red > 0.8 && green < 0.5 && blue < 0.2);
    }
}
