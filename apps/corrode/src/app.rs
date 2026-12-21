//! The window: sidebar, conversation and composer.
//!
//! egui is an "immediate mode" GUI: `ui()` runs every frame and simply draws
//! the current state. There are no widget objects to keep in sync; a button
//! is just `if ui.button("Send").clicked() { ... }`.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use corrode_ghost::{Animator, Scene};
use corrode_protocol::{CommandStatus, Thread};
use corrode_session::{
    Connection, Conversation, Entry, Event, Load, Session, ThreadState, TurnState, account_label,
    account_short, codex_version,
};
use eframe::egui::{self, Align, Id, Key, KeyboardShortcut, Layout, Modifiers, RichText};

use crate::backend::{Backend, Command};
use crate::widgets::{self, BoxStyle};
use crate::{ghost_ui, markdown, theme};

/// How long switching between chats takes, in seconds.
const VIEW_FADE: f64 = 0.18;

pub struct CorrodeApp {
    session: Session,
    /// Events from the background thread. `std::sync::mpsc` because the GUI
    /// side is not async: we take whatever has arrived each frame.
    events: Receiver<Event>,
    backend: Backend,
    /// Text in the message box.
    composer: String,
    /// Model for the next chat; `None` = the server's default.
    model: Option<String>,
    /// What's on screen, and since when. Used to fade in a new view.
    view: (String, f64),
    /// The ghost in the chat, and which chat it belongs to.
    ghost: Animator,
    ghost_thread: Option<String>,
    /// When the sidebar ghost started its hop (on hover).
    logo_hop: Option<f64>,
    /// Where the big ghost on the welcome screen was last drawn.
    welcome_ghost: Option<egui::Rect>,
    /// The ghost flying from the welcome screen into the chat: from where, since when.
    flight: Option<(egui::Rect, f64)>,
    /// The chat waiting for "really delete?".
    confirm_delete: Option<Thread>,
}

/// What the ghost in the chat shows right now.
#[derive(Clone, Copy)]
struct GhostNow {
    scene: Scene,
    t: f32,
    /// Something to show (working or finishing), not just idle.
    active: bool,
    /// Keep its place but don't draw it (it's still flying in).
    hidden: bool,
}

/// What the user clicked this frame. Collected while drawing and handled
/// afterwards, because while drawing we only borrow the session to read it.
enum Action {
    NewChat(Option<String>),
    ChooseFolder,
    Resume(Thread),
    Send,
    Stop,
    Copy(String),
    /// Right-click → "Delete chat…": ask first.
    AskDelete(Thread),
}

impl CorrodeApp {
    pub fn new(ctx: egui::Context) -> Self {
        crate::fonts::install(&ctx);
        theme::apply(&ctx);
        let (events_tx, events_rx) = channel();
        CorrodeApp {
            session: Session::default(),
            events: events_rx,
            backend: Backend::start(events_tx, ctx),
            composer: String::new(),
            model: None,
            view: (String::new(), 0.0),
            ghost: Animator::default(),
            ghost_thread: None,
            logo_hop: None,
            welcome_ghost: None,
            flight: None,
            confirm_delete: None,
        }
    }

