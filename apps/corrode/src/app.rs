//! The window: sidebar, conversation and composer.
//!
//! egui is an "immediate mode" GUI: `ui()` runs every frame and simply draws
//! the current state. There are no widget objects to keep in sync; a button
//! is just `if ui.button("Send").clicked() { ... }`.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use corrode_ghost::{Animator, Scene};
use corrode_protocol::{
    Account, ApprovalDecision, CommandStatus, FileUpdateChange, PatchChangeKind, RequestId, Thread,
};
use corrode_session::{
    Access, Approval, ApprovalKind, Connection, Conversation, Entry, Event, Load, Session,
    ThreadState, TurnState, account_label, account_short, codex_version,
};
use eframe::egui::{self, Align, Id, Key, KeyboardShortcut, Layout, Modifiers, RichText};

use crate::backend::{Backend, Command};
use crate::icons::{self, Icon};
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
    /// The chat waiting for a new name.
    rename_thread: Option<Thread>,
    rename_text: String,
    profile_dialog: bool,
    settings_dialog: bool,
    confirm_logout: bool,
    /// "Give Codex full access?" is open.
    confirm_full: bool,
    /// Show archived chats instead of recent chats in the sidebar.
    show_archived: bool,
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
    /// Right-click → "Delete chat": ask first.
    AskDelete(Thread),
    AskRename(Thread),
    Archive(Thread),
    Unarchive(Thread),
    ShowArchived,
    ShowRecent,
    Login,
    OpenProfile,
    OpenSettings,
    AskLogout,
    /// The user answered an approval card.
    Answer(RequestId, ApprovalDecision),
    /// A new access level from the chip. Full access asks first.
    SetAccess(Access),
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
            rename_thread: None,
            rename_text: String::new(),
            profile_dialog: false,
            settings_dialog: false,
            confirm_logout: false,
            confirm_full: false,
            show_archived: false,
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
            Action::AskRename(thread) => {
                self.rename_text = thread.title().to_string();
                self.rename_thread = Some(thread);
            }
            Action::Archive(thread) => self.backend.send(Command::Archive {
                thread_id: thread.id,
            }),
            Action::Unarchive(thread) => self.backend.send(Command::Unarchive {
                thread_id: thread.id,
            }),
            Action::ShowArchived => self.show_archived = true,
            Action::ShowRecent => self.show_archived = false,
            Action::Login => self.backend.send(Command::Login),
            Action::OpenProfile => self.profile_dialog = true,
            Action::OpenSettings => self.settings_dialog = true,
            Action::AskLogout => self.confirm_logout = true,
            Action::Answer(id, decision) => self.answer(&id, decision),
            Action::SetAccess(Access::Full) => self.confirm_full = true,
            Action::SetAccess(access) => self.session.access = access,
        }
    }

    /// Send the user's answer and take the card away.
    fn answer(&mut self, id: &RequestId, decision: ApprovalDecision) {
        let yes = matches!(
            decision,
            ApprovalDecision::Accept | ApprovalDecision::AcceptForSession
        );
        if let ThreadState::Ready(c) = &mut self.session.thread
            && c.answer(id, yes).is_some()
        {
            self.backend.send(Command::Answer {
                id: id.clone(),
                decision,
            });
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
                    access: self.session.access,
                    first_message: Some(text),
                });
                self.composer.clear();
            }
            ThreadState::Ready(c) => {
                if c.send_message(text.clone()) {
                    self.backend.send(Command::SendMessage {
                        thread_id: c.thread_id.clone(),
                        text,
                        access: self.session.access,
                    });
                    self.composer.clear();
                }
            }
            _ => {}
        }
    }

    fn stop(&mut self) {
        // Codex is waiting on a question: "cancel" says no and stops the
        // turn in one go.
        let waiting: Vec<RequestId> = match &self.session.thread {
            ThreadState::Ready(c) => c.approvals.iter().map(|a| a.id.clone()).collect(),
            _ => Vec::new(),
        };
        if !waiting.is_empty() {
            for id in waiting {
                self.answer(&id, ApprovalDecision::Cancel);
            }
            return;
        }
        if let ThreadState::Ready(c) = &self.session.thread
            && let TurnState::Running(turn_id) = &c.turn
        {
            self.backend.send(Command::Interrupt {
                thread_id: c.thread_id.clone(),
                turn_id: turn_id.clone(),
            });
        }
    }

    fn profile_dialog(&mut self, ctx: &egui::Context) {
        if !self.profile_dialog {
            return;
        }
        let mut close = false;
        let frame = egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(20));
        let response = egui::Modal::new(Id::unique("profile"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.horizontal(|ui| {
                    let rect = egui::Rect::from_center_size(
                        ui.cursor().left_top() + egui::vec2(18.0, 18.0),
                        egui::vec2(36.0, 36.0),
                    );
                    ui.add_space(36.0);
                    ui.painter()
                        .circle_filled(rect.center(), 18.0, theme::ACCENT);
                    let initials = account_initials_from_session(&self.session);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        initials,
                        egui::FontId::proportional(14.0),
                        theme::ON_ACCENT,
                    );
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(account_name_from_session(&self.session))
                                .size(16.0)
                                .color(theme::TEXT),
                        );
                        ui.label(
                            RichText::new(account_detail_from_session(&self.session))
                                .small()
                                .color(theme::WEAK),
                        );
                    });
                });
                ui.add_space(16.0);
                ui.label(RichText::new("Account").small().color(theme::WEAK));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(account_label_from_session(&self.session)).color(theme::TEXT),
                );
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::chip(ui, RichText::new("Close"), true).clicked() {
                        close = true;
                    }
                });
            });
        if response.response.clicked_elsewhere() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            self.profile_dialog = false;
        }
    }

    fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.settings_dialog {
            return;
        }
        let mut close = false;
        let frame = egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(20));
        let response = egui::Modal::new(Id::unique("settings"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new("Settings").size(18.0).color(theme::TEXT));
                ui.add_space(12.0);
                ui.label(RichText::new("Default access").small().color(theme::WEAK));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for access in Access::ALL {
                        let selected = self.session.access == access;
                        if widgets::chip(
                            ui,
                            RichText::new(access.label()).color(if selected {
                                theme::ON_ACCENT
                            } else {
                                theme::TEXT
                            }),
                            true,
                        )
                        .clicked()
                        {
                            self.session.access = access;
                        }
                    }
                });
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::chip(ui, RichText::new("Close"), true).clicked() {
                        close = true;
                    }
                });
            });
        if response.response.clicked_elsewhere() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            self.settings_dialog = false;
        }
    }

    fn confirm_logout_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_logout {
            return;
        }
        let mut answer = None;
        let frame = egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(20));
        let response = egui::Modal::new(Id::unique("confirm-logout"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::LogOut, theme::DANGER);
                    ui.label(RichText::new("Log out?").size(18.0).color(theme::TEXT));
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Corrode will disconnect this ChatGPT account.")
                        .color(theme::WEAK),
                );
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::danger_button(ui, "Log out").clicked() {
                        answer = Some(true);
                    }
                    if widgets::chip(ui, RichText::new("Cancel"), true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if response.response.clicked_elsewhere() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.backend.send(Command::Logout);
                self.confirm_logout = false;
            }
            Some(false) => self.confirm_logout = false,
            None => {}
        }
    }

    /// Rename an existing chat in a small modal, in the same visual language
    /// as delete and full-access confirmations.
    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(thread) = self.rename_thread.clone() else {
            return;
        };
        let mut answer = None;
        let frame = egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(20));
        let response = egui::Modal::new(Id::unique("rename-chat"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new("Rename chat").size(18.0).color(theme::TEXT));
                ui.add_space(10.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.rename_text)
                        .desired_width(f32::INFINITY)
                        .hint_text("Chat name"),
                );
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save = widgets::primary_button(ui, "Save");
                    if save.clicked()
                        || (response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        answer = Some(true);
                    }
                    if widgets::chip(ui, RichText::new("Cancel"), true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if response.response.clicked_elsewhere() {
            answer = Some(false);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                let name = self.rename_text.trim().to_string();
                if !name.is_empty() {
                    self.backend.send(Command::Rename {
                        thread_id: thread.id,
                        name,
                    });
                }
                self.rename_thread = None;
            }
            Some(false) => self.rename_thread = None,
            None => {}
        }
    }

    /// "Give Codex full access?" over a dimmed window, until answered.
    fn confirm_full_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_full {
            return;
        }
        let mut answer = None;
        let frame = egui::Frame::new()
            .fill(theme::CARD)
            .stroke(egui::Stroke::new(1.0, theme::CARD_STROKE))
            .corner_radius(16)
            .inner_margin(egui::Margin::same(20));
        let response = egui::Modal::new(Id::unique("confirm-full"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Warning, theme::DANGER);
                    ui.label(
                        RichText::new("Give Codex full access?")
                            .size(18.0)
                            .color(theme::TEXT),
                    );
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Codex can then run any command and change or delete any file on \
                         this Mac, also outside the project, and it will never ask first.",
                    )
                    .color(theme::WEAK),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Only for projects you trust. It applies to this chat only.")
                        .color(theme::WEAK),
                );
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let allow = widgets::danger_button(ui, "Allow full access");
                    if allow.clicked() {
                        answer = Some(true);
                    }
                    if widgets::chip(ui, RichText::new("Cancel"), true).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if response.should_close() {
            answer = Some(false);
        }
        if let Some(yes) = answer {
            if yes {
                self.session.access = Access::Full;
            }
            self.confirm_full = false;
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
                    let delete = widgets::danger_button(ui, "Delete");
                    if delete.clicked() {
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
    /// macOS keeps sending scroll events after a flick ("momentum"). egui
    /// would smooth the big ones out over several frames, so the view trails
    /// behind the fingers. Marking each trackpad event as a fresh touch makes
    /// egui apply it right away: the view moves exactly as the OS says.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let events = std::mem::take(&mut raw_input.events);
        for event in events {
            if let egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                source,
                modifiers,
                ..
            } = &event
                && matches!(
                    source,
                    egui::MouseWheelSource::Trackpad | egui::MouseWheelSource::Momentum
                )
            {
                raw_input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::Vec2::ZERO,
                    phase: egui::TouchPhase::Start,
                    source: *source,
                    modifiers: *modifiers,
                });
            }
            raw_input.events.push(event);
        }
    }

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
        let dialog_open = self.confirm_delete.is_some()
            || self.confirm_full
            || self.rename_thread.is_some()
            || self.profile_dialog
            || self.settings_dialog
            || self.confirm_logout;
        if ui.input(|i| i.key_pressed(Key::Escape)) && !dialog_open {
            actions.push(Action::Stop);
        }
        // ⌘⏎ says yes to the question Codex is waiting on, as in the Codex app.
        if !dialog_open
            && let Some(first) = self
                .session
                .conversation()
                .and_then(|c| c.approvals.first())
            && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
        {
            actions.push(Action::Answer(first.id.clone(), ApprovalDecision::Accept));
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
                let hovered = sidebar(
                    ui,
                    &self.session,
                    logo,
                    logo_alpha,
                    self.show_archived,
                    &mut actions,
                );
                if hovered && logo_alpha > 0.9 && self.logo_hop.is_none() {
                    self.logo_hop = Some(now);
                }
            });

        egui::Panel::bottom("composer")
            // No line above it: the composer card is enough of an edge.
            .show_separator_line(false)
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
        self.rename_dialog(ui.ctx());
        self.profile_dialog(ui.ctx());
        self.settings_dialog(ui.ctx());
        self.confirm_logout_dialog(ui.ctx());
        self.confirm_full_dialog(ui.ctx());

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
    show_archived: bool,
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
        .show(ui, |ui| status(ui, session, show_archived, actions));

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
        icons::icon(ui, Icon::Plus, theme::ACCENT);
        ui.label(RichText::new("New chat").color(theme::TEXT));
    });
    if new_chat.clicked() {
        actions.push(Action::NewChat(session.cwd().map(String::from)));
    }

    if show_archived {
        let back = widgets::boxed_row(ui, 30.0, BoxStyle::ROW, false, true, |ui| {
            ui.label(RichText::new("‹  Recent").color(theme::WEAK));
        });
        if back.clicked() {
            actions.push(Action::ShowRecent);
        }
        section(ui, "Archive");
    } else {
        section(ui, "Recent");
    }
    if let Some(e) = &session.sidebar_error {
        ui.label(RichText::new(e).small().color(ui.visuals().error_fg_color));
    }
    let threads: Vec<_> = session
        .thread_list()
        .iter()
        .filter(|thread| thread.archived == show_archived)
        .collect();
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
            _ if threads.is_empty() => {
                let empty = if show_archived {
                    "  No archived chats"
                } else {
                    "  No chats yet"
                };
                ui.label(RichText::new(empty).color(theme::WEAK));
            }
            _ => {
                for thread in threads {
                    let selected = session.thread_id() == Some(thread.id.as_str());
                    let row =
                        widgets::boxed_row(ui, 30.0, BoxStyle::ROW, selected, connected, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(thread.title()).color(theme::TEXT))
                                    .truncate(),
                            );
                        });
                    if selected {
                        icons::selected_bar(ui.painter(), row.rect, theme::ACCENT);
                    }
                    let row = row.on_hover_text(short_path(&thread.cwd));
                    if row.clicked() && !selected {
                        actions.push(Action::Resume(thread.clone()));
                    }
                    // Right-click: a small menu for this chat.
                    widgets::menu(&row).show(|ui| {
                        if !thread.archived
                            && widgets::menu_item(ui, Icon::Pencil, "Rename", theme::TEXT).clicked()
                        {
                            actions.push(Action::AskRename(thread.clone()));
                            ui.close();
                        }
                        let archived = thread.archived;
                        let (icon, label) = if archived {
                            (Icon::Archive, "Unarchive")
                        } else {
                            (Icon::Archive, "Archive")
                        };
                        if widgets::menu_item(ui, icon, label, theme::TEXT).clicked() {
                            if archived {
                                actions.push(Action::Unarchive(thread.clone()));
                            } else {
                                actions.push(Action::Archive(thread.clone()));
                            }
                            ui.close();
                        }
                        if widgets::menu_item(ui, Icon::Trash, "Delete chat", theme::DANGER)
                            .clicked()
                        {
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

fn account_initials_from_session(session: &Session) -> String {
    if let Load::Ready(a) = &session.account {
        if let Some(Account::Chatgpt {
            email: Some(email), ..
        }) = &a.account
        {
            let first = email
                .split('@')
                .next()
                .unwrap_or("User")
                .trim()
                .chars()
                .next()
                .unwrap_or('U');
            return first.to_uppercase().to_string();
        }
    }
    "U".into()
}

fn account_name_from_session(session: &Session) -> String {
    if let Load::Ready(a) = &session.account {
        if let Some(Account::Chatgpt {
            email: Some(email), ..
        }) = &a.account
        {
            return email.split('@').next().unwrap_or("ChatGPT").to_string();
        }
        return account_short(a);
    }
    "Not signed in".into()
}

fn account_detail_from_session(session: &Session) -> String {
    if let Load::Ready(a) = &session.account {
        if let Some(Account::Chatgpt { plan_type, .. }) = &a.account {
            return format!("ChatGPT · {plan_type}");
        }
        return account_short(a);
    }
    "Account".into()
}

fn account_label_from_session(session: &Session) -> String {
    if let Load::Ready(a) = &session.account {
        account_label(a)
    } else {
        "Sign in to your Codex account.".into()
    }
}

fn status(ui: &mut egui::Ui, session: &Session, show_archived: bool, actions: &mut Vec<Action>) {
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
        let dot = ui
            .allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover())
            .1;
        icons::paint(ui.painter(), dot.rect, Icon::Dot, color);
        let r = dot | ui.label(RichText::new(text).small().color(theme::WEAK));
        if !hover.is_empty() {
            r.on_hover_text(hover);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            if let Load::Ready(a) = &session.account {
                let signed_in = a.account.is_some();
                let size = egui::vec2(36.0, 32.0);
                let (rect, account) = ui.allocate_exact_size(size, egui::Sense::click());
                let hovered = ui.ctx().animate_bool_with_time(
                    account.id.with("hover"),
                    account.hovered(),
                    0.12,
                );
                let fill = widgets::mix(egui::Color32::TRANSPARENT, theme::HOVER, hovered);
                ui.painter().rect_filled(rect, 8.0, fill);
                ui.painter().circle_filled(
                    egui::pos2(rect.center().x, rect.center().y),
                    13.0,
                    if signed_in {
                        theme::ACCENT
                    } else {
                        theme::CHIP_HOVER
                    },
                );
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    account_initials_from_session(session),
                    egui::FontId::proportional(11.0),
                    if signed_in {
                        theme::ON_ACCENT
                    } else {
                        theme::WEAK
                    },
                );
                account
                    .clone()
                    .on_hover_cursor(egui::CursorIcon::PointingHand);

                egui::Popup::menu(&account)
                    .frame(widgets::menu_frame())
                    .show(|ui| {
                        if signed_in {
                            if widgets::menu_item(ui, Icon::User, "Profile", theme::TEXT).clicked()
                            {
                                actions.push(Action::OpenProfile);
                                ui.close();
                            }
                            if widgets::menu_item(ui, Icon::Settings, "Settings", theme::TEXT)
                                .clicked()
                            {
                                actions.push(Action::OpenSettings);
                                ui.close();
                            }
                            if widgets::menu_item(ui, Icon::LogOut, "Log out", theme::DANGER)
                                .clicked()
                            {
                                actions.push(Action::AskLogout);
                                ui.close();
                            }
                        } else if widgets::menu_item(ui, Icon::User, "Log in", theme::TEXT)
                            .clicked()
                        {
                            actions.push(Action::Login);
                            ui.close();
                        }
                    });
            }
            let (archive_label, archive_action) = if show_archived {
                ("Recent chats", Action::ShowRecent)
            } else {
                ("Archived chats", Action::ShowArchived)
            };
            let size = egui::vec2(36.0, 32.0);
            let (rect, archive) = ui.allocate_exact_size(size, egui::Sense::click());
            let hovered =
                ui.ctx()
                    .animate_bool_with_time(archive.id.with("hover"), archive.hovered(), 0.12);
            let fill = widgets::mix(egui::Color32::TRANSPARENT, theme::HOVER, hovered);
            ui.painter().rect_filled(rect, 8.0, fill);
            icons::paint(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), egui::vec2(14.0, 14.0)),
                Icon::Archive,
                theme::WEAK,
            );
            let archive = archive
                .clone()
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(archive_label);
            egui::Popup::menu(&archive)
                .frame(widgets::menu_frame())
                .show(|ui| {
                    if widgets::menu_item(ui, Icon::Archive, archive_label, theme::TEXT).clicked() {
                        actions.push(archive_action);
                        ui.close();
                    }
                });
        });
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
    // from where the previous chat was. We follow new output ourselves
    // (instead of `stick_to_bottom`), so it never fights the user.
    // A pass egui repeats (see `request_discard` below) is not a new opening.
    let just_opened = just_opened && ui.ctx().current_pass_index() == 0;
    let fid = Id::unique(("follow", &c.thread_id));
    let mut follow: Follow = ui.data(|d| d.get_temp(fid)).unwrap_or_default();
    if just_opened {
        follow.on = true;
    }
    let area_rect = ui.available_rect_before_wrap();
    let scrolling_up = ui.input(|i| {
        let over = i.pointer.hover_pos().is_some_and(|p| area_rect.contains(p));
        over && i.smooth_scroll_delta.y > 0.5
    });
    if scrolling_up {
        follow.on = false;
    }
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("chat", &c.thread_id))
        .auto_shrink(false);
    // Where we put the view this frame, if we move it.
    let set = if just_opened {
        // How tall the chat is, we only know after this pass (see below).
        None
    } else if follow.on {
        // Right at the bottom, no animation: new lines simply appear.
        Some(follow.max)
    } else {
        None
    };
    if let Some(offset) = set {
        area = area.vertical_scroll_offset(offset);
    }
    let out = area.show(ui, |ui| {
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
            // Turns far outside the view are not laid out again: they only
            // take up the height they had last time. Long chats stay fast.
            let view = ui.clip_rect().expand(600.0);
            let width = ui.available_width().round() as i32;
            for (i, group) in groups.into_iter().enumerate() {
                let hid = Id::unique(("turn-height", &c.thread_id, i, width));
                let known: Option<f32> = ui.data(|d| d.get_temp(hid));
                let top = ui.cursor().top();
                if i != last
                    && let Some(h) = known
                    && (top > view.bottom() || top + h < view.top())
                {
                    ui.add_space(h);
                    continue;
                }
                let running = i == last && c.is_busy();
                let ghost = if i == last { ghost } else { None };
                if let Some(rect) = turn_ui(ui, &c.thread_id, i, group, running, c, ghost, actions)
                {
                    spot = Some(rect);
                }
                let h = ui.cursor().top() - top;
                ui.data_mut(|d| d.insert_temp(hid, h));
            }
            ui.add_space(20.0);
        });
        spot
    });

    let max = (out.content_size.y - out.inner_rect.height()).max(0.0);
    let offset = out.state.clamped_offset().y;
    match set {
        // The view moved away from where we put it: the user grabbed the
        // scroll bar or scrolled. Stop following.
        Some(o) if offset < o.min(max) - 1.0 => follow.on = false,
        _ => {}
    }
    // Back at the very bottom: follow again.
    if !follow.on && !scrolling_up && offset >= max - 2.0 {
        follow.on = true;
    }
    follow.max = max;
    if just_opened {
        // Now we know where the bottom is. Throw this pass away and draw
        // again right there, so the chat opens at the latest message with
        // nothing blank or scrolling in between.
        ui.ctx()
            .request_discard("open the chat at the latest message");
    } else if follow.on && max - offset >= 0.5 {
        // New output came in this frame: show it in the next one.
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(fid, follow));
    out.inner
}

