use super::*;
use egui::{Shape, Stroke, StrokeKind};

pub(super) enum Icon {
    Back,
    Play,
    Pause,
    Skip(bool),
    Next,
    /// One page back in a menu.
    Previous,
    Speaker(bool),
    Audio,
    Subtitles,
    Settings,
    Fullscreen(bool),
    Close,
}
impl Icon {
    fn label(&self) -> &'static str {
        match self {
            Self::Back => "Back to library",
            Self::Play => "Play (Space)",
            Self::Pause => "Pause (Space)",
            Self::Skip(true) => "Forward 10 seconds",
            Self::Skip(false) => "Back 10 seconds",
            Self::Next => "Next episode (N)",
            Self::Previous => "Back",
            Self::Speaker(true) => "Unmute (M)",
            Self::Speaker(false) => "Mute (M)",
            Self::Audio => "Audio language",
            Self::Subtitles => "Subtitles (C)",
            Self::Settings => "Settings",
            Self::Fullscreen(true) => "Exit full screen (F or double-click)",
            Self::Fullscreen(false) => "Full screen (F or double-click)",
            Self::Close => "Close (Esc)",
        }
    }

    pub(super) fn button(self, ui: &mut Ui, active: bool, focus: &mut bool) -> bool {
        self.labeled(ui, None, active, focus)
    }

    /// The icon with its name beside it, when there is room for one.
    pub(super) fn labeled(self, ui: &mut Ui, name: Option<&str>, active: bool, focus: &mut bool) -> bool {
        let name = name.map(|n| ui.painter().layout_no_wrap(n.into(), FontId::proportional(15.), Color32::PLACEHOLDER));
        let extra = name.as_ref().map_or(0., |g| g.size().x + 8.);
        let (r, response) = ui.allocate_exact_size(vec2(42. + extra, 42.), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), self.label()));
        *focus |= response.has_focus();
        let p = ui.painter();
        let c = r.left_center() + vec2(21., 0.);
        let hot = response.hovered() || response.has_focus();
        let color = if hot || active { GOLD } else { WHITE };
        if hot {
            p.rect_filled(r, palette::RADIUS, Color32::from_white_alpha(26));
        }
        if let Some(galley) = name {
            p.galley(pos2(c.x + 19., c.y - galley.size().y / 2.), galley, color);
        }
        let stroke = Stroke::new(1.9, color);
        let at = |x, y| c + vec2(x, y);
        let line = |a, b, x, y| {
            p.line_segment([at(a, b), at(x, y)], stroke);
        };
        let rect = |x, y, w, h| Rect::from_min_size(at(x, y), vec2(w, h));
        let arc = |radius: f32, start: f32, end: f32| {
            let points =
                (0..=32).map(|i| c + egui::Vec2::angled(start + (end - start) * i as f32 / 32.) * radius).collect();
            p.add(Shape::line(points, stroke));
        };
        match self {
            Self::Back => {
                line(9., 0., -9., 0.);
                for y in [-8., 8.] {
                    line(-9., 0., -1., y);
                }
            }
            Self::Close => {
                line(-7., -7., 7., 7.);
                line(7., -7., -7., 7.);
            }
            Self::Play => {
                p.add(Shape::convex_polygon(vec![at(-6., -10.), at(10., 0.), at(-6., 10.)], color, Stroke::NONE));
            }
            Self::Pause => {
                for x in [-7., 2.] {
                    p.rect_filled(rect(x, -9., 5., 18.), 0, color);
                }
            }
            Self::Speaker(muted) => {
                p.rect_filled(rect(-11., -4., 5., 8.), 0, color);
                p.add(Shape::convex_polygon(
                    vec![at(-7., -4.), at(-1., -9.), at(-1., 9.), at(-7., 4.)],
                    color,
                    Stroke::NONE,
                ));
                if muted {
                    line(3., -4., 11., 4.);
                    line(3., 4., 11., -4.);
                } else {
                    for radius in [5., 10.] {
                        arc(radius, -0.82, 0.82);
                    }
                }
            }
            Self::Skip(forward) => {
                let sign = if forward { 1. } else { -1. };
                let top = -std::f32::consts::FRAC_PI_2;
                arc(10., top, top - sign * (std::f32::consts::TAU - 0.8));
                for y in [-14., -6.] {
                    line(-3. * sign, y, 2. * sign, -10.);
                }
                p.text(c + vec2(0., 1.), Align2::CENTER_CENTER, "10", FontId::proportional(11.), color);
            }
            Self::Audio => {
                for (x, h) in [(-10., 3.), (-5., 7.), (0., 10.), (5., 5.), (10., 3.)] {
                    line(x, -h, x, h);
                }
            }
            Self::Subtitles => {
                p.rect_stroke(rect(-11., -8., 22., 16.), 2, stroke, StrokeKind::Middle);
                line(-8., 0., -3., 0.);
                line(-1., 0., 8., 0.);
                line(-8., 4., 2., 4.);
                line(4., 4., 8., 4.);
            }
            Self::Previous => {
                line(3., -7., -4., 0.);
                line(-4., 0., 3., 7.);
            }
            Self::Next => {
                p.add(Shape::convex_polygon(vec![at(-9., -9.), at(5., 0.), at(-9., 9.)], color, Stroke::NONE));
                p.rect_filled(rect(6., -9., 3., 18.), 0, color);
            }
            Self::Settings => {
                p.circle_stroke(c, 7.8, stroke);
                p.circle_stroke(c, 3., stroke);
                for n in 0..8 {
                    let v = egui::Vec2::angled(n as f32 * std::f32::consts::FRAC_PI_4);
                    p.line_segment([c + v * 7., c + v * 11.], (3.6, color));
                }
            }
            Self::Fullscreen(full) => {
                for x in [-1., 1.] {
                    for y in [-1., 1.] {
                        let (a, b) = if full { (3., 10.) } else { (10., 3.) };
                        line(x * a, y * a, x * b, y * a);
                        line(x * a, y * a, x * a, y * b);
                    }
                }
            }
        }
        response.on_hover_text(self.label()).clicked()
    }
}
