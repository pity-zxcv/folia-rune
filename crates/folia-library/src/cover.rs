// Album art for the wall: the embedded front cover, else a cover image beside the file, cropped and shrunk to a tile.

use std::collections::VecDeque;
use std::path::Path;

use image::DynamicImage;
use image::imageops::FilterType;
use lofty::picture::PictureType;
use lofty::prelude::*;

/// Decoded RGBA pixels ready for the GPU.
#[derive(Debug, Clone)]
pub struct Cover {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const SIDECAR_NAMES: [&str; 6] = ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg", "front.png"];

/// Whether the track has an embedded picture or a cover file beside it, without decoding pixels.
pub fn has_cover(track_path: &Path) -> bool {
    tag_has_picture(track_path) || sidecar_file(track_path).is_some()
}

/// The embedded picture, or the cover file beside the track, as stored. No crop and no RGBA conversion.
pub fn cover_bytes(track_path: &Path) -> Option<Vec<u8>> {
    embedded_bytes(track_path).or_else(|| sidecar(track_path))
}

/// The track's cover filling `width`×`height` like CSS `object-fit: cover`, or `None` when it has none.
pub fn cover_for(track_path: &Path, width: u32, height: u32) -> Option<Cover> {
    let bytes = cover_bytes(track_path)?;
    cover_rgba(&bytes, width, height)
        .inspect_err(|err| tracing::debug!(path = %track_path.display(), error = %err, "cannot decode cover"))
        .ok()
}

/// Decodes `bytes` to `width`×`height`, cropped like CSS `object-fit: cover`.
pub fn cover_rgba(bytes: &[u8], width: u32, height: u32) -> Result<Cover, image::ImageError> {
    let width = width.max(1);
    let height = height.max(1);
    let image = decode_reduced(bytes, |_, _| (width, height))?;
    Ok(pixels(fill(image, width, height)))
}

/// Decodes once for a square panel cover and an uncropped background or palette sample, in that order.
pub fn cover_and_background(
    bytes: &[u8],
    side: u32,
    background_edge: u32,
) -> Result<(Cover, Cover), image::ImageError> {
    let side = side.max(1);
    let edge = background_edge.max(1);
    let image = decode_reduced(bytes, |width, height| {
        let (fit_width, fit_height) = fit_within(width, height, edge);
        (side.max(fit_width), side.max(fit_height))
    })?;
    let background = if image.width().max(image.height()) > edge {
        image.resize(edge, edge, FilterType::Triangle)
    } else {
        image.clone()
    };
    Ok((pixels(fill(image, side, side)), pixels(background)))
}

/// A small decoded preview cached beside an image in the application's cover cache directory.
pub fn cached_cover_thumbnail(path: &Path, side: u32) -> Result<Cover, image::ImageError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let cached = path.with_extension(format!("thumb-{side}-v1.png"));
    if let Ok(bytes) = std::fs::read(&cached)
        && let Ok(cover) = cover_rgba(&bytes, side, side)
    {
        return Ok(cover);
    }
    let bytes = std::fs::read(path)?;
    let cover = cover_rgba(&bytes, side, side)?;
    let temporary =
        cached.with_extension(format!("{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let save = image::save_buffer_with_format(
        &temporary,
        &cover.rgba,
        cover.width,
        cover.height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .and_then(|()| std::fs::rename(&temporary, &cached).map_err(image::ImageError::IoError));
    if let Err(err) = save {
        tracing::warn!(error = &err as &dyn std::error::Error, "cover thumbnail cache write failed");
        if let Err(err) = std::fs::remove_file(&temporary)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(error = &err as &dyn std::error::Error, "cover thumbnail temporary file cleanup failed");
        }
    }
    Ok(cover)
}

/// Decodes the whole cover without cropping, limiting its longest edge for full-window backgrounds.
pub fn cover_uncropped(bytes: &[u8], max_edge: u32) -> Result<Cover, image::ImageError> {
    let edge = max_edge.max(1);
    let image = decode_reduced(bytes, |width, height| fit_within(width, height, edge))?;
    let image =
        if image.width().max(image.height()) > edge { image.resize(edge, edge, FilterType::Triangle) } else { image };
    Ok(pixels(image))
}

/// The dimensions `resize(edge, edge)` yields for a source of `width`×`height`, rounded up so a
/// decode that keeps at least these pixels never feeds the resize less than a whole decode would.
fn fit_within(width: u32, height: u32, edge: u32) -> (u32, u32) {
    if width.max(height) <= edge {
        return (width, height);
    }
    let ratio = edge as f64 / width.max(height) as f64;
    ((width as f64 * ratio).ceil() as u32, (height as f64 * ratio).ceil() as u32)
}

/// Decodes `bytes`, shrinking a JPEG during decoding so its pixels stay at least the size `needed`
/// reports for the full dimensions: the crop and resize that follow then see no fewer pixels than a
/// whole decode would give them, so covers never upscale and never lose sharpness. Other formats,
/// and JPEGs the lean decoder cannot read, decode whole as before.
fn decode_reduced(
    bytes: &[u8],
    needed: impl FnOnce(u32, u32) -> (u32, u32),
) -> Result<DynamicImage, image::ImageError> {
    if is_jpeg(bytes)
        && let Some(image) = jpeg_scaled(bytes, needed)
    {
        return Ok(image);
    }
    image::load_from_memory(bytes)
}

fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// JPEG pixels shrunk inside the decoder's own DCT: the most reduced of 1/1, 1/2, 1/4 and 1/8 that
/// still leaves both dimensions at least what `needed` asks of the full size. `None` on any surprise,
/// so the caller falls back to the whole decode; CMYK and 16-bit sources convert elsewhere.
fn jpeg_scaled(bytes: &[u8], needed: impl FnOnce(u32, u32) -> (u32, u32)) -> Option<DynamicImage> {
    use jpeg_decoder::PixelFormat;
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let (full_width, full_height) = (u32::from(info.width), u32::from(info.height));
    if full_width == 0 || full_height == 0 {
        return None;
    }
    let (min_width, min_height) = needed(full_width, full_height);
    let scaled = |len: u32, factor: u32| (len * factor).div_ceil(8);
    let factor = [1u32, 2, 4]
        .into_iter()
        .find(|factor| scaled(full_width, *factor) >= min_width && scaled(full_height, *factor) >= min_height)
        .unwrap_or(8);
    if factor == 8 {
        return None;
    }
    // `scale` picks the least reduction reaching the request in one axis; asking exactly for the
    // factor's output forces it, since nothing more reduced can reach that size in either axis.
    let request = (scaled(full_width, factor) as u16, scaled(full_height, factor) as u16);
    let (width, height) = decoder.scale(request.0, request.1).ok()?;
    let data = decoder.decode().ok()?;
    match info.pixel_format {
        PixelFormat::L8 => {
            image::GrayImage::from_raw(u32::from(width), u32::from(height), data).map(DynamicImage::ImageLuma8)
        }
        PixelFormat::RGB24 => {
            image::RgbImage::from_raw(u32::from(width), u32::from(height), data).map(DynamicImage::ImageRgb8)
        }
        _ => None,
    }
}

fn pixels(image: DynamicImage) -> Cover {
    let rgba = image.into_rgba8();
    Cover { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() }
}

/// Crops the centre to the target's aspect ratio, then shrinks it to the target; never enlarges.
fn fill(image: DynamicImage, width: u32, height: u32) -> DynamicImage {
    let (source_width, source_height) = (image.width(), image.height());
    let scale = (width as f32 / source_width as f32).max(height as f32 / source_height as f32);
    let crop_width = ((width as f32 / scale).round() as u32).clamp(1, source_width);
    let crop_height = ((height as f32 / scale).round() as u32).clamp(1, source_height);
    let cropped = if crop_width == source_width && crop_height == source_height {
        image
    } else {
        image.crop_imm((source_width - crop_width) / 2, (source_height - crop_height) / 2, crop_width, crop_height)
    };
    if scale < 1.0 { cropped.resize_exact(width, height, FilterType::Triangle) } else { cropped }
}

fn tag_has_picture(track_path: &Path) -> bool {
    let Ok(file) = lofty::read_from_path(track_path) else { return false };
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else { return false };
    tag.pictures().iter().any(|picture| !picture.data().is_empty())
}

/// The embedded front-cover bytes exactly as stored (no decode), preferring
/// the CoverFront picture type — exposed for cache-file extraction pipelines
/// that need the original compressed bytes rather than decoded pixels.
pub fn embedded_bytes(track_path: &Path) -> Option<Vec<u8>> {
    let file = lofty::read_from_path(track_path).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let pictures = tag.pictures();
    let picture = pictures.iter().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| pictures.first())?;
    let data = picture.data();
    (!data.is_empty()).then(|| data.to_vec())
}

