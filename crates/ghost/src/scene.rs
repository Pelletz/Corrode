//! The scenes: what the stage shows at a given time.
//!
//! Every scene is built the same way: shadow, ghost, props. The ghost always
//! comes from [`sprites::ghost`], so it can't look different anywhere.
//!
//! Animation runs in "frames" of the pixel art (about 8-12 per second, like
//! classic sprites); the app still redraws smoothly, only the pixel picture
//! changes in steps.

use crate::sprites::{self, Eyes, Px, SIGN};
use crate::{STAGE_H, STAGE_W};

/// Where the ghost stands when it doesn't move.
pub const GHOST_X: i32 = 2;
pub const GHOST_Y: i32 = 5;
/// The row below the ghost's feet, for its shadow. Nothing else goes there.
const FLOOR: i32 = 13;

/// Laptop position: right of the ghost.
const LAPTOP_X: i32 = 10;

/// How long the one-off scenes take, in seconds.
pub const IDEA_TIME: f32 = 0.9;
pub const LAPTOP_OUT_TIME: f32 = 0.6;
pub const LAPTOP_IN_TIME: f32 = 0.6;
pub const DONE_TIME: f32 = 1.0;
pub const FAILED_TIME: f32 = 1.0;
pub const DECLINED_TIME: f32 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scene {
    /// Waiting: floats, blinks, looks around now and then. Loops.
    Idle,
    /// No connection: eyes closed, "z z". Loops.
    Sleeping,
    /// Something is loading: the ghost tipples. Loops.
    Walking,
    /// A thought bubble with dots. Loops.
    Thinking,
    /// A bulb lights up above its head. Once.
    Idea,
    /// The laptop comes up and opens. Once.
    LaptopOut,
    /// Typing on the laptop: text appears on the screen. Loops.
    Typing,
    /// The laptop shows a terminal running a command. Loops.
    Terminal,
    /// The laptop closes and goes away. Once.
    LaptopIn,
    /// A happy hop with sparkles. Once.
    Done,
    /// A shake with a red "!". Once.
    Failed,
    /// Holds up a sign with a "?": Codex waits for the user's answer. Loops.
    Asking,
    /// Shakes its head, looking left and right: the user said no. Once.
    Declined,
}

impl Scene {
    /// How long a one-off scene lasts; `None` for scenes that loop.
    pub fn duration(self) -> Option<f32> {
        match self {
            Scene::Idea => Some(IDEA_TIME),
            Scene::LaptopOut => Some(LAPTOP_OUT_TIME),
            Scene::LaptopIn => Some(LAPTOP_IN_TIME),
            Scene::Done => Some(DONE_TIME),
            Scene::Failed => Some(FAILED_TIME),
            Scene::Declined => Some(DECLINED_TIME),
            _ => None,
        }
    }
}

/// Collects pixels and drops whatever falls off the stage.
struct Canvas {
    px: Vec<Px>,
}

impl Canvas {
    fn put(&mut self, x: i32, y: i32, c: char) {
        if let Some(color) = sprites::color(c) {
            self.put_rgba(x, y, color);
        }
    }

    fn put_rgba(&mut self, x: i32, y: i32, color: sprites::Rgba) {
        if (0..STAGE_W).contains(&x) && (0..STAGE_H).contains(&y) {
            self.px.push(Px { x, y, color });
        }
    }

    /// Draw a sprite; with `above_floor`, rows at or below the floor are cut
    /// off (the laptop slides up "from under the desk").
    fn sprite(&mut self, rows: &[&str], x: i32, y: i32, above_floor: bool) {
        for (r, line) in rows.iter().enumerate() {
            let yy = y + r as i32;
            if above_floor && yy >= FLOOR {
                continue;
            }
            for (c, ch) in line.chars().enumerate() {
                self.put(x + c as i32, yy, ch);
            }
        }
    }

