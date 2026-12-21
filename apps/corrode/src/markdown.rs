//! Draws Codex's answers from Markdown: paragraphs, **bold**, *italic*,
//! `code`, links, headings, lists, quotes, code blocks and tables.
//!
//! Two steps: `parse` turns the text into a tree of [`Block`]s (with the
//! `pulldown-cmark` parser), `show` draws the blocks. Keeping them apart makes
//! both easier to read and lets us test the parsing without a window.

use eframe::egui::{
    self, Align, Color32, FontFamily, FontId, Layout, RichText, Sense, Stroke, TextFormat,
    text::LayoutJob,
};
use std::sync::Arc;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::icons::Icon;
use crate::{fonts, theme, widgets};

/// Body text size and line height. 1.6 × the size reads comfortably.
const SIZE: f32 = 15.0;
const LINE: f32 = 1.6;
/// Space between paragraphs and other blocks.
const GAP: f32 = 10.0;

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// How a piece of text looks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// A piece of text with one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

/// One block of the answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Vec<Span>),
    Heading(u8, Vec<Span>),
    Code {
        lang: String,
        text: String,
    },
    /// `start` is the first number of a numbered list, `None` for bullets.
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    Table {
        header: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
}

/// Things that contain other blocks while we're inside them.
enum Container {
    Blocks(Vec<Block>),
    Quote(Vec<Block>),
    Item(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Table {
        header: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
        row: Vec<Vec<Span>>,
    },
}

/// Turn Markdown text into blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut stack = vec![Container::Blocks(Vec::new())];
    let mut spans: Vec<Span> = Vec::new();
    let mut style = Style::default();
    let mut code: Option<(String, String)> = None; // (language, text) inside a code block

    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph | Tag::Heading { .. } | Tag::TableCell => spans.clear(),
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => l.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    code = Some((lang, String::new()));
                }
                Tag::List(start) => stack.push(Container::List {
                    start,
                    items: Vec::new(),
                }),
                Tag::Item => stack.push(Container::Item(Vec::new())),
                Tag::BlockQuote(_) => stack.push(Container::Quote(Vec::new())),
                Tag::Table(_) => stack.push(Container::Table {
                    header: Vec::new(),
                    rows: Vec::new(),
                    row: Vec::new(),
                }),
                Tag::TableHead | Tag::TableRow => {
                    if let Some(Container::Table { row, .. }) = stack.last_mut() {
                        row.clear();
                    }
                }
                Tag::Emphasis => style.italic = true,
                Tag::Strong => style.bold = true,
                Tag::Strikethrough => style.strike = true,
                Tag::Link { dest_url, .. } => style.link = Some(dest_url.to_string()),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    let p = Block::Paragraph(std::mem::take(&mut spans));
                    push_block(&mut stack, p);
                }
                TagEnd::Heading(level) => {
                    let h = Block::Heading(heading_level(level), std::mem::take(&mut spans));
                    push_block(&mut stack, h);
                }
                TagEnd::CodeBlock => {
                    if let Some((lang, text)) = code.take() {
                        let text = text.trim_end_matches('\n').to_string();
                        push_block(&mut stack, Block::Code { lang, text });
                    }
                }
                TagEnd::Item => {
                    // In "tight" lists the text comes without a paragraph.
                    if !spans.is_empty() {
                        let p = Block::Paragraph(std::mem::take(&mut spans));
                        push_block(&mut stack, p);
                    }
                    if let Some(Container::Item(blocks)) = stack.pop()
                        && let Some(Container::List { items, .. }) = stack.last_mut()
                    {
                        items.push(blocks);
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Container::List { start, items }) = stack.pop() {
                        push_block(&mut stack, Block::List { start, items });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    if let Some(Container::Quote(blocks)) = stack.pop() {
                        push_block(&mut stack, Block::Quote(blocks));
                    }
                }
                TagEnd::TableCell => {
                    if let Some(Container::Table { row, .. }) = stack.last_mut() {
                        row.push(std::mem::take(&mut spans));
                    }
                }
                TagEnd::TableHead => {
                    if let Some(Container::Table { header, row, .. }) = stack.last_mut() {
                        *header = std::mem::take(row);
                    }
                }
                TagEnd::TableRow => {
                    if let Some(Container::Table { rows, row, .. }) = stack.last_mut() {
                        rows.push(std::mem::take(row));
                    }
                }
                TagEnd::Table => {
                    if let Some(Container::Table { header, rows, .. }) = stack.pop() {
                        push_block(&mut stack, Block::Table { header, rows });
                    }
                }
                TagEnd::Emphasis => style.italic = false,
                TagEnd::Strong => style.bold = false,
                TagEnd::Strikethrough => style.strike = false,
                TagEnd::Link => style.link = None,
                _ => {}
            },
            Event::Text(t) => match &mut code {
                Some((_, buf)) => buf.push_str(&t),
                None => add_span(&mut spans, &t, &style),
            },
            Event::Code(t) => {
                let code_style = Style {
                    code: true,
                    ..style.clone()
                };
                add_span(&mut spans, &t, &code_style);
            }
            Event::SoftBreak => add_span(&mut spans, " ", &style),
            Event::HardBreak => add_span(&mut spans, "\n", &style),
            Event::Rule => push_block(&mut stack, Block::Rule),
            Event::TaskListMarker(done) => {
                add_span(&mut spans, if done { "☑ " } else { "☐ " }, &style)
            }
            Event::Html(t) | Event::InlineHtml(t) => add_span(&mut spans, &t, &style),
            _ => {}
        }
    }

    // Close whatever is still open (an answer that is still streaming in).
    if let Some((lang, text)) = code.take() {
        push_block(&mut stack, Block::Code { lang, text });
    }
    if !spans.is_empty() {
        push_block(&mut stack, Block::Paragraph(spans));
    }
    while stack.len() > 1 {
        let block = match stack.pop() {
            Some(Container::Quote(b)) => Block::Quote(b),
            Some(Container::Item(b)) => Block::List {
                start: None,
                items: vec![b],
            },
            Some(Container::List { start, items }) => Block::List { start, items },
            Some(Container::Table { header, rows, .. }) => Block::Table { header, rows },
            Some(Container::Blocks(b)) => Block::Quote(b),
            None => break,
        };
        push_block(&mut stack, block);
    }
    match stack.pop() {
        Some(Container::Blocks(blocks)) => blocks,
        _ => Vec::new(),
    }
}