    fn handle(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::NewChat(cwd) => self.session.new_chat(cwd),
            Action::ChooseFolder => {
                if let Some(path) = pick_folder() {
                    self.session.new_chat(Some(path));
                }
            }
            Action::Resume(thread) => {
                self.session.resume(&thread);
                self.backend.send(Command::Resume {
                    thread_id: thread.id,
                });
            }
            Action::Send => self.send(ctx.input(|i| i.time)),
            Action::Stop => self.stop(),
            Action::Copy(text) => ctx.copy_text(text),
            Action::AskDelete(thread) => self.confirm_delete = Some(thread),
        }
    }

    fn send(&mut self, now: f64) {
        let text = self.composer.trim().to_string();
        if text.is_empty() {
            return;
        }
        match &mut self.session.thread {
            // A new chat: start the thread, the message follows right after.
            ThreadState::Draft { cwd } => {
                let Some(cwd) = cwd.clone().or_else(pick_folder) else {
                    return; // no folder, nothing to do
                };
                self.session.start_thread(cwd.clone(), Some(text.clone()));
                // The big ghost flies from the middle to its place in the chat.
                if let Some(from) = self.welcome_ghost {
                    self.flight = Some((from, now));
                }
                self.backend.send(Command::StartThread {
                    cwd,
                    model: self.model.clone(),
                    first_message: Some(text),
                });
                self.composer.clear();
            }
            ThreadState::Ready(c) => {
                if c.send_message(text.clone()) {
                    self.backend.send(Command::SendMessage {
                        thread_id: c.thread_id.clone(),
                        text,
                    });
                    self.composer.clear();
                }
            }
            _ => {}
        }
    }

    fn stop(&mut self) {
        if let ThreadState::Ready(c) = &self.session.thread
            && let TurnState::Running(turn_id) = &c.turn
        {
            self.backend.send(Command::Interrupt {
                thread_id: c.thread_id.clone(),
                turn_id: turn_id.clone(),
            });
        }
    }

    /// "Delete this chat?" over a dimmed window, until answered.
    fn confirm_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(thread) = &self.confirm_delete else {
            return;
        };
        let mut answer = None;
        let frame = egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(20));
        let response = egui::Modal::new(Id::unique("confirm-delete"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(
                    RichText::new("Delete this chat?")
                        .size(18.0)
                        .color(theme::TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "“{}” will be deleted for good. It also disappears from the Codex app.",
                        thread.title()
                    ))
                    .color(theme::WEAK),
                );
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let delete =
                        egui::Button::new(RichText::new("Delete").color(egui::Color32::WHITE))
                            .fill(egui::Color32::from_rgb(190, 62, 52))
                            .corner_radius(9);
                    if ui.add(delete).clicked() {
                        answer = Some(true);
                    }
                    if widgets::chip(ui, RichText::new("Cancel"), true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        // Esc or a click next to the dialog means "no".
        if response.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                let thread_id = thread.id.clone();
                self.backend.send(Command::Delete { thread_id });
                self.confirm_delete = None;
            }
            Some(false) => self.confirm_delete = None,
            None => {}
        }
    }

    fn busy(&self) -> bool {
        matches!(&self.session.thread, ThreadState::Ready(c) if c.is_busy())
    }

    /// A name for what's on screen. When it changes, the new view fades in.
    fn view_key(&self) -> String {
        match &self.session.thread {
            ThreadState::Draft { cwd } => format!("draft:{}", cwd.as_deref().unwrap_or("")),
            ThreadState::Starting { .. } => "starting".into(),
            ThreadState::Ready(c) => format!("thread:{}", c.thread_id),
            ThreadState::Failed { .. } => "failed".into(),
        }
    }

    /// 0 → 1 over `VIEW_FADE` seconds after the view changed, eased out.
    /// Also says whether the view changed in this very frame.
    fn view_progress(&mut self, ctx: &egui::Context) -> (f32, bool) {
        let now = ctx.input(|i| i.time);
        let key = self.view_key();
        let changed = key != self.view.0;
        if changed {
            self.view = (key, now);
        }
        let t = ((now - self.view.1) / VIEW_FADE).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            ctx.request_repaint();
        }
        // "Ease out": fast at first, gentle at the end. Feels snappy.
        (egui::emath::easing::cubic_out(t), changed)
    }
}

