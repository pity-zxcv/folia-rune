// The listening character as 48 × 48 pixel art: the original figure, each persona, every pose.
// Sprite coordinates are art pixels on the original 48 × 32 sheet.

use super::canvas::PixelCanvas;
use super::mood::{Arms, Eyes};
use super::portraits::paint_persona;
use super::props::paint_props;
use super::stage::Stage;
use super::tuning::Character;

const ORANGE: &str = "#d77757";
const SHADE: &str = "#b25d40";
const DARK: &str = "#383838";
const CREAM: &str = "#f2ebe0";
const GRAY: &str = "#999999";
const BROWN: &str = "#8a5a3a";
const GUITAR: [&str; 7] = [
    "..................hh",
    "...............nnnh.",
    "..bbb.......nnn.....",
    ".bbbbbb..nnn........",
    "bbpkpbbnn...........",
    "bbbppbbb............",
    ".bbbbbb.............",
];

/** Where a figure's parts are, in art pixels before the jump's lift. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Body {
    pub top: i32,
    pub eyes: i32,
    pub mouth: i32,
    pub ground: i32,
    pub hand: (i32, i32),
    pub held: (i32, i32),
}

/** The figure's base row in art pixels, before the jump. */
pub fn figure_y(s: &Stage, beat: f64) -> i32 {
    let act = s.act.as_str();
    let t = s.t;
    let pose = s.pose;
    let gait = if act == "walk" { s.gait } else { pose.step };
    let rise = gait % 2;
    let bob = i32::from(beat % 1.0 < 0.3);
    let free = act == "listen" || act == "look";
    if act == "fly" {
        9 + (t * 1.7).sin().round() as i32 + pose.dip
    } else if act == "type" {
        5 + bob
    } else if act == "warm" {
        14 + bob
    } else {
        12 - rise - if act == "guitar" { bob } else { 0 } + if free || act == "tea" { pose.dip } else { 0 } + if free { pose.low } else { 0 }
    }
}

/** The sheet row the sprite is anchored at. */
pub fn sheet_base(act: &str) -> i32 {
    16 + match act {
        "fly" => 16,
        "type" => 18,
        "warm" => 26,
        _ => 22,
    }
}

/** The head's top and the mouth on the 48 × 48 sheet, lift included. */
pub fn head_on_sheet(s: &Stage, character: Character, beat: f64) -> (i32, i32) {
    let y = figure_y(s, beat);
    let lift = 16 - s.pose.air;
    if character == Character::Original {
        return (lift + y - if s.scene == 3 { 6 } else { 0 }, lift + y + 5);
    }
    let sits = i32::from(s.pose.low == 2 && (s.act == "listen" || s.act == "look"));
    let chin = y + sits + if s.act == "fly" { 5 } else { 3 };
    (lift + chin - 12, lift + chin - 2)
}

/** `outline`: a one-pixel rim around the figure, so white hair and robes stay visible on light paper. */
pub fn paint_actor(ctx: &mut PixelCanvas, s: &Stage, beat: f64, character: Character, outline: Option<&str>) -> i32 {
    ctx.clear_rect(0, 0, 48, 48);
    ctx.save();
    ctx.translate(0.0, (16 - s.pose.air) as f64);
    if s.pose.flip {
        ctx.translate(48.0, 0.0);
        ctx.scale(-1.0, 1.0);
    }
    let (anchor, body) = paint_pose(ctx, s, beat, character);
    if s.trick.is_some() {
        paint_props(ctx, s, &body);
    }
    ctx.restore();
    if let Some(outline) = outline {
        paint_outline(ctx, outline);
    }
    16 + anchor
}

fn paint_outline(ctx: &mut PixelCanvas, color: &str) {
    let data = ctx.data.clone();
    let solid = |x: i32, y: i32| x >= 0 && y >= 0 && x < 48 && y < 48 && data[(y as usize * 48 + x as usize) * 4 + 3] > 0;
    for y in 0..48 {
        for x in 0..48 {
            if !solid(x, y) && (solid(x - 1, y) || solid(x + 1, y) || solid(x, y - 1) || solid(x, y + 1)) {
                ctx.fill_rect(x as f64, y as f64, 1.0, 1.0, color);
            }
        }
    }
}

