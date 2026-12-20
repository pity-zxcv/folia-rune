// Built-in emo and avatar packs: the original's `emo/` and `avatar/` images embedded into the
// binary, decoded lazily, with the circular and rounded-corner masks the DOM got from CSS
// baked into the pixels at decode time (iced canvas clips are rectangular).

use folia_visualizer_core::core::image::Handle;

use super::senders::Side;
use super::{LEFT_AVATAR_INDICES, RIGHT_AVATAR_INDEX, hash_string};

// The original's glob order: emo filenames sort alphabetically; avatars sort by `localeCompare`,
// which is byte-wise for these names — every `avatar1x` before `avatar2`…`avatar9`.
const EMO_PNGS: &[(&str, &[u8])] = &[
    ("happy1", include_bytes!("../../../../../assets/cappella/emo/happy1.png")),
    ("love1", include_bytes!("../../../../../assets/cappella/emo/love1.png")),
    ("normal1", include_bytes!("../../../../../assets/cappella/emo/normal1.png")),
    ("sleepy1", include_bytes!("../../../../../assets/cappella/emo/sleepy1.png")),
    ("sleepy2", include_bytes!("../../../../../assets/cappella/emo/sleepy2.png")),
    ("sleepy3", include_bytes!("../../../../../assets/cappella/emo/sleepy3.png")),
    ("vibe1", include_bytes!("../../../../../assets/cappella/emo/vibe1.png")),
    ("vibe2", include_bytes!("../../../../../assets/cappella/emo/vibe2.png")),
    ("vibe3", include_bytes!("../../../../../assets/cappella/emo/vibe3.png")),
];

const AVATAR_PNGS: &[(&str, &[u8])] = &[
    ("avatar10", include_bytes!("../../../../../assets/cappella/avatar/avatar10.png")),
    ("avatar11", include_bytes!("../../../../../assets/cappella/avatar/avatar11.png")),
    ("avatar12", include_bytes!("../../../../../assets/cappella/avatar/avatar12.png")),
    ("avatar13", include_bytes!("../../../../../assets/cappella/avatar/avatar13.png")),
    ("avatar14", include_bytes!("../../../../../assets/cappella/avatar/avatar14.png")),
    ("avatar15", include_bytes!("../../../../../assets/cappella/avatar/avatar15.png")),
    ("avatar16", include_bytes!("../../../../../assets/cappella/avatar/avatar16.png")),
    ("avatar17", include_bytes!("../../../../../assets/cappella/avatar/avatar17.png")),
    ("avatar2", include_bytes!("../../../../../assets/cappella/avatar/avatar2.png")),
    ("avatar3", include_bytes!("../../../../../assets/cappella/avatar/avatar3.png")),
    ("avatar4", include_bytes!("../../../../../assets/cappella/avatar/avatar4.png")),
    ("avatar5", include_bytes!("../../../../../assets/cappella/avatar/avatar5.png")),
    ("avatar6", include_bytes!("../../../../../assets/cappella/avatar/avatar6.png")),
    ("avatar8", include_bytes!("../../../../../assets/cappella/avatar/avatar8.png")),
    ("avatar9", include_bytes!("../../../../../assets/cappella/avatar/avatar9.png")),
];

fn decode(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let decoded = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some((width, height, rgba.into_raw()))
}

fn handle(width: u32, height: u32, pixels: Vec<u8>) -> Handle {
    Handle::from_rgba(width, height, pixels)
}

/// Multiply every pixel's alpha by `mask(x, y)` in `[0, 1]`, with one-pixel-ish smooth edges.
fn mask_alpha(pixels: &mut [u8], width: u32, height: u32, mask: impl Fn(f32, f32) -> f32) {
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            let coverage = mask(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
            pixels[at + 3] = (pixels[at + 3] as f32 * coverage).round() as u8;
        }
    }
}

