// One square per terminal art pixel. The face, bangs and shoulders share a grid with the original props.

use super::actor::Body;
use super::canvas::PixelCanvas;
use super::mood::{Arms, Eyes};
use super::stage::Stage;
use super::tuning::Character;

const SKIN: &str = "#ffe3d3";
const INK: &str = "#27232b";
const WHITE: &str = "#fff9f5";

fn palette(id: Character, key: char) -> Option<&'static str> {
    let color = match (id, key) {
        (_, 's') => SKIN,
        (Character::Claude, 'w') => "#fff0d7",
        (_, 'w') => WHITE,
        (Character::Chatgpt, 'h') => WHITE,
        (Character::Chatgpt, 'a') => "#c8a8e6",
        (Character::Chatgpt, 'k') => INK,
        (Character::Claude, 'h') => "#f58440",
        (Character::Claude, 'a') => "#ffda66",
        (Character::Claude, 'k') => INK,
        (Character::Deepseek, 'h') => "#5076bd",
        (Character::Deepseek, 'a') => "#65c5ef",
        (Character::Deepseek, 'k') => "#384d84",
        (Character::Folia, 'h') => "#d1dcf6",
        (Character::Folia, 'a') => "#659fff",
        (Character::Folia, 'k') => "#383342",
        (Character::Kimi, 'h') => "#d9d3f7",
        (Character::Kimi, 'a') => "#a0baf3",
        (Character::Kimi, 'k') => "#292954",
        (Character::Kimi, 'r') => "#ff7064",
        (Character::Kimi, 'y') => "#ffe267",
        (Character::Kimi, 'b') => "#44dfbf",
        (Character::Glm, 'h') => "#49455b",
        (Character::Glm, 'a') => "#577ec5",
        (Character::Glm, 'k') => "#242331",
        (Character::Glm, 'b') => "#aabbdb",
        (Character::Gemini, 'h') => "#8980de",
        (Character::Gemini, 'a') => "#73e2f3",
        (Character::Gemini, 'k') => "#47317a",
        (Character::Gemini, 'p') => "#ef9ad5",
        _ => return None,
    };
    Some(color)
}

const HEAD: [&str; 12] = [
    ".....hhhhhh.....",
    "...hhhhhhhhhh...",
    "..hhhhhhhhhhhh..",
    ".hhhhhhhhhhhhhh.",
    ".hhhhhhhhhhhhhh.",
    ".hhhhshhhhshhhh.",
    ".hhhssshhssshhh.",
    ".hhsssssssssshh.",
    ".hhsssssssssshh.",
    ".hhsssssssssshh.",
    ".hhhsssssssshhh.",
    ".hhhhsssssshhhh.",
];

fn outfit(id: Character) -> &'static [&'static str] {
    match id {
        Character::Chatgpt => &[".aaawwwaaa.", ".aawwwwwaa.", "...awwwa...", "..wwawaww..", "..wwwwwww..", ".wwwwwwwww."],
        Character::Claude => &[".wwkkkkkww.", ".wwwkkkwww.", "..wkkwkkw..", "..kkwhwkk..", ".kkwwwwwkk.", ".kwwwwwwwk."],
        Character::Deepseek => &[".kkwwkwwkk.", ".kkwkkkwkk.", "..kkwwwkk..", "..kwwwwwk..", ".kwwwwwwwk.", ".kkkkkkkkk."],
        Character::Folia => &[".wwaawaaww.", ".wwaaaaaww.", "...wawaw...", "..waawaaw..", "..wwwwwww..", ".wwwwwwwww."],
        Character::Kimi => &[".wwkkwkkww.", ".wwwkkkwww.", "...kwawk...", "..kkkwkkk..", ".kkkwwwkkk.", "kkkwwwwwkkk"],
        Character::Glm => &[".wwkkwkkww.", ".wwwkkkwww.", "..kkkakkk..", "..kkkwkkk..", ".kkkwwwkkk.", ".kkwwwwwkk."],
        Character::Gemini => &[".kkkwswkkk.", ".kkkwwwkkk.", "..kkkakkk..", "..kkahakk..", ".kkhhahhkk.", ".kwwwwwwwk."],
        Character::Original => &[],
    }
}

