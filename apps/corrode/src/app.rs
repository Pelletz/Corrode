//! The window: top bar, conversation and composer.
//!
//! egui is an "immediate mode" GUI: `ui()` runs every frame and simply draws
//! the current state. There are no widget objects to keep in sync; a button
//! is just `if ui.button("Send").clicked() { ... }`.

use std::sync::mpsc::{Receiver, channel};

use corrode_protocol::CommandStatus;
use corrode_session::{
    Connection, Conversation, Entry, Load, Session, ThreadState, TurnState, account_label,
    account_short, codex_version,
};
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText};

use crate::backend::{Backend, Command};

pub struct CorrodeApp {
    session: Session,
    /// Events from the background thread. `std::sync::mpsc` because the GUI
    /// side is not async: we take whatever has arrived each frame.
    events: Receiver<corrode_session::Event>,
    backend: Backend,
    /// Text in the message box.
    composer: String,
    /// Model for the next chat; `None` = the server's default.
    model: Option<String>,
}

impl CorrodeApp {
    pub fn new(ctx: egui::Context) -> Self {
        let (events_tx, events_rx) = channel();
        CorrodeApp {
            session: Session::default(),
            events: events_rx,
            backend: Backend::start(events_tx, ctx),
            composer: String::new(),
            model: None,
        }
    }

    fn connected(&self) -> bool {
        matches!(self.session.connection, Connection::Connected(_))
    }

    /// Start a new conversation in `cwd`.
    fn start_thread(&mut self, cwd: String) {
        self.session.start_thread(cwd.clone());
        self.backend.send(Command::StartThread {
            cwd,
            model: self.model.clone(),
        });
    }

    /// Open the system's folder picker. It blocks until the user picks or
    /// cancels, which is fine for a dialog.
    fn choose_folder(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a project folder")
            .pick_folder()
        {
            self.start_thread(path.to_string_lossy().into_owned());
        }
    }

    fn send_message(&mut self) {
        let text = self.composer.trim().to_string();
        if text.is_empty() {
            return;
        }
        if let ThreadState::Ready(c) = &mut self.session.thread
            && c.send_message(text.clone())
        {
            self.backend.send(Command::SendMessage {
                thread_id: c.thread_id.clone(),
                text,
            });
            self.composer.clear();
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
}

impl eframe::App for CorrodeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // `try_iter` never blocks: it returns what's there and stops.
        for event in self.events.try_iter() {
            self.session.apply(event);
        }

        // Esc stops a running turn.
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.stop();
        }

        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));

        if matches!(self.session.thread, ThreadState::Ready(_)) {
            egui::Panel::bottom("composer").show(ui, |ui| self.composer(ui));
        }

        egui::CentralPanel::default().show(ui, |ui| match &self.session.thread {
            ThreadState::NoProject => self.welcome(ui),
            ThreadState::Starting { cwd } => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Starting a conversation in {}", short_path(cwd)));
                });
            }
            ThreadState::Failed { cwd, error } => {
                ui.colored_label(ui.visuals().error_fg_color, error);
                if !cwd.is_empty() && ui.button("Try again").clicked() {
                    let cwd = cwd.clone();
                    self.start_thread(cwd);
                }
            }
            ThreadState::Ready(c) => conversation(ui, c),
        });
    }
}

impl CorrodeApp {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Corrode").strong());
            ui.separator();
            connection_status(ui, &self.session.connection);