struct Hands {
    right: (i32, i32),
    left: (i32, i32),
    links: Vec<(i32, i32)>,
    front: bool,
}

/** The original figure's hands for each pose. */
fn original_hands(y: i32, arms: Arms, side: i32, raised: i32, gait: i32, typing: i32) -> Hands {
    let left = (16, y + 4 - i32::from(gait == 3) - typing);
    match arms {
        Arms::Wave => Hands { right: (30 + side, y - 2), left, links: vec![(30, y)], front: false },
        Arms::Point => Hands { right: (31, y - 2), left, links: vec![(30, y)], front: false },
        Arms::Up => Hands { right: (31, y - 2), left: (15, y - 2), links: vec![(30, y), (17, y)], front: false },
        Arms::Mouth => Hands { right: (26, y + 4), left, links: vec![], front: true },
        Arms::Eyes => Hands { right: (30, y + 1 - side), left: (16, y + side), links: vec![], front: false },
        Arms::Head => Hands { right: (29 + side, y - 2), left, links: vec![(29 + side, y)], front: false },
        Arms::Hold => Hands { right: (27, y + 5), left: (19, y + 5), links: vec![], front: true },
        Arms::Chest => Hands { right: (25, y + 4), left: (21, y + 4), links: vec![], front: true },
        Arms::Out => Hands { right: (32, y + 3), left, links: vec![(30, y + 4), (31, y + 4)], front: false },
        Arms::Low => Hands { right: (31, y + 7), left, links: vec![(30, y + 6)], front: false },
        Arms::Down => Hands { right: (30, y + 4 - raised), left, links: vec![], front: false },
    }
}

