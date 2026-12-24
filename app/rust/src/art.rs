//! Session-local artwork. Drop the cache on sign-out, including any pending downloads.
use std::{
    collections::VecDeque,
    io::Cursor,
    sync::mpsc,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, Vec2, pos2, vec2};
use image::{ImageDecoder, ImageReader, Limits};
use tokio::task::JoinHandle;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const CACHE_BYTES: usize = 96 * 1024 * 1024;
const MAX_ACTIVE: usize = 8;
const RETRY: Duration = Duration::from_secs(60);
/// How long a picture takes to appear once it has loaded.
const FADE: f32 = 0.22;

/// What a picture is for, which sets how large it is kept.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Posters in rows and grids, and people.
    Poster,
    /// The large poster on a title's page.
    Cover,
    /// Backdrops on cards, episode stills and clips.
    Wide,
    /// A backdrop across the whole window.
    Hero,
    /// A title's lettering, which keeps its transparency.
    Logo,
}
impl Kind {
    fn limits(self) -> (u32, u32) {
        match self {
            Self::Poster => (300, 450),
            Self::Cover => (600, 900),
            Self::Wide => (800, 450),
            Self::Hero => (1600, 900),
            Self::Logo => (800, 300),
        }
    }
}

/// How to place a picture that covers a rectangle.
#[derive(Clone, Copy)]
pub struct Look {
    pub kind: Kind,
    pub radius: u8,
    /// Which part stays when the shape differs: 0 is left or top, 1 right or bottom.
    pub align: Vec2,
    pub zoom: f32,
    pub opacity: f32,
}
impl Look {
    pub fn new(kind: Kind) -> Self {
        Self { kind, radius: 0, align: vec2(0.5, 0.5), zoom: 1., opacity: 1. }
    }
    pub fn radius(self, radius: u8) -> Self {
        Self { radius, ..self }
    }
    pub fn align(self, x: f32, y: f32) -> Self {
        Self { align: vec2(x, y), ..self }
    }
    pub fn zoom(self, zoom: f32) -> Self {
        Self { zoom, ..self }
    }
    pub fn opacity(self, opacity: f32) -> Self {
        Self { opacity, ..self }
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    url: String,
    kind: Kind,
}

/// A picture that is ready to draw.
#[derive(Clone)]
pub struct Picture {
    pub id: egui::TextureId,
    pub size: Vec2,
    /// The colour that stands out in it.
    pub tint: Option<Color32>,
    since: Instant,
}

enum Entry {
    Ready(TextureHandle, Option<Color32>, Instant),
    Failed(Instant),
}

impl Entry {
    fn bytes(&self) -> usize {
        match self {
            Self::Ready(t, ..) => t.byte_size(),
            Self::Failed(_) => 0,
        }
    }
}

type Decoded = (ColorImage, Option<Color32>);

pub struct Art {
    client: reqwest::Client,
    pending: Vec<(Key, JoinHandle<()>)>,
    cache: VecDeque<(Key, Entry)>,
    bytes: usize,
    tx: mpsc::Sender<(Key, Option<Decoded>)>,
    rx: mpsc::Receiver<(Key, Option<Decoded>)>,
}

impl Default for Art {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { client: reqwest::Client::new(), pending: Vec::new(), cache: VecDeque::new(), bytes: 0, tx, rx }
    }
}

impl Drop for Art {
    fn drop(&mut self) {
        for (_, task) in &self.pending {
            task.abort();
        }
    }
}

enum Found {
    Ready(Picture),
    Loading,
    Missing,
}

impl Art {
    fn collect(&mut self, ctx: &egui::Context) {
        while let Ok((key, image)) = self.rx.try_recv() {
            self.pending.retain(|(k, _)| *k != key);
            let entry = match image {
                // URLs may contain credentials, so never expose them in the texture inspector.
                Some((pixels, tint)) => {
                    let texture = ctx.load_texture("artwork", pixels, egui::TextureOptions::LINEAR);
                    Entry::Ready(texture, tint, Instant::now())
                }
                None => Entry::Failed(Instant::now()),
            };
            self.bytes += entry.bytes();
            self.cache.push_back((key, entry));
            while self.bytes > CACHE_BYTES || self.cache.len() > 512 {
                let Some((_, old)) = self.cache.pop_front() else { break };
                self.bytes -= old.bytes();
            }
        }
    }

