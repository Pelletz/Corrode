//! Corrode's pixel ghost: the app's mascot and logo.
//!
//! Everything here is plain data and math, no GUI: a scene is a function
//! "time → list of pixels". The app paints those pixels with egui, a test
//! can check them, and a preview tool can turn them into a GIF.
//!
//! Design rules (keep them!):
//! - There is exactly one ghost, [`sprites::GHOST`]. Animations may only
//!   change its eyes and its legs, and move it by whole pixels.
//! - Every prop (bubble, bulb, laptop, ...) lives on the same pixel grid as
//!   the ghost. No smooth sub-pixel movement, no scaling: one resolution.

pub mod animator;
pub mod scene;
pub mod sprites;

pub use animator::{Activity, Animator};
pub use scene::{Scene, render};
pub use sprites::{Px, Rgba};

/// Size of the stage every scene is drawn on, in ghost pixels.
pub const STAGE_W: i32 = 20;
pub const STAGE_H: i32 = 14;