/// Whether the chat follows new output, and how far down the bottom was
/// last frame.
#[derive(Clone, Copy)]
struct Follow {
    on: bool,
    max: f32,
}

impl Default for Follow {
    fn default() -> Self {
        Self { on: true, max: 0.0 }
    }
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
            Some(*i) != answer
                && matches!(
                    e,
                    Entry::Agent { .. } | Entry::Command { .. } | Entry::FileChange { .. }
                )
        })
        .map(|(_, e)| e)
        .collect();

    if running {
        for e in &work {
            work_ui(ui, e);
        }
        // Questions Codex waits on, right where the work stopped.
        for approval in &c.approvals {
            approval_card(ui, approval, group.rest, actions);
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
                widgets::icon_chip(
                    ui,
                    Icon::Copy,
                    RichText::new("Copy").small().color(theme::WEAK),
                    true,
                )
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
        let t = widgets::ease(ui, Id::unique(("ghost", thread_id)), visible, 0.25);
        if t > 0.0 {
            let width = ui.available_width();
            let (row, _) =
                ui.allocate_exact_size(egui::vec2(width, height * t), egui::Sense::hover());
            let view = ui.clip_rect();
            // Sticky: when its row is below the visible part of the chat,
            // the ghost waits at the bottom edge, just above the composer.
            // Scrolled all the way down, it sits under the output again.
            let lift = if visible {
                (row.top() + height - (view.bottom() - 6.0)).max(0.0)
            } else {
                0.0
            };
            let place = egui::Rect::from_min_size(
                row.min - egui::vec2(0.0, lift),
                egui::vec2(width, height),
            );
            if lift > 0.0 {
                // The backdrop fades in as the ghost lifts, so it never flickers.
                backdrop(
                    ui.painter(),
                    view,
                    place.top() - 10.0,
                    (lift / 24.0).min(1.0),
                );
            }
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(place)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            child.set_clip_rect(if lift > 0.0 {
                view
            } else {
                row.intersect(view)
            });
            child.multiply_opacity(t);
            spot = Some(ghost_ui::stage_ex(
                &mut child,
                g.scene,
                g.t,
                ghost_ui::CHAT_UNIT,
                0,
                g.hidden,
            ));
            child.add_space(6.0);
            let text = c
                .status_line
                .clone()
                .unwrap_or_else(|| ghost_label(g.scene, c, group.rest));
            child.label(RichText::new(text).color(theme::WEAK));
        }
    }
    ui.add_space(26.0);
    spot
}

