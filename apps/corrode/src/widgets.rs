//! Small building blocks with hover and press feedback: boxes, chips,
//! round buttons and fold-out sections.
//!
//! The animations use `ctx.animate_bool_with_time`: egui remembers a value per
//! id and moves it towards 0 or 1 over the given time. We use that value to
//! blend colors or fade content in.

use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Layout, Rect, Response, RichText, Sense, Stroke, Ui,
    collapsing_header::CollapsingState, emath::easing,
};

use crate::icons::{self, Icon};
use crate::theme;

/// How fast hover effects fade, in seconds. Short = snappy.
const HOVER_TIME: f32 = 0.12;

/// Animate towards 0 or 1 with an "ease out" curve: quick start, soft landing,
/// no slow-down in the middle. Every animation in Corrode goes through this,
/// so they all feel the same.
pub fn ease(ui: &Ui, id: Id, on: bool, seconds: f32) -> f32 {
    ui.ctx()
        .animate_bool_with_time_and_easing(id, on, seconds, easing::cubic_out)
}

/// Blend two colors: `t = 0` gives `a`, `t = 1` gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// Colors of a box in its three states.
#[derive(Clone, Copy)]
pub struct BoxStyle {
    pub fill: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub stroke: Color32,
    pub radius: u8,
}

impl BoxStyle {
    /// Sidebar rows: invisible until hovered.
    pub const ROW: BoxStyle = BoxStyle {
        fill: Color32::TRANSPARENT,
        hover: theme::HOVER,
        pressed: theme::PRESSED,
        stroke: Color32::TRANSPARENT,
        radius: 8,
    };
    /// Cards in the conversation (commands, "Worked for").
    pub const CARD: BoxStyle = BoxStyle {
        fill: theme::CARD,
        hover: theme::CARD_HOVER,
        pressed: theme::PRESSED,
        stroke: theme::CARD_STROKE,
        radius: 10,
    };
    /// Chips (folder, copy): a bit lighter than the card they sit on.
    pub const CHIP: BoxStyle = BoxStyle {
        fill: theme::CHIP,
        hover: theme::CHIP_HOVER,
        pressed: theme::PRESSED,
        stroke: Color32::TRANSPARENT,
        radius: 9,
    };
}

/// A clickable box of the given height and full width. `add` draws what's
/// inside, left to right and vertically centered.
pub fn boxed_row(
    ui: &mut Ui,
    height: f32,
    style: BoxStyle,
    selected: bool,
    enabled: bool,
    add: impl FnOnce(&mut Ui),
) -> Response {
    let size = egui::vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_box(ui, rect, response.id, style, selected, enabled, &response);
    // A child ui inside the box, so labels can be cut with "…" when too long.
    let inner = rect.shrink2(egui::vec2(12.0, 0.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            // Text in a box is not selectable: otherwise the label would take
            // the click (to start a text selection) and the box would miss it.
            ui.style_mut().interaction.selectable_labels = false;
            if !enabled {
                ui.multiply_opacity(0.5);
            }
            add(ui)
        },
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Paint a box's background with animated hover and press states.
pub fn paint_box(
    ui: &Ui,
    rect: Rect,
    id: Id,
    style: BoxStyle,
    selected: bool,
    enabled: bool,
    response: &Response,
) {
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let h = ease(ui, id.with("hover"), hovered || selected, HOVER_TIME);
    let p = ease(ui, id.with("press"), pressed, HOVER_TIME / 2.0);
    let fill = mix(mix(style.fill, style.hover, h), style.pressed, p);
    let radius = CornerRadius::same(style.radius);
    ui.painter().rect_filled(rect, radius, fill);
    if style.stroke != Color32::TRANSPARENT {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, style.stroke),
            egui::StrokeKind::Inside,
        );
    }
}

/// A chip: a small box that fits its text.
pub fn chip(ui: &mut Ui, text: RichText, enabled: bool) -> Response {
    chip_with(ui, None, text, enabled)
}

/// A chip with a small icon before its text.
pub fn icon_chip(ui: &mut Ui, icon: Icon, text: RichText, enabled: bool) -> Response {
    chip_with(ui, Some(icon), text, enabled)
}

