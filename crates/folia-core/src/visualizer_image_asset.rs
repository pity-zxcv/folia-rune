// Single-image visualizer asset validation and construction; durable blob storage is injected.

use serde::{Deserialize, Serialize};

pub const MONET_PORTRAIT_IMAGE_KEY: &str = "monet_portrait_image";
pub const SUPPORTED_IMAGE_EXTENSIONS: [&str; 6] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredVisualizerImageAsset {
    pub id: String,
    pub name: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub blob: Vec<u8>,
}

pub fn is_supported_visualizer_image_file(file_name: &str, mime_type: &str) -> bool {
    let lower_name = file_name.to_lowercase();
    mime_type.starts_with("image/")
        || SUPPORTED_IMAGE_EXTENSIONS.iter().any(|extension| lower_name.ends_with(extension))
}

pub fn build_stored_visualizer_image_asset(
    file_name: &str,
    mime_type: &str,
    blob: Vec<u8>,
    now_ms: u64,
) -> StoredVisualizerImageAsset {
    StoredVisualizerImageAsset {
        id: format!("{now_ms}-{file_name}"),
        name: file_name.to_owned(),
        mime_type: if mime_type.is_empty() { "application/octet-stream".to_owned() } else { mime_type.to_owned() },
        blob,
    }
}

pub fn build_stored_monet_portrait_image(
    file_name: &str,
    mime_type: &str,
    blob: Vec<u8>,
    now_ms: u64,
) -> StoredVisualizerImageAsset {
    build_stored_visualizer_image_asset(file_name, mime_type, blob, now_ms)
}

pub fn validate_stored_visualizer_image_asset(
    asset: Option<StoredVisualizerImageAsset>,
) -> Option<StoredVisualizerImageAsset> {
    asset
}

pub fn is_supported_monet_portrait_file(file_name: &str, mime_type: &str) -> bool {
    is_supported_visualizer_image_file(file_name, mime_type)
}

pub trait VisualizerImageAssetStorage {
    fn get_asset(&mut self, key: &str) -> Option<StoredVisualizerImageAsset>;
    fn save_asset(&mut self, key: &str, image: &StoredVisualizerImageAsset);
    fn clear_asset(&mut self, key: &str);
}

pub fn get_stored_visualizer_image_asset(
    storage: &mut dyn VisualizerImageAssetStorage,
    key: &str,
) -> Option<StoredVisualizerImageAsset> {
    validate_stored_visualizer_image_asset(storage.get_asset(key))
}

pub fn save_stored_visualizer_image_asset(
    storage: &mut dyn VisualizerImageAssetStorage,
    key: &str,
    image: &StoredVisualizerImageAsset,
) {
    storage.save_asset(key, image);
}

pub fn clear_stored_visualizer_image_asset(storage: &mut dyn VisualizerImageAssetStorage, key: &str) {
    storage.clear_asset(key);
}

pub fn get_monet_portrait_image(storage: &mut dyn VisualizerImageAssetStorage) -> Option<StoredVisualizerImageAsset> {
    get_stored_visualizer_image_asset(storage, MONET_PORTRAIT_IMAGE_KEY)
}

pub fn save_monet_portrait_image(storage: &mut dyn VisualizerImageAssetStorage, image: &StoredVisualizerImageAsset) {
    save_stored_visualizer_image_asset(storage, MONET_PORTRAIT_IMAGE_KEY, image);
}

pub fn clear_monet_portrait_image(storage: &mut dyn VisualizerImageAssetStorage) {
    clear_stored_visualizer_image_asset(storage, MONET_PORTRAIT_IMAGE_KEY);
}