const WINGS: [&str; 6] = [".....aa", "...aaaa", ".aaaaaa", "aaaaaa.", "aa..a..", "a......"];
const FOLIA_LOCKS: [&str; 7] = ["hhhhh", "hhhhh", "hhhhh", "hhhhh", ".hhhh", ".hhhh", "..hh."];
const SILVER_LOCKS: [&str; 7] = ["..hhh", ".hhhh", ".hahh", "hhahh", "haah.", ".aa..", "..a.."];
const DARK_LOCKS: [&str; 7] = ["hhhh", "hhhk", "hhhk", "hahk", "hahk", "ahh.", ".h.."];
const TAIL: [&str; 7] = [".....hh..", "...hhhhh.", "..hhhhhhh", "hhhhhhhww", ".hhhhwww.", "....www..", "....w...."];
const LOCKS: [&str; 6] = ["..hhh", ".hhhh", "hhhhh", "hhhhh", "h.hh.", "..h.."];

const WAVE0: [&str; 8] = ["...ss.", "...ss.", "...ss.", "..cc..", "..cc..", ".cc...", "cc....", "c....."];
const WAVE1: [&str; 8] = [".....ss", ".....ss", "....ss.", "...cc..", "..cc...", ".cc....", "cc.....", "c......"];
const POINT: [&str; 8] = [".......ss", "......ss.", ".....ss..", "....cc...", "...cc....", "..cc.....", ".cc......", "cc......."];
const TO_MOUTH: [&str; 4] = ["ss..", "ss..", ".cc.", "..cc"];
const TO_EYE: [&str; 7] = ["ss..", "ss..", ".c..", ".cc.", "..c.", "..cc", "...c"];
const HELD: [&str; 2] = ["ss....ss", "ss....ss"];
const TOGETHER: [&str; 2] = [".ssss.", "ssssss"];
const OUTWARD: [&str; 2] = ["cccss", "...ss"];
const DOWNWARD: [&str; 4] = ["cc...", ".cc..", "..ss.", "..ss."];

fn to_head() -> Vec<String> {
    let mut rows = vec!["ss.".to_string(), "ss.".to_string()];
    rows.extend(std::iter::repeat(".c.".to_string()).take(11));
    rows.push("cc.".to_string());
    rows
}

#[derive(Clone)]
struct Arm {
    x: i32,
    y: i32,
    art: Vec<String>,
    mirror: bool,
}

struct PersonaArms {
    list: Vec<Arm>,
    left: bool,
    right: bool,
    hand: (i32, i32),
}

fn owned(art: &[&str]) -> Vec<String> {
    art.iter().map(|row| row.to_string()).collect()
}

fn one(x: i32, y: i32, art: Vec<String>, hand: (i32, i32)) -> PersonaArms {
    PersonaArms { list: vec![Arm { x, y, art, mirror: false }], left: true, right: false, hand }
}