impl eframe::App for CorrodeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // `try_iter` never blocks: it returns what's there and stops.
        for event in self.events.try_iter() {
            self.session.apply(event);
        }
        // While Codex works, redraw every second so "Thinking… 5s" counts up.
        if self.busy() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let (fade, just_opened) = self.view_progress(ui.ctx());
        let now = ui.input(|i| i.time);

        // The chat ghost follows what Codex does in the open chat.
        let ghost = match &self.session.thread {
            ThreadState::Ready(c) => {
                if self.ghost_thread.as_deref() != Some(c.thread_id.as_str()) {
                    self.ghost.reset();
                    self.ghost_thread = Some(c.thread_id.clone());
                }
                let (scene, t) = self.ghost.update(ghost_ui::activity(c), now);
                Some(GhostNow {
                    scene,
                    t,
                    active: self.ghost.is_active(),
                    hidden: self.flight.is_some(),
                })
            }
            _ => None,
        };
        // The sidebar ghost hops once when the mouse comes over it.
        // The small ghost in the sidebar steps aside while the big one is on
        // the welcome screen (or flying), so there are never two at once.
        let big_ghost_shown =
            matches!(self.session.thread, ThreadState::Draft { .. }) || self.flight.is_some();
        let logo_alpha = widgets::ease(ui, Id::unique("logo-visible"), !big_ghost_shown, 0.3);
        let logo = match self.logo_hop {
            Some(start) if now - start < corrode_ghost::scene::DONE_TIME as f64 => {
                (Scene::Done, (now - start) as f32)
            }
            _ => {
                self.logo_hop = None;
                (Scene::Idle, now as f32)
            }
        };

        let mut actions = Vec::new();
        // Esc stops Codex, unless it's closing the delete dialog.
        if ui.input(|i| i.key_pressed(Key::Escape)) && self.confirm_delete.is_none() {
            actions.push(Action::Stop);
        }

        egui::Panel::left("sidebar")
            .exact_size(260.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR)
                    .inner_margin(egui::Margin::symmetric(10, 14)),
            )
            .show(ui, |ui| {
                let hovered = sidebar(ui, &self.session, logo, logo_alpha, &mut actions);
                if hovered && logo_alpha > 0.9 && self.logo_hop.is_none() {
                    self.logo_hop = Some(now);
                }
            });

        egui::Panel::bottom("composer")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 6,
                        bottom: 16,
                    }),
            )
            .show(ui, |ui| {
                column(ui, |ui| {
                    composer(
                        ui,
                        &self.session,
                        &mut self.composer,
                        &mut self.model,
                        &mut actions,
                    )
                });
            });

        // Where the ghosts end up this frame (filled while drawing).
        let mut welcome_rect = None;
        let mut spot = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                let flying = self.flight.is_some();
                // The new view fades in and slides up a little.
                ui.multiply_opacity(fade);
                ui.add_space((1.0 - fade) * 10.0);
                match &self.session.thread {
                    ThreadState::Draft { .. } => {
                        welcome_rect = Some(welcome(ui, &self.session.connection, now));
                    }
                    ThreadState::Starting { cwd, pending } => column(ui, |ui| {
                        ui.add_space(28.0);
                        if let Some(text) = pending {
                            user_bubble(ui, text);
                        }
                        ui.horizontal(|ui| {
                            spot = Some(ghost_ui::stage_ex(
                                ui,
                                Scene::Walking,
                                now as f32,
                                ghost_ui::CHAT_UNIT,
                                0,
                                flying,
                            ));
                            ui.label(
                                RichText::new(format!("Opening {}…", folder_name(cwd)))
                                    .color(theme::WEAK),
                            );
                        });
                    }),
                    ThreadState::Failed { cwd, error } => column(ui, |ui| {
                        ui.add_space(28.0);
                        notice(ui, error, true);
                        if !cwd.is_empty()
                            && widgets::chip(ui, RichText::new("Try again"), true).clicked()
                        {
                            actions.push(Action::NewChat(Some(cwd.clone())));
                        }
                    }),
                    ThreadState::Ready(c) => {
                        spot = conversation(ui, c, just_opened, ghost, &mut actions);
                    }
                }
            });

        self.welcome_ghost = welcome_rect;
        // The flying ghost, above everything, until it has landed.
        if let Some((from, start)) = self.flight {
            let p = ((now - start) / ghost_ui::FLIGHT_TIME) as f32;
            let to = spot.unwrap_or(from);
            ghost_ui::paint_flight(ui.ctx(), from, to, p, now as f32);
            if (p >= 1.0 && spot.is_some()) || now - start > 3.0 {
                self.flight = None;
            }
        }

        self.confirm_delete_dialog(ui.ctx());

        let ctx = ui.ctx().clone();
        for action in actions {
            self.handle(&ctx, action);
        }
    }
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