/// Decode the emo pack once, each image masked to the original's `rounded-2xl` (16px on the
/// drawn sizes, scaled here to the image's own pixels at 8% of the smaller side).
pub fn decode_emo_pack() -> Vec<Handle> {
    EMO_PNGS
        .iter()
        .filter_map(|(_, png)| {
            let (width, height, mut pixels) = decode(png)?;
            let radius = width.min(height) as f32 * 0.125;
            let (width_f, height_f) = (width as f32, height as f32);
            mask_alpha(&mut pixels, width, height, move |x, y| {
                // Signed distance to a rounded rectangle of half-extents (w/2, h/2) with corner radius r.
                let qx = (x - width_f / 2.0).abs() - (width_f / 2.0 - radius);
                let qy = (y - height_f / 2.0).abs() - (height_f / 2.0 - radius);
                let outside = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - radius;
                (0.5 - outside).clamp(0.0, 1.0)
            });
            Some(handle(width, height, pixels))
        })
        .collect()
}

/// Decode the avatar pack once, each masked to a circle (the original's `rounded-full`).
pub fn decode_avatar_pack() -> Vec<Handle> {
    AVATAR_PNGS
        .iter()
        .filter_map(|(_, png)| {
            let (width, height, mut pixels) = decode(png)?;
            let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
            let radius = cx.min(cy);
            mask_alpha(&mut pixels, width, height, move |x, y| {
                let distance = (x - cx).hypot(y - cy);
                (radius - distance + 0.5).clamp(0.0, 1.0)
            });
            Some(handle(width, height, pixels))
        })
        .collect()
}

/// The original's `getSeededIndex`.
fn seeded_index(seed: &str, side: &str, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    (hash_string(&format!("{seed}|{side}|{length}")) as usize) % length
}

/// `pickStableBuiltinAvatarImage` reduced to a pack index: the right speaker takes one fixed
/// avatar per song; the left speakers rotate through the rest, offset by the song's seed.
pub fn pick_builtin_avatar(pool_len: usize, avatar_index: usize, side: Side, seed: &str) -> usize {
    if pool_len == 0 {
        return 0;
    }
    let right_index = seeded_index(seed, "right", pool_len);
    if side == Side::Right {
        return right_index;
    }
    // The left pool is the pack minus the right avatar, indices shifted down past it.
    let left_pool_len = pool_len.saturating_sub(1);
    if left_pool_len == 0 {
        return right_index;
    }
    let offset = seeded_index(seed, "left", left_pool_len);
    let in_pool = avatar_index.wrapping_add(offset) % left_pool_len;
    // Map the pool position back to a pack index, skipping the right avatar.
    if in_pool < right_index { in_pool } else { in_pool + 1 }
}

/// The avatar cell used when the cover art supplies the grid: fixed index 8 on the right,
/// the rotating five on the left (`LEFT_AVATAR_INDICES` / `RIGHT_AVATAR_INDEX`).
pub fn cover_crop_index(avatar_index: usize, side: Side) -> usize {
    if side == Side::Right { RIGHT_AVATAR_INDEX } else { LEFT_AVATAR_INDICES[avatar_index % LEFT_AVATAR_INDICES.len()] }
}

/// Crop one cell of the 3x3 grid out of the cover art and mask it circular, for
/// `avatarSource: 'cover'`. Returns `None` when the portrait is not RGBA-backed.
pub fn cover_avatar(portrait: &Handle, cell: usize, grid: usize) -> Option<Handle> {
    let (width, height, pixels) = match portrait {
        Handle::Rgba { width, height, pixels, .. } => (*width, *height, pixels.as_ref()),
        _ => return None,
    };
    if width == 0 || height == 0 {
        return None;
    }
    let col = cell % grid;
    let row = cell / grid;
    // The cover is drawn at 300% zoom and positioned so the cell fills the circle:
    // the cell is the middle square band of the cover, stepped by thirds.
    let side = width.min(height);
    let cell_size = side / grid as u32;
    if cell_size == 0 {
        return None;
    }
    // Centre-crop the square first, then take the cell within it.
    let x0 = (width.saturating_sub(side)) / 2 + col as u32 * cell_size;
    let y0 = (height.saturating_sub(side)) / 2 + row as u32 * cell_size;
    let mut out = vec![0u8; (cell_size * cell_size * 4) as usize];
    for y in 0..cell_size {
        for x in 0..cell_size {
            let sx = (x0 + x).min(width - 1);
            let sy = (y0 + y).min(height - 1);
            let from = ((sy * width + sx) * 4) as usize;
            let to = ((y * cell_size + x) * 4) as usize;
            out[to..to + 4].copy_from_slice(&pixels[from..from + 4]);
        }
    }
    let centre = cell_size as f32 / 2.0;
    let radius = centre;
    mask_alpha(&mut out, cell_size, cell_size, move |x, y| {
        let distance = (x - centre).hypot(y - centre);
        (radius - distance + 0.5).clamp(0.0, 1.0)
    });
    Some(handle(cell_size, cell_size, out))
}