/** The arms that leave the body for a pose, which down arms they replace, and where the doing's right hand is. */
fn arms_for(arms: Arms, side: i32, chin: i32, top: i32) -> PersonaArms {
    match arms {
        Arms::Wave => one(30, chin - 8, owned(if side != 0 { &WAVE1 } else { &WAVE0 }), (33 + side * 2, chin - 8)),
        Arms::Point => one(30, chin - 8, owned(&POINT), (37, chin - 8)),
        Arms::Up => PersonaArms {
            list: vec![
                Arm { x: 30, y: chin - 8, art: owned(&WAVE0), mirror: false },
                Arm { x: 13, y: chin - 8, art: owned(&WAVE0), mirror: true },
            ],
            left: false,
            right: false,
            hand: (33, chin - 8),
        },
        Arms::Mouth => one(25, chin - 2, owned(&TO_MOUTH), (25, chin - 2)),
        Arms::Eyes => PersonaArms {
            list: vec![
                Arm { x: 26, y: chin - 5 + side, art: owned(&TO_EYE), mirror: false },
                Arm { x: 18, y: chin - 4 - side, art: owned(&TO_EYE), mirror: true },
            ],
            left: false,
            right: false,
            hand: (26, chin - 5),
        },
        Arms::Head => one(29 + side, top - 1, to_head(), (29 + side, top - 1)),
        Arms::Hold => PersonaArms { list: vec![Arm { x: 20, y: chin + 2, art: owned(&HELD), mirror: false }], left: false, right: false, hand: (26, chin + 2) },
        Arms::Chest => PersonaArms { list: vec![Arm { x: 21, y: chin + 1, art: owned(&TOGETHER), mirror: false }], left: false, right: false, hand: (24, chin + 1) },
        Arms::Out => one(28, chin + 1, owned(&OUTWARD), (31, chin + 1)),
        Arms::Low => one(28, chin + 1, owned(&DOWNWARD), (30, chin + 3)),
        Arms::Down => PersonaArms { list: Vec::new(), left: true, right: true, hand: (28, chin + 1) },
    }
}

pub fn paint_persona(ctx: &mut PixelCanvas, id: Character, s: &Stage, y: i32, closed: bool, gait: i32) -> Body {
    let sitting = s.pose.low == 2 && (s.act == "listen" || s.act == "look");
    if !sitting {
        return paint_figure(ctx, id, s, y, closed, gait, false);
    }
    ctx.save();
    ctx.begin_path();
    ctx.rect(0.0, -64.0, 48.0, 64.0 + 22.0);
    ctx.clip_rect();
    let body = paint_figure(ctx, id, s, y + 1, closed, gait, true);
    ctx.restore();
    body
}