fn paint_pose(ctx: &mut PixelCanvas, s: &Stage, beat: f64, character: Character) -> (i32, Body) {
    let rect = |ctx: &mut PixelCanvas, x: i32, y: i32, w: i32, h: i32, color: &str| ctx.fill_rect(x as f64, y as f64, w as f64, h as f64, color);
    let act = s.act.as_str();
    let time = s.time;
    let t = s.t;
    let pose = s.pose;
    let gait = if act == "walk" { s.gait } else { pose.step };
    let bob = i32::from(beat % 1.0 < 0.3);
    let fly = act == "fly";
    let typing = act == "type";
    let warm = act == "warm";
    let sip = act == "tea" && time % 3.0 > 2.0;
    let y = figure_y(s, beat);
    let glance = pose.gaze.unwrap_or(if act == "look" && !pose.up { [0.0, -1.0, 0.0, 1.0][(time / 1.2).floor() as usize % 4] } else { s.dir });
    let look_up = if pose.up { 1 } else if pose.eyes == Eyes::Down { -1 } else { 0 };
    let shut = t % 4.3 > 4.15 || sip || pose.eyes == Eyes::Closed;
    let eyes = if shut { 1 } else { 2 };
    let key = (t * 9.0).floor() as i32 % 3;
    let typing_raised = i32::from(typing && key == 1);
    let raised = if sip { 3 } else if warm { 2 } else if typing_raised != 0 { typing_raised } else { i32::from(gait == 1) };
    let mut body;
    if character == Character::Original {
        rect(ctx, 18, y, 12, 8, ORANGE);
        let hands = original_hands(y, pose.arms, pose.side, raised, gait, i32::from(typing && key == 0));
        for (x, row) in &hands.links {
            rect(ctx, *x, *row, 1, 1, ORANGE);
        }
        rect(ctx, hands.left.0, hands.left.1, 2, 2, if hands.front { SHADE } else { ORANGE });
        rect(ctx, hands.right.0, hands.right.1, 2, 2, if hands.front { SHADE } else { ORANGE });
        for x in [20, 27] {
            rect(ctx, x + glance as i32, y + 4 - eyes - look_up, 1, eyes, "#1c1c1c");
        }
        if pose.mouth {
            rect(ctx, 23, y + 5, 2, 2, "#1c1c1c");
        }
        body = Body { top: y, eyes: y + 2, mouth: y + 5, ground: 22, hand: hands.right, held: (24, y + 5) };
    } else {
        body = paint_persona(ctx, character, s, y, shut, gait);
    }
    if fly && character == Character::Original {
        rect(ctx, 18, y, 12, 1, DARK);
        for x in [19, 26] {
            rect(ctx, x, y - 2, 3, 2, GRAY);
            rect(ctx, x, y - 2, 1, 1, CREAM);
        }
    }
    if fly {
        for i in 0..6 {
            rect(ctx, 4, y - 1 + i, 2 + i / 2, 1, CREAM);
        }
        rect(ctx, 4, y, 1, 5, ORANGE);
        rect(ctx, 6, y + 5, 36, 6, CREAM);
        rect(ctx, 8, y + 8, 32, 1, ORANGE);
        rect(ctx, 42, y + 6, 2, 4, BROWN);
        rect(ctx, 16, y + 11, 18, 2, "#cbc1b2");
        rect(ctx, 16, y + 12, 18, 1, DARK);
        let spin = (t * 12.0).floor() as i32 % 2;
        rect(ctx, 44, y + 2 + spin * 4, 1, 12 - spin * 8, GRAY);
        return (16, body);
    }
    if character == Character::Original && s.scene == 2 {
        rect(ctx, 17, y - 1, 14, 1, DARK);
        for x in [16, 30] {
            rect(ctx, x, y + 1, 2, 3, GRAY);
        }
    } else if character == Character::Original && s.scene == 3 {
        rect(ctx, 19, y - 3, 10, 2, CREAM);
        rect(ctx, 20, y - 4, 8, 1, CREAM);
        rect(ctx, 18, y - 1, 12, 1, GRAY);
        rect(ctx, 23, y - 6, 2, 2, CREAM);
        body = Body { top: y - 6, ..body };
    }
    if typing {
        rect(ctx, 18, 13, 12, 5, GRAY);
        rect(ctx, 18, 13, 12, 1, CREAM);
        rect(ctx, 23, 15, 3, 1, ORANGE);
        rect(ctx, 24, 14, 1, 3, ORANGE);
        return (18, body);
    }
    if character == Character::Original {
        for (i, x) in [19, 21, 26, 28].iter().enumerate() {
            let lift = i32::from(gait == 1 + 2 * (i as i32 % 2));
            let length = (if warm { 24 } else { 22 }) - y - 8 - lift;
            if length > 0 {
                rect(ctx, *x, y + 8, 1, length, ORANGE);
            }
        }
        if pose.kick != 0 && pose.low == 2 {
            rect(ctx, if pose.kick < 0 { 16 } else { 30 }, 21, 2, 1, ORANGE);
        }
    }
    if act == "tea" || warm {
        let mug = (if sip { 29 } else { 32 }) - if character == Character::Original { 0 } else { 3 };
        let top = y + if character == Character::Original { 2 - i32::from(sip) } else if sip { -1 } else { 4 };
        rect(ctx, mug, top, 2, 3, CREAM);
        rect(ctx, mug + 2, top + 1, 1, 1, CREAM);
    }
    if warm {
        rect(ctx, 9, 24, 30, 2, BROWN);
        rect(ctx, 9, 24, 30, 1, CREAM);
        return (26, body);
    }
    if act == "guitar" {
        let shift = if character == Character::Original { 0 } else { -2 };
        for (i, line) in GUITAR.iter().enumerate() {
            for (j, c) in line.chars().enumerate() {
                if c != '.' {
                    rect(ctx, 16 + j as i32 + shift, y + 4 + i as i32 + shift, 1, 1, match c {
                        'b' => CREAM,
                        'n' => BROWN,
                        'p' => ORANGE,
                        _ => DARK,
                    });
                }
            }
        }
        rect(ctx, 18 + shift, y + 7 + bob + shift, 2, 1, if character == Character::Original { ORANGE } else { "#ffe3d3" });
    }
    (22, body)
}
