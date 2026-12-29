//! The two dot displays. This only says how large, how visible and which colour
//! every dot is. Drawing them is the job of `dot_view.rs` on the desktop, and of
//! `DotsView.kt` and `Dots.tsx` on the phone.
//!
//! Time is counted in frames of a sixteenth of a second, but may be anything
//! in between, so the movement stays smooth at any refresh rate.

use std::f32::consts::TAU;

pub const WIDTH: usize = 57;
pub const HEIGHT: usize = 13;
pub const FPS: f32 = 16.;
/// The cursor's left column.
const CURSOR: usize = 35;
/// Frames until everything but the voice repeats.
pub const LOOP: f32 = 64.;
pub const LINK_LOOP: f32 = 96.;

const EMPTY: f32 = 0.085;

pub const SMALL_WIDTH: usize = 9;
pub const SMALL_HEIGHT: usize = 5;

/// Tiny words without meaning, 64 columns that repeat. The bits are the rows
/// 5 to 8.
const WORDS: [u8; 64] = [
    6, 6, 6, 7, 0, 0, 6, 6, 7, 7, 6, 6, 0, 0, 6, 6, 6, 0, 0, 6, 7, 6, 6, 6, 0, 0, 6, 6, 6, 7, 6, 6,
    14, 0, 0, 6, 7, 0, 0, 6, 6, 7, 6, 14, 0, 0, 6, 6, 6, 7, 0, 0, 6, 7, 6, 7, 7, 7, 0, 0, 6, 6, 6,
    0,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Voice,
    Cursor,
    Text,
    Failed,
    Off,
}

/// The five colours a display uses, as red, green and blue from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colours {
    pub voice: [f32; 3],
    pub cursor: [f32; 3],
    pub text: [f32; 3],
    pub failed: [f32; 3],
    pub off: [f32; 3],
}

impl Colours {
    /// Red, green and blue of each, in the order above.
    pub fn from_flat(parts: &[f32; 15]) -> Self {
        let get = |n: usize| [parts[n * 3], parts[n * 3 + 1], parts[n * 3 + 2]];
        Self {
            voice: get(0),
            cursor: get(1),
            text: get(2),
            failed: get(3),
            off: get(4),
        }
    }

    fn get(&self, ink: Ink) -> [f32; 3] {
        match ink {
            Ink::Voice => self.voice,
            Ink::Cursor => self.cursor,
            Ink::Text => self.text,
            Ink::Failed => self.failed,
            Ink::Off => self.off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    /// Half its width, where 1 is the distance to the next dot.
    pub radius: f32,
    pub alpha: f32,
    pub colour: [f32; 3],
}

impl Dot {
    /// Somewhere between two dots.
    pub fn towards(self, other: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            radius: mix(self.radius, other.radius),
            alpha: mix(self.alpha, other.alpha),
            colour: std::array::from_fn(|i| mix(self.colour[i], other.colour[i])),
        }
    }
}

pub type Grid = [[Dot; WIDTH]; HEIGHT];
/// How much of something is at each dot, from 0 to 1.
type Mask = [[f32; WIDTH]; HEIGHT];

const NOTHING: Mask = [[0.; WIDTH]; HEIGHT];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    Idle,
    Voice,
    Writing,
    Failed,
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Small {
    Voice,
    Writing,
    Failed,
}

impl Scene {
    /// As the phone's Kotlin and TypeScript count them.
    pub fn from_number(number: i32) -> Self {
        match number {
            1 => Self::Voice,
            2 => Self::Writing,
            3 => Self::Failed,
            4 => Self::Link,
            _ => Self::Idle,
        }
    }
}

impl Small {
    pub fn from_number(number: i32) -> Self {
        match number {
            0 => Self::Voice,
            1 => Self::Writing,
            _ => Self::Failed,
        }
    }
}

/// How loud it was `n` frames ago, moving smoothly between measurements.
/// `levels` are the last ones, newest first, and `part` is how much of a frame
/// has passed since the newest came.
pub fn voice_of(levels: &[f32], part: f32) -> impl Fn(f32) -> f32 {
    move |n| {
        let at = (n - part).max(-1.);
        let (whole, part) = (at.floor(), at - at.floor());
        let get = |i: f32| {
            if i < 0. {
                levels.first().copied()
            } else {
                levels.get(i as usize).copied()
            }
            .unwrap_or(0.05)
        };
        get(whole) * (1. - part) + get(whole + 1.) * part
    }
}

/// The large display as plain numbers, row by row: radius, visibility, red,
/// green and blue of each dot.
pub fn flat(scene: Scene, f: f32, part: f32, levels: &[f32], colours: &Colours) -> Vec<f32> {
    let grid = draw(scene, f, colours, &voice_of(levels, part));
    grid.as_flattened()
        .iter()
        .flat_map(|d| [d.radius, d.alpha, d.colour[0], d.colour[1], d.colour[2]])
        .collect()
}

/// The radius of every dot of the small display, row by row.
pub fn flat_small(state: Small, f: f32, part: f32, levels: &[f32]) -> Vec<f32> {
    let voice = voice_of(levels, part);
    // The voice enters on the left here as well.
    draw_small(state, f, &|x| voice(x) * 0.9)
        .as_flattened()
        .to_vec()
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A voice made up of a few waves, for places where nobody speaks.
#[cfg(test)]
fn pretend_level(s: f32) -> f32 {
    let k = TAU * s / 64.;
    (0.44
        + 0.20 * (3. * k + 0.4).sin()
        + 0.34 * (7. * k + 2.1).sin()
        + 0.20 * (12. * k + 4.).sin()
        + 0.10 * (19. * k + 1.).sin())
    .clamp(0.05, 1.15)
}

struct Canvas<'a> {
    grid: Grid,
    colours: &'a Colours,
}

impl<'a> Canvas<'a> {
    fn new(colours: &'a Colours) -> Self {
        let row = std::array::from_fn(|x| {
            let x = x as f32;
            Dot {
                radius: EMPTY,
                alpha: 0.34 * (0.35 + 0.65 * smooth(-1., 5., x) * (1. - smooth(51., 57., x))),
                colour: colours.off,
            }
        });
        Self {
            grid: [row; HEIGHT],
            colours,
        }
    }

