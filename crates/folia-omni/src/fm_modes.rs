use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalFmSelection {
    pub mode: String,
    pub scene: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalFmModeEntry {
    pub id: String,
    pub label_key: String,
    pub label_fallback: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalFmSceneEntry {
    pub id: String,
    pub category: String,
    pub label_key: String,
    pub label_fallback: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalFmSceneCategoryEntry {
    pub id: String,
    pub label_key: String,
    pub label_fallback: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalFmCatalogName {
    pub label_key: String,
    pub label_fallback: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalFmCatalog {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<PersonalFmCatalogName>,
    pub modes: Vec<PersonalFmModeEntry>,
    pub scenes: Vec<PersonalFmSceneEntry>,
    pub categories: Vec<PersonalFmSceneCategoryEntry>,
}

fn fm_entry(id: &str, label_key: &str, label_fallback: &str, keywords: &[&str]) -> PersonalFmModeEntry {
    PersonalFmModeEntry {
        id: id.to_owned(),
        label_key: label_key.to_owned(),
        label_fallback: label_fallback.to_owned(),
        keywords: keywords.iter().map(|keyword| (*keyword).to_owned()).collect(),
    }
}

fn fm_scene(
    id: &str,
    category: &str,
    label_key: &str,
    label_fallback: &str,
    keywords: &[&str],
) -> PersonalFmSceneEntry {
    PersonalFmSceneEntry {
        id: id.to_owned(),
        category: category.to_owned(),
        label_key: label_key.to_owned(),
        label_fallback: label_fallback.to_owned(),
        keywords: keywords.iter().map(|keyword| (*keyword).to_owned()).collect(),
    }
}

fn fm_category(id: &str, label_key: &str, label_fallback: &str) -> PersonalFmSceneCategoryEntry {
    PersonalFmSceneCategoryEntry {
        id: id.to_owned(),
        label_key: label_key.to_owned(),
        label_fallback: label_fallback.to_owned(),
    }
}

pub static DEFAULT_PERSONAL_FM_SELECTION: LazyLock<PersonalFmSelection> =
    LazyLock::new(|| PersonalFmSelection { mode: "DEFAULT".to_owned(), scene: None });

pub static PERSONAL_FM_MODES: LazyLock<Vec<PersonalFmModeEntry>> = LazyLock::new(|| {
    vec![
        fm_entry("DEFAULT", "personalFmMode.mode.DEFAULT", "Default", &["moren", "mr"]),
        fm_entry("FAMILIAR", "personalFmMode.mode.FAMILIAR", "Familiar", &["shuxi", "sx"]),
        fm_entry("EXPLORE", "personalFmMode.mode.EXPLORE", "Explore", &["tansuo", "ts"]),
        fm_entry("PUZZLE_MODE_RCMD", "personalFmMode.mode.PUZZLE_MODE_RCMD", "Puzzle", &["pintu", "pt"]),
        fm_entry("SCENE_RCMD", "personalFmMode.mode.SCENE_RCMD", "Scene", &["changjing", "cj"]),
    ]
});

pub static PERSONAL_FM_SCENES: LazyLock<Vec<PersonalFmSceneEntry>> = LazyLock::new(|| {
    vec![
        fm_scene("NIGHT_EMO", "mood", "personalFmMode.scene.NIGHT_EMO", "Melancholy", &["shanggan", "sg"]),
        fm_scene("CURE", "mood", "personalFmMode.scene.CURE", "Healing", &["zhiyu", "zy"]),
        fm_scene("CHEERFUL", "mood", "personalFmMode.scene.CHEERFUL", "Cheerful", &["huankuai", "hk"]),
        fm_scene("LYRICAL", "mood", "personalFmMode.scene.LYRICAL", "Lyrical", &["shuqing", "sq"]),
        fm_scene("INSPIRATIONAL", "mood", "personalFmMode.scene.INSPIRATIONAL", "Inspirational", &["lizhi", "lz"]),
        fm_scene("RELAX", "mood", "personalFmMode.scene.RELAX", "Relax", &["fangsong", "fs"]),
        fm_scene("SWEET", "mood", "personalFmMode.scene.SWEET", "Love Songs", &["qingge", "qg"]),
        fm_scene("EXERCISE", "activity", "personalFmMode.scene.EXERCISE", "Workout", &["yundong", "yd"]),
        fm_scene("FOCUS", "activity", "personalFmMode.scene.FOCUS", "Focus", &["zhuanzhu", "zz"]),
        fm_scene("SLEEP_HELP", "activity", "personalFmMode.scene.SLEEP_HELP", "Sleep", &["zhumian", "zm"]),
        fm_scene("TAKE_SHOWER", "activity", "personalFmMode.scene.TAKE_SHOWER", "Shower", &["xizao", "xz"]),
        fm_scene("COMMUTE", "activity", "personalFmMode.scene.COMMUTE", "Commute", &["chuxing", "cx"]),
        fm_scene("COFFEE_SHOP", "activity", "personalFmMode.scene.COFFEE_SHOP", "Coffee Shop", &["kafeiguan", "kfg"]),
        fm_scene("GAMES", "activity", "personalFmMode.scene.GAMES", "Gaming", &["youxi", "yx"]),
        fm_scene("DANCE", "activity", "personalFmMode.scene.DANCE", "Dance", &["wudao", "wd"]),
        fm_scene("RAINY", "activity", "personalFmMode.scene.RAINY", "Rainy Day", &["yutian", "yt"]),
        fm_scene("RHYTHM_BLUES", "genre", "personalFmMode.scene.RHYTHM_BLUES", "R&B", &["rb", "randb"]),
        fm_scene("RAP", "genre", "personalFmMode.scene.RAP", "Rap", &["shuochang", "sc"]),
        fm_scene("K_POP", "genre", "personalFmMode.scene.K_POP", "K-Pop", &["kpop"]),
        fm_scene("ELECTRONIC", "genre", "personalFmMode.scene.ELECTRONIC", "Electronic", &["dianyin", "dy"]),
        fm_scene("ROCK", "genre", "personalFmMode.scene.ROCK", "Rock", &["yaogun", "yg"]),
        fm_scene("FOLK", "genre", "personalFmMode.scene.FOLK", "Folk", &["minyao", "my"]),
        fm_scene("GUDIAN", "genre", "personalFmMode.scene.GUDIAN", "Classical", &["gudian", "gd"]),
        fm_scene("JAZZ", "genre", "personalFmMode.scene.JAZZ", "Jazz", &["jueshi", "js"]),
        fm_scene("BLUE", "genre", "personalFmMode.scene.BLUE", "Blues", &["landiao", "ld"]),
        fm_scene("PUNK", "genre", "personalFmMode.scene.PUNK", "Funk", &["fangke", "fk"]),
        fm_scene("COUNTRY", "genre", "personalFmMode.scene.COUNTRY", "Country", &["xiangcunyue", "xcy"]),
        fm_scene("LIGHT", "genre", "personalFmMode.scene.LIGHT", "Light Music", &["qingyinyue", "qyy"]),
        fm_scene("GUOFENG", "genre", "personalFmMode.scene.GUOFENG", "Guofeng", &["guofeng", "gf"]),
        fm_scene("MANYAO", "genre", "personalFmMode.scene.MANYAO", "Slow DJ", &["manyao", "manyaodj", "my"]),
        fm_scene("MUSICAL", "genre", "personalFmMode.scene.MUSICAL", "Musical", &["yinyueju", "yyj"]),
        fm_scene("ACG", "genre", "personalFmMode.scene.ACG", "ACG", &["erciyuan", "ecy"]),
        fm_scene("JINGDIAN", "genre", "personalFmMode.scene.JINGDIAN", "Classics", &["jingdian", "jd"]),
        fm_scene(
            "ORIGINAL_MUSICIAL",
            "genre",
            "personalFmMode.scene.ORIGINAL_MUSICIAL",
            "Indie Original",
            &["baozangyuanchuang", "bzyc"],
        ),
        fm_scene("YINGSHI", "genre", "personalFmMode.scene.YINGSHI", "Soundtrack", &["yingshi", "ys"]),
        fm_scene("CHINESE", "language", "personalFmMode.scene.CHINESE", "Mandarin", &["huayu", "hy"]),
        fm_scene("ENGLISH", "language", "personalFmMode.scene.ENGLISH", "Western", &["oumei", "om"]),
        fm_scene("YUEYU", "language", "personalFmMode.scene.YUEYU", "Cantonese", &["yueyu", "yy"]),
        fm_scene("JAPANESE", "language", "personalFmMode.scene.JAPANESE", "Japanese", &["riyu", "ry"]),
        fm_scene("FRANCH", "language", "personalFmMode.scene.FRANCH", "French", &["fayu", "fy"]),
        fm_scene("LATIN", "language", "personalFmMode.scene.LATIN", "Latin", &["lading", "ld"]),
        fm_scene("GLOBAL", "language", "personalFmMode.scene.GLOBAL", "Global", &["quanqiu", "qq"]),
    ]
});

pub static PERSONAL_FM_SCENE_CATEGORIES: LazyLock<Vec<PersonalFmSceneCategoryEntry>> = LazyLock::new(|| {
    vec![
        fm_category("mood", "personalFmMode.category.mood", "Mood"),
        fm_category("activity", "personalFmMode.category.activity", "Moment"),
        fm_category("genre", "personalFmMode.category.genre", "Genre"),
        fm_category("language", "personalFmMode.category.language", "Language"),
    ]
});

pub static DEFAULT_PERSONAL_FM_CATALOG: LazyLock<PersonalFmCatalog> = LazyLock::new(|| PersonalFmCatalog {
    name: None,
    modes: PERSONAL_FM_MODES.clone(),
    scenes: PERSONAL_FM_SCENES.clone(),
    categories: PERSONAL_FM_SCENE_CATEGORIES.clone(),
});

pub static EMPTY_PERSONAL_FM_CATALOG: LazyLock<PersonalFmCatalog> =
    LazyLock::new(|| PersonalFmCatalog { name: None, modes: Vec::new(), scenes: Vec::new(), categories: Vec::new() });

pub fn personal_fm_entry_label(
    label_key: &str,
    label_fallback: &str,
    translate: impl Fn(&str, Option<&str>) -> String,
) -> String {
    if label_key.is_empty() { label_fallback.to_owned() } else { translate(label_key, Some(label_fallback)) }
}

pub fn get_personal_fm_scene_entry<'a>(
    id: Option<&str>,
    catalog: &'a PersonalFmCatalog,
) -> Option<&'a PersonalFmSceneEntry> {
    catalog.scenes.iter().find(|entry| Some(entry.id.as_str()) == id)
}

fn string_property<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.as_object()?.get(key)?.as_str()
}

/// Drops a scene that no longer exists, and a scene attached to a mode that cannot carry one.
/// `raw` is JSON because upstream accepts untyped stored data and probes properties dynamically.
pub fn normalize_personal_fm_selection(raw: &Value, catalog: &PersonalFmCatalog) -> PersonalFmSelection {
    let candidate_mode = string_property(raw, "mode");
    let mode = candidate_mode.filter(|mode| catalog.modes.iter().any(|entry| entry.id == *mode)).unwrap_or("DEFAULT");
    if mode != "SCENE_RCMD" {
        return PersonalFmSelection { mode: mode.to_owned(), scene: None };
    }
    let scene = string_property(raw, "scene")
        .filter(|scene| catalog.scenes.iter().any(|entry| entry.id == *scene))
        .map(str::to_owned);
    match scene {
        Some(scene) => PersonalFmSelection { mode: "SCENE_RCMD".to_owned(), scene: Some(scene) },
        None => DEFAULT_PERSONAL_FM_SELECTION.clone(),
    }
}

pub fn is_same_personal_fm_selection(left: &PersonalFmSelection, right: &PersonalFmSelection) -> bool {
    left == right
}

pub fn is_default_personal_fm_selection(selection: &PersonalFmSelection) -> bool {
    selection == &*DEFAULT_PERSONAL_FM_SELECTION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalFmRequestOptions {
    pub mode: String,
    pub submode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<String>,
}

pub fn to_personal_fm_request_options(
    selection: &PersonalFmSelection,
    station: Option<&str>,
) -> PersonalFmRequestOptions {
    PersonalFmRequestOptions {
        mode: selection.mode.clone(),
        submode: selection.scene.clone(),
        station: station.filter(|station| !station.is_empty()).map(str::to_owned),
    }
}

pub fn get_personal_fm_selection_label(
    selection: &PersonalFmSelection,
    catalog: &PersonalFmCatalog,
    translate: impl Fn(&str, Option<&str>) -> String,
) -> String {
    let mode_entry = catalog.modes.iter().find(|entry| entry.id == selection.mode).unwrap_or(&PERSONAL_FM_MODES[0]);
    let mode_label = personal_fm_entry_label(&mode_entry.label_key, &mode_entry.label_fallback, &translate);
    match get_personal_fm_scene_entry(selection.scene.as_deref(), catalog) {
        Some(scene_entry) => format!(
            "{} · {}",
            mode_label,
            personal_fm_entry_label(&scene_entry.label_key, &scene_entry.label_fallback, translate)
        ),
        None => mode_label,
    }
}

fn catalog_display_name(
    name: &PersonalFmCatalogName,
    translate: &impl Fn(&str, &str, Option<&str>) -> String,
) -> String {
    if name.label_key.is_empty() {
        name.label_fallback.clone()
    } else {
        translate(&name.label_key, &name.label_fallback, None)
    }
}

pub fn get_personal_fm_picker_title(
    catalog: Option<&PersonalFmCatalog>,
    translate: impl Fn(&str, &str, Option<&str>) -> String,
) -> String {
    match catalog.and_then(|catalog| catalog.name.as_ref()) {
        Some(name) => {
            translate("commandPalette.fmModeTitleOf", "{{name}} mode", Some(&catalog_display_name(name, &translate)))
        }
        None => translate("commandPalette.fmModeTitle", "Personal FM mode", None),
    }
}

pub fn get_personal_fm_open_picker_label(
    catalog: Option<&PersonalFmCatalog>,
    translate: impl Fn(&str, &str, Option<&str>) -> String,
) -> String {
    match catalog.and_then(|catalog| catalog.name.as_ref()) {
        Some(name) => translate(
            "personalFmMode.openPickerOf",
            "Switch the {{name}} mode",
            Some(&catalog_display_name(name, &translate)),
        ),
        None => translate("personalFmMode.openPicker", "Switch the Personal FM mode", None),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalFmStatusKind {
    Applied,
    Empty,
    Failed,
}

pub fn get_personal_fm_status_text(
    kind: PersonalFmStatusKind,
    catalog: Option<&PersonalFmCatalog>,
    translate: impl Fn(&str, &str, Option<&str>) -> String,
) -> String {
    let (key, fallback, key_of, fallback_of) = match kind {
        PersonalFmStatusKind::Applied => {
            ("statusApplied", "Personal FM switched to", "statusAppliedOf", "{{name}} switched to")
        }
        PersonalFmStatusKind::Empty => (
            "statusEmpty",
            "This Personal FM mode returned nothing",
            "statusEmptyOf",
            "This {{name}} mode returned nothing",
        ),
        PersonalFmStatusKind::Failed => (
            "statusFailed",
            "Failed to switch the Personal FM mode",
            "statusFailedOf",
            "Failed to switch the {{name}} mode",
        ),
    };
    match catalog.and_then(|catalog| catalog.name.as_ref()) {
        Some(name) => {
            translate(&format!("personalFmMode.{key_of}"), fallback_of, Some(&catalog_display_name(name, &translate)))
        }
        None => translate(&format!("personalFmMode.{key}"), fallback, None),
    }
}