/// Returns `true` when the mouse is over the logo ghost.
fn sidebar(
    ui: &mut egui::Ui,
    session: &Session,
    logo: (Scene, f32),
    logo_alpha: f32,
    actions: &mut Vec<Action>,
) -> bool {
    // Status sits at the bottom; panels inside the sidebar keep it there and
    // give the list above whatever height is left.
    egui::Panel::bottom("sidebar_status")
        .frame(egui::Frame::new().inner_margin(egui::Margin {
            left: 0,
            right: 0,
            top: 8,
            bottom: 0,
        }))
        .show(ui, |ui| status(ui, session));

    let logo_hovered = ui
        .horizontal(|ui| {
            ui.add_space(8.0);
            // Fades out (keeping its space) while the big ghost is shown.
            let r = ui
                .scope(|ui| {
                    ui.multiply_opacity(logo_alpha);
                    ghost_ui::logo(ui, logo.0, logo.1)
                })
                .inner;
            ui.add_space(2.0);
            ui.label(RichText::new("Corrode").size(18.0).color(theme::TEXT));
            r.hovered()
        })
        .inner;
    ui.add_space(8.0);

    let connected = matches!(session.connection, Connection::Connected(_));
    let new_chat = widgets::boxed_row(ui, 34.0, BoxStyle::CARD, false, connected, |ui| {
        ui.label(RichText::new("✏").color(theme::WEAK));
        ui.label(RichText::new("New chat").color(theme::TEXT));
    });
    if new_chat.clicked() {
        actions.push(Action::NewChat(session.cwd().map(String::from)));
    }

    section(ui, "Projects");
    let projects = session.projects(5);
    for project in &projects {
        let name = folder_name(project);
        // Two folders with the same name: show the parent folder too.
        let twin = projects.iter().filter(|p| folder_name(p) == name).count() > 1;
        let selected = matches!(session.thread, ThreadState::Draft { .. })
            && session.cwd() == Some(project.as_str());
        let row = widgets::boxed_row(ui, 30.0, BoxStyle::ROW, selected, connected, |ui| {
            ui.label(RichText::new("📁").color(theme::WEAK));
            ui.add(egui::Label::new(RichText::new(&name).color(theme::TEXT)).truncate());
            if twin {
                ui.add(
                    egui::Label::new(RichText::new(parent_name(project)).color(theme::WEAK))
                        .truncate(),
                );
            }
        });
        if row.on_hover_text(short_path(project)).clicked() {
            actions.push(Action::NewChat(Some(project.clone())));
        }
    }
    let add = widgets::boxed_row(ui, 30.0, BoxStyle::ROW, false, connected, |ui| {
        ui.label(RichText::new("＋").color(theme::WEAK));
        ui.label(RichText::new("Add folder…").color(theme::WEAK));
    });
    if add.clicked() {
        actions.push(Action::ChooseFolder);
    }

    section(ui, "Recent");
    if let Some(e) = &session.sidebar_error {
        ui.label(RichText::new(e).small().color(ui.visuals().error_fg_color));
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| match &session.threads {
            Load::Loading if connected => {
                ui.add_space(4.0);
                ui.spinner();
            }
            Load::Failed(e) => {
                ui.label(RichText::new("  Could not load chats").color(theme::WEAK))
                    .on_hover_text(e);
            }
            _ if session.thread_list().is_empty() => {
                ui.label(RichText::new("  No chats yet").color(theme::WEAK));
            }
            _ => {
                for thread in session.thread_list() {
                    let selected = session.thread_id() == Some(thread.id.as_str());
                    let row =
                        widgets::boxed_row(ui, 30.0, BoxStyle::ROW, selected, connected, |ui| {
                            if selected {
                                ui.label(RichText::new("▍").color(theme::ACCENT));
                            }
                            ui.add(
                                egui::Label::new(RichText::new(thread.title()).color(theme::TEXT))
                                    .truncate(),
                            );
                        });
                    let row = row.on_hover_text(short_path(&thread.cwd));
                    if row.clicked() && !selected {
                        actions.push(Action::Resume(thread.clone()));
                    }
                    // Right-click: a small menu for this chat.
                    row.context_menu(|ui| {
                        let delete = egui::Button::new(
                            RichText::new("🗑  Delete chat…").color(ui.visuals().error_fg_color),
                        )
                        .frame(false);
                        if ui.add(delete).clicked() {
                            actions.push(Action::AskDelete(thread.clone()));
                            ui.close();
                        }
                    });
                }
            }
        });
    logo_hovered
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new(title).small().color(theme::WEAK));
    });
    ui.add_space(2.0);
}

fn status(ui: &mut egui::Ui, session: &Session) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let (color, text, hover) = match &session.connection {
            Connection::Starting => (theme::WEAK, "Starting…".to_string(), String::new()),
            Connection::Connected(info) => (
                theme::GREEN,
                codex_version(info).map_or("Connected".into(), |v| format!("Codex {v}")),
                info.user_agent.clone(),
            ),
            Connection::Failed(e) => (
                ui.visuals().error_fg_color,
                "Not connected".into(),
                e.clone(),
            ),
            Connection::Disconnected => (
                ui.visuals().warn_fg_color,
                "App-server stopped".into(),
                "Restart Corrode to reconnect.".into(),
            ),
        };
        let r = ui.label(RichText::new("●").small().color(color))
            | ui.label(RichText::new(text).small().color(theme::WEAK));
        if !hover.is_empty() {
            r.on_hover_text(hover);
        }
        if let Load::Ready(a) = &session.account {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                // The email only shows on hover, so screenshots stay clean.
                ui.label(RichText::new(account_short(a)).small().color(theme::WEAK))
                    .on_hover_text(account_label(a));
            });
        }
    });
    if let Connection::Failed(e) = &session.connection {
        ui.label(RichText::new(e).small().color(ui.visuals().error_fg_color));
    }
}