/// Covers the chat under the pinned ghost: fades in from `top`, solid below.
fn backdrop(painter: &egui::Painter, view: egui::Rect, top: f32, strength: f32) {
    let fade = 18.0;
    let bg = theme::BG.gamma_multiply(strength);
    let solid = egui::Rect::from_min_max(egui::pos2(view.left(), top + fade), view.right_bottom());
    painter.rect_filled(solid, 0.0, bg);
    let mut mesh = egui::Mesh::default();
    let (l, r) = (view.left(), view.right());
    mesh.colored_vertex(egui::pos2(l, top), egui::Color32::TRANSPARENT);
    mesh.colored_vertex(egui::pos2(r, top), egui::Color32::TRANSPARENT);
    mesh.colored_vertex(egui::pos2(r, top + fade), bg);
    mesh.colored_vertex(egui::pos2(l, top + fade), bg);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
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
        Scene::Asking => "Waiting for your answer".into(),
        Scene::Declined => "Declined".into(),
        Scene::Idle | Scene::Walking | Scene::Sleeping => String::new(),
    }
}

/// A notice in a soft box: ⚠ for errors, ⓘ otherwise.
fn notice(ui: &mut egui::Ui, text: &str, is_error: bool) {
    let (icon, color) = if is_error {
        (Icon::Warning, ui.visuals().error_fg_color)
    } else {
        (Icon::Info, theme::WEAK)
    };
    egui::Frame::new()
        .fill(theme::CARD)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                icons::icon(ui, icon, color);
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
                // Success gets a drawn check mark instead of text.
                (_, Some(0)) => (String::new(), theme::GREEN),
                (_, Some(code)) => (format!("exit {code}"), ui.visuals().warn_fg_color),
                (CommandStatus::Failed, None) => ("failed".to_string(), ui.visuals().warn_fg_color),
                _ => (String::new(), theme::WEAK),
            };
            let shown = display_command(command);
            let row = widgets::boxed_row(ui, 34.0, BoxStyle::CARD, open, true, |ui| {
                widgets::chevron(ui, openness, theme::WEAK);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if *exit_code == Some(0) && *status != CommandStatus::InProgress {
                        icons::icon(ui, Icon::Check, theme::GREEN);
                    } else {
                        ui.label(RichText::new(&mark).small().color(color));
                    }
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
        Entry::FileChange {
            item_id, changes, ..
        } => {
            for (n, change) in changes.iter().enumerate() {
                file_change_ui(ui, (item_id, n), change, false);
            }
        }
        _ => {}
    }
}