fn sidecar_file(track_path: &Path) -> Option<std::path::PathBuf> {
    let dir = track_path.parent()?;
    SIDECAR_NAMES.iter().map(|name| dir.join(name)).find(|path| path.is_file())
}

fn sidecar(track_path: &Path) -> Option<Vec<u8>> {
    std::fs::read(sidecar_file(track_path)?).ok()
}

/// Negative entries carry no pixel bytes, so the byte budget alone cannot bound them.
const MAX_ENTRIES: usize = 4096;

/// Decoded covers kept for reuse under a byte budget; the least recently used go first once it is passed.
/// `V` is whatever the caller draws from (an image handle); `None` remembers a song without a cover.
pub struct CoverCache<K, V> {
    limit: usize,
    used: usize,
    /// Key, cover, its bytes, and the pass it was last used in.
    entries: VecDeque<(K, Option<V>, usize, u64)>,
    /// Set once `begin_pass` is called: entries used in the current pass are kept even past the budget.
    pass: Option<u64>,
}

impl<K: PartialEq, V> CoverCache<K, V> {
    pub fn new(limit_bytes: usize) -> Self {
        Self { limit: limit_bytes, used: 0, entries: VecDeque::new(), pass: None }
    }

    /// The entry for `key`, without counting it as a use.
    pub fn peek(&self, key: &K) -> Option<&Option<V>> {
        self.entries.iter().find(|(k, ..)| k == key).map(|(_, value, ..)| value)
    }