// ---------------------------------------------------------------------------
// Main area
// ---------------------------------------------------------------------------

/// A centered column of at most `COLUMN_WIDTH`, like a page.
fn column<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let full = ui.available_rect_before_wrap();
    let width = (full.width() - 48.0).clamp(120.0, theme::COLUMN_WIDTH);
    let rect = egui::Rect::from_min_size(
        egui::pos2(full.center().x - width / 2.0, full.top()),
        egui::vec2(width, full.height().max(0.0)),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
        add,
    )
    .inner
}

/// Returns where the ghost is drawn.
fn welcome(ui: &mut egui::Ui, connection: &Connection, now: f64) -> egui::Rect {
    let (scene, text) = match connection {
        Connection::Starting => (Scene::Walking, "Waking up…"),
        Connection::Connected(_) => (Scene::Idle, "What are we building?"),
        Connection::Failed(_) | Connection::Disconnected => {
            (Scene::Sleeping, "Codex isn't running")
        }
    };
    ui.vertical_centered(|ui| {
        let size = ghost_ui::stage_size(ghost_ui::WELCOME_UNIT);
        ui.add_space((ui.available_height() * 0.42 - size.y).max(16.0));
        let rect = ghost_ui::stage_centered(ui, scene, now as f32, ghost_ui::WELCOME_UNIT);
        ui.add_space(8.0);
        ui.label(RichText::new(text).size(28.0).color(theme::TEXT));
        rect
    })
    .inner
}

/// The user's message: a rounded bubble on the right that fits its text.
fn user_bubble(ui: &mut egui::Ui, text: &str) {
    let padding = egui::vec2(16.0, 10.0);
    let max_text = ui.available_width() * 0.72 - padding.x * 2.0;
    let galley = ui.painter().layout(
        text.to_string(),
        egui::FontId::proportional(15.0),
        egui::Color32::WHITE,
        max_text,
    );
    let size = galley.size() + padding * 2.0;
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), size.y),
        egui::Sense::hover(),
    );
    let bubble = egui::Rect::from_min_size(egui::pos2(row.right() - size.x, row.top()), size);
    ui.painter().rect_filled(bubble, 18.0, theme::BUBBLE);
    ui.painter()
        .galley(bubble.min + padding, galley, egui::Color32::WHITE);
    ui.add_space(20.0);
}

fn conversation(
    ui: &mut egui::Ui,
    c: &Conversation,
    just_opened: bool,
    ghost: Option<GhostNow>,
    actions: &mut Vec<Action>,
) -> Option<egui::Rect> {
    // Each chat has its own scroll position, so switching never slides
    // from where the previous chat was.
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("chat", &c.thread_id))
        .auto_shrink(false)
        // Follow new text as it streams in, unless the user scrolled up.
        .stick_to_bottom(true);
    if just_opened {
        // Open at the latest message, without scrolling there visibly.
        area = area.vertical_scroll_offset(1.0e9);
    }
    area.show(ui, |ui| {
        let mut spot = None;
        column(ui, |ui| {
            ui.add_space(28.0);
            if c.entries.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "Ask Codex something about {}.",
                        folder_name(&c.cwd)
                    ))
                    .color(theme::WEAK),
                );
            }
            let groups = turn_groups(&c.entries);
            let last = groups.len().saturating_sub(1);
            for (i, group) in groups.into_iter().enumerate() {
                let running = i == last && c.is_busy();
                let ghost = if i == last { ghost } else { None };
                if let Some(rect) = turn_ui(ui, &c.thread_id, i, group, running, c, ghost, actions)
                {
                    spot = Some(rect);
                }
            }
            ui.add_space(20.0);
        });
        spot
    })
    .inner
}

/// The entries of one turn: the user's message and what followed it.
struct TurnGroup<'a> {
    user: Option<&'a str>,
    rest: &'a [Entry],
}

/// Split the flat list of entries at each user message.
fn turn_groups(entries: &[Entry]) -> Vec<TurnGroup<'_>> {
    let mut groups = Vec::new();
    let mut start = 0;
    for (i, e) in entries.iter().enumerate() {
        if let Entry::User(_) = e
            && i > start
        {
            groups.push(make_group(&entries[start..i]));
            start = i;
        }
    }
    if start < entries.len() {
        groups.push(make_group(&entries[start..]));
    }
    groups
}

