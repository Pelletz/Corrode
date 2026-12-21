//! Corrode: a small native window onto the Codex app-server.
//!
//! Two threads:
//! - the main thread runs the egui window (GUI toolkits want the main thread,
//!   macOS insists on it),
//! - a background thread runs a tokio runtime that talks to the app-server
//!   (see `backend.rs`) and sends [`Event`]s back over a channel.

mod backend;

use std::sync::mpsc::{Receiver, channel};

use corrode_session::{Connection, Event, Load, Session, account_label};
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Corrode")
            .with_inner_size([560.0, 460.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Corrode",
        options,
        // This closure runs once the window exists. `cc.egui_ctx` is a handle
        // the background thread uses to ask for a redraw.
        Box::new(|cc| {
            let (events_tx, events_rx) = channel();
            backend::start(events_tx, cc.egui_ctx.clone());
            Ok(Box::new(CorrodeApp {
                session: Session::default(),
                events: events_rx,
            }))
        }),
    )
}

struct CorrodeApp {
    session: Session,
    /// Events from the background thread. `std::sync::mpsc` because the GUI
    /// side is not async: we just take whatever has arrived each frame.
    events: Receiver<Event>,
}

impl eframe::App for CorrodeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // `try_iter` never blocks: it returns what's there and stops.
        for event in self.events.try_iter() {
            self.session.apply(event);
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Corrode");
            ui.add_space(8.0);

            ui.label(egui::RichText::new("App-server").strong());
            match &self.session.connection {
                Connection::Starting => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Starting…");
                    });
                }
                Connection::Connected(info) => {
                    ui.label(format!(
                        "Connected ({}), {}",
                        info.platform_os, info.user_agent
                    ));
                }
                Connection::Failed(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                Connection::Disconnected => {
                    ui.colored_label(ui.visuals().warn_fg_color, "The app-server has stopped.");
                }
            }
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Account").strong());
            match &self.session.account {
                Load::Loading => {
                    ui.spinner();
                }
                Load::Ready(a) => {
                    ui.label(account_label(a));
                }
                Load::Failed(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
            }
            ui.add_space(8.0);

            ui.label(egui::RichText::new("Models").strong());
            match &self.session.models {
                Load::Loading => {
                    ui.spinner();
                }
                Load::Failed(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                Load::Ready(models) if models.is_empty() => {
                    ui.label("No models available.");
                }
                Load::Ready(models) => {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Grid::new("models").striped(true).show(ui, |ui| {
                            for m in models {
                                ui.label(&m.display_name);
                                ui.monospace(&m.id);
                                ui.label(if m.is_default { "default" } else { "" });
                                ui.end_row();
                            }
                        });
                    });
                }
            }
        });
    }
}
