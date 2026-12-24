//! Faces, names and text the way the Flutter app sets them.
use crate::{fonts, icons, palette};
use couchmates_core::api::Person;
use eframe::egui::{
    Align, Color32, FontId, Galley, Painter, Pos2, Rect, TextFormat, TextureHandle, epaint::RectShape, pos2,
    text::LayoutJob, vec2,
};
use std::{collections::HashMap, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub const GREEN: Color32 = Color32::from_rgb(0x3E, 0xCF, 0x8E);
const VERIFIED: Color32 = Color32::from_rgb(0x1D, 0x9B, 0xF0);

/// A Material text style: font, letter spacing and line height.
#[derive(Clone)]
pub struct Type(pub FontId, f32, f32);

pub fn title_medium() -> Type {
    Type(fonts::semibold(16.), 0.5, 24.)
}
pub fn body_large() -> Type {
    Type(fonts::body(16.), 0.5, 24.)
}
pub fn title_small() -> Type {
    Type(fonts::semibold(14.), 0.1, 20.)
}
pub fn body_medium() -> Type {
    Type(fonts::body(14.), 0.25, 20.)
}
/// The title of a compact list row.
pub fn body_dense() -> Type {
    Type(fonts::body(13.), 0.5, 20.)
}
pub fn body_small() -> Type {
    Type(fonts::body(12.), 0.4, 16.)
}
pub fn body_small_strong() -> Type {
    Type(fonts::semibold(12.), 0.4, 16.)
}
pub fn label_medium() -> Type {
    Type(fonts::body(12.), 0.5, 16.)
}
pub fn label_small() -> Type {
    Type(fonts::body(11.), 0.5, 16.)
}
pub fn label_tiny() -> Type {
    Type(fonts::body(10.), 0.5, 14.5)
}
pub fn emoji_large() -> Type {
    Type(fonts::body(34.), 0., 39.)
}

impl Type {
    pub fn format(&self, color: Color32) -> TextFormat {
        TextFormat {
            extra_letter_spacing: self.1,
            line_height: Some(self.2),
            valign: Align::Center,
            ..TextFormat::simple(self.0.clone(), color)
        }
    }
    /// Text wrapped to a width.
    pub fn wrap(&self, p: &Painter, text: &str, color: Color32, width: f32) -> Arc<Galley> {
        let mut job = LayoutJob::single_section(text.to_owned(), self.format(color));
        job.wrap.max_width = width;
        p.layout_job(job)
    }
    /// One line, cut with an ellipsis when it doesn't fit.
    pub fn line(&self, p: &Painter, text: &str, color: Color32, width: f32) -> Arc<Galley> {
        let mut job = LayoutJob::single_section(text.replace('\n', " "), self.format(color));
        job.wrap.max_width = width.max(1.);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        p.layout_job(job)
    }
    /// Draw one line from its left edge, centred on a height. Gives its width.
    pub fn left(&self, p: &Painter, at: Pos2, text: &str, color: Color32, width: f32) -> f32 {
        let g = self.line(p, text, color, width);
        let size = g.size();
        p.galley(at - vec2(0., size.y / 2.), g, color);
        size.x
    }
    /// The same, up to a right edge.
    pub fn right(&self, p: &Painter, at: Pos2, text: &str, color: Color32) -> f32 {
        let g = self.line(p, text, color, f32::INFINITY);
        let size = g.size();
        p.galley(at - vec2(size.x, size.y / 2.), g, color);
        size.x
    }
}

/// A name with the blue tick after it for a chat admin. Gives its width.
pub fn name(p: &Painter, at: Pos2, person: (&str, bool), style: &Type, color: Color32, width: f32) -> f32 {
    let (name, admin) = person;
    let tick = style.0.size + 1.;
    let side = if admin { tick + 3. } else { 0. };
    let used = style.left(p, at, name, color, width - side);
    if admin {
        icons::paint(p, at + vec2(used + 3. + tick / 2., 0.), tick, icons::VERIFIED, VERIFIED);
    }
    used + side
}

/// The first letters of the first and last name.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace().filter_map(|w| w.graphemes(true).next());
    let Some(first) = words.next() else { return "?".into() };
    format!("{first}{}", words.next_back().unwrap_or_default()).to_uppercase()
}

/// The colour behind someone's initials: the same for everyone who sees them.
fn color(id: &str) -> Color32 {
    const COLORS: [u32; 8] = [0x7C9CFF, 0x26A69A, 0xFF7A59, 0xFFB300, 0xE91E63, 0x9C27B0, 0x8BC34A, 0x29B6F6];
    let sum = id.encode_utf16().fold(0u64, |a, c| (a * 31 + u64::from(c)) & 0x7fff_ffff);
    let c = COLORS[sum as usize % COLORS.len()];
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Friends' pictures, by their path on the Hub. The path changes with the
/// picture, so each is fetched once.
#[derive(Default)]
pub struct Photos {
    ready: HashMap<String, Option<TextureHandle>>,
    /// Pictures drawn but not fetched yet.
    pub wanted: Vec<String>,
}

impl Photos {
    pub fn arrived(&mut self, path: String, picture: Option<TextureHandle>) {
        self.ready.insert(path, picture);
    }

    /// A round avatar: the photo, or initials while it loads or without one.
    /// `online` adds the dot, on a panel of the colour given with it.
    pub fn face(&mut self, p: &Painter, center: Pos2, size: f32, person: &Person, online: Option<bool>) {
        if let Some(path) = &person.photo
            && !self.ready.contains_key(path)
        {
            self.ready.insert(path.clone(), None);
            self.wanted.push(path.clone());
        }
        let picture = person.photo.as_ref().and_then(|path| self.ready.get(path)?.as_ref());
        if let Some(texture) = picture {
            let r = Rect::from_center_size(center, vec2(size, size));
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
            p.add(RectShape::filled(r, size / 2., Color32::WHITE).with_texture(texture.id(), whole));
        } else {
            p.circle_filled(center, size / 2., color(&person.id));
            let g = p.layout_no_wrap(initials(&person.name), fonts::semibold(size * 0.38), Color32::WHITE);
            p.galley(center - g.size() / 2., g, Color32::WHITE);
        }
        if let Some(online) = online {
            let dot = size * 0.3;
            let at = center + vec2(size - dot, size - dot) / 2.;
            p.circle_filled(at, dot / 2., palette::HIGH);
            let ink = if online { GREEN } else { Color32::from_gray(0x9E) };
            p.circle_filled(at, dot / 2. - 2., ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_and_colours_match_the_flutter_app() {
        assert_eq!(initials("bob marsh"), "BM");
        assert_eq!(initials("Ann Lee van Dam"), "AD");
        assert_eq!(initials("  carol "), "C");
        assert_eq!(initials(""), "?");
        assert_eq!(color("1111222233334444"), Color32::from_rgb(0x7C, 0x9C, 0xFF));
        // 'a' is 97: 97 % 8 = 1.
        assert_eq!(color("a"), Color32::from_rgb(0x26, 0xA6, 0x9A));
    }
}