/// Add a block to the innermost container that holds blocks.
fn push_block(stack: &mut [Container], block: Block) {
    // `iter_mut().rev()`: from the innermost container outwards.
    for c in stack.iter_mut().rev() {
        match c {
            Container::Blocks(b) | Container::Quote(b) | Container::Item(b) => {
                b.push(block);
                return;
            }
            _ => continue,
        }
    }
}

/// Add text, merging with the previous span if the style is the same.
fn add_span(spans: &mut Vec<Span>, text: &str, style: &Style) {
    if let Some(last) = spans.last_mut()
        && last.style == *style
    {
        last.text.push_str(text);
        return;
    }
    spans.push(Span {
        text: text.to_string(),
        style: style.clone(),
    });
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        _ => 4,
    }
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

/// Parses text into blocks for egui's frame cache.
#[derive(Default)]
struct Parse;

impl egui::cache::ComputerMut<&str, Arc<Vec<Block>>> for Parse {
    fn compute(&mut self, text: &str) -> Arc<Vec<Block>> {
        Arc::new(parse(text))
    }
}

/// Keeps the parsed blocks of every text that was drawn last frame. While an
/// animation runs, egui redraws 60+ times a second; parsing again each time
/// would make it stutter.
type ParseCache = egui::cache::FrameCache<Arc<Vec<Block>>, Parse>;

/// Draw Markdown text. `weak` dims everything (for intermediate notes).
pub fn show(ui: &mut egui::Ui, text: &str, weak: bool) {
    // `Arc::clone` is cheap: it only copies a pointer to the cached blocks.
    let blocks = ui.memory_mut(|m| Arc::clone(m.caches.cache::<ParseCache>().get(text)));
    blocks_ui(ui, &blocks, weak);
}

fn blocks_ui(ui: &mut egui::Ui, blocks: &[Block], weak: bool) {
    let color = if weak { theme::WEAK } else { theme::TEXT };
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            ui.add_space(GAP);
        }
        match block {
            Block::Paragraph(spans) => paragraph(ui, spans, SIZE, color, false),
            Block::Heading(level, spans) => {
                let size = match level {
                    1 => 22.0,
                    2 => 19.0,
                    3 => 17.0,
                    _ => SIZE,
                };
                if i > 0 {
                    ui.add_space(6.0);
                }
                paragraph(ui, spans, size, color, true);
            }
            Block::Code { lang, text } => code_block(ui, lang, text),
            Block::List { start, items } => list(ui, *start, items, weak),
            Block::Quote(inner) => quote(ui, inner),
            Block::Table { header, rows } => table(ui, header, rows, color),
            Block::Rule => {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
            }
        }
    }
}

