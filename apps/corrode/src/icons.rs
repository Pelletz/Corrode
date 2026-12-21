//! Small line icons, drawn with the painter instead of emoji. They look the
//! same on every system and match the thin lines of the rest of the UI.
//!
//! Each icon is drawn on a 14 × 14 grid and scaled to the size it gets.

use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Plus,
    Pencil,
    Archive,
    User,
    Settings,
    LogOut,
    Folder,
    Trash,
    Copy,
    Warning,
    Info,
    Check,
    Lock,
    Stop,
    ArrowUp,
    Dot,
}

/// The size icons take next to body text.
pub const SIZE: f32 = 14.0;

/// An icon as a widget, `SIZE` wide, vertically centered in its row.
pub fn icon(ui: &mut Ui, icon: Icon, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE), Sense::hover());
    paint(ui.painter(), rect, icon, color);
    response
}

/// Draw `icon` into `rect` (best square).
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()) / 14.0;
    let o = rect.center() - egui::vec2(7.0, 7.0) * s;
    let p = |x: f32, y: f32| o + egui::vec2(x, y) * s;
    let stroke = Stroke::new(1.4 * s.max(1.0), color);
    let line =
        |pts: &[(f32, f32)]| Shape::line(pts.iter().map(|&(x, y)| p(x, y)).collect(), stroke);
    let closed = |pts: &[(f32, f32)]| {
        Shape::closed_line(pts.iter().map(|&(x, y)| p(x, y)).collect(), stroke)
    };
    let shapes: Vec<Shape> = match icon {
        Icon::Plus => vec![
            line(&[(7.0, 2.0), (7.0, 12.0)]),
            line(&[(2.0, 7.0), (12.0, 7.0)]),
        ],
        Icon::Pencil => vec![
            closed(&[
                (3.0, 11.0),
                (4.0, 7.5),
                (10.5, 1.0),
                (13.0, 3.5),
                (6.5, 10.0),
            ]),
            line(&[(4.0, 7.5), (6.5, 10.0)]),
            line(&[(2.0, 13.0), (5.0, 12.0)]),
        ],
        Icon::Archive => vec![
            closed(&[(2.0, 3.0), (12.0, 3.0), (12.0, 12.0), (2.0, 12.0)]),
            line(&[(1.0, 2.0), (13.0, 2.0), (13.0, 5.0), (1.0, 5.0), (1.0, 2.0)]),
            line(&[(5.0, 8.0), (9.0, 8.0)]),
        ],
        Icon::User => vec![
            Shape::circle_stroke(p(7.0, 4.8), 2.8 * s, stroke),
            Shape::closed_line(
                vec![
                    p(2.5, 12.5),
                    p(3.7, 9.0),
                    p(7.0, 7.8),
                    p(10.3, 9.0),
                    p(11.5, 12.5),
                ],
                stroke,
            ),
        ],
        Icon::Settings => vec![
            Shape::circle_stroke(p(7.0, 7.0), 2.4 * s, stroke),
            Shape::circle_stroke(p(7.0, 7.0), 5.5 * s, stroke),
            line(&[(7.0, 0.8), (7.0, 3.0)]),
            line(&[(7.0, 11.0), (7.0, 13.2)]),
            line(&[(0.8, 7.0), (3.0, 7.0)]),
            line(&[(11.0, 7.0), (13.2, 7.0)]),
        ],
        Icon::LogOut => vec![
            line(&[(2.0, 2.5), (8.0, 2.5), (8.0, 5.0)]),
            line(&[(8.0, 9.0), (8.0, 11.5), (2.0, 11.5)]),
            line(&[(2.0, 2.5), (2.0, 11.5)]),
            line(&[(6.0, 7.0), (13.0, 7.0)]),
            line(&[(10.0, 4.0), (13.0, 7.0), (10.0, 10.0)]),
        ],
        Icon::Folder => vec![closed(&[
            (1.5, 3.0),
            (5.5, 3.0),
            (7.0, 4.5),
            (12.5, 4.5),
            (12.5, 11.5),
            (1.5, 11.5),
        ])],
        Icon::Trash => vec![
            line(&[(2.0, 4.0), (12.0, 4.0)]),
            line(&[(5.5, 4.0), (5.5, 2.5), (8.5, 2.5), (8.5, 4.0)]),
            line(&[(3.5, 4.0), (4.3, 12.5), (9.7, 12.5), (10.5, 4.0)]),
        ],
        Icon::Copy => vec![
            closed(&[(1.5, 4.5), (9.5, 4.5), (9.5, 12.5), (1.5, 12.5)]),
            line(&[(4.5, 4.5), (4.5, 1.5), (12.5, 1.5), (12.5, 9.5), (9.5, 9.5)]),
        ],
        Icon::Warning => vec![
            closed(&[(7.0, 1.5), (13.0, 12.5), (1.0, 12.5)]),
            line(&[(7.0, 5.5), (7.0, 8.5)]),
            Shape::circle_filled(p(7.0, 10.5), 0.9 * s, color),
        ],
        Icon::Info => vec![
            Shape::circle_stroke(p(7.0, 7.0), 6.0 * s, stroke),
            line(&[(7.0, 6.5), (7.0, 10.5)]),
            Shape::circle_filled(p(7.0, 4.3), 0.9 * s, color),
        ],
        Icon::Check => vec![line(&[(2.5, 7.5), (5.5, 10.5), (11.5, 3.5)])],
        Icon::Lock => {
            let mut arc: Vec<(f32, f32)> = vec![(4.5, 6.5)];
            for k in 0..=8 {
                let a = std::f32::consts::PI * (1.0 + k as f32 / 8.0);
                arc.push((7.0 + 2.5 * a.cos(), 4.5 + 2.5 * a.sin()));
            }
            arc.push((9.5, 6.5));
            vec![
                closed(&[(2.5, 6.5), (11.5, 6.5), (11.5, 12.5), (2.5, 12.5)]),
                line(&arc),
            ]
        }
        Icon::Stop => vec![Shape::rect_filled(
            Rect::from_min_max(p(3.5, 3.5), p(10.5, 10.5)),
            1.5 * s,
            color,
        )],
        Icon::ArrowUp => vec![
            line(&[(7.0, 12.0), (7.0, 2.5)]),
            line(&[(2.5, 7.0), (7.0, 2.5), (11.5, 7.0)]),
        ],
        Icon::Dot => vec![Shape::circle_filled(p(7.0, 7.0), 3.5 * s, color)],
    };
    painter.extend(shapes);
}

/// A thin bar on the left of `rect`, marking the selected row.
pub fn selected_bar(painter: &egui::Painter, rect: Rect, color: Color32) {
    let bar = Rect::from_center_size(
        Pos2::new(rect.left() + 4.0, rect.center().y),
        egui::vec2(3.0, rect.height() * 0.5),
    );
    painter.rect_filled(bar, 1.5, color);
}