    fn find(&mut self, ctx: &egui::Context, url: &str, kind: Kind) -> Found {
        self.collect(ctx);
        if url.is_empty() || url.len() > 8192 {
            return Found::Missing;
        }
        let matches = |key: &Key| key.kind == kind && key.url == url;
        if let Some(i) = self.cache.iter().position(|(k, _)| matches(k)) {
            let (key, entry) = self.cache.remove(i).unwrap();
            let found = match &entry {
                Entry::Ready(t, tint, since) => {
                    Some(Found::Ready(Picture { id: t.id(), size: t.resolution_vec2(), tint: *tint, since: *since }))
                }
                Entry::Failed(time) if time.elapsed() < RETRY => {
                    ctx.request_repaint_after(RETRY.saturating_sub(time.elapsed()));
                    Some(Found::Missing)
                }
                Entry::Failed(_) => None,
            };
            if let Some(found) = found {
                self.cache.push_back((key, entry));
                return found;
            }
        }
        // Completion triggers a repaint. Only cards still visible then compete for the free slot.
        if self.pending.len() >= MAX_ACTIVE || self.pending.iter().any(|(k, _)| matches(k)) {
            return Found::Loading;
        }
        let key = Key { url: url.into(), kind };
        let request = key.clone();
        let (ctx, client, tx) = (ctx.clone(), self.client.clone(), self.tx.clone());
        let task = tokio::spawn(async move {
            let image = match download(&client, &request.url).await {
                Some(bytes) => tokio::task::spawn_blocking(move || decode(&bytes, kind)).await.ok().flatten(),
                None => None,
            };
            if tx.send((request, image)).is_ok() {
                ctx.request_repaint();
            }
        });
        self.pending.push((key, task));
        Found::Loading
    }

    /// The picture if it is ready. Otherwise this starts loading it.
    pub fn get(&mut self, ctx: &egui::Context, url: Option<&str>, kind: Kind) -> Option<Picture> {
        match self.find(ctx, url?, kind) {
            Found::Ready(picture) => Some(picture),
            _ => None,
        }
    }

    /// Whether waiting longer won't bring this picture.
    pub fn missing(&mut self, ctx: &egui::Context, url: Option<&str>, kind: Kind) -> bool {
        url.is_none_or(|url| matches!(self.find(ctx, url, kind), Found::Missing))
    }

    /// Cover a rectangle with a picture, or with a breathing placeholder while
    /// it loads. False when there is none, so the caller can draw its own.
    pub fn cover(&mut self, ui: &egui::Ui, rect: Rect, url: Option<&str>, look: Look) -> bool {
        let Some(url) = url else { return false };
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return true;
        }
        let ctx = ui.ctx();
        match self.find(ctx, url, look.kind) {
            Found::Missing => false,
            Found::Loading => {
                skeleton(ui, rect, look);
                true
            }
            Found::Ready(picture) => {
                let shown = (picture.since.elapsed().as_secs_f32() / FADE).min(1.);
                if shown < 1. {
                    skeleton(ui, rect, look);
                    ctx.request_repaint();
                }
                let uv = crop(picture.size.x / picture.size.y, rect.aspect_ratio(), look.align);
                let uv = Rect::from_center_size(uv.center(), uv.size() / look.zoom.max(1.));
                ui.painter().add(
                    egui::epaint::RectShape::filled(
                        rect,
                        look.radius,
                        Color32::WHITE.gamma_multiply(look.opacity * shown),
                    )
                    .with_texture(picture.id, uv),
                );
                true
            }
        }
    }

    pub fn paint(&mut self, ui: &egui::Ui, rect: Rect, url: &str, hero: bool) {
        self.paint_rounded(ui, rect, url, hero, 0);
    }
    /// Like `paint`, with rounded corners (posters and cards).
    pub fn paint_rounded(&mut self, ui: &egui::Ui, rect: Rect, url: &str, hero: bool, radius: u8) {
        let kind = if hero { Kind::Hero } else { Kind::Poster };
        if !self.cover(ui, rect, Some(url), Look::new(kind).radius(radius)) {
            ui.painter().rect_filled(rect, radius, crate::palette::CARD);
        }
    }
}

/// The loading placeholder: the tile colour, breathing gently.
fn skeleton(ui: &egui::Ui, rect: Rect, look: Look) {
    let now = ui.input(|i| i.time);
    let wave = ((now / 1.1 * std::f64::consts::PI).cos() * 0.5 + 0.5) as f32;
    let color = crate::palette::HIGH.lerp_to_gamma(crate::palette::RAISED, wave);
    ui.painter().rect_filled(rect, look.radius, color.gamma_multiply(look.opacity));
    ui.ctx().request_repaint_after(Duration::from_millis(50));
}