/// The look of one span as an egui text format.
fn format(style: &Style, size: f32, color: Color32, bold: bool) -> TextFormat {
    let mut f = TextFormat {
        font_id: if style.code {
            FontId::new(size - 1.5, FontFamily::Monospace)
        } else {
            FontId::new(size, FontFamily::Proportional)
        },
        line_height: Some(size * LINE),
        color,
        italics: style.italic,
        ..Default::default()
    };
    if style.bold || bold {
        f.coords = fonts::bold();
        f.color = if color == theme::WEAK {
            color
        } else {
            Color32::WHITE
        };
    }
    if style.code {
        f.background = theme::CODE_BG;
        f.background_corner_radius = 4.into();
        f.expand_bg = 2.0;
    }
    if style.link.is_some() {
        f.color = theme::LINK;
    }
    if style.strike {
        f.strikethrough = Stroke::new(1.0, color);
    }
    f
}

fn layout_job(spans: &[Span], size: f32, color: Color32, bold: bool, wrap: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        job.append(&span.text, 0.0, format(&span.style, size, color, bold));
    }
    job.wrap.max_width = wrap;
    job
}

/// A paragraph. Without links it's a normal selectable label; with links we
/// draw it ourselves so a click on a link can open it.
fn paragraph(ui: &mut egui::Ui, spans: &[Span], size: f32, color: Color32, bold: bool) {
    let job = layout_job(spans, size, color, bold, ui.available_width());
    if spans.iter().all(|s| s.style.link.is_none()) {
        ui.add(egui::Label::new(job).selectable(true));
        return;
    }
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    ui.painter().galley(rect.min, galley.clone(), color);

    // Which link is under the mouse? Find the character, then its span.
    if let Some(pos) = response.hover_pos() {
        let index = galley.cursor_from_pos(pos - rect.min).index.0;
        let mut start = 0;
        for span in spans {
            let len = span.text.chars().count();
            if (start..start + len).contains(&index) {
                if let Some(url) = &span.style.link {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if response.clone().on_hover_text(url).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
                break;
            }
            start += len;
        }
    }
}

fn list(ui: &mut egui::Ui, start: Option<u64>, items: &[Vec<Block>], weak: bool) {
    for (i, item) in items.iter().enumerate() {
        let marker = match start {
            Some(n) => format!("{}.", n + i as u64),
            None => "•".to_string(),
        };
        if i > 0 {
            ui.add_space(4.0);
        }
        ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, SIZE * LINE), Sense::hover());
            ui.painter().text(
                egui::pos2(rect.right() - 6.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                marker,
                FontId::proportional(SIZE),
                theme::WEAK,
            );
            ui.vertical(|ui| blocks_ui(ui, item, weak));
        });
    }
}

fn quote(ui: &mut egui::Ui, inner: &[Block]) {
    let response = egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 16,
            right: 0,
            top: 2,
            bottom: 2,
        })
        .show(ui, |ui| blocks_ui(ui, inner, true))
        .response;
    let r = response.rect;
    ui.painter().vline(
        r.left() + 2.0,
        r.y_range(),
        Stroke::new(3.0, theme::CARD_STROKE),
    );
}

/// A code block: dark box with the language and a copy button on top.
pub fn code_block(ui: &mut egui::Ui, lang: &str, code: &str) {
    egui::Frame::new()
        .fill(theme::CODE_BG)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let label = if lang.is_empty() { "code" } else { lang };
                ui.label(RichText::new(label).small().color(theme::WEAK));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_chip(
                        ui,
                        Icon::Copy,
                        RichText::new("Copy").small().color(theme::WEAK),
                        true,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(code.to_string());
                    }
                });
            });
            ui.add_space(4.0);
            egui::ScrollArea::horizontal()
                .id_salt(ui.next_auto_id())
                .show(ui, |ui| {
                    let mut job = LayoutJob::default();
                    job.append(
                        code,
                        0.0,
                        TextFormat {
                            font_id: FontId::monospace(13.0),
                            line_height: Some(13.0 * 1.5),
                            color: theme::TEXT,
                            ..Default::default()
                        },
                    );
                    ui.add(egui::Label::new(job).selectable(true).extend());
                });
        });
}

