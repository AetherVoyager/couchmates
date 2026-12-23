//! Draws the updater: a banner when an update is ready, and its settings.
//! The work itself is in `couchmates_desktop::updater`.
use couchmates_desktop::{
    form,
    updater::{Status, Updater, VERSION},
};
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
        let status = self.updater.status();
        let busy = matches!(status, Status::Checking | Status::Downloading { .. });
        let note = match &status {
            Status::Idle => String::new(),
            Status::Checking => "Checking for a new version…".into(),
            Status::Current => "You have the newest version.".into(),
            Status::Available { version, .. } => format!("Version {version} is available."),
            Status::Downloading { version, percent } => format!("Downloading version {version}: {percent}%"),
            Status::Ready { version } => format!("Version {version} is ready to install."),
            Status::Failed(message) => message.to_string(),
        };
        let mut check = false;
        form::row(ui, &format!("Couchmates {VERSION}"), &note, |ui| match &status {
            Status::Available { page, .. } => {
                if form::primary(ui, "Download", true) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
            Status::Ready { .. } => {
                if form::primary(ui, "Restart to update", true) {
                    self.restart(ui.ctx());
                }
            }
            _ => {
                check = ui.add_enabled_ui(!busy, |ui| form::button(ui, "Check for updates")).inner;
            }
        });
        let changed = form::switch(
            ui,
            "Update automatically",
            "Downloads in the background and installs when you close the app.",
            automatic,
        );
        if *automatic && (check || changed) {
            self.start(ui.ctx());
        } else if check {
            let ctx = ui.ctx().clone();
            self.updater.check(move || ctx.request_repaint());
        }
        changed
    }
}
