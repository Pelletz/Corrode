//! The pixels: one ghost, its eyes and legs, and the props around it.
//!
//! Sprites are written as text, one character per pixel, so you can see the
//! picture in the code. `.` means transparent; the other letters are colors
//! (see [`color`]).

/// A color: red, green, blue, alpha.
pub type Rgba = [u8; 4];

/// One pixel on the stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Px {
    pub x: i32,
    pub y: i32,
    pub color: Rgba,
}

/// The ghost's body: pastel pink.
pub const BODY: Rgba = [244, 184, 200, 255];
pub const WHITE: Rgba = [255, 255, 255, 255];
pub const BLACK: Rgba = [20, 20, 20, 255];
pub const SHADOW: Rgba = [0, 0, 0, 70];

/// What each letter in a sprite means.
pub fn color(c: char) -> Option<Rgba> {
    Some(match c {
        'o' => BODY,
        'w' => WHITE,
        'k' => BLACK,
        'b' => [236, 236, 240, 255], // thought bubble
        'y' => [255, 205, 70, 255],  // bulb
        'Y' => [255, 244, 180, 255], // bulb, bright middle
        'p' => [255, 228, 120, 255], // rays and sparkles
        'g' => [150, 150, 158, 255], // bulb socket, unlit bulb
        's' => [118, 118, 128, 255], // laptop lid / screen frame
        'd' => [22, 24, 30, 255],    // screen
        'm' => [86, 86, 96, 255],    // keyboard
        'n' => [58, 58, 66, 255],    // laptop base
        'l' => [215, 215, 225, 255], // lit key, text on screen
        'G' => [95, 205, 120, 255],  // terminal prompt
        'r' => [235, 82, 70, 255],   // "!"
        'z' => [180, 185, 210, 255], // sleeping "z"
        _ => return None,
    })
}

/// THE ghost. 8 × 8. Never draw a different one.
pub const GHOST: [&str; 8] = [
    "..oooo..", //
    ".oooooo.", //
    "owkowkoo", // eyes (rows 2 and 3, columns 1-2 and 4-5)
    "owkowkoo", //
    "oookoooo", // mouth
    "oooooooo", //
    "oooooooo", //
    "o.oo.oo.", // legs
];

/// The legs in the other step, for walking and tippling.
pub const LEGS_STEP: &str = ".oo.oo.o";

/// Where the eyes are: (column, row) of each eye's top-left pixel.
pub const EYES_AT: [(i32, i32); 2] = [(1, 2), (4, 2)];

/// Which way the ghost looks. Only the 2 × 2 eye pixels change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eyes {
    /// The normal look, to the right.
    Right,
    /// Up to the right, at the thought bubble or the bulb.
    UpRight,
    /// Down to the right, at the laptop.
    DownRight,
    Left,
    Closed,
    /// Pleased: the lid line sits high.
    Happy,
}

impl Eyes {
    /// The 2 × 2 pixels of one eye, as rows.
    pub fn pixels(self) -> [&'static str; 2] {
        match self {
            Eyes::Right => ["wk", "wk"],
            Eyes::UpRight => ["wk", "ww"],
            Eyes::DownRight => ["ww", "wk"],
            Eyes::Left => ["kw", "kw"],
            Eyes::Closed => ["oo", "kk"],
            Eyes::Happy => ["kk", "oo"],
        }
    }
}

/// The ghost's pixels with the given eyes and legs, its top-left at (x, y).
pub fn ghost(eyes: Eyes, step: bool, x: i32, y: i32) -> Vec<Px> {
    let mut out = Vec::with_capacity(64);
    for (row, line) in GHOST.iter().enumerate() {
        let line = if row == 7 && step { LEGS_STEP } else { line };
        for (col, c) in line.chars().enumerate() {
            let (col, row) = (col as i32, row as i32);
            let c = eye_override(eyes, col, row).unwrap_or(c);
            if let Some(color) = color(c) {
                out.push(Px {
                    x: x + col,
                    y: y + row,
                    color,
                });
            }
        }
    }
    out
}

/// If (col, row) is part of an eye, the eye's pixel for this look.
fn eye_override(eyes: Eyes, col: i32, row: i32) -> Option<char> {
    for (ex, ey) in EYES_AT {
        let (dx, dy) = (col - ex, row - ey);
        if (0..2).contains(&dx) && (0..2).contains(&dy) {
            return eyes.pixels()[dy as usize].chars().nth(dx as usize);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Props
// ---------------------------------------------------------------------------

pub const BUBBLE: [&str; 5] = [
    ".bbbbbbb.", //
    "bbbbbbbbb", //
    "bbbbbbbbb", //
    "bbbbbbbbb", //
    ".bbbbbbb.", //
];

/// A sign with a "?", held up while Codex waits for an answer.
pub const SIGN: [&str; 7] = [
    "bbbbbbb", //
    "bbkkkbb", //
    "bbbbkbb", //
    "bbbkkbb", //
    "bbbkbbb", //
    "bbbbbbb", //
    "bbbkbbb", //
];

pub const BULB: [&str; 4] = [
    ".yy.", //
    "yYYy", //
    "yYYy", //
    ".gg.", //
];

pub const SPARKLE: [&str; 3] = [
    ".p.", //
    "ppp", //
    ".p.", //
];

pub const ZED: [&str; 3] = [
    "zzz", //
    ".z.", //
    "zzz", //
];

pub const KEYBOARD: [&str; 2] = [
    "mmmmmmmmm", //
    ".nnnnnnn.", //
];