/// A table like in a document: bold header, thin lines between rows, and
/// columns that wrap their text to fit the width.
fn table(ui: &mut egui::Ui, header: &[Vec<Span>], rows: &[Vec<Vec<Span>>], color: Color32) {
    let columns = header
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if columns == 0 {
        return;
    }
    let gap = 24.0; // space between columns
    let pad_y = 10.0; // space above and below a row's text
    let available = ui.available_width();

    // How wide each column would like to be (its longest cell on one line).
    let natural = |col: usize| -> f32 {
        std::iter::once(header.get(col))
            .chain(rows.iter().map(|r| r.get(col)))
            .flatten()
            .map(|cell| {
                let job = layout_job(cell, SIZE, color, false, f32::INFINITY);
                ui.painter().layout_job(job).size().x
            })
            .fold(40.0, f32::max)
    };
    let natural: Vec<f32> = (0..columns).map(natural).collect();
    let room = available - gap * (columns as f32 - 1.0);
    let total: f32 = natural.iter().sum();
    let widths: Vec<f32> = if total <= room {
        natural
    } else {
        // Too wide: share the room by how much each column wants,
        // but give every column at least a little.
        let min = (room / columns as f32).min(90.0);
        let extra = room - min * columns as f32;
        natural.iter().map(|n| min + extra * n / total).collect()
    };

    let draw_row = |ui: &mut egui::Ui, cells: &[Vec<Span>], bold: bool, line: Color32| {
        let galleys: Vec<_> = (0..columns)
            .map(|c| {
                let empty = Vec::new();
                let cell = cells.get(c).unwrap_or(&empty);
                ui.painter()
                    .layout_job(layout_job(cell, SIZE, color, bold, widths[c]))
            })
            .collect();
        let height = galleys.iter().map(|g| g.size().y).fold(0.0, f32::max) + pad_y * 2.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(available, height), Sense::hover());
        let mut x = rect.left();
        for (c, g) in galleys.into_iter().enumerate() {
            ui.painter()
                .galley(egui::pos2(x, rect.top() + pad_y), g, color);
            x += widths[c] + gap;
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, line));
    };

    if !header.is_empty() {
        draw_row(ui, header, true, theme::CARD_STROKE);
    }
    for (i, row) in rows.iter().enumerate() {
        let line = if i + 1 == rows.len() {
            Color32::TRANSPARENT
        } else {
            theme::DIVIDER
        };
        draw_row(ui, row, false, line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn paragraphs_with_styles() {
        let blocks = parse("Hello **bold** and `code` and [link](https://x.y).");
        let Block::Paragraph(spans) = &blocks[0] else {
            panic!("not a paragraph")
        };
        assert_eq!(text(spans), "Hello bold and code and link.");
        assert!(spans.iter().any(|s| s.style.bold && s.text == "bold"));
        assert!(spans.iter().any(|s| s.style.code && s.text == "code"));
        assert!(
            spans
                .iter()
                .any(|s| s.style.link.as_deref() == Some("https://x.y"))
        );
    }

    #[test]
    fn tables() {
        let blocks = parse("| A | B |\n|---|---|\n| 1 | **2** |\n| 3 | 4 |\n");
        let Block::Table { header, rows } = &blocks[0] else {
            panic!("not a table: {blocks:?}")
        };
        assert_eq!(header.len(), 2);
        assert_eq!(text(&header[0]), "A");
        assert_eq!(rows.len(), 2);
        assert!(rows[0][1][0].style.bold);
    }

    #[test]
    fn lists_and_headings() {
        let blocks = parse("# Title\n\n- one\n- two\n\n1. a\n2. b\n");
        assert!(matches!(&blocks[0], Block::Heading(1, _)));
        assert!(matches!(&blocks[1], Block::List { start: None, items } if items.len() == 2));
        assert!(matches!(&blocks[2], Block::List { start: Some(1), .. }));
    }

    #[test]
    fn code_blocks_even_while_streaming() {
        let blocks = parse("```rust\nfn main() {}\n```");
        assert_eq!(
            blocks[0],
            Block::Code {
                lang: "rust".into(),
                text: "fn main() {}".into()
            }
        );
        // Not closed yet: still a code block.
        let blocks = parse("```sh\nls");
        assert!(matches!(&blocks[0], Block::Code { text, .. } if text == "ls"));
    }
}