/// One changed file: a row with its name and +/- counts that folds out to
/// the diff. `open` folds it out from the start.
fn file_change_ui(ui: &mut egui::Ui, key: (&str, usize), change: &FileUpdateChange, open: bool) {
    let id = Id::unique(("file", key.0, key.1));
    if open
        && !widgets::is_open(ui, id)
        && ui.data(|d| d.get_temp::<bool>(id.with("init")).is_none())
    {
        ui.data_mut(|d| d.insert_temp(id.with("init"), true));
        widgets::toggle_open(ui, id);
    }
    let lines = diff_lines(change);
    let added = lines.iter().filter(|(k, _)| *k == DiffLine::Added).count();
    let removed = lines
        .iter()
        .filter(|(k, _)| *k == DiffLine::Removed)
        .count();
    let what = match &change.kind {
        PatchChangeKind::Add => "new",
        PatchChangeKind::Delete => "deleted",
        PatchChangeKind::Update { move_path: Some(_) } => "moved",
        PatchChangeKind::Update { move_path: None } => "",
    };
    let openness = widgets::openness(ui, id);
    let row = widgets::boxed_row(
        ui,
        34.0,
        BoxStyle::CARD,
        widgets::is_open(ui, id),
        true,
        |ui| {
            widgets::chevron(ui, openness, theme::WEAK);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("\u{2212}{removed}"))
                        .small()
                        .color(theme::DANGER),
                );
                ui.label(
                    RichText::new(format!("+{added}"))
                        .small()
                        .color(theme::GREEN),
                );
                if !what.is_empty() {
                    ui.label(RichText::new(what).small().color(theme::WEAK));
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(short_path(&change.path))
                            .monospace()
                            .color(theme::TEXT),
                    )
                    .truncate(),
                );
            });
        },
    );
    if row.on_hover_text(&change.path).clicked() {
        widgets::toggle_open(ui, id);
    }
    widgets::fold_out(ui, id, |ui| diff_view(ui, id, &lines));
    ui.add_space(4.0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffLine {
    Added,
    Removed,
    /// `@@ -1,3 +1,4 @@` and file headers.
    Header,
    Context,
}

/// The lines of a change, each with its kind. A new file may come as its
/// plain content: then every line is added.
fn diff_lines(change: &FileUpdateChange) -> Vec<(DiffLine, &str)> {
    let is_unified = change
        .diff
        .lines()
        .any(|l| l.starts_with("@@") || l.starts_with("+++") || l.starts_with("---"));
    change
        .diff
        .lines()
        .map(|line| {
            if !is_unified {
                let kind = match change.kind {
                    PatchChangeKind::Add => DiffLine::Added,
                    PatchChangeKind::Delete => DiffLine::Removed,
                    PatchChangeKind::Update { .. } => DiffLine::Context,
                };
                return (kind, line);
            }
            if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
                (DiffLine::Header, line)
            } else if let Some(rest) = line.strip_prefix('+') {
                (DiffLine::Added, rest)
            } else if let Some(rest) = line.strip_prefix('-') {
                (DiffLine::Removed, rest)
            } else {
                (DiffLine::Context, line.strip_prefix(' ').unwrap_or(line))
            }
        })
        .collect()
}

