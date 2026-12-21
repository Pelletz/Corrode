//! Paints the pixel ghost with egui.
//!
//! All the drawing logic lives in the `corrode-ghost` crate; this only turns
//! its pixels into rectangles. `unit` is the size of one ghost pixel in
//! points. Every pixel is a whole, crisp square, so the ghost looks the same
//! at every size.

use corrode_ghost::scene::{GHOST_X, GHOST_Y};
use corrode_ghost::{Activity, STAGE_H, STAGE_W, Scene, render, sprites};
use corrode_session::{Conversation, Entry};
use eframe::egui::{self, Color32, Rect, Response, Sense};

/// Pixel size in the chat, on the welcome screen and in the sidebar logo.
pub const CHAT_UNIT: f32 = 3.0;
pub const WELCOME_UNIT: f32 = 7.0;
pub const LOGO_UNIT: f32 = 3.0;

/// The size of a whole stage at this pixel size.
pub fn stage_size(unit: f32) -> egui::Vec2 {
    egui::vec2(STAGE_W as f32 * unit, STAGE_H as f32 * unit)
}

/// How long the ghost flies from the welcome screen to the chat, in seconds.
pub const FLIGHT_TIME: f64 = 0.75;

/// A stage, shifted so the ghost itself is in the middle (for the
/// welcome screen, where there's no laptop on its right).
pub fn stage_centered(ui: &mut egui::Ui, scene: Scene, t: f32, unit: f32) -> Rect {
    // The ghost's middle is at x = GHOST_X + 4, the stage's at STAGE_W / 2.
    let shift = STAGE_W / 2 - (GHOST_X + 4);
    stage_ex(ui, scene, t, unit, shift, false)
}

/// Draw a scene at time `t` on a stage at the next free spot. Returns where
/// the ghost's body is on screen (for the flight to land there).
/// `shift` moves everything right by whole
/// pixels, `hidden` keeps the space but draws nothing (while the ghost is
/// flying in).
pub fn stage_ex(
    ui: &mut egui::Ui,
    scene: Scene,
    t: f32,
    unit: f32,
    shift: i32,
    hidden: bool,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(stage_size(unit), Sense::hover());
    if !hidden {
        paint(
            ui.painter(),
            ui.opacity(),
            rect.min,
            &render(scene, t),
            unit,
            -shift,
            0,
        );
    }
    // Pixel animations change in steps; ask for the next picture in time.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
    let body =
        rect.min.round() + egui::vec2((GHOST_X + shift) as f32 * unit, GHOST_Y as f32 * unit);
    Rect::from_min_size(body, egui::vec2(8.0 * unit, 8.0 * unit))
}

/// The ghost flying from `from` to `to` (both: where its body is), `p` going
/// from 0 to 1. It tipples on the way, grows or shrinks to the new size and
/// takes a little arc. Drawn above everything else.
pub fn paint_flight(ctx: &egui::Context, from: Rect, to: Rect, p: f32, t: f32) {
    let e = egui::emath::easing::cubic_in_out(p.clamp(0.0, 1.0));
    let min = from.min + (to.min - from.min) * e;
    let size = from.size() + (to.size() - from.size()) * e;
    // An arc: up in the middle, as if it jumps over.
    let arc =
        (std::f32::consts::PI * e).sin() * (from.center() - to.center()).length().min(400.0) * 0.12;
    let unit = size.x / 8.0;
    let pixels: Vec<_> = render(Scene::Walking, t)
        .into_iter()
        .filter(|p| (GHOST_X..GHOST_X + 8).contains(&p.x) && p.color != sprites::SHADOW)
        .collect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("ghost-flight"),
    ));
    paint(
        &painter,
        1.0,
        min - egui::vec2(0.0, arc),
        &pixels,
        unit,
        GHOST_X,
        GHOST_Y,
    );
    ctx.request_repaint();
}