fn chip_with(ui: &mut Ui, icon: Option<Icon>, text: RichText, enabled: bool) -> Response {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let padding = egui::vec2(10.0, 5.0);
    let icon_w = if icon.is_some() { 12.0 + 6.0 } else { 0.0 };
    let size = galley.size() + padding * 2.0 + egui::vec2(icon_w, 0.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_box(
        ui,
        rect,
        response.id,
        BoxStyle::CHIP,
        false,
        enabled,
        &response,
    );
    let color = if enabled { theme::TEXT } else { theme::WEAK };
    if let Some(icon) = icon {
        let r = Rect::from_center_size(
            egui::pos2(rect.left() + padding.x + 6.0, rect.center().y),
            egui::vec2(12.0, 12.0),
        );
        icons::paint(ui.painter(), r, icon, theme::WEAK);
    }
    ui.painter()
        .galley(rect.min + padding + egui::vec2(icon_w, 0.0), galley, color);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A round button with one icon, in the accent color when enabled.
pub fn round_button(ui: &mut Ui, icon: Icon, enabled: bool) -> Response {
    let size = 30.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), Sense::click());
    let ctx = ui.ctx();
    let h = ctx.animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        HOVER_TIME,
    );
    let base = if enabled { theme::ACCENT } else { theme::CHIP };
    let fill = mix(base, Color32::WHITE, h * 0.15);
    ui.painter().circle_filled(rect.center(), size / 2.0, fill);
    let symbol = Rect::from_center_size(rect.center(), egui::vec2(14.0, 14.0));
    let color = if enabled {
        theme::ON_ACCENT
    } else {
        theme::WEAK
    };
    icons::paint(ui.painter(), symbol, icon, color);
    if enabled {
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A primary action in Corrode's one dialog-button style.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let text = RichText::new(text).color(theme::ON_ACCENT);
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let padding = egui::vec2(12.0, 7.0);
    let size = galley.size() + padding * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let h = ease(
        ui,
        response.id.with("hover"),
        response.hovered(),
        HOVER_TIME,
    );
    let fill = mix(theme::ACCENT, egui::Color32::WHITE, h * 0.12);
    ui.painter().rect_filled(rect, 9.0, fill);
    ui.painter()
        .galley(rect.min + padding, galley, theme::ON_ACCENT);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A destructive confirmation in the same geometry as primary_button.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    let text = RichText::new(text).color(egui::Color32::WHITE);
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let padding = egui::vec2(12.0, 7.0);
    let size = galley.size() + padding * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let h = ease(
        ui,
        response.id.with("hover"),
        response.hovered(),
        HOVER_TIME,
    );
    let fill = mix(theme::DANGER.gamma_multiply(0.80), theme::DANGER, h * 0.20);
    ui.painter().rect_filled(rect, 9.0, fill);
    ui.painter()
        .galley(rect.min + padding, galley, egui::Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A small ring that fills up clockwise, for usage. Pink, red near the end.
pub fn paint_meter(painter: &egui::Painter, rect: Rect, fraction: f32) {
    let fraction = fraction.clamp(0.0, 1.0);
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0 - 1.5;
    painter.circle_stroke(c, r, Stroke::new(2.0, theme::CHIP_HOVER));
    if fraction > 0.0 {
        let color = if fraction >= 0.9 {
            theme::DANGER
        } else {
            theme::ACCENT
        };
        let steps = (fraction * 40.0).ceil().max(2.0) as usize;
        let start = -std::f32::consts::FRAC_PI_2;
        let points: Vec<egui::Pos2> = (0..=steps)
            .map(|k| {
                let a = start + std::f32::consts::TAU * fraction * k as f32 / steps as f32;
                c + egui::vec2(a.cos(), a.sin()) * r
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, color)));
    }
}

/// A right-click menu for `response`: a rounded card with a thin border and
/// a soft shadow, like the macOS context menus.
pub fn menu(response: &Response) -> egui::Popup<'_> {
    egui::Popup::context_menu(response).frame(menu_frame())
}

/// The look of Corrode's menus.
pub fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::CARD_STROKE))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(5))
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(90),
        })
}

/// A row in a right-click menu: icon and text in regular weight,
/// with a soft highlight on hover.
pub fn menu_item(ui: &mut Ui, icon: Icon, text: &str, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(200.0, 32.0), Sense::click());
    let h =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), HOVER_TIME);
    if h > 0.0 {
        ui.painter()
            .rect_filled(rect, 6.0, color.gamma_multiply(0.14 * h));
    }
    let r = Rect::from_center_size(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        egui::vec2(14.0, 14.0),
    );
    icons::paint(ui.painter(), r, icon, color);
    ui.painter().text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(14.0),
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The state of a fold-out. egui's `CollapsingState` remembers whether it's
/// open and how tall its content was, so opening can animate the height.
fn fold_state(ui: &Ui, id: Id) -> CollapsingState {
    CollapsingState::load_with_default_open(ui.ctx(), id, false)
}

/// Is the fold-out with this id open?
pub fn is_open(ui: &Ui, id: Id) -> bool {
    fold_state(ui, id).is_open()
}

/// How far open it is right now, 0 to 1, while it animates.
pub fn openness(ui: &Ui, id: Id) -> f32 {
    fold_state(ui, id).openness(ui.ctx())
}

pub fn toggle_open(ui: &Ui, id: Id) {
    let mut state = fold_state(ui, id);
    state.toggle(ui);
    state.store(ui.ctx());
}

/// Draw `body` if the fold-out is open. Opening grows the height smoothly
/// (the content is clipped while it grows) and fades the content in.
pub fn fold_out(ui: &mut Ui, id: Id, body: impl FnOnce(&mut Ui)) {
    let mut state = fold_state(ui, id);
    let t = state.openness(ui.ctx());
    state.show_body_unindented(ui, |ui| {
        ui.multiply_opacity(t);
        ui.add_space(4.0);
        body(ui);
    });
}

/// A chevron that turns from › (closed) to ⌄ (open) as the fold-out opens.
pub fn chevron(ui: &mut Ui, openness: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
    let c = rect.center();
    let angle = openness * std::f32::consts::FRAC_PI_2;
    let rot = egui::emath::Rot2::from_angle(angle);
    // Two short lines forming ">" around the center, rotated.
    let points = [
        egui::vec2(-2.0, -4.0),
        egui::vec2(2.0, 0.0),
        egui::vec2(-2.0, 4.0),
    ]
    .map(|p| c + rot * p);
    let stroke = Stroke::new(1.5, color);
    ui.painter().line_segment([points[0], points[1]], stroke);
    ui.painter().line_segment([points[1], points[2]], stroke);
}