    fn put(&mut self, mask: &Mask, size: f32, ink: Ink, alpha: f32) {
        let colour = self.colours.get(ink);
        for (dots, amounts) in self.grid.iter_mut().zip(mask) {
            for (dot, amount) in dots.iter_mut().zip(amounts) {
                let m = amount.clamp(0., 1.);
                let w = (m * 2.2).min(1.);
                dot.radius = dot.radius.max(EMPTY + (size - EMPTY) * m);
                dot.alpha = dot.alpha.max(alpha * (m * 2.4).min(1.));
                dot.colour = std::array::from_fn(|i| dot.colour[i] * (1. - w) + colour[i] * w);
            }
        }
    }

    fn cursor(&mut self, ink: Ink, on: f32) {
        let mut mask = NOTHING;
        for row in &mut mask[3..10] {
            row[CURSOR..CURSOR + 2].fill(on);
        }
        self.put(&mask, 0.46, ink, 1.);
    }
}

/// Words on their way to the right, fading out at the edge.
fn words(f: f32) -> Mask {
    let at = |column: i32, row: usize| {
        let bits = WORDS[column.rem_euclid(64) as usize];
        f32::from((5..=8).contains(&row) && bits & (1 << (row.max(5) - 5)) != 0)
    };
    let whole = f.floor();
    let part = f - whole;
    let mut mask = NOTHING;
    for (y, row) in mask.iter_mut().enumerate() {
        for (x, m) in row.iter_mut().enumerate().skip(CURSOR + 3) {
            let column = x as i32 - (CURSOR as i32 + 3) - whole as i32;
            let amount = at(column, y) * (1. - part) + at(column - 1, y) * part;
            *m = amount * (1. - smooth(WIDTH as f32 - 9., WIDTH as f32 + 1., x as f32));
        }
    }
    mask
}

/// `level(n)` is how loud it was `n` frames ago, from 0.05 to 1.15.
fn voice(canvas: &mut Canvas, level: &dyn Fn(f32) -> f32) {
    let mut mask = NOTHING;
    for x in 0..CURSOR {
        let c = x as f32;
        let cursor = CURSOR as f32;
        let loud =
            level(c) * (1. - 0.72 * smooth(cursor - 13., cursor - 1., c)) * smooth(-1., 8., c);
        let half = 0.55 + 6.8 * loud;
        for (y, row) in mask.iter_mut().enumerate() {
            let away = (y as f32 - 6.).abs() / half;
            row[x] = (1.05 - 0.95 * away.powf(1.25)).clamp(0., 1.) * smooth(-1., 4., c);
        }
    }
    canvas.put(&mask, 0.47, Ink::Voice, 1.);
    canvas.cursor(Ink::Cursor, 1.);
}

fn idle(canvas: &mut Canvas, f: f32) {
    let k = TAU * f / 64.;
    let mut mask = NOTHING;
    for (x, m) in mask[6].iter_mut().enumerate().take(CURSOR - 1).skip(2) {
        *m = 0.42 + 0.22 * (x as f32 / 4.2 - 2. * k).sin();
    }
    canvas.put(&mask, 0.40, Ink::Voice, 0.8);
    canvas.cursor(Ink::Cursor, 0.45 + 0.55 * (0.5 + 0.5 * (2. * k).cos()));
}

fn writing(canvas: &mut Canvas, f: f32) {
    let mut mask = NOTHING;
    for x in 2..CURSOR - 1 {
        let c = x as f32;
        let m = (0.5 + 0.4 * (TAU * (c - 2. * f) / 16.).sin()) * smooth(1., 7., c);
        mask[6][x] = m;
        mask[5][x] = m * 0.35;
        mask[7][x] = m * 0.35;
    }
    canvas.put(&mask, 0.42, Ink::Text, 1.);
    canvas.put(&words(2. * f), 0.42, Ink::Text, 1.);
    canvas.cursor(Ink::Cursor, 1.);
}

fn failed(canvas: &mut Canvas) {
    let mut mask = NOTHING;
    mask[6][2..CURSOR - 1].fill(0.8);
    mask[6][18..24].fill(0.);
    mask[5][17] = 0.8;
    mask[7][24] = 0.8;
    canvas.put(&mask, 0.36, Ink::Failed, 1.);
    canvas.cursor(Ink::Failed, 1.);
}

/// A bubble with a voice in it goes to the other computer, and one with text
/// comes back.
fn link(canvas: &mut Canvas, f: f32) {
    let t = f / LINK_LOOP;
    let mut line = NOTHING;
    for (x, m) in line[5].iter_mut().enumerate() {
        *m = 0.34 * smooth(-1., 3., x as f32) * (1. - smooth(53., 57., x as f32));
    }
    let (u, sound) = if t < 0.47 {
        (t / 0.47, true)
    } else if (0.5..0.97).contains(&t) {
        ((t - 0.5) / 0.47, false)
    } else {
        return canvas.put(&line, 0.40, Ink::Off, 0.9);
    };
    let k = smooth(0., 0.12, u) * (1. - smooth(0.9, 1., u));
    let gone = 46. * (smooth(0., 1., u) * 0.35 + u * 0.65);
    // Bubbles have details one dot wide, so they move from dot to dot.
    let middle = if sound { 5. + gone } else { 51. - gone }.round_ties_even();
    let tail = if sound { -1. } else { 1. };
    if k > 0.05 {
        for (x, m) in line[5].iter_mut().enumerate() {
            if (x as f32 - middle).abs() <= 7. * k {
                *m = 0.;
            }
        }
    }
    canvas.put(&line, 0.40, Ink::Off, 0.9);
    if k <= 0.05 {
        return;
    }
    let (wide, high, round) = (6.4 * k, 4.6 * k, 3.6 * k);
    let mut mask = NOTHING;
    for (y, row) in mask.iter_mut().enumerate() {
        let down = y as f32 - 5.4;
        let line = y as i32 - 5;
        for (x, m) in row.iter_mut().enumerate() {
            let across = x as f32 - middle;
            let corner = (across.abs() - wide + round)
                .max(0.)
                .hypot((down.abs() - high + round).max(0.));
            *m = (0.62 - (corner - round)).clamp(0., 1.) * (k * 1.6).min(1.);
            if k <= 0.9 {
                continue;
            }
            let column = across as i32;
            if [(5, 4.), (5, 5.), (6, 5.)].contains(&(line, across * tail)) {
                *m = 0.95;
            }
            let hole = if sound {
                [(-4, 0), (-2, 2), (0, 1), (2, 3), (4, 1)]
                    .iter()
                    .any(|(c, half)| column == *c && line.abs() <= *half)
            } else {
                (column.abs() <= 4 && line == -1) || ((-4..=1).contains(&column) && line == 1)
            };
            if hole {
                *m = 0.;
            }
        }
    }
    canvas.put(&mask, 0.47, if sound { Ink::Voice } else { Ink::Text }, 1.);
}

/// One picture. `level(n)` is how loud it was `n` frames ago; only the voice
/// needs it.
pub fn draw(scene: Scene, f: f32, colours: &Colours, level: &dyn Fn(f32) -> f32) -> Grid {
    let mut canvas = Canvas::new(colours);
    match scene {
        Scene::Idle => idle(&mut canvas, f),
        Scene::Voice => voice(&mut canvas, level),
        Scene::Writing => writing(&mut canvas, f),
        Scene::Failed => failed(&mut canvas),
        Scene::Link => link(&mut canvas, f),
    }
    canvas.grid
}

pub type SmallGrid = [[f32; SMALL_WIDTH]; SMALL_HEIGHT];

/// The voice of the small display when there is no microphone to ask.
#[cfg(test)]
fn pretend_small(f: f32, x: f32) -> f32 {
    let t = TAU * f / 64.;
    0.55 + 0.33 * (4. * t - x * 0.9).sin()
        + 0.27 * (7. * t + x * 1.7 + 1.).sin()
        + 0.15 * (11. * t - x * 2.3).sin()
}

/// The radius of every dot of the small display. Empty ones aren't drawn.
pub fn draw_small(state: Small, f: f32, level: &dyn Fn(f32) -> f32) -> SmallGrid {
    let t = TAU * f / 64.;
    std::array::from_fn(|y| {
        let away = (y as f32 - 2.).abs();
        std::array::from_fn(|x| {
            let x = x as f32;
            let on_line = f32::from(away == 0.);
            match state {
                Small::Voice => {
                    let shape = 0.55 + 0.45 * ((x - 4.) / 4. * 1.25).cos();
                    let half = 0.35 + 2.5 * level(x).clamp(0., 1.1) * shape;
                    0.42 * (half - away + 0.45).clamp(0., 1.)
                }
                Small::Writing => {
                    let pulse = (3. * t - x * TAU / 9.).cos().clamp(0., 1.);
                    on_line * (0.15 + 0.27 * pulse * pulse)
                }
                Small::Failed => on_line * 0.2,
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_gets_the_same_dots() {
        let levels = [0.9, 0.4, 0.2];
        let grid = draw(Scene::Voice, 3., &DARK, &voice_of(&levels, 0.5));
        let flat = flat(Scene::from_number(1), 3., 0.5, &levels, &DARK);
        assert_eq!(flat.len(), WIDTH * HEIGHT * 5);
        let dot = grid[6][20];
        let at = (6 * WIDTH + 20) * 5;
        assert_eq!(flat[at..at + 2], [dot.radius, dot.alpha]);
        assert_eq!(flat[at + 2..at + 5], dot.colour);
        assert_eq!(flat_small(Small::from_number(1), 3., 0., &[]).len(), 45);
    }

    const DARK: Colours = Colours {
        voice: rgb(247, 243, 236),
        cursor: rgb(116, 221, 162),
        text: rgb(160, 201, 255),
        failed: rgb(255, 127, 117),
        off: rgb(154, 150, 165),
    };

    const fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
        [r as f32 / 255., g as f32 / 255., b as f32 / 255.]
    }

    /// The design came with a small Python program. Its output for a number
    /// of frames, every seventh dot, is in `dots_reference.txt`.
    #[test]
    fn every_scene_looks_like_the_design() {
        let mut checked = 0;
        for line in include_str!("dots_reference.txt").lines() {
            let mut words = line.split(' ');
            let name = words.next().unwrap();
            let f: f32 = words.next().unwrap().parse().unwrap();
            let expected: Vec<Vec<f32>> = words
                .map(|w| w.split(',').map(|n| n.parse().unwrap()).collect())
                .collect();
            let drawn: Vec<Vec<f32>> = if let Some(state) = name.strip_prefix("mini-") {
                let state = match state {
                    "voice" => Small::Voice,
                    "writing" => Small::Writing,
                    _ => Small::Failed,
                };
                draw_small(state, f, &|x| pretend_small(f, x))
                    .as_flattened()
                    .iter()
                    .map(|r| vec![*r])
                    .collect()
            } else {
                let scene = match name {
                    "voice" => Scene::Voice,
                    "idle" => Scene::Idle,
                    "writing" => Scene::Writing,
                    "failed" => Scene::Failed,
                    _ => Scene::Link,
                };
                draw(scene, f, &DARK, &|n| pretend_level(n - f))
                    .as_flattened()
                    .iter()
                    .step_by(7)
                    .map(|d| vec![d.radius, d.alpha, d.colour[0], d.colour[2]])
                    .collect()
            };
            assert_eq!(drawn.len(), expected.len());
            for (i, (a, b)) in drawn.iter().zip(&expected).enumerate() {
                for (a, b) in a.iter().zip(b) {
                    assert!(
                        (a - b).abs() < 0.004,
                        "{name} {f}, dot {i}: {drawn:?}",
                        drawn = (a, b)
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 2000);
    }

    #[test]
    fn recording_never_shows_words() {
        let grid = draw(Scene::Voice, 12., &DARK, &|_| 1.);
        let empty = draw(Scene::Failed, 0., &DARK, &|_| 0.);
        for (row, other) in grid.iter().zip(&empty) {
            assert_eq!(row[CURSOR + 2..], other[CURSOR + 2..]);
        }
    }
}