/// The diff, one row per line with a green or red tint. Only the rows in
/// view are drawn, so long diffs stay fast.
fn diff_view(ui: &mut egui::Ui, id: Id, lines: &[(DiffLine, &str)]) {
    if lines.is_empty() {
        ui.label(RichText::new("  (no changes to show)").color(theme::WEAK));
        return;
    }
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 3.0;
    egui::Frame::new()
        .fill(theme::CODE_BG)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(0, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(id.with("diff"))
                .max_height(320.0)
                .auto_shrink([false, true])
                .show_rows(ui, row_h, lines.len(), |ui, range| {
                    for (kind, text) in &lines[range] {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), row_h),
                            egui::Sense::hover(),
                        );
                        let (sign, color, tint) = match kind {
                            DiffLine::Added => ("+", theme::GREEN, Some(theme::GREEN)),
                            DiffLine::Removed => ("\u{2212}", theme::DANGER, Some(theme::DANGER)),
                            DiffLine::Header => ("", theme::WEAK, None),
                            DiffLine::Context => ("", theme::TEXT, None),
                        };
                        if let Some(tint) = tint {
                            ui.painter()
                                .rect_filled(rect, 0.0, tint.gamma_multiply(0.12));
                        }
                        let y = rect.center().y;
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, y),
                            egui::Align2::LEFT_CENTER,
                            sign,
                            font.clone(),
                            color,
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 26.0, y),
                            egui::Align2::LEFT_CENTER,
                            text,
                            font.clone(),
                            if *kind == DiffLine::Context {
                                theme::TEXT
                            } else {
                                color
                            },
                        );
                    }
                });
        });
}

