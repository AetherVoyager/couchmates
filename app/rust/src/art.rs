//! Session-local artwork. Drop the cache on sign-out, including any pending downloads.
use std::{
    collections::VecDeque,
    io::Cursor,
    sync::mpsc,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, pos2, vec2};
use image::{ImageDecoder, ImageReader, Limits};
use tokio::task::JoinHandle;

const SURFACE: Color32 = crate::palette::BACKGROUND;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_ACTIVE: usize = 4;
const RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq)]
struct Key {
    url: String,
    hero: bool,
}

enum Entry {
    Ready(TextureHandle),
    Failed(Instant),
}

impl Entry {
    fn bytes(&self) -> usize {
        match self {
            Self::Ready(t) => t.byte_size(),
            Self::Failed(_) => 0,
        }
    }
}

type ResultImage = (Key, Option<ColorImage>);

pub struct Art {
    client: reqwest::Client,
    pending: Vec<(Key, JoinHandle<()>)>,
    cache: VecDeque<(Key, Entry)>,
    bytes: usize,
    tx: mpsc::Sender<ResultImage>,
    rx: mpsc::Receiver<ResultImage>,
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

impl Art {
    fn collect(&mut self, ctx: &egui::Context) {
        while let Ok((key, image)) = self.rx.try_recv() {
            self.pending.retain(|(k, _)| *k != key);
            let entry = match image {
                // URLs may contain credentials, so never expose them in the texture inspector.
                Some(pixels) => Entry::Ready(ctx.load_texture("artwork", pixels, egui::TextureOptions::LINEAR)),
                None => Entry::Failed(Instant::now()),
            };
            self.bytes += entry.bytes();
            self.cache.push_back((key, entry));
            while self.bytes > CACHE_BYTES || self.cache.len() > 256 {
                if let Some((_, old)) = self.cache.pop_front() {
                    self.bytes -= old.bytes();
                }
            }
        }
    }

    pub fn paint(&mut self, ui: &egui::Ui, rect: Rect, url: &str, hero: bool) {
        self.paint_rounded(ui, rect, url, hero, 0);
    }
    /// Like `paint`, with rounded corners (posters and cards).
    pub fn paint_rounded(&mut self, ui: &egui::Ui, rect: Rect, url: &str, hero: bool, radius: u8) {
        let ctx = ui.ctx();
        self.collect(ctx);
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }
        let painter = ui.painter();
        painter.rect_filled(rect, radius, SURFACE);
        if url.is_empty() || url.len() > 8192 {
            return;
        }
        let matches = |key: &Key| key.hero == hero && key.url == url;
        if let Some(i) = self.cache.iter().position(|(k, _)| matches(k)) {
            let (key, entry) = self.cache.remove(i).unwrap();
            match &entry {
                Entry::Ready(texture) => {
                    painter.add(
                        egui::epaint::RectShape::filled(rect, radius, Color32::WHITE)
                            .with_texture(texture.id(), crop(texture.aspect_ratio(), rect.aspect_ratio())),
                    );
                    if hero {
                        shade(painter, rect);
                    }
                    self.cache.push_back((key, entry));
                    return;
                }
                Entry::Failed(time) if time.elapsed() < RETRY => {
                    ctx.request_repaint_after(RETRY.saturating_sub(time.elapsed()));
                    self.cache.push_back((key, entry));
                    return;
                }
                Entry::Failed(_) => {}
            }
        }

        // Completion triggers a repaint. Only cards still visible then compete for the free slot.
        if self.pending.len() >= MAX_ACTIVE || self.pending.iter().any(|(k, _)| matches(k)) {
            return;
        }
        let key = Key { url: url.into(), hero };
        let request = key.clone();
        let (ctx, client, tx) = (ctx.clone(), self.client.clone(), self.tx.clone());
        let task = tokio::spawn(async move {
            let image = match download(&client, &request.url).await {
                Some(bytes) => tokio::task::spawn_blocking(move || decode(&bytes, hero)).await.ok().flatten(),
                None => None,
            };
            if tx.send((request, image)).is_ok() {
                ctx.request_repaint();
            }
        });
        self.pending.push((key, task));
    }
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

fn decode(data: &[u8], hero: bool) -> Option<ColorImage> {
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
    let (w, h) = if hero { (1600, 900) } else { (300, 450) };
    let image = if image.width() > w || image.height() > h { image.thumbnail(w, h) } else { image };
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &image.into_rgba8()))
}

// Crop in texture coordinates so resize never stretches art or triggers a fresh decode.
fn crop(source: f32, target: f32) -> Rect {
    let ratio = target / source;
    Rect::from_center_size(pos2(0.5, 0.5), vec2(ratio.min(1.0), ratio.recip().min(1.0)))
}

fn shade(painter: &egui::Painter, rect: Rect) {
    let clear = Color32::TRANSPARENT;
    let fade = |r: Rect, colors: [Color32; 4]| {
        let mut mesh = egui::epaint::Mesh::default();
        for (p, color) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(colors) {
            mesh.colored_vertex(p, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
    };
    let mut left = rect;
    left.max.x -= rect.width() * 0.12;
    fade(left, [SURFACE, clear, clear, SURFACE]);
    let mut bottom = rect;
    bottom.min.y += rect.height() * 0.56;
    fade(bottom, [clear, clear, SURFACE, SURFACE]);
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
        assert!(decode(b"<html>", true).is_none());
        assert!(decode(&png(4097, 1), false).is_none());
    }

    #[test]
    fn downsampling_preserves_aspect_without_upscaling() {
        let data = png(600, 300);
        assert_eq!(decode(&data, false).unwrap().resolution(), [300, 150]);
        assert_eq!(decode(&data, true).unwrap().resolution(), [600, 300]);
    }

    #[test]
    fn cover_crop_keeps_center_and_fills_both_orientations() {
        assert_eq!(crop(2.0, 1.0), Rect::from_min_max(pos2(0.25, 0.), pos2(0.75, 1.)));
        assert_eq!(crop(1.0, 2.0), Rect::from_min_max(pos2(0., 0.25), pos2(1., 0.75)));
    }
}
