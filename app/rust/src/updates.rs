//! Draws the updater: a banner when an update is ready, and its settings.
//! The work itself is in `couchmates_desktop::updater`.
use couchmates_desktop::updater::{Status, Updater, VERSION};
use eframe::egui;

#[derive(Default)]
pub struct Updates {
    updater: Updater,
    dismissed: bool,
    reopen: bool,
}
impl Updates {
    pub fn start(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.updater.keep_current(move || ctx.request_repaint());
    }

    /// Call when the app closes. A waiting update installs now, and the new
    /// version opens if the user chose to restart.
    pub fn close(&mut self, automatic: bool) {
        if automatic || self.reopen {
            let _ = self.updater.install(self.reopen);
        }
    }

    fn restart(&mut self, ctx: &egui::Context) {
        self.reopen = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn banner(&mut self, ui: &mut egui::Ui, settings: bool) {
        if self.dismissed || settings {
            return;
        }
        match self.updater.status() {
            Status::Ready { version } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Couchmates {version} is ready."));
                    if ui.button("Restart to update").clicked() {
                        self.restart(ui.ctx());
                    }
                    self.dismissed = ui.button("Later").clicked();
                });
            }
            Status::Available { version, page } => {
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(format!("Couchmates {version} for Windows is available"), page);
                    self.dismissed = ui.button("Later").clicked();
                });
            }
            _ => {}
        }
    }

    pub fn settings(&mut self, ui: &mut egui::Ui, automatic: &mut bool) -> bool {
        ui.separator();
        ui.heading("Updates");
        ui.weak(format!("Couchmates {VERSION} · Windows x64"));
        let changed = ui.checkbox(automatic, "Keep Couchmates up to date automatically").changed();
        ui.weak("Updates download in the background and install when you close the app.");
        let status = self.updater.status();
        let busy = matches!(status, Status::Checking | Status::Downloading { .. });
        let check = ui.add_enabled(!busy, egui::Button::new("Check now")).clicked();
        if *automatic && (check || changed) {
            self.start(ui.ctx());
        } else if check {
            let ctx = ui.ctx().clone();
            self.updater.check(move || ctx.request_repaint());
        }
        match status {
            Status::Idle => {}
            Status::Checking => {
                ui.spinner();
            }
            Status::Current => {
                ui.weak("You have the newest version.");
            }
            Status::Available { version, page } => {
                ui.hyperlink_to(format!("Download Couchmates {version}"), page);
            }
            Status::Downloading { version, percent } => {
                ui.weak(format!("Downloading Couchmates {version}: {percent}%"));
            }
            Status::Ready { version } => {
                if ui.button(format!("Restart and update to {version}")).clicked() {
                    self.restart(ui.ctx());
                }
            }
            Status::Failed(message) => {
                ui.weak(message);
            }
        }
        changed
    }
}