/// The ghost alone (no props, no shadow), for the logo.
pub fn logo(ui: &mut egui::Ui, scene: Scene, t: f32) -> Response {
    // Only the part of the stage where the ghost stands (plus a row above
    // for hopping).
    let (x0, y0) = (
        corrode_ghost::scene::GHOST_X,
        corrode_ghost::scene::GHOST_Y - 2,
    );
    let size = egui::vec2(8.0 * LOGO_UNIT, 10.0 * LOGO_UNIT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let only_ghost: Vec<_> = render(scene, t)
        .into_iter()
        .filter(|p| (x0..x0 + 8).contains(&p.x) && (y0..y0 + 10).contains(&p.y))
        .filter(|p| p.color != sprites::SHADOW)
        .collect();
    paint(
        ui.painter(),
        ui.opacity(),
        rect.min,
        &only_ghost,
        LOGO_UNIT,
        x0,
        y0,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(33));
    response
}

/// Paint pixels with their stage position (ox, oy) at `origin`.
fn paint(
    painter: &egui::Painter,
    opacity: f32,
    origin: egui::Pos2,
    pixels: &[sprites::Px],
    unit: f32,
    ox: i32,
    oy: i32,
) {
    // Snap to whole points so the squares stay sharp.
    let origin = origin.round();
    for p in pixels {
        let [r, g, b, a] = p.color;
        let min = origin + egui::vec2((p.x - ox) as f32 * unit, (p.y - oy) as f32 * unit);
        let color = Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * opacity) as u8);
        painter.rect_filled(Rect::from_min_size(min, egui::vec2(unit, unit)), 0.0, color);
    }
}

/// What Codex is doing in this conversation, for the ghost.
pub fn activity(c: &Conversation) -> Activity {
    // Only the current (last) turn counts.
    let start = c
        .entries
        .iter()
        .rposition(|e| matches!(e, Entry::User(_)))
        .unwrap_or(0);
    let turn = &c.entries[start..];
    if !c.approvals.is_empty() {
        return Activity::Asking;
    }
    if c.declined_at
        .is_some_and(|t| t.elapsed().as_secs_f32() < 0.6)
    {
        return Activity::Declined;
    }
    if c.is_busy() {
        let last = turn.iter().rev().find(|e| {
            matches!(
                e,
                Entry::Agent { .. } | Entry::Command { .. } | Entry::FileChange { .. }
            )
        });
        return match last {
            Some(Entry::Command { status, .. })
                if *status == corrode_protocol::CommandStatus::InProgress =>
            {
                Activity::Command
            }
            Some(Entry::Agent { .. } | Entry::FileChange { .. }) => Activity::Typing,
            _ => Activity::Thinking,
        };
    }
    let failed = turn
        .iter()
        .any(|e| matches!(e, Entry::Notice { is_error: true, .. }));
    match turn.iter().any(|e| matches!(e, Entry::TurnDone { .. })) {
        true if failed => Activity::Failed,
        true => Activity::Done,
        false => Activity::Idle,
    }
}

/// The app icon: a white ghost on a pastel pink tile with rounded corners,
/// in the proportions macOS uses for app icons. Pink all around the ghost.
pub fn icon() -> egui::IconData {
    const SIZE: usize = 512;
    // The tile leaves room around it, like every macOS icon.
    let margin = 50.0;
    let radius = 92.0;
    let pink = crate::theme::ACCENT;
    let dark = [40, 28, 32, 255];
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    // The tile, with soft edges: each pixel's coverage by the rounded square.
    let half = (SIZE as f32 - 2.0 * margin) / 2.0;
    let center = SIZE as f32 / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = (x as f32 + 0.5 - center).abs() - (half - radius);
            let py = (y as f32 + 0.5 - center).abs() - (half - radius);
            let outside = (px.max(0.0).powi(2) + py.max(0.0).powi(2)).sqrt() + px.max(py).min(0.0);
            let alpha = (radius - outside + 0.5).clamp(0.0, 1.0);
            let i = (y * SIZE + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[pink.r(), pink.g(), pink.b(), (alpha * 255.0) as u8]);
        }
    }

    // The ghost in white: its eyes are just the pupils.
    let unit = 26;
    let pad = (SIZE - 8 * unit) / 2;
    for p in sprites::ghost(sprites::Eyes::Right, false, 0, 0) {
        let color = if p.color == sprites::BLACK {
            dark
        } else {
            [255, 255, 255, 255]
        };
        for dy in 0..unit {
            for dx in 0..unit {
                let x = pad + p.x as usize * unit + dx;
                let y = pad + p.y as usize * unit + dy;
                let i = (y * SIZE + x) * 4;
                rgba[i..i + 4].copy_from_slice(&color);
            }
        }
    }
    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