fn paint_figure(ctx: &mut PixelCanvas, id: Character, s: &Stage, y: i32, closed: bool, gait: i32, sitting: bool) -> Body {
    let stamp = |ctx: &mut PixelCanvas, x: i32, top: i32, rows: &[&str], mirror: bool| {
        for (i, row) in rows.iter().enumerate() {
            for (j, key) in row.chars().enumerate() {
                if let Some(color) = palette(id, key) {
                    let xx = x + if mirror { row.chars().count() as i32 - j as i32 - 1 } else { j as i32 };
                    ctx.fill_rect(xx as f64, (top + i as i32) as f64, 1.0, 1.0, color);
                }
            }
        }
    };
    let act = s.act.as_str();
    let t = s.t;
    let time = s.time;
    let pose = s.pose;
    let fly = act == "fly";
    let listening = id == Character::Folia && (fly || act == "listen" || act == "look") && pose.arms == Arms::Down && s.trick.is_none();
    let chin = y + if fly { 5 } else { 3 };
    let top = chin - HEAD.len() as i32;
    let sway = (t * 2.0).sin().round() as i32;
    let sleeve = if id == Character::Deepseek || id == Character::Gemini { "kk" } else { "ww" };
    let arms = arms_for(if fly { Arms::Down } else { pose.arms }, pose.side, chin, top);
    let body = || Body { top, eyes: top + 7, mouth: top + 10, ground: 22, hand: arms.hand, held: (24, chin + 2) };

    if !fly {
        for right in [false, true] {
            if id == Character::Kimi {
                stamp(ctx, (if right { 29 } else { 14 }) + sway, chin - 2, &SILVER_LOCKS, right);
            } else if id == Character::Glm {
                stamp(ctx, if right { 29 } else { 15 }, chin - 2, &DARK_LOCKS, right);
            } else if id == Character::Folia {
                stamp(ctx, if right { 28 } else { 15 }, chin - 2, &FOLIA_LOCKS, right);
            } else {
                stamp(ctx, (if right { 29 } else { 14 }) + sway, chin - 2, &LOCKS, right);
            }
            if id == Character::Chatgpt {
                stamp(ctx, if right { 28 } else { 13 }, chin + 1, &WINGS, right);
            }
            if sitting {
                ctx.fill_rect(if pose.kick == if right { 1 } else { -1 } { if right { 29.0 } else { 16.0 } } else if right { 28.0 } else { 17.0 }, if pose.kick == if right { 1 } else { -1 } { 20.0 } else { 21.0 }, 3.0, 1.0, WHITE);
            } else if act != "type" && act != "warm" {
                let lift = i32::from(gait == if right { 3 } else { 1 });
                let spread = if gait % 2 == 0 && act == "walk" { if right { 1 } else { -1 } } else { 0 };
                ctx.fill_rect((if right { 25 } else { 21 } + spread) as f64, (chin + 5) as f64, 2.0, (22 - chin - 5 - lift) as f64, WHITE);
            }
        }
        if id == Character::Glm {
            stamp(ctx, 29, chin - 1 + sway, &TAIL, false);
        }
        if id == Character::Deepseek {
            stamp(ctx, 28, chin + 1 + sway, &["..hh..hh", "...hhhh.", "....hh..", "...hh...", "hhhh...."], false);
        }
        if id == Character::Gemini {
            stamp(ctx, 28, chin + 2 + sway, &["......h", ".....hh", "h..hhhh", "hhhhhh.", ".hhhh.."], false);
        }
        stamp(ctx, 19, chin, outfit(id), false);
        let typing = (t * 9.0).floor() as i32 % 2;
        let left = if act == "type" { typing } else { i32::from(gait == 3) };
        let right = if act == "type" { 1 - typing } else { i32::from(gait == 1) };
        if !listening {
            if arms.left {
                stamp(ctx, 19, chin + 1 - left, &[sleeve, "ss"], false);
            }
            if arms.right {
                stamp(ctx, 28, chin + 1 - right, &[sleeve, "ss"], false);
            }
        }
    }
    stamp(ctx, 16, top, &HEAD, false);
    if id == Character::Chatgpt {
        for right in [false, true] {
            stamp(ctx, if right { 27 } else { 17 }, top - 3, &[".hh.", "hh..", "hh..", "hhh.", ".hhh"], right);
            stamp(ctx, if right { 30 } else { 14 }, top + 7, &["sss", ".ss"], right);
        }
        stamp(ctx, 22, top - 2, &[".hh", "hh."], false);
        stamp(ctx, 27, top + 2, &[".aaa.", "aawwa", "awawa", "awwaa", ".aaa.", "..a..", "..a.."], false);
    } else if id == Character::Claude {
        stamp(ctx, 29, top + 3, &["kkk.", "kkk.", "kkww", ".k.w", "...w"], false);
        stamp(ctx, 27, top, &["a.a.a", ".aaa.", "aahaa", ".aaa.", "a.a.a"], false);
    } else if id == Character::Deepseek {
        stamp(ctx, 18, top - 3, &["..hhh.", ".h...h", ".h....", "..h..."], false);
        stamp(ctx, 17, top - 1, &["....ww.ww.....", "..wwwwwwwwww..", ".wwwhhhhhhhww.", "wwhhhhhhhhhhww", "whhhhhhhhhhhhw"], false);
        stamp(ctx, 29, top + 2, &["a..a", "aaaa", "a..a"], false);
        for right in [false, true] {
            stamp(ctx, if right { 31 } else { 13 }, top + 7, &["..h", ".hh", "www"], right);
        }
    } else if id == Character::Kimi {
        stamp(ctx, 17, top - 2, &["....ww.ww.....", "..wwwwwwwww...", ".wwaaaaaaaaww.", "wwahhhhhhhhaww", "wahhhhhhhhhhha"], false);
        stamp(ctx, 28, top + 3, &["kk..kk", "kkwwkk", ".kkkk.", ".k..k.", "k...kk"], false);
        stamp(ctx, 26, top - 1, &["...w......", "..wkw..rrr", ".wkkkw.yyy", "wkkkkkwbbb", "wwwwwww..."], false);
        stamp(ctx, 31, top + 5, &["a", "a", "a", "ww", "ww"], false);
    } else if id == Character::Glm {
        for right in [false, true] {
            stamp(ctx, if right { 29 } else { 12 }, top, &["....hhh", "..hhhhh", "hhhhhhh", ".hwwwhh", "...wwhh"], right);
        }
        stamp(ctx, 18, top - 2, &["...ww..ww...", ".wwwwwwwwww.", "wwkkkkkkkkww", "wkkkkkkkkkkw", "wkbkkbbkkbkw", ".kkbbkkbbkk.", "..www..www.."], false);
        stamp(ctx, 30, top + 3, &["aw.", "a.w", "a..", "a..", "bb.", "bw.", "b.."], false);
    } else if id == Character::Folia {
        stamp(ctx, 23, top - 3, &["hh.", ".hh", ".h."], false);
        for right in [false, true] {
            stamp(ctx, if right { 27 } else { 17 }, top - 2, &["w...", "www.", "wwww", ".www"], right);
            stamp(ctx, if right { 29 } else { 14 }, top + 4, &["..hkh", ".hhkh", ".hkhh", ".hkkk", "hhkkk", "hhkkk", ".hkkh", ".hhhh"], right);
            if listening {
                stamp(ctx, if right { 27 } else { 16 }, top + 9, &[".s...", ".ss..", "..ss.", "...sw", "...ww"], right);
            }
        }
        stamp(ctx, 17, top, &["....hhhhhh....", "..kkkkkkkkkk..", ".kkhhhhhhhhkk.", "kkhhhhhhhhhhkk", "khhhhhhhhhhhhk"], false);
        stamp(ctx, 28, top + 3, &["aaa", "a..", "aaa", "a..", "a.."], false);
        if listening {
            stamp(ctx, 20, top + 8, &["kkk..kkk"], false);
            return body();
        }
    } else {
        for right in [false, true] {
            stamp(ctx, if right { 27 } else { 17 }, top - 2, &["ph..", "pph.", "ppph", "pphh", "phhh"], right);
        }
        stamp(ctx, 22, top - 3, &[".hhh", "hh..", "h..."], false);
        stamp(ctx, 27, top + 2, &["..a..", "..a..", "aaaaa", "..a..", "..a.."], false);
        for right in [false, true] {
            stamp(ctx, if right { 30 } else { 15 }, top + 5, &[".hh", "hhh", "hhh", ".hh"], right);
        }
    }
    for arm in &arms.list {
        let replaced: Vec<String> = arm.art.iter().map(|row| row.replace('c', &sleeve[0..1])).collect();
        let refs: Vec<&str> = replaced.iter().map(String::as_str).collect();
        stamp(ctx, arm.x, arm.y, &refs, arm.mirror);
    }
    let glance = pose.gaze.unwrap_or(if act == "look" && !pose.up { [0.0, -1.0, 0.0, 1.0][(time / 1.2).floor() as usize % 4] } else { s.dir });
    let up = if pose.up { 1 } else if pose.eyes == Eyes::Down { -1 } else { 0 };
    for right in [false, true] {
        let color = if id == Character::Gemini { if right { "#f6bb10" } else { "#ca3889" } } else { INK };
        ctx.fill_rect((if right { 26.0 } else { 21.0 }) + glance, (top + if closed { 9 } else { 7 } - up) as f64, if closed { 2.0 } else { 1.0 }, if closed { 1.0 } else { 3.0 }, color);
    }
    if pose.mouth {
        ctx.fill_rect(23.0, (top + 10) as f64, 2.0, 2.0, INK);
    }
    body()
}