    /// The ghost, moved by (dx, dy), with a shadow that shrinks as it rises.
    fn ghost(&mut self, eyes: Eyes, step: bool, dx: i32, dy: i32) {
        let lift = (-dy).clamp(0, 2);
        for x in (GHOST_X + 1 + lift)..(GHOST_X + 7 - lift) {
            self.put_rgba(x + dx, FLOOR, sprites::SHADOW);
        }
        self.px
            .extend(sprites::ghost(eyes, step, GHOST_X + dx, GHOST_Y + dy));
    }

    /// The laptop. `lid` = how many rows of the screen are up (0 = closed,
    /// 5 = open), `dy` moves it down (to slide it in and out).
    fn laptop(&mut self, lid: i32, dy: i32) {
        self.sprite(&sprites::KEYBOARD, LAPTOP_X, 11 + dy, true);
        if lid <= 0 {
            // Closed: the lid lies flat on the keyboard.
            self.sprite(&["sssssss"], LAPTOP_X + 1, 10 + dy, true);
            return;
        }
        let lid = lid.min(5);
        let top = 11 - lid + dy;
        for row in 0..lid {
            let y = top + row;
            let edge = row == 0 || row == lid - 1;
            for col in 0..7 {
                let side = col == 0 || col == 6;
                let c = if edge || side { 's' } else { 'd' };
                self.put(LAPTOP_X + 1 + col, y, c);
            }
        }
    }
}

/// Frame number at `fps` frames per second.
fn frame(t: f32, fps: f32) -> i32 {
    (t.max(0.0) * fps) as i32
}

/// A small, stable "random" number for frame `n` (no randomness needed).
fn wiggle(n: i32) -> i32 {
    ((n.wrapping_mul(1103515245).wrapping_add(12345)) >> 8).rem_euclid(1 << 15)
}

/// Blink for a moment every few seconds. `offset` keeps blinks out of sync.
fn blinking(t: f32, every: f32, offset: f32) -> bool {
    (t + offset).rem_euclid(every) > every - 0.14
}