            // Everything after this sits at the right edge.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &self.session.account {
                    Load::Loading => {
                        ui.spinner();
                    }
                    Load::Ready(a) => {
                        // The email only shows on hover, so screenshots stay clean.
                        ui.label(account_short(a)).on_hover_text(account_label(a));
                    }
                    Load::Failed(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, "Account unknown")
                            .on_hover_text(e);
                    }
                }
            });
        });

        ui.horizontal(|ui| {
            let connected = self.connected();
            let folder = match &self.session.thread {
                ThreadState::Starting { cwd } | ThreadState::Failed { cwd, .. } => {
                    Some(cwd.clone())
                }
                ThreadState::Ready(c) => Some(c.cwd.clone()),
                ThreadState::NoProject => None,
            };
            if let Some(folder) = &folder {
                ui.label("📁").on_hover_text(folder);
                ui.label(short_path(folder)).on_hover_text(folder);
            }
            if ui
                .add_enabled(connected, egui::Button::new("Choose folder…"))
                .clicked()
            {
                self.choose_folder();
            }
            if let ThreadState::Ready(c) = &self.session.thread {
                let (cwd, busy) = (c.cwd.clone(), c.is_busy());
                if ui
                    .add_enabled(!busy, egui::Button::new("New chat"))
                    .on_hover_text("Start a fresh conversation in this folder")
                    .clicked()
                {
                    self.start_thread(cwd);
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.model_picker(ui);
            });
        });
        ui.add_space(4.0);
    }

    fn model_picker(&mut self, ui: &mut egui::Ui) {
        let models = self.session.model_list().to_vec();
        if models.is_empty() {
            return;
        }
        let name_of = |id: &str| {
            models
                .iter()
                .find(|m| m.id == id)
                .map_or(id.to_string(), |m| m.display_name.clone())
        };
        let default_name = models
            .iter()
            .find(|m| m.is_default)
            .map(|m| m.display_name.clone())
            .unwrap_or_else(|| "Default".into());
        let selected = match &self.model {
            Some(id) => name_of(id),
            None => default_name.clone(),
        };
        egui::ComboBox::from_id_salt("model")
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.model, None, format!("{default_name} (default)"));
                for m in models.iter().filter(|m| !m.is_default && !m.hidden) {
                    ui.selectable_value(&mut self.model, Some(m.id.clone()), &m.display_name)
                        .on_hover_text(&m.description);
                }
            })
            .response
            .on_hover_text("Model for the next chat");
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            ui.heading("Choose a project folder");
            ui.add_space(4.0);
            ui.label("Codex works inside this folder.");
            ui.label(
                RichText::new(
                    "For now it can only read files there. Editing comes with approvals.",
                )
                .weak(),
            );
            ui.add_space(12.0);
            if ui
                .add_enabled(self.connected(), egui::Button::new("Choose folder…"))
                .clicked()
            {
                self.choose_folder();
            }
        });
    }

    fn composer(&mut self, ui: &mut egui::Ui) {
        let busy = matches!(&self.session.thread, ThreadState::Ready(c) if c.is_busy());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let button_width = 70.0;
            let edit = egui::TextEdit::multiline(&mut self.composer)
                .hint_text("Message Codex · Enter to send, Shift+Enter for a new line")
                .desired_rows(2)
                .desired_width(ui.available_width() - button_width)
                // Shift+Enter makes a new line; plain Enter is ours (send).
                .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
            let response = ui.add(edit);
            let enter = response.has_focus()
                && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none());

            if busy {
                if ui.button("Stop").on_hover_text("Esc").clicked() {
                    self.stop();
                }
            } else {
                let can_send = !self.composer.trim().is_empty();
                if (ui
                    .add_enabled(can_send, egui::Button::new("Send"))
                    .clicked()
                    || enter)
                    && can_send
                {
                    self.send_message();
                    response.request_focus();
                }
            }
        });
        ui.add_space(6.0);
    }
}

fn connection_status(ui: &mut egui::Ui, connection: &Connection) {
    let (color, text, hover) = match connection {
        Connection::Starting => (Color32::GRAY, "Starting…".to_string(), String::new()),
        Connection::Connected(info) => (
            Color32::from_rgb(80, 180, 100),
            match codex_version(info) {
                Some(v) => format!("Connected · Codex {v}"),
                None => "Connected".into(),
            },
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
    let response = ui.label(RichText::new("●").color(color)) | ui.label(text);
    if !hover.is_empty() {
        response.on_hover_text(hover);
    }
    // Show connection errors in full, they're the first thing to fix.
    if let Connection::Failed(e) = connection {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

fn conversation(ui: &mut egui::Ui, c: &Conversation) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        // Follow new text as it streams in, unless the user scrolled up.
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if c.entries.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "Ask Codex something about {}. Model: {}",
                        short_path(&c.cwd),
                        c.model
                    ))
                    .weak(),
                );
            }
            for entry in &c.entries {
                entry_ui(ui, entry);
                ui.add_space(8.0);
            }
            if c.is_busy() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let text = c.status_line.as_deref().unwrap_or("Codex is working…");
                    ui.label(RichText::new(text).weak());
                });
            }
        });
}

fn entry_ui(ui: &mut egui::Ui, entry: &Entry) {
    match entry {
        Entry::User(text) => {
            egui::Frame::group(ui.style())
                .fill(ui.visuals().faint_bg_color)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("You").small().weak());
                    ui.add(egui::Label::new(text).selectable(true));
                });
        }
        Entry::Agent { text, .. } => {
            ui.label(RichText::new("Codex").small().weak());
            ui.add(egui::Label::new(text).selectable(true));
        }
        Entry::Command {
            item_id,
            command,
            output,
            status,
            exit_code,
        } => {
            let state = match (status, exit_code) {
                (CommandStatus::InProgress, _) => "running…".to_string(),
                (CommandStatus::Declined, _) => "declined".to_string(),
                (_, Some(code)) => format!("exit {code}"),
                (CommandStatus::Failed, None) => "failed".to_string(),
                _ => String::new(),
            };
            let title = RichText::new(format!("$ {command}   {state}")).monospace();
            egui::CollapsingHeader::new(title)
                .id_salt(item_id)
                .default_open(false)
                .show(ui, |ui| {
                    if output.is_empty() {
                        ui.label(RichText::new("(no output)").weak());
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt(item_id)
                            .max_height(220.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(output).monospace())
                                        .selectable(true),
                                );
                            });
                    }
                });
        }
        Entry::Notice { text, is_error } => {
            let color = if *is_error {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().weak_text_color()
            };
            ui.label(RichText::new(text).italics().color(color));
        }
    }
}

/// `/Users/paul/Desktop/Corrode` → `~/Desktop/Corrode`
fn short_path(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && path.starts_with(&home) => {
            format!("~{}", &path[home.len()..])
        }
        _ => path.to_string(),
    }
}
