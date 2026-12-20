// A single choice owns both the actor and the scenery accents; the scene is picked by the song unless fixed.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Character {
    #[default]
    Original,
    Chatgpt,
    Claude,
    Deepseek,
    Gemini,
    Folia,
    Kimi,
    Glm,
}

pub const CHARACTERS: [Character; 8] = [
    Character::Original,
    Character::Chatgpt,
    Character::Claude,
    Character::Deepseek,
    Character::Gemini,
    Character::Folia,
    Character::Kimi,
    Character::Glm,
];

/** In the order of the runtime's scene numbers: flight 0, hills 1, room 2, snow 3. */
pub const SCENE_NAMES: [&str; 4] = ["flight", "hills", "room", "snow"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneChoice {
    #[default]
    Auto,
    Flight,
    Hills,
    Room,
    Snow,
}

impl SceneChoice {
    pub fn scene_index(self) -> Option<usize> {
        match self {
            Self::Auto => None,
            Self::Flight => Some(0),
            Self::Hills => Some(1),
            Self::Room => Some(2),
            Self::Snow => Some(3),
        }
    }

    pub fn from_scene(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Flight),
            1 => Some(Self::Hills),
            2 => Some(Self::Room),
            3 => Some(Self::Snow),
            _ => None,
        }
    }
}

