//! Draws the updater: a banner when an update is ready, and its settings.
//! The work itself is in `couchmates_desktop::updater`.
use couchmates_desktop::{
    buttons, fonts, form, icons, palette,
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

    /// A strip at the top of `page` when a new version waits.
    pub fn banner(&mut self, ui: &mut egui::Ui, page: egui::Rect) {
        if self.dismissed {
            return;
        }
        let (text, link) = match self.updater.status() {
            Status::Ready { version } => (format!("Couchmates {version} is ready."), None),
            Status::Available { version, page } => (format!("Couchmates {version} is available."), Some(page)),
            _ => return,
        };
        let strip = page.with_max_y(page.top() + 60.);
        ui.interact(strip, egui::Id::unique("update-strip"), egui::Sense::click());
        ui.painter().rect_filled(strip, 0, palette::PANEL);
        ui.painter().hline(strip.x_range(), strip.bottom(), (1., palette::OUTLINE));
        let gutter = palette::gutter(page.width());
        icons::paint(
            ui.painter(),
            strip.left_center() + egui::vec2(gutter + 12., 0.),
            24.,
            icons::SYSTEM_UPDATE_ALT,
            palette::MUTED,
        );
        let at = strip.left_center() + egui::vec2(gutter + 40., 0.);
        ui.painter().text(at, egui::Align2::LEFT_CENTER, text, fonts::body(14.), egui::Color32::WHITE);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let place = strip.shrink2(egui::vec2(gutter, 0.));
        ui.scope_builder(egui::UiBuilder::new().max_rect(place).layout(layout), |ui| {
            let label = if link.is_some() { "Download" } else { "Restart to update" };
            if buttons::filled(ui, None, label).clicked() {
                match link {
                    Some(page) => ui.ctx().open_url(egui::OpenUrl::new_tab(page)),
                    None => self.restart(ui.ctx()),
                }
            }
            self.dismissed = buttons::text(ui, None, "Later", palette::accent()).clicked();
        });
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
        let title = format!("Couchmates {VERSION}");
        let note = if note.is_empty() { "Not checked yet" } else { &note };
        let row = form::Tile::new(&title).icon(icons::SYSTEM_UPDATE_ALT).note(note);
        row.with(ui, 150., |ui| match &status {
            Status::Available { page, .. } => {
                if buttons::filled(ui, None, "Download").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
            Status::Ready { .. } => {
                if buttons::filled(ui, None, "Restart to update").clicked() {
                    self.restart(ui.ctx());
                }
            }
            _ => {
                check = ui.add_enabled_ui(!busy, |ui| buttons::outlined(ui, None, "Check now")).inner.clicked();
            }
        });
        let changed = form::switch(
            ui,
            "Update automatically",
            "Downloads in the background and installs when you close the app",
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