fn make_group(entries: &[Entry]) -> TurnGroup<'_> {
    match entries.first() {
        Some(Entry::User(text)) => TurnGroup {
            user: Some(text),
            rest: &entries[1..],
        },
        _ => TurnGroup {
            user: None,
            rest: entries,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn turn_ui(
    ui: &mut egui::Ui,
    thread_id: &str,
    index: usize,
    group: TurnGroup<'_>,
    running: bool,
    c: &Conversation,
    ghost: Option<GhostNow>,
    actions: &mut Vec<Action>,
) -> Option<egui::Rect> {
    if let Some(text) = group.user {
        user_bubble(ui, text);
    }
    let duration = group.rest.iter().find_map(|e| match e {
        Entry::TurnDone { duration_ms } => Some(*duration_ms),
        _ => None,
    });
    // The last agent message is the answer; everything before it is work.
    let answer = if running {
        None
    } else {
        group
            .rest
            .iter()
            .rposition(|e| matches!(e, Entry::Agent { .. }))
    };
    let work: Vec<&Entry> = group
        .rest
        .iter()
        .enumerate()
        .filter(|(i, e)| {
            Some(*i) != answer && matches!(e, Entry::Agent { .. } | Entry::Command { .. })
        })
        .map(|(_, e)| e)
        .collect();

    if running {
        for e in &work {
            work_ui(ui, e);
        }
    } else if !work.is_empty() || matches!(duration, Some(Some(_))) {
        let id = Id::unique(("work", thread_id, index));
        let openness = widgets::openness(ui, id);
        let label = match duration {
            Some(Some(ms)) => format!("Worked for {}", format_duration(ms)),
            _ => "Worked".to_string(),
        };
        // A compact row: text plus a chevron that turns as it opens.
        let header = ui
            .horizontal(|ui| {
                let r = widgets::chip(ui, RichText::new(label).color(theme::WEAK), true);
                widgets::chevron(ui, openness, theme::WEAK);
                r
            })
            .inner;
        if header.clicked() {
            widgets::toggle_open(ui, id);
        }
        widgets::fold_out(ui, id, |ui| {
            if work.is_empty() {
                ui.label(RichText::new("Nothing to show.").color(theme::WEAK));
            }
            for e in &work {
                work_ui(ui, e);
            }
        });
        ui.add_space(8.0);
    }

    if let Some(Entry::Agent { text, .. }) = answer.map(|i| &group.rest[i]) {
        markdown::show(ui, text, false);
        let copy = ui
            .horizontal(|ui| {
                widgets::chip(ui, RichText::new("⧉ Copy").small().color(theme::WEAK), true)
            })
            .inner
            .on_hover_text("Copy the answer");
        if copy.clicked() {
            actions.push(Action::Copy(text.clone()));
        }
    }

    for e in group.rest {
        if let Entry::Notice { text, is_error } = e {
            notice(ui, text, *is_error);
        }
    }

    // The ghost shows what Codex is doing, and finishes with a little
    // animation after the answer. Its row grows and shrinks smoothly.
    let mut spot = None;
    if let Some(g) = ghost {
        let visible = running || g.active;
        let height = ghost_ui::stage_size(ghost_ui::CHAT_UNIT).y;
        widgets::reveal(
            ui,
            Id::unique(("ghost", thread_id)),
            visible,
            height,
            |ui| {
                spot = Some(ghost_ui::stage_ex(
                    ui,
                    g.scene,
                    g.t,
                    ghost_ui::CHAT_UNIT,
                    0,
                    g.hidden,
                ));
                ui.add_space(6.0);
                let text = c
                    .status_line
                    .clone()
                    .unwrap_or_else(|| ghost_label(g.scene, c, group.rest));
                ui.label(RichText::new(text).color(theme::WEAK));
            },
        );
    }
    ui.add_space(26.0);
    spot
}

/// What the ghost's row says next to it.
fn ghost_label(scene: Scene, c: &Conversation, turn: &[Entry]) -> String {
    let secs = c
        .elapsed_secs()
        .map(|s| format!(" {s}s"))
        .unwrap_or_default();
    match scene {
        Scene::Thinking => format!("Thinking…{secs}"),
        Scene::Idea => "Got it!".into(),
        Scene::LaptopOut | Scene::Typing => format!("Writing…{secs}"),
        Scene::Terminal => {
            let running = turn.iter().rev().find_map(|e| match e {
                Entry::Command {
                    command,
                    status: CommandStatus::InProgress,
                    ..
                } => Some(display_command(command)),
                _ => None,
            });
            match running {
                Some(cmd) => format!("Running {cmd}"),
                None => format!("Running a command…{secs}"),
            }
        }
        Scene::LaptopIn => "Wrapping up…".into(),
        Scene::Done => "Done".into(),
        Scene::Failed => "That didn't work".into(),
        Scene::Idle | Scene::Walking | Scene::Sleeping => String::new(),
    }
}

/// A notice in a soft box: ⚠ for errors, ⓘ otherwise.
fn notice(ui: &mut egui::Ui, text: &str, is_error: bool) {
    let (icon, color) = if is_error {
        ("⚠", ui.visuals().error_fg_color)
    } else {
        ("ⓘ", theme::WEAK)
    };
    egui::Frame::new()
        .fill(theme::CARD)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icon).color(color));
                ui.label(RichText::new(text).color(color));
            });
        });
    ui.add_space(6.0);
}

