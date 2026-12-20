//! Tempera's user image pool: metadata normalization, persistence conversion, deterministic
//! shot choice and placement. Binary files are copied by the shell into the app data directory;
//! the tuning table carries only this small metadata, matching the original IndexedDB split.

use crate::seed_hash::hash01;

pub const MAX_LAYER_IMAGES: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub struct LayerImage {
    pub id: String,
    pub name: String,
    /// Rust-side asset location. Absolute paths are accepted for imported settings; files copied
    /// by Folia use the managed tempera image directory.
    pub path: String,
    pub align: String,
    pub vertical_align: String,
    pub scale: f64,
    pub opacity: f64,
}

impl Default for LayerImage {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            path: String::new(),
            align: "free".into(),
            vertical_align: "bottom".into(),
            scale: 0.7,
            opacity: 1.0,
        }
    }
}

fn number(value: Option<&toml::Value>, fallback: f64) -> f64 {
    match value {
        Some(toml::Value::Float(value)) => *value,
        Some(toml::Value::Integer(value)) => *value as f64,
        _ => fallback,
    }
}

fn string(value: Option<&toml::Value>, fallback: &str) -> String {
    match value {
        Some(toml::Value::String(value)) => value.clone(),
        _ => fallback.to_string(),
    }
}

fn choice(value: String, choices: &[&str], fallback: &str) -> String {
    if choices.contains(&value.as_str()) { value } else { fallback.to_string() }
}

fn normalize(mut image: LayerImage, index: usize) -> LayerImage {
    if image.id.is_empty() {
        image.id = format!("layer-{index}");
    }
    if image.name.is_empty() {
        image.name = image.id.clone();
    }
    image.align = choice(image.align, &["left", "center", "right", "free"], "free");
    image.vertical_align = choice(image.vertical_align, &["top", "center", "bottom", "free"], "bottom");
    image.scale = if image.scale.is_finite() { image.scale.clamp(0.05, 2.0) } else { 0.7 };
    image.opacity = if image.opacity.is_finite() { image.opacity.clamp(0.0, 1.0) } else { 1.0 };
    image
}

/// Read the original `layerImages` array. Unknown fields are ignored; `path` is Folia's
/// managed-file counterpart to the browser blob stored in IndexedDB.
pub fn layer_images_from_toml(value: Option<&toml::Value>) -> Vec<LayerImage> {
    let Some(toml::Value::Array(items)) = value else { return Vec::new() };
    items
        .iter()
        .filter_map(toml::Value::as_table)
        .take(MAX_LAYER_IMAGES)
        .enumerate()
        .map(|(index, table)| {
            let default = LayerImage::default();
            normalize(
                LayerImage {
                    id: string(table.get("id"), ""),
                    name: string(table.get("name"), ""),
                    path: string(table.get("path"), ""),
                    align: string(table.get("align"), &default.align),
                    vertical_align: string(table.get("verticalAlign"), &default.vertical_align),
                    scale: number(table.get("scale"), default.scale),
                    opacity: number(table.get("opacity"), default.opacity),
                },
                index,
            )
        })
        .collect()
}

pub fn layer_images_to_toml(images: &[LayerImage]) -> toml::Value {
    toml::Value::Array(
        images
            .iter()
            .take(MAX_LAYER_IMAGES)
            .enumerate()
            .map(|(index, image)| {
                let image = normalize(image.clone(), index);
                let mut table = toml::map::Map::new();
                table.insert("id".into(), toml::Value::String(image.id));
                table.insert("name".into(), toml::Value::String(image.name));
                if !image.path.is_empty() {
                    table.insert("path".into(), toml::Value::String(image.path));
                }
                table.insert("align".into(), toml::Value::String(image.align));
                table.insert("verticalAlign".into(), toml::Value::String(image.vertical_align));
                table.insert("scale".into(), toml::Value::Float(image.scale));
                table.insert("opacity".into(), toml::Value::Float(image.opacity));
                toml::Value::Table(table)
            })
            .collect(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub opacity: f64,
    pub flip: bool,
}

fn band(value: &str, horizontal: bool) -> (f64, f64) {
    match (horizontal, value) {
        (true, "left") => (0.14, 0.32),
        (true, "center") => (0.4, 0.6),
        (true, "right") => (0.68, 0.86),
        (false, "top") => (0.14, 0.32),
        (false, "center") => (0.4, 0.6),
        (false, "bottom") => (0.68, 0.86),
        (false, _) => (0.12, 0.88),
        (true, _) => (0.12, 0.88),
    }
}

/// `resolveTemperaImagePlacement`: seed-driven so seeks repaint the identical composition.
pub fn placement(image: &LayerImage, seed: u32) -> Placement {
    let horizontal = band(&image.align, true);
    let vertical = band(&image.vertical_align, false);
    Placement {
        x: horizontal.0 + (horizontal.1 - horizontal.0) * hash01(seed, 1, 251),
        y: vertical.0 + (vertical.1 - vertical.0) * hash01(seed, 2, 257),
        scale: image.scale * (0.9 + hash01(seed, 3, 263) * 0.2),
        rotation: (hash01(seed, 4, 269) - 0.5) * 0.08,
        opacity: image.opacity,
        flip: hash01(seed, 5, 271) > 0.5,
    }
}

/// `resolveTemperaShotImage`: frequency gate plus neighbour-shot repetition avoidance.
pub fn shot_image<'a>(
    pool: &'a [LayerImage],
    frequency: f64,
    seed: u32,
    previous_id: Option<&str>,
) -> Option<&'a LayerImage> {
    if pool.is_empty() || hash01(seed, 6, 277) >= frequency.clamp(0.0, 1.0) {
        return None;
    }
    let start = (hash01(seed, 7, 281) * pool.len() as f64).floor() as usize % pool.len();
    for offset in 0..pool.len() {
        let candidate = &pool[(start + offset) % pool.len()];
        if Some(candidate.id.as_str()) != previous_id {
            return Some(candidate);
        }
    }
    pool.get(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_round_trips_and_caps() {
        let image =
            LayerImage { id: "a".into(), name: "A".into(), path: "C:/img/a.png".into(), ..LayerImage::default() };
        let mut many = vec![image; 20];
        let value = layer_images_to_toml(&many);
        many = layer_images_from_toml(Some(&value));
        assert_eq!(many.len(), MAX_LAYER_IMAGES);
        assert_eq!(many[0].path, "C:/img/a.png");
        assert_eq!(many[0].vertical_align, "bottom");
    }

    #[test]
    fn selection_and_placement_are_deterministic() {
        let image = LayerImage { id: "a".into(), ..LayerImage::default() };
        assert_eq!(placement(&image, 42), placement(&image, 42));
        assert!(shot_image(std::slice::from_ref(&image), 1.0, 42, None).is_some());
        assert!(shot_image(std::slice::from_ref(&image), 0.0, 42, None).is_none());
    }
}