/// The colour that stands out in a picture: an average weighted towards the
/// vivid pixels, so a blue sky wins over grey shadows.
fn standout(image: &image::DynamicImage) -> Option<Color32> {
    let small = image.thumbnail(48, 27).into_rgb8();
    let (mut sum, mut total) = ([0.; 3], 0.);
    for pixel in small.pixels() {
        let c = pixel.0.map(|v| f32::from(v) / 255.);
        let (high, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let vivid = if high == 0. { 0. } else { (high - low) / high };
        let weight = 0.05 + vivid * vivid * high;
        for i in 0..3 {
            sum[i] += c[i] * weight;
        }
        total += weight;
    }
    (total > 0.).then(|| {
        let [r, g, b] = sum.map(|v| (v / total * 255.).round() as u8);
        Color32::from_rgb(r, g, b)
    })
}

/// A dark page colour from artwork: its hue, kept muted, at a low lightness,
/// so white text stays easy to read on it.
pub fn page_tint(art: Color32) -> Color32 {
    let c = [art.r(), art.g(), art.b()].map(|v| f32::from(v) / 255.);
    let (high, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let (light, span) = ((high + low) / 2., high - low);
    if span == 0. {
        return Color32::from_gray(24);
    }
    let saturation = (span / (1. - (2. * light - 1.).abs()) * 0.75).clamp(0., 0.55);
    let light = 0.095;
    let top = light * (1. + saturation);
    let bottom = 2. * light - top;
    // The hue is where each channel sits between the lowest and the highest.
    let [r, g, b] = c.map(|v| ((bottom + (v - low) / span * (top - bottom)) * 255.).round() as u8);
    Color32::from_rgb(r, g, b)
}

async fn download(client: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    let mut response = client.get(url).timeout(Duration::from_secs(12)).send().await.ok()?.error_for_status().ok()?;
    if response.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_BYTES - data.len() {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(data)
}

fn decode(data: &[u8], kind: Kind) -> Option<Decoded> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > 48 * 1024 * 1024 {
        return None;
    }
    let image = image::DynamicImage::from_decoder(decoder).ok()?;
    let (w, h) = kind.limits();
    let image = if image.width() > w || image.height() > h { image.thumbnail(w, h) } else { image };
    let size = [image.width() as usize, image.height() as usize];
    let tint = if kind == Kind::Hero { standout(&image) } else { None };
    Some((ColorImage::from_rgba_unmultiplied(size, &image.into_rgba8()), tint))
}

// Crop in texture coordinates so resize never stretches art or triggers a fresh decode.
fn crop(source: f32, target: f32, align: Vec2) -> Rect {
    let ratio = target / source;
    let size = vec2(ratio.min(1.0), ratio.recip().min(1.0));
    Rect::from_min_size(pos2((1. - size.x) * align.x, (1. - size.y) * align.y), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(w, h).write_to(&mut file, image::ImageFormat::Png).unwrap();
        file.into_inner()
    }

    #[test]
    fn rejects_invalid_or_oversized_art() {
        assert!(decode(b"<html>", Kind::Hero).is_none());
        assert!(decode(&png(4097, 1), Kind::Poster).is_none());
    }

    #[test]
    fn downsampling_preserves_aspect_without_upscaling() {
        let data = png(600, 300);
        assert_eq!(decode(&data, Kind::Poster).unwrap().0.resolution(), [300, 150]);
        assert_eq!(decode(&data, Kind::Hero).unwrap().0.resolution(), [600, 300]);
    }

    #[test]
    fn cover_crop_keeps_center_and_fills_both_orientations() {
        let middle = vec2(0.5, 0.5);
        assert_eq!(crop(2.0, 1.0, middle), Rect::from_min_max(pos2(0.25, 0.), pos2(0.75, 1.)));
        assert_eq!(crop(1.0, 2.0, middle), Rect::from_min_max(pos2(0., 0.25), pos2(1., 0.75)));
    }

    #[test]
    fn page_colours_are_dark_and_keep_the_hue() {
        let blue = page_tint(Color32::from_rgb(40, 90, 220));
        assert!(blue.b() > blue.g() && blue.g() > blue.r());
        assert!(blue.b() < 45);
        assert_eq!(page_tint(Color32::from_gray(120)), Color32::from_gray(24));
        let mut picture = image::RgbImage::from_pixel(96, 54, image::Rgb([90, 90, 90]));
        for x in 0..24 {
            for y in 0..54 {
                picture.put_pixel(x, y, image::Rgb([230, 20, 20]));
            }
        }
        let red = standout(&image::DynamicImage::ImageRgb8(picture)).unwrap();
        assert!(red.r() > 170 && red.g() < 60);
    }
}
