// Cappella's settings manifest, mirroring the original `cappella/tuning.ts`.
// The custom-pack choices follow the original's rule: selectable only once the listener
// has uploaded pictures — the `requires` paths are the asset store keys those uploads land in.

use crate::tuning::{Choice, Group, Item, Manifest};

const EMOJI_PACKS: &[Choice] = &[
    Choice { value: "builtin", label_key: "options.cappellaEmojiSourceBuiltin", requires: None },
    Choice {
        value: "custom",
        label_key: "options.cappellaEmojiSourceCustom",
        requires: Some("cappellaCustomEmojiPack"),
    },
];

const AVATAR_SOURCES: &[Choice] = &[
    Choice { value: "cover", label_key: "options.cappellaAvatarSourceCover", requires: None },
    Choice { value: "builtin", label_key: "options.cappellaAvatarSourceBuiltin", requires: None },
    Choice { value: "color", label_key: "options.cappellaAvatarSourceColor", requires: None },
    Choice {
        value: "custom",
        label_key: "options.cappellaAvatarSourceCustom",
        requires: Some("cappellaCustomAvatarPack"),
    },
];

const ITEMS: &[Item] = &[
    Item::Switch {
        key: "showEmoMessages",
        label_key: "options.cappellaShowEmoMessages",
        hint_key: None,
        default: true,
    },
    Item::Select {
        key: "emojiPackSource",
        label_key: "options.cappellaEmojiSource",
        hint_key: None,
        options: EMOJI_PACKS,
        default: "builtin",
    },
    Item::Select {
        key: "avatarSource",
        label_key: "options.cappellaAvatarSource",
        hint_key: None,
        options: AVATAR_SOURCES,
        default: "cover",
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-cappella", title_key: "options.cappellaSettings", foot_key: None, items: ITEMS }];

/// The original's `DEFAULT_CAPPELLA_TUNING` as data: the storage key matches the original's
/// `cappella_tuning` so a listener's settings carry over.
pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("cappella_tuning", &[], GROUPS);
    manifest.reset_key = Some("notifications.cappellaReset");
    manifest.opaque = &["cappellaCustomEmojiPack", "cappellaCustomAvatarPack"];
    manifest
}