/// Codex waits for a yes: what it wants to do, and three answers.
fn approval_card(
    ui: &mut egui::Ui,
    approval: &Approval,
    turn: &[Entry],
    actions: &mut Vec<Action>,
) {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.55)))
        .corner_radius(12)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = match &approval.kind {
                ApprovalKind::Command { .. } => "Codex wants to run a command".to_string(),
                ApprovalKind::Files => {
                    let n = turn
                        .iter()
                        .find_map(|e| match e {
                            Entry::FileChange {
                                item_id, changes, ..
                            } if *item_id == approval.item_id => Some(changes.len()),
                            _ => None,
                        })
                        .unwrap_or(0);
                    match n {
                        1 => "Codex wants to change a file".to_string(),
                        0 => "Codex wants to change files".to_string(),
                        n => format!("Codex wants to change {n} files"),
                    }
                }
            };
            ui.label(RichText::new(title).color(theme::TEXT).strong());
            if let Some(reason) = approval.reason.as_deref().filter(|r| !r.trim().is_empty()) {
                ui.label(RichText::new(reason).color(theme::WEAK));
            }
            ui.add_space(6.0);
            match &approval.kind {
                ApprovalKind::Command { command, cwd } => {
                    markdown::code_block(ui, "command", &display_command(command));
                    if let Some(cwd) = cwd {
                        ui.label(
                            RichText::new(format!("in {}", short_path(cwd)))
                                .small()
                                .color(theme::WEAK),
                        );
                    }
                }
                ApprovalKind::Files => {
                    let changes = turn.iter().find_map(|e| match e {
                        Entry::FileChange {
                            item_id, changes, ..
                        } if *item_id == approval.item_id => Some(changes),
                        _ => None,
                    });
                    for (n, change) in changes.into_iter().flatten().enumerate() {
                        // Unfolded right away: you should see what you approve.
                        file_change_ui(ui, (&approval.item_id, n), change, true);
                    }
                }
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let allow = widgets::primary_button(ui, "Allow  \u{2318}\u{23CE}");
                if allow.on_hover_text("Allow once (Command+Return)").clicked() {
                    actions.push(Action::Answer(
                        approval.id.clone(),
                        ApprovalDecision::Accept,
                    ));
                }
                if widgets::chip(ui, RichText::new("Allow for this chat"), true)
                    .on_hover_text("Don't ask again for the same kind of thing in this chat")
                    .clicked()
                {
                    actions.push(Action::Answer(
                        approval.id.clone(),
                        ApprovalDecision::AcceptForSession,
                    ));
                }
                if widgets::chip(ui, RichText::new("Decline"), true)
                    .on_hover_text("Codex goes on without it. Esc declines and stops.")
                    .clicked()
                {
                    actions.push(Action::Answer(
                        approval.id.clone(),
                        ApprovalDecision::Decline,
                    ));
                }
            });
        });
    ui.add_space(8.0);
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
                    Some(cwd) => folder_name(cwd),
                    None => "Choose folder".to_string(),
                };
                let chip = widgets::icon_chip(
                    ui,
                    Icon::Folder,
                    RichText::new(label).small(),
                    draft && connected,
                )
                .on_hover_text(
                    session
                        .cwd()
                        .map_or("Codex works inside this folder".into(), short_path),
                );
                if chip.clicked() && draft {
                    actions.push(Action::ChooseFolder);
                }
                access_chip(ui, session.access, connected, actions);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_send = connected && !busy && !text.trim().is_empty();
                    if busy {
                        if widgets::round_button(ui, Icon::Stop, true)
                            .on_hover_text("Stop (Esc)")
                            .clicked()
                        {
                            actions.push(Action::Stop);
                        }
                    } else if (widgets::round_button(ui, Icon::ArrowUp, can_send)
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
                    ui.add_space(2.0);
                    usage_chip(ui, session);
                });
            });
        });
}