/// One step of Codex's work: a note in between, or a command.
fn work_ui(ui: &mut egui::Ui, entry: &Entry) {
    match entry {
        Entry::Agent { text, .. } => {
            ui.add_space(2.0);
            markdown::show(ui, text, true);
        }
        Entry::Command {
            item_id,
            command,
            output,
            status,
            exit_code,
        } => {
            let id = Id::unique(("cmd", item_id));
            let open = widgets::is_open(ui, id);
            let openness = widgets::openness(ui, id);
            let (mark, color) = match (status, exit_code) {
                (CommandStatus::InProgress, _) => ("running".to_string(), theme::WEAK),
                (CommandStatus::Declined, _) => {
                    ("declined".to_string(), ui.visuals().warn_fg_color)
                }
                (_, Some(0)) => ("✓".to_string(), theme::GREEN),
                (_, Some(code)) => (format!("exit {code}"), ui.visuals().warn_fg_color),
                (CommandStatus::Failed, None) => ("failed".to_string(), ui.visuals().warn_fg_color),
                _ => (String::new(), theme::WEAK),
            };
            let shown = display_command(command);
            let row = widgets::boxed_row(ui, 34.0, BoxStyle::CARD, open, true, |ui| {
                widgets::chevron(ui, openness, theme::WEAK);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(&mark).small().color(color));
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("$ {shown}"))
                                .monospace()
                                .color(theme::TEXT),
                        )
                        .truncate(),
                    );
                });
            });
            if row.on_hover_text(command).clicked() {
                widgets::toggle_open(ui, id);
            }
            widgets::fold_out(ui, id, |ui| {
                if output.trim().is_empty() {
                    ui.label(RichText::new("  (no output)").color(theme::WEAK));
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(("out", item_id))
                        .max_height(260.0)
                        .show(ui, |ui| {
                            markdown::code_block(ui, "output", output.trim_end())
                        });
                }
            });
            ui.add_space(4.0);
        }
        _ => {}
    }
}

fn composer(
    ui: &mut egui::Ui,
    session: &Session,
    text: &mut String,
    model: &mut Option<String>,
    actions: &mut Vec<Action>,
) {
    let connected = matches!(session.connection, Connection::Connected(_));
    let draft = matches!(session.thread, ThreadState::Draft { .. });
    let busy = matches!(&session.thread, ThreadState::Ready(c) if c.is_busy());

    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
        .corner_radius(18)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            let edit = egui::TextEdit::multiline(text)
                .hint_text(RichText::new("Ask Codex anything").color(theme::WEAK))
                // No border of its own: the card around it is the frame.
                .frame(egui::Frame::NONE)
                .background_color(theme::CARD)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                // Shift+Enter makes a new line; plain Enter is ours (send).
                .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
            let response = ui.add(edit);
            let enter = response.has_focus()
                && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none());
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                // Folder chip: in a new chat it picks the folder.
                let label = match session.cwd() {
                    Some(cwd) => format!("📁 {}", folder_name(cwd)),
                    None => "📁 Choose folder".to_string(),
                };
                let chip = widgets::chip(ui, RichText::new(label).small(), draft && connected)
                    .on_hover_text(
                        session
                            .cwd()
                            .map_or("Codex works inside this folder".into(), short_path),
                    );
                if chip.clicked() && draft {
                    actions.push(Action::ChooseFolder);
                }
                widgets::chip(
                    ui,
                    RichText::new("🔒 Read-only").small().color(theme::WEAK),
                    false,
                )
                .on_hover_text(
                    "Codex can read this folder but not change it. Approvals come next.",
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_send = connected && !busy && !text.trim().is_empty();
                    if busy {
                        if widgets::round_button(ui, "■", true)
                            .on_hover_text("Stop (Esc)")
                            .clicked()
                        {
                            actions.push(Action::Stop);
                        }
                    } else if (widgets::round_button(ui, "↑", can_send)
                        .on_hover_text("Send (Enter) · new line with Shift+Enter")
                        .clicked()
                        || enter)
                        && can_send
                    {
                        actions.push(Action::Send);
                        response.request_focus();
                    }
                    ui.add_space(4.0);
                    if draft {
                        model_picker(ui, session, model);
                    } else if let ThreadState::Ready(c) = &session.thread {
                        ui.label(
                            RichText::new(model_name(session, &c.model))
                                .small()
                                .color(theme::WEAK),
                        );
                    }
                });
            });
        });
}