/** The scene after the one on screen, for the quick control. */
pub fn next_scene(current: SceneChoice, shown: Option<usize>) -> SceneChoice {
    if current == SceneChoice::Auto {
        let next = (shown.map(|v| v as i32).unwrap_or(-1) + 1).rem_euclid(4) as usize;
        return SceneChoice::from_scene(next).unwrap_or(SceneChoice::Auto);
    }
    match current {
        SceneChoice::Auto => SceneChoice::Auto,
        SceneChoice::Flight => SceneChoice::Hills,
        SceneChoice::Hills => SceneChoice::Room,
        SceneChoice::Room => SceneChoice::Snow,
        SceneChoice::Snow => SceneChoice::Auto,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TuneTuning {
    pub character: Character,
    pub scene: SceneChoice,
    pub keyword_colors: bool,
}

impl Default for TuneTuning {
    fn default() -> Self {
        Self { character: Character::Original, scene: SceneChoice::Auto, keyword_colors: true }
    }
}

pub fn normalize_character(value: Option<&str>) -> Character {
    match value {
        Some("chatgpt") => Character::Chatgpt,
        Some("claude") => Character::Claude,
        Some("deepseek") => Character::Deepseek,
        Some("gemini") => Character::Gemini,
        Some("folia") => Character::Folia,
        Some("kimi") => Character::Kimi,
        Some("glm") => Character::Glm,
        _ => Character::Original,
    }
}

pub fn normalize_scene(value: Option<&str>) -> SceneChoice {
    match value {
        Some("flight") => SceneChoice::Flight,
        Some("hills") => SceneChoice::Hills,
        Some("room") => SceneChoice::Room,
        Some("snow") => SceneChoice::Snow,
        _ => SceneChoice::Auto,
    }
}

use crate::tuning::{Choice, Group, Item, Manifest, PictureChoice};

const SCENES: &[Choice] = &[
    Choice { value: "auto", label_key: "options.tuneScene_auto", requires: None },
    Choice { value: "flight", label_key: "options.tuneScene_flight", requires: None },
    Choice { value: "hills", label_key: "options.tuneScene_hills", requires: None },
    Choice { value: "room", label_key: "options.tuneScene_room", requires: None },
    Choice { value: "snow", label_key: "options.tuneScene_snow", requires: None },
];

fn paint_character_picture(
    frame: &mut folia_visualizer_core::canvas::Frame,
    rect: folia_visualizer_core::core::Rectangle,
    character: Character,
) {
    use super::actor::paint_actor;
    use super::canvas::PixelCanvas;
    use super::mood::REST;
    use super::stage::Stage;

    let stage = Stage {
        scene: 1,
        t: 1.0,
        gait: 0,
        world: 0.0,
        cam: 0,
        x: 0.0,
        y: 0.0,
        act: "look".to_string(),
        dir: 0.0,
        time: 0.0,
        left: 0.0,
        spot: 0.0,
        pose: REST,
        trick: None,
    };
    let mut canvas = PixelCanvas::new(48, 48);
    paint_actor(&mut canvas, &stage, 0.5, character, None);
    let (crop_x, crop_y, crop_w, crop_h) = if character == Character::Original { (12, 24, 24, 15) } else { (4, 14, 40, 25) };
    let scale = (rect.width / crop_w as f32).min(rect.height / crop_h as f32);
    let ox = rect.x + (rect.width - crop_w as f32 * scale) / 2.0;
    let oy = rect.y + (rect.height - crop_h as f32 * scale) / 2.0;
    for y in 0..crop_h {
        let mut x = 0;
        while x < crop_w {
            let at = (((crop_y + y) * 48 + crop_x + x) * 4) as usize;
            if canvas.data[at + 3] == 0 {
                x += 1;
                continue;
            }
            let rgb = (canvas.data[at], canvas.data[at + 1], canvas.data[at + 2]);
            let mut end = x + 1;
            while end < crop_w {
                let next = (((crop_y + y) * 48 + crop_x + end) * 4) as usize;
                if canvas.data[next + 3] == 0 || (canvas.data[next], canvas.data[next + 1], canvas.data[next + 2]) != rgb {
                    break;
                }
                end += 1;
            }
            frame.fill_rectangle(
                folia_visualizer_core::core::Point::new(ox + x as f32 * scale, oy + y as f32 * scale),
                folia_visualizer_core::core::Size::new((end - x) as f32 * scale, scale),
                folia_visualizer_core::core::Color::from_rgb8(rgb.0, rgb.1, rgb.2),
            );
            x = end;
        }
    }
}

macro_rules! picture_fn {
    ($name:ident, $character:expr) => {
        fn $name(
            frame: &mut folia_visualizer_core::canvas::Frame,
            rect: folia_visualizer_core::core::Rectangle,
            _theme: &folia_core::Theme,
        ) {
            paint_character_picture(frame, rect, $character);
        }
    };
}

picture_fn!(picture_original, Character::Original);
picture_fn!(picture_chatgpt, Character::Chatgpt);
picture_fn!(picture_claude, Character::Claude);
picture_fn!(picture_deepseek, Character::Deepseek);
picture_fn!(picture_gemini, Character::Gemini);
picture_fn!(picture_folia, Character::Folia);
picture_fn!(picture_kimi, Character::Kimi);
picture_fn!(picture_glm, Character::Glm);

const CHARACTERS_ROWS: &[PictureChoice] = &[
    PictureChoice { value: "original", label_key: "options.tuneName_original", requires: None, picture: picture_original },
    PictureChoice { value: "chatgpt", label_key: "options.tuneName_chatgpt", requires: None, picture: picture_chatgpt },
    PictureChoice { value: "claude", label_key: "options.tuneName_claude", requires: None, picture: picture_claude },
    PictureChoice { value: "deepseek", label_key: "options.tuneName_deepseek", requires: None, picture: picture_deepseek },
    PictureChoice { value: "gemini", label_key: "options.tuneName_gemini", requires: None, picture: picture_gemini },
    PictureChoice { value: "folia", label_key: "options.tuneName_folia", requires: None, picture: picture_folia },
    PictureChoice { value: "kimi", label_key: "options.tuneName_kimi", requires: None, picture: picture_kimi },
    PictureChoice { value: "glm", label_key: "options.tuneName_glm", requires: None, picture: picture_glm },
];

const SCENE_ITEMS: &[Item] = &[
    Item::Select {
        key: "scene",
        label_key: "options.tuneScene",
        hint_key: Some("options.tuneSceneHint"),
        options: SCENES,
        default: "auto",
    },
    Item::Switch {
        key: "keywordColors",
        label_key: "options.tuneKeywordColors",
        hint_key: Some("options.tuneKeywordColorsHint"),
        default: true,
    },
];

const CHARACTER_ITEMS: &[Item] = &[
    Item::Picture {
        key: "character",
        label_key: "options.tuneCharacter",
        hint_key: None,
        options: CHARACTERS_ROWS,
        default: "original",
    },
];

const GROUPS: &[Group] = &[
    Group { id: "vis-tune-scene", title_key: "options.tuneScene", foot_key: None, items: SCENE_ITEMS },
    Group { id: "vis-tune-character", title_key: "options.tuneCharacter", foot_key: Some("options.tuneFontCredit"), items: CHARACTER_ITEMS },
];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("tune_tuning", &[], GROUPS);
    manifest.reset_key = Some("notifications.tuneReset");
    manifest
}
