//! Host-side loading and caching for Cappella custom emoji/avatar packs.
//!
//! Upstream stores uploaded bytes immutably and hands blob-backed assets to the visualizer. The
//! Rust shell persists file paths in tuning metadata instead, so this adapter owns file loading;
//! the renderer's fingerprint cache still owns image decoding and fallback behavior.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use folia_visualizer::custom_packs::{CustomImage, CustomPacks};

const EMOJI_KEY: &str = "cappellaCustomEmojiPack";
const AVATAR_KEY: &str = "cappellaCustomAvatarPack";

#[derive(Debug, Default)]
pub struct CappellaAssetHost {
    cache: RefCell<Option<(u64, CustomPacks)>>,
}

fn paths(values: &folia_visualizer::Values, key: &str) -> Vec<String> {
    match values.opaque(key) {
        Some(toml::Value::Array(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}

fn hash_file(hasher: &mut impl Hasher, path: &str) {
    path.hash(hasher);
    match std::fs::metadata(path) {
        Ok(metadata) => {
            true.hash(hasher);
            metadata.len().hash(hasher);
            metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .hash(hasher);
        }
        Err(_) => false.hash(hasher),
    }
}

fn signature(values: &folia_visualizer::Values) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for key in [EMOJI_KEY, AVATAR_KEY] {
        key.hash(&mut hasher);
        for path in paths(values, key) {
            hash_file(&mut hasher, &path);
        }
    }
    hasher.finish()
}

fn load_pack(values: &folia_visualizer::Values, key: &str, prefix: &str) -> Vec<CustomImage> {
    paths(values, key)
        .iter()
        .enumerate()
        .filter_map(|(index, path)| {
            let bytes = std::fs::read(path).ok()?;
            let name = std::path::Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned())?;
            Some(CustomImage::new(format!("{prefix}-{index}-{name}"), bytes))
        })
        .collect()
}

impl CappellaAssetHost {
    /// The packs for the current tuning. Bytes are re-read only when a stored path's metadata
    /// changes; missing files are omitted and therefore take the renderer's built-in fallback.
    pub fn packs(&self, values: &folia_visualizer::Values) -> CustomPacks {
        let signature = signature(values);
        if let Some((cached_signature, packs)) = &*self.cache.borrow() {
            if *cached_signature == signature {
                return packs.clone();
            }
        }
        let packs = CustomPacks {
            emo_images: load_pack(values, EMOJI_KEY, "cappella-emoji"),
            avatar_images: load_pack(values, AVATAR_KEY, "cappella-avatar"),
        };
        *self.cache.borrow_mut() = Some((signature, packs.clone()));
        packs
    }
}