/// Draw `scene` at time `t` (seconds since the scene started).
pub fn render(scene: Scene, t: f32) -> Vec<Px> {
    let mut c = Canvas { px: Vec::new() };
    match scene {
        Scene::Idle => {
            let bob = if frame(t, 2.0) % 2 == 1 { -1 } else { 0 };
            let eyes = if blinking(t, 3.4, 0.0) {
                Eyes::Closed
            } else if (t % 6.0) > 4.2 && (t % 6.0) < 4.9 {
                Eyes::Left
            } else {
                Eyes::Right
            };
            c.ghost(eyes, bob == -1, 0, bob);
        }
        Scene::Sleeping => {
            let bob = if frame(t, 1.0) % 2 == 1 { -1 } else { 0 };
            c.ghost(Eyes::Closed, false, 0, bob);
            // Two "z" drifting up and to the right, one after the other.
            for k in 0..2 {
                let p = ((t + k as f32 * 0.9) % 1.8) / 1.8;
                let step = (p * 4.0) as i32;
                c.sprite(&sprites::ZED, 10 + step, 4 - step, false);
            }
        }
        Scene::Walking => {
            let n = frame(t, 7.0);
            c.ghost(Eyes::Right, n % 2 == 1, 0, if n % 2 == 1 { -1 } else { 0 });
        }
        Scene::Thinking => {
            let bob = if frame(t, 1.6) % 2 == 1 { -1 } else { 0 };
            let eyes = if blinking(t, 3.0, 1.0) {
                Eyes::Closed
            } else {
                Eyes::UpRight
            };
            c.ghost(eyes, false, 0, bob);
            // The trail appears first, then the bubble.
            if t >= 0.08 {
                c.put(10, 6, 'b');
            }
            if t >= 0.16 {
                c.put(11, 5, 'b');
            }
            if t >= 0.24 {
                c.sprite(&sprites::BUBBLE, 11, 0, false);
                // 0, 1, 2, 3 dots, again and again.
                let dots = frame(t - 0.24, 3.3) % 4;
                for d in 0..dots {
                    c.put(13 + d * 2, 2, 'o');
                }
            }
        }
        Scene::Idea => {
            // A little jump of joy, then stand still under the bulb.
            let dy = match frame(t, 10.0) {
                1..=2 => -1,
                _ => 0,
            };
            c.ghost(Eyes::UpRight, false, 0, dy);
            let lit = t >= 0.12;
            if lit {
                c.sprite(&sprites::BULB, 4, 0, false);
                if frame(t, 8.0) % 2 == 0 {
                    for (x, y) in [(2, 1), (9, 1), (3, 3), (8, 3)] {
                        c.put(x, y, 'p');
                    }
                }
            } else {
                let unlit: Vec<String> = sprites::BULB
                    .iter()
                    .map(|r| r.replace(['y', 'Y'], "g"))
                    .collect();
                let rows: Vec<&str> = unlit.iter().map(String::as_str).collect();
                c.sprite(&rows, 4, 0, false);
            }
        }
        Scene::LaptopOut => {
            c.ghost(Eyes::DownRight, false, 0, 0);
            if t < 0.3 {
                // Slide up from under the desk, closed.
                c.laptop(0, 3 - frame(t, 10.0));
            } else {
                // Open the lid, one row at a time.
                c.laptop(1 + frame(t - 0.3, 14.0), 0);
            }
        }
        Scene::Typing => {
            let eyes = if blinking(t, 2.8, 0.5) {
                Eyes::Closed
            } else {
                Eyes::DownRight
            };
            c.ghost(eyes, false, 0, 0);
            c.laptop(5, 0);
            // Text appears line by line (lines of 5, 3 and 4 pixels).
            let n = frame(t, 11.0);
            let lines = [5, 3, 4];
            let total: i32 = lines.iter().sum();
            let mut typed = n % (total + 4); // a short pause before it starts over
            for (row, len) in lines.iter().enumerate() {
                let shown = typed.min(*len);
                for x in 0..shown {
                    c.put(LAPTOP_X + 2 + x, 7 + row as i32, 'o');
                }
                typed -= shown;
            }
            // The key being pressed lights up.
            if n % 2 == 0 {
                c.put(LAPTOP_X + 1 + wiggle(n) % 7, 11, 'l');
            }
        }
        Scene::Terminal => {
            c.ghost(Eyes::DownRight, false, 0, 0);
            c.laptop(5, 0);
            // Lines scroll up: each starts with a green prompt pixel.
            let n = frame(t, 3.0);
            for row in 0..3 {
                let line = n + row;
                let y = 7 + row;
                c.put(LAPTOP_X + 2, y, 'G');
                let len = if row == 2 { 0 } else { 1 + wiggle(line) % 3 };
                for x in 0..len {
                    c.put(LAPTOP_X + 4 + x, y, 'l');
                }
            }
            // A blinking cursor on the last line.
            if frame(t, 4.0) % 2 == 0 {
                c.put(LAPTOP_X + 4, 9, 'l');
            }
        }
        Scene::LaptopIn => {
            c.ghost(Eyes::DownRight, false, 0, 0);
            if t < 0.3 {
                c.laptop(4 - frame(t, 14.0), 0);
            } else {
                c.laptop(0, 1 + frame(t - 0.3, 10.0));
            }
        }
        Scene::Done => {
            let dy = match frame(t, 12.0) {
                1 | 5 => -1,
                2..=4 => -2,
                _ => 0,
            };
            c.ghost(Eyes::Happy, dy < 0, 0, dy);
            if (0.15..0.85).contains(&t) {
                let n = frame(t, 6.0);
                let spots = [(0, 1), (11, 3), (10, 0)];
                for (i, (x, y)) in spots.iter().enumerate() {
                    if (n + i as i32) % 3 != 0 {
                        c.sprite(&sprites::SPARKLE, *x, *y, false);
                    }
                }
            }
        }
        Scene::Failed => {
            let shake = [0, -1, 1, -1, 1, 0];
            let n = frame(t, 14.0) as usize;
            let dx = shake.get(n).copied().unwrap_or(0);
            c.ghost(Eyes::Right, false, dx, 0);
            // A red "!" above its head.
            c.sprite(&["rr", "rr", "..", "rr"], 5, 0, false);
        }
        Scene::Asking => {
            // Holds up a sign and waits; sign and ghost bob together.
            let bob = if frame(t, 1.4) % 2 == 1 { -1 } else { 0 };
            let eyes = if blinking(t, 3.2, 0.6) {
                Eyes::Closed
            } else {
                Eyes::UpRight
            };
            c.ghost(eyes, false, 0, bob);
            c.sprite(&SIGN, 11, 1 + bob, false);
            for y in 8..11 {
                c.put(14, y + bob, 'n');
            }
        }
        Scene::Declined => {
            // "No": a few quick looks left and right.
            let looks = [
                Eyes::Left,
                Eyes::Right,
                Eyes::Left,
                Eyes::Right,
                Eyes::Right,
            ];
            let n = frame(t, 7.0) as usize;
            let eyes = looks.get(n).copied().unwrap_or(Eyes::Right);
            let dx = match eyes {
                Eyes::Left if n < 4 => -1,
                _ => 0,
            };
            c.ghost(eyes, false, dx, 0);
        }
    }
    c.px
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::{BODY, EYES_AT, GHOST};

    const ALL: [Scene; 13] = [
        Scene::Idle,
        Scene::Sleeping,
        Scene::Walking,
        Scene::Thinking,
        Scene::Idea,
        Scene::LaptopOut,
        Scene::Typing,
        Scene::Terminal,
        Scene::LaptopIn,
        Scene::Done,
        Scene::Failed,
        Scene::Asking,
        Scene::Declined,
    ];

    fn is_eye(col: i32, row: i32) -> bool {
        EYES_AT
            .iter()
            .any(|(ex, ey)| (0..2).contains(&(col - ex)) && (0..2).contains(&(row - ey)))
    }

    /// The design rule: in every scene, at every moment, the ghost's body is
    /// exactly the one ghost. Only eyes and legs may differ, and it may only
    /// be moved by whole pixels.
    #[test]
    fn the_ghost_never_changes() {
        for scene in ALL {
            for step in 0..60 {
                let t = step as f32 * 0.05;
                let px = render(scene, t);
                // Find the ghost: its body is rows 0-6 minus the eyes.
                let found = (-3..=3)
                    .flat_map(|dx| (-3..=3).map(move |dy| (dx, dy)))
                    .find(|(dx, dy)| {
                        GHOST.iter().take(7).enumerate().all(|(row, line)| {
                            line.chars().enumerate().all(|(col, ch)| {
                                let (col, row) = (col as i32, row as i32);
                                if is_eye(col, row) || ch != 'o' {
                                    return true;
                                }
                                let (x, y) = (GHOST_X + dx + col, GHOST_Y + dy + row);
                                px.iter().any(|p| p.x == x && p.y == y && p.color == BODY)
                            })
                        })
                    });
                assert!(found.is_some(), "{scene:?} at {t}s: ghost body changed");
            }
        }
    }

    #[test]
    fn everything_stays_on_the_stage() {
        for scene in ALL {
            for step in 0..60 {
                for p in render(scene, step as f32 * 0.05) {
                    assert!((0..STAGE_W).contains(&p.x) && (0..STAGE_H).contains(&p.y));
                }
            }
        }
    }

    #[test]
    fn the_laptop_opens_and_closes_fully() {
        let has = |px: &[Px], x: i32, y: i32| px.iter().any(|p| p.x == x && p.y == y);
        // The top-left corner of the open lid: there at the end of LaptopOut,
        // so switching to Typing doesn't jump.
        let corner = (LAPTOP_X + 1, 6);
        assert!(has(
            &render(Scene::LaptopOut, LAPTOP_OUT_TIME - 0.01),
            corner.0,
            corner.1
        ));
        assert!(has(&render(Scene::Typing, 0.0), corner.0, corner.1));
        // And the first frame of LaptopIn still shows it (no jump the other way).
        assert!(has(&render(Scene::LaptopIn, 0.0), LAPTOP_X + 1, 7));
        // At the end of LaptopIn the laptop is (almost) gone below the floor.
        let gone = render(Scene::LaptopIn, LAPTOP_IN_TIME - 0.01);
        assert!(gone.iter().all(|p| p.x < LAPTOP_X || p.y >= 12));
    }
}
