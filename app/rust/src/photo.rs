//! Preview the exact square crop before the user uploads it. Re-encoding
//! removes camera metadata, including orientation and location.
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use std::{
    io::{Cursor, Read},
    path::Path,
};
const LIMIT: usize = 16 * 1024 * 1024;
pub fn prepare(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| "Could not open the photo.")?;
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= LIMIT as u64) {
        return Err("Choose a photo under 16 MB.".into());
    }
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|_| "Could not read the photo.")?;
    crop(&bytes).ok_or_else(|| "Choose a JPEG, PNG or WebP photo under 16 MB and 8192 pixels per side.".into())
}

fn crop(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 85).encode_image(&square(bytes)?).ok()?;
    Some(jpeg)
}

/// A picture ready to draw.
pub fn pixels(bytes: &[u8]) -> Option<eframe::egui::ColorImage> {
    let img = square(bytes)?;
    Some(eframe::egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw()))
}

fn square(bytes: &[u8]) -> Option<image::RgbImage> {
    if bytes.len() > LIMIT {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > 80 * 1024 * 1024 {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    img.apply_orientation(orientation);
    let side = img.width().min(img.height());
    if side == 0 {
        return None;
    }
    let square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let output = if side > 256 { square.thumbnail(256, 256) } else { square };
    Some(output.to_rgb8())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn center_crop_strips_unrelated_bytes() {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(600, 320).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let mut bytes = bytes.into_inner();
        bytes.extend_from_slice(b"private-metadata");
        let jpeg = crop(&bytes).unwrap();
        assert!(jpeg.starts_with(&[255, 216]));
        assert!(!jpeg.windows(16).any(|x| x == b"private-metadata"));
        let img = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((img.width(), img.height()), (256, 256));
        assert!(crop(b"not a picture").is_none());
    }
}