/// Next to the model: a small ring with the highest usage. A click opens
/// a card with a bar for the context and each limit.
fn usage_chip(ui: &mut egui::Ui, session: &Session) {
    let context = session.conversation().and_then(|c| c.context_percent());
    let windows: Vec<_> = session
        .rate_limits
        .iter()
        .flat_map(|l| [l.primary, l.secondary])
        .flatten()
        .collect();
    let highest = windows
        .iter()
        .map(|w| w.used_percent.clamp(0, 100) as u8)
        .chain(context)
        .max();
    let Some(highest) = highest else {
        return; // nothing known yet
    };

    let (rect, chip) = ui.allocate_exact_size(egui::vec2(56.0, 26.0), egui::Sense::click());
    widgets::paint_box(ui, rect, chip.id, BoxStyle::CHIP, false, true, &chip);
    let ring = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        egui::vec2(12.0, 12.0),
    );
    widgets::paint_meter(ui.painter(), ring, highest as f32 / 100.0);
    ui.painter().text(
        egui::pos2(rect.left() + 27.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        format!("{highest}%"),
        egui::TextStyle::Small.resolve(ui.style()),
        theme::WEAK,
    );
    let chip = chip
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Usage");

    egui::Popup::menu(&chip)
        .frame(widgets::menu_frame().inner_margin(egui::Margin::same(14)))
        .show(|ui| {
            ui.set_width(280.0);
            let mut first = true;
            let mut gap = |ui: &mut egui::Ui| {
                if !std::mem::take(&mut first) {
                    ui.add_space(14.0);
                }
            };
            if let Some(p) = context {
                gap(ui);
                usage_row(ui, "Context", p as f32 / 100.0, None, "This chat");
            }
            for w in &windows {
                gap(ui);
                let name = match w.window_duration_mins {
                    Some(m) if m < 1440 => format!("{} limit", window_name(Some(m))),
                    other => window_name(other),
                };
                // Where in the window we are now: the marker on the bar.
                let now_mark = match (w.resets_at, w.window_duration_mins) {
                    (Some(at), Some(mins)) if mins > 0 => {
                        let left = (at - unix_now()) as f32 / (mins as f32 * 60.0);
                        Some((1.0 - left).clamp(0.0, 1.0))
                    }
                    _ => None,
                };
                let sub = match w.resets_at {
                    Some(at) => format!("Resets {}", resets_in(at)),
                    None => String::new(),
                };
                usage_row(ui, &name, w.used_percent as f32 / 100.0, now_mark, &sub);
            }
        });
}