pub use crate::custom_packs::{CustomImage, CustomPacks, pack_fingerprint};

/// Rasterize SVG uploads through the same resvg engine family browsers use conceptually for
/// vector images. Rasterization is a platform adaptation: upstream hands SVG to DOM image elements,
/// while the native renderer needs pixels. Two-times intrinsic size keeps the tiny Cappella cells
/// crisp without making metadata-sized SVGs enormous.
fn decode_svg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &options).ok()?;
    let size = tree.size();
    if size.width() <= 0.0 || size.height() <= 0.0 {
        return None;
    }
    let target = (size.width().max(size.height()) * 2.0).ceil().clamp(1.0, 4096.0);
    let scale = target / size.width().max(size.height());
    let width = ((size.width() * scale).round() as u32).max(1);
    let height = ((size.height() * scale).round() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let straight = pixel.demultiply();
            [straight.red(), straight.green(), straight.blue(), straight.alpha()]
        })
        .collect();
    Some((width, height, pixels))
}

fn decode_custom(image: &CustomImage) -> Option<(u32, u32, Vec<u8>)> {
    let decoded = image::load_from_memory(image.bytes.as_ref()).ok();
    let (width, height, pixels) = match decoded {
        Some(decoded) => {
            let rgba = decoded.to_rgba8();
            let (width, height) = rgba.dimensions();
            (width, height, rgba.into_raw())
        }
        None => decode_svg(image.bytes.as_ref())?,
    };
    (width > 0 && height > 0).then_some((width, height, pixels))
}

/// Decode uploaded emo images in supplied order and bake the same rounded-rectangle mask as built-ins.
pub fn decode_custom_emo(images: &[CustomImage]) -> Vec<Handle> {
    images
        .iter()
        .filter_map(|image| {
            let (width, height, mut pixels) = decode_custom(image)?;
            let radius = width.min(height) as f32 * 0.125;
            let (width_f, height_f) = (width as f32, height as f32);
            mask_alpha(&mut pixels, width, height, move |x, y| {
                let qx = (x - width_f / 2.0).abs() - (width_f / 2.0 - radius);
                let qy = (y - height_f / 2.0).abs() - (height_f / 2.0 - radius);
                let outside = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                (0.5 - outside).clamp(0.0, 1.0)
            });
            Some(handle(width, height, pixels))
        })
        .collect()
}

/// Decode uploaded avatar images in supplied order and bake the circular CSS mask.
pub fn decode_custom_avatars(images: &[CustomImage]) -> Vec<Handle> {
    images
        .iter()
        .filter_map(|image| {
            let (width, height, mut pixels) = decode_custom(image)?;
            let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
            let radius = cx.min(cy);
            mask_alpha(&mut pixels, width, height, move |x, y| {
                let distance = (x - cx).hypot(y - cy);
                (radius - distance + 0.5).clamp(0.0, 1.0)
            });
            Some(handle(width, height, pixels))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{CustomImage, decode_custom};

    #[test]
    fn custom_svg_upload_rasterizes() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4" fill="#ff0000"/></svg>"##;
        let (width, height, pixels) = decode_custom(&CustomImage::new("svg", svg.to_vec())).expect("svg rasterizes");
        assert_eq!((width, height), (16, 8));
        assert_eq!(&pixels[..4], &[255, 0, 0, 255]);
    }
}