fn model_picker(ui: &mut egui::Ui, session: &Session, model: &mut Option<String>) {
    let models = session.model_list();
    if models.is_empty() {
        return;
    }
    let default_name = models
        .iter()
        .find(|m| m.is_default)
        .map_or("Default".to_string(), |m| m.display_name.clone());
    let selected = match model {
        Some(id) => model_name(session, id),
        None => default_name.clone(),
    };
    egui::ComboBox::from_id_salt("model")
        .selected_text(RichText::new(selected).small())
        .show_ui(ui, |ui| {
            ui.selectable_value(model, None, format!("{default_name} (default)"));
            for m in models.iter().filter(|m| !m.is_default && !m.hidden) {
                ui.selectable_value(model, Some(m.id.clone()), &m.display_name)
                    .on_hover_text(&m.description);
            }
        });
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn pick_folder() -> Option<String> {
    // The system's folder dialog. It blocks until the user picks or cancels,
    // which is fine for a dialog.
    rfd::FileDialog::new()
        .set_title("Choose a project folder")
        .pick_folder()
        .map(|p| p.to_string_lossy().into_owned())
}

fn model_name(session: &Session, id: &str) -> String {
    session
        .model_list()
        .iter()
        .find(|m| m.id == id || m.model == id)
        .map_or(id.to_string(), |m| m.display_name.clone())
}

/// `/Users/paul/Developer/Corrode` → `~/Developer/Corrode`
fn short_path(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_string(),
    }
}

/// `/Users/paul/Developer/Corrode` → `Corrode`
fn folder_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or(path.to_string(), |n| n.to_string_lossy().into_owned())
}

/// `/Users/paul/Desktop/test` → `Desktop`
fn parent_name(path: &str) -> String {
    std::path::Path::new(path)
        .parent()
        .map(|p| folder_name(&p.to_string_lossy()))
        .unwrap_or_default()
}

/// `8000` → `8s`, `95000` → `1m 35s`
fn format_duration(ms: i64) -> String {
    let secs = (ms / 1000).max(1);
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {}s", secs / 60, secs % 60)
    }
}

/// Codex wraps commands in a shell: `/bin/zsh -lc "ls -la"`. Show `ls -la`.
fn display_command(command: &str) -> String {
    for marker in [" -lc ", " -c "] {
        if let Some(pos) = command.find(marker)
            && !command[..pos].contains(' ')
        {
            let inner = command[pos + marker.len()..].trim();
            let unquoted = inner
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| inner.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(inner);
            return unquoted.to_string();
        }
    }
    command.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_the_shell_wrapper() {
        assert_eq!(
            display_command(r#"/bin/zsh -lc "printf 'test' > test.txt""#),
            "printf 'test' > test.txt"
        );
        assert_eq!(display_command("bash -c 'ls -la'"), "ls -la");
        assert_eq!(display_command("ls -la"), "ls -la");
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(8000), "8s");
        assert_eq!(format_duration(95000), "1m 35s");
        assert_eq!(format_duration(10), "1s");
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("/Users/p/Desktop/test"), "test");
        assert_eq!(parent_name("/Users/p/Desktop/test"), "Desktop");
    }

    #[test]
    fn groups_turns() {
        let entries = vec![
            Entry::User("a".into()),
            Entry::Agent {
                item_id: "1".into(),
                text: "x".into(),
            },
            Entry::TurnDone { duration_ms: None },
            Entry::User("b".into()),
        ];
        let groups = turn_groups(&entries);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].user, Some("a"));
        assert_eq!(groups[0].rest.len(), 2);
        assert_eq!(groups[1].rest.len(), 0);
    }
}