/// One row in the usage card: name and percent, a bar, a quiet line below.
/// `now` marks how far through its time window we are.
fn usage_row(ui: &mut egui::Ui, name: &str, used: f32, now: Option<f32>, sub: &str) {
    let used = used.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).color(theme::TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{:.0}%", used * 100.0)).color(theme::WEAK));
        });
    });
    ui.add_space(2.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover());
    let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 6.0));
    ui.painter().rect_filled(bar, 3.0, theme::CHIP);
    let color = if used >= 0.9 {
        theme::DANGER
    } else {
        theme::ACCENT
    };
    if used > 0.0 {
        let fill = egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * used, bar.height()));
        ui.painter().rect_filled(fill, 3.0, color);
    }
    if let Some(t) = now {
        let x = bar.left() + bar.width() * t;
        ui.painter().rect_filled(
            egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::vec2(2.0, 12.0)),
            1.0,
            theme::TEXT,
        );
    }
    if !sub.is_empty() {
        ui.add_space(2.0);
        ui.label(RichText::new(sub).small().color(theme::WEAK));
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// "5h", "Weekly", ... for a limit window of this many minutes.
fn window_name(mins: Option<i64>) -> String {
    match mins {
        Some(10080) => "Weekly".into(),
        Some(1440) => "Daily".into(),
        Some(m) if m % 1440 == 0 => format!("{}d", m / 1440),
        Some(m) if m % 60 == 0 => format!("{}h", m / 60),
        Some(m) => format!("{m}m"),
        None => "Limit".into(),
    }
}

/// "in 2h 10m" for a Unix time in seconds.
fn resets_in(at: i64) -> String {
    let secs = (at - unix_now()).max(0);
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    match (d, h) {
        (0, 0) => format!("in {}m", m.max(1)),
        (0, _) => format!("in {h}h {m}m"),
        _ => format!("in {d}d {h}h"),
    }
}

/// The access level of this chat. A click opens a small menu; full access
/// is shown in red, so it is never on by accident.
fn access_chip(ui: &mut egui::Ui, access: Access, enabled: bool, actions: &mut Vec<Action>) {
    let icon = access_icon(access);
    let color = if access == Access::Full {
        theme::DANGER
    } else {
        theme::WEAK
    };
    let chip = widgets::icon_chip(
        ui,
        icon,
        RichText::new(access.label()).small().color(color),
        enabled,
    )
    .on_hover_text(access.description());
    egui::Popup::menu(&chip)
        .frame(widgets::menu_frame())
        .show(|ui| {
            for a in Access::ALL {
                let color = if a == Access::Full {
                    theme::DANGER
                } else {
                    theme::TEXT
                };
                let item = widgets::menu_item(ui, access_icon(a), a.label(), color)
                    .on_hover_text(a.description());
                if a == access {
                    icons::selected_bar(ui.painter(), item.rect, theme::ACCENT);
                }
                if item.clicked() {
                    if a != access {
                        actions.push(Action::SetAccess(a));
                    }
                    ui.close();
                }
            }
        });
}

fn access_icon(access: Access) -> Icon {
    match access {
        Access::ReadOnly => Icon::Lock,
        Access::Workspace => Icon::Folder,
        Access::Full => Icon::Warning,
    }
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
    fn limit_window_names() {
        assert_eq!(window_name(Some(300)), "5h");
        assert_eq!(window_name(Some(10080)), "Weekly");
        assert_eq!(window_name(Some(2880)), "2d");
        assert_eq!(window_name(None), "Limit");
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("/Users/p/Desktop/test"), "test");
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

#[cfg(test)]
mod open_test {
    use super::*;

    /// All text drawn in one frame.
    fn texts(shapes: &[egui::epaint::ClippedShape]) -> String {
        let mut out = String::new();
        for s in shapes {
            if let egui::Shape::Text(t) = &s.shape {
                out.push_str(t.galley.text());
                out.push('\n');
            }
        }
        out
    }

    #[test]
    fn a_long_chat_opens_at_the_latest_message() {
        let mut c = Conversation::new("t".into(), "/tmp/p".into(), "m".into());
        for i in 0..40 {
            c.entries.push(Entry::User(format!("Question {i}")));
            c.entries.push(Entry::Agent {
                item_id: format!("a{i}"),
                text: "A long answer line.\n\n".repeat(10),
            });
            c.entries.push(Entry::TurnDone {
                duration_ms: Some(1000),
            });
        }
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 760.0),
            )),
            ..Default::default()
        };
        let frame = |open: bool| {
            let mut out = ctx.run_ui(input(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    conversation(ui, &c, open, None, &mut Vec::new());
                });
            });
            out.textures_delta.clear();
            out
        };
        // The very first picture already shows the end of the chat.
        let first = texts(&frame(true).shapes);
        assert!(first.contains("Question 39"), "{first}");
        assert!(!first.contains("Question 0\n"), "{first}");
        // And it stays there.
        for _ in 0..30 {
            frame(false);
        }
        let later = texts(&frame(false).shapes);
        assert!(later.contains("Question 39"), "{later}");
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// `cargo test --release -p corrode frame_time -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn frame_time() {
        let answer = "## Result\n\nSome **bold** text and `code` with a [link](https://x.y). "
            .repeat(8)
            + "\n\n| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n- one\n- two\n- three\n";
        let mut c = Conversation::new("t".into(), "/tmp/p".into(), "m".into());
        for i in 0..60 {
            c.entries
                .push(Entry::User(format!("Question {i}: what does this do?")));
            c.entries.push(Entry::Command {
                item_id: format!("c{i}"),
                command: "ls -la".into(),
                output: "a\nb\n".into(),
                status: CommandStatus::Completed,
                exit_code: Some(0),
            });
            c.entries.push(Entry::Agent {
                item_id: format!("a{i}"),
                text: answer.clone(),
            });
            c.entries.push(Entry::TurnDone {
                duration_ms: Some(8000),
            });
        }
        let ctx = egui::Context::default();
        let input = |wheel: f32| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 760.0),
            )),
            events: if wheel != 0.0 {
                vec![
                    egui::Event::PointerMoved(egui::pos2(500.0, 400.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, wheel),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                        source: egui::MouseWheelSource::Trackpad,
                    },
                ]
            } else {
                vec![]
            },
            ..Default::default()
        };
        let wheel = std::cell::Cell::new(0.0f32);
        let run = |c: &Conversation, open: bool| {
            let t = std::time::Instant::now();
            let mut out = ctx.run_ui(input(wheel.get()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let mut a = Vec::new();
                    conversation(ui, c, open, None, &mut a);
                });
            });
            out.textures_delta.clear();
            let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
            t.elapsed().as_secs_f64() * 1000.0
        };
        for _ in 0..5 {
            run(&c, true);
        }
        let n = 50;
        let steady: f64 = (0..n).map(|_| run(&c, false)).sum::<f64>() / n as f64;
        // Streaming: the last answer grows every frame.
        let mut stream = 0.0;
        for k in 0..n {
            if let Some(Entry::Agent { text, .. }) = c
                .entries
                .iter_mut()
                .rev()
                .find(|e| matches!(e, Entry::Agent { .. }))
            {
                text.push_str(&format!(" word{k}"));
            }
            stream += run(&c, false);
        }
        println!(
            "steady {steady:.2} ms/frame, streaming {:.2} ms/frame",
            stream / n as f64
        );
        wheel.set(40.0);
        let times: Vec<f64> = (0..300).map(|_| run(&c, false)).collect();
        let avg = times.iter().sum::<f64>() / times.len() as f64;
        let max = times.iter().cloned().fold(0.0, f64::max);
        let f: Follow = ctx
            .data(|d| d.get_temp(Id::unique(("follow", "t"))))
            .unwrap_or_default();
        println!(
            "scrolling up: avg {avg:.2} ms, max {max:.2} ms, bottom {}, following {}",
            f.max, f.on
        );
    }
}