    /// Starts a new pass over what is on screen: covers touched or inserted from now on are in use and are not dropped
    /// for each other, so a view that needs more than the budget does not keep evicting its own covers.
    pub fn begin_pass(&mut self) {
        self.pass = Some(self.pass.map_or(1, |pass| pass + 1));
    }

    /// Finishes marking visible images and releases old pixels even if no new image arrives.
    pub fn end_pass(&mut self) {
        while self.used > self.limit || self.entries.len() > MAX_ENTRIES {
            let Some(index) = self.entries.iter().position(|entry| self.pass.is_none_or(|pass| entry.3 != pass)) else {
                break;
            };
            if let Some((_, _, bytes, _)) = self.entries.remove(index) {
                self.used -= bytes;
            }
        }
    }

    /// Marks `key` as just used so it is kept longest.
    pub fn touch(&mut self, key: &K) {
        if let Some(at) = self.entries.iter().position(|(k, ..)| k == key)
            && let Some(mut entry) = self.entries.remove(at)
        {
            entry.3 = self.pass.unwrap_or(0);
            self.entries.push_back(entry);
        }
    }

    /// Adds or replaces `key`, whose pixels take `bytes`, then drops the oldest until the budget holds or only covers
    /// in use in the current pass are left.
    pub fn insert(&mut self, key: K, value: Option<V>, bytes: usize) {
        if let Some(at) = self.entries.iter().position(|(k, ..)| *k == key)
            && let Some((_, _, old, _)) = self.entries.remove(at)
        {
            self.used -= old;
        }
        let pass = self.pass;
        self.entries.push_back((key, value, bytes, pass.unwrap_or(0)));
        self.used += bytes;
        let stale = |entry: &(K, Option<V>, usize, u64)| pass.is_none_or(|pass| entry.3 != pass);
        while (self.used > self.limit || self.entries.len() > MAX_ENTRIES)
            && self.entries.len() > 1
            && self.entries.front().is_some_and(stale)
        {
            if let Some((_, _, freed, _)) = self.entries.pop_front() {
                self.used -= freed;
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.used = 0;
    }

    pub fn remove(&mut self, key: &K) {
        if let Some(index) = self.entries.iter().position(|(id, ..)| id == key)
            && let Some((_, _, bytes, _)) = self.entries.remove(index)
        {
            self.used -= bytes;
        }
    }

    /// Bytes of pixels held now.
    pub fn used_bytes(&self) -> usize {
        self.used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG of `width`×`height`, the left half red and the right half blue.
    fn jpeg_halves(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, _| {
            if x < width / 2 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 255]) }
        });
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image).write_to(&mut encoded, image::ImageFormat::Jpeg).expect("jpeg encode");
        encoded.into_inner()
    }

    #[test]
    fn jpeg_covers_decode_to_the_asked_tile_size() {
        // Sizes whose scaled decode reduces inside the decoder: the crop and resize that follow
        // must still land on the exact tile dimensions a whole decode yields.
        for (width, height) in [(1400u32, 1400u32), (1237, 941), (2000, 400)] {
            let bytes = jpeg_halves(width, height);
            for side in [64u32, 256, 512] {
                let cover = cover_rgba(&bytes, side, side).expect("cover");
                let crop = width.min(height);
                let expected = if crop > side { side } else { crop };
                assert_eq!(
                    (cover.width, cover.height),
                    (expected, expected),
                    "{width}x{height} at {side}: tiles never upscale and never lose the crop"
                );
            }
        }
    }

    #[test]
    fn scaled_jpeg_decode_keeps_the_centre_crop() {
        let bytes = jpeg_halves(1400, 700);
        let cover = cover_rgba(&bytes, 64, 64).expect("cover");
        let pixel = |x: u32, y: u32| &cover.rgba[((y * cover.width + x) * 4) as usize..][..3];
        // The centre crop of a 2:1 cover is its middle square: red left, blue right, margins
        // avoiding the JPEG and resample bleed around the seam.
        assert!(pixel(8, 32)[0] > 160 && pixel(8, 32)[2] < 80, "left stays red: {:?}", pixel(8, 32));
        assert!(pixel(56, 32)[2] > 160 && pixel(56, 32)[0] < 80, "right stays blue: {:?}", pixel(56, 32));
    }

    #[test]
    fn background_edges_keep_their_dimensions() {
        let bytes = jpeg_halves(3000, 3000);
        let (panel, background) = cover_and_background(&bytes, 512, 1920).expect("covers");
        assert_eq!((panel.width, panel.height), (512, 512));
        assert_eq!((background.width, background.height), (1920, 1920), "full backgrounds keep their edge");
        let (_, sample) = cover_and_background(&bytes, 512, 50).expect("covers");
        assert_eq!(sample.width.max(sample.height), 50);
        let uncropped = cover_uncropped(&bytes, 1920).expect("uncropped");
        assert_eq!((uncropped.width, uncropped.height), (1920, 1920));
    }

    #[test]
    fn small_covers_decode_whole_as_before() {
        let bytes = jpeg_halves(200, 150);
        let cover = cover_rgba(&bytes, 512, 512).expect("cover");
        assert_eq!((cover.width, cover.height), (150, 150), "small sources never upscale");
        let uncropped = cover_uncropped(&bytes, 1920).expect("uncropped");
        assert_eq!((uncropped.width, uncropped.height), (200, 150));
    }
}
