//! Host-supplied custom image packs shared by style renderers independently of feature gates.

/// One uploaded image as raw file bytes. The renderer decodes it lazily and fingerprints content
/// for cache invalidation. Order is significant: it is the pack order, exactly like upload order in
/// the original asset store. Animated formats are reduced to their first frame by the static image
/// pipeline, which is the visualizer's documented rendering contract.
#[derive(Clone, Debug)]
pub struct CustomImage {
    pub id: String,
    pub bytes: std::sync::Arc<[u8]>,
}

impl CustomImage {
    pub fn new(id: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self { id: id.into(), bytes: std::sync::Arc::from(bytes.into()) }
    }
}

/// The complete Cappella custom-pack contract. A host loads/persists uploads and passes them with
/// the scene; if the tuning selects `custom` but the relevant pack is absent, empty, or
/// undecodable, rendering falls back to the built-in pack.
#[derive(Clone, Debug, Default)]
pub struct CustomPacks {
    pub emo_images: Vec<CustomImage>,
    pub avatar_images: Vec<CustomImage>,
}

pub fn pack_fingerprint(images: &[CustomImage]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for image in images {
        image.id.hash(&mut hash);
        image.bytes.len().hash(&mut hash);
        // Content bytes are hashed too: hosts may rewrite a file in place under the same id.
        image.bytes.as_ref().hash(&mut hash);
    }
    hash.finish()
}
