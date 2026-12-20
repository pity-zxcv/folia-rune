use std::collections::HashMap;

use base64::Engine;
use image::ImageEncoder;

use crate::custom_css::{ObsCssAssetEncoder, ObsCssCanvasMime, ObsCssSourceBlob};

/// Native in-memory implementation of the browser blob/canvas boundary. Resize filtering and PNG/JPEG
/// byte encoders are not specified identically by browsers, so exact compressed bytes are an adaptation;
/// dimensions, MIME selection, quality mapping, transparency preservation, and data-URL shape follow upstream.
#[derive(Debug, Default)]
pub struct ObsCssMemoryAssetEncoder {
    blobs: HashMap<String, ObsCssSourceBlob>,
}

impl ObsCssMemoryAssetEncoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_blob(&mut self, source_url: impl Into<String>, mime_type: impl Into<String>, bytes: Vec<u8>) {
        self.blobs.insert(source_url.into(), ObsCssSourceBlob { mime_type: mime_type.into(), bytes });
    }

    pub fn len(&self) -> usize {
        self.blobs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blobs.is_empty()
    }
}

fn decode_image_or_svg(bytes: &[u8]) -> Option<image::DynamicImage> {
    if let Ok(decoded) = image::load_from_memory(bytes) {
        return Some(decoded);
    }
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &options).ok()?;
    let size = tree.size();
    if size.width() <= 0.0 || size.height() <= 0.0 {
        return None;
    }
    // Browser image elements expose CSS-pixel intrinsic dimensions; rasterize once at those
    // dimensions because the encoder's own canvas step applies the required downscale afterwards.
    let width = size.width().round().max(1.0) as u32;
    let height = size.height().round().max(1.0) as u32;
    let scale = width as f32 / size.width();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let pixels: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let straight = pixel.demultiply();
            [straight.red(), straight.green(), straight.blue(), straight.alpha()]
        })
        .collect();
    image::RgbaImage::from_raw(width, height, pixels).map(image::DynamicImage::ImageRgba8)
}

impl ObsCssAssetEncoder for ObsCssMemoryAssetEncoder {
    fn read_source_blob(&mut self, source_url: &str) -> Option<ObsCssSourceBlob> {
        self.blobs.get(source_url).cloned()
    }

    fn encode_bounded_data_url(
        &mut self,
        source_url: &str,
        max_size: usize,
        mime_type: ObsCssCanvasMime,
        quality: Option<f64>,
    ) -> Option<String> {
        let blob = self.blobs.get(source_url)?;
        let decoded = decode_image_or_svg(&blob.bytes)?;
        let natural_width = decoded.width() as f64;
        let natural_height = decoded.height() as f64;
        if natural_width == 0.0 || natural_height == 0.0 {
            return None;
        }
        let scale = (max_size as f64 / natural_width.max(natural_height)).min(1.0);
        let width = (natural_width * scale).round().max(1.0) as u32;
        let height = (natural_height * scale).round().max(1.0) as u32;
        let resized = decoded.resize_exact(width, height, image::imageops::FilterType::Triangle);
        let mut bytes = Vec::new();
        match mime_type {
            ObsCssCanvasMime::Jpeg => {
                let rgb = resized.to_rgb8();
                let quality = quality.unwrap_or(0.75).mul_add(100.0, 0.0).round().clamp(1.0, 100.0) as u8;
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
                    .write_image(rgb.as_raw(), width, height, image::ExtendedColorType::Rgb8)
                    .ok()?;
            }
            ObsCssCanvasMime::Png => {
                let rgba = resized.to_rgba8();
                image::codecs::png::PngEncoder::new(&mut bytes)
                    .write_image(rgba.as_raw(), width, height, image::ExtendedColorType::Rgba8)
                    .ok()?;
            }
        }
        Some(format!("data:{};base64,{}", mime_type.as_str(), base64::engine::general_purpose::STANDARD.encode(bytes)))
    }
}
