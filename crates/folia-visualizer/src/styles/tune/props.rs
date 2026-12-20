// What a little doing holds or brings onto the sheet, in the same pixel strings as the figures.

use super::actor::Body;
use super::canvas::PixelCanvas;
use super::mood::Arms;
use super::pet::{Doing, EDGE, TrickId};
use super::stage::Stage;

const K: &str = "#2b2b33";
const W: &str = "#fff9f5";
const B: &str = "#8a5a3a";
const C: &str = "#f2ebe0";
const R: &str = "#e0605a";
const Y: &str = "#f6c945";
const G: &str = "#5fae5a";
const P: &str = "#f29bc0";
const U: &str = "#5b8fd6";
const O: &str = "#e8964a";
const S: &str = "#9a9a9a";
const L: &str = "#d8ecff";

const BOOK: [&str; 5] = ["bbbbb.bbbbb", "bcccckccccb", "bckkcbckkcb", "bcccckccccb", "bbbbbbbbbbb"];
const PAGE: [&str; 3] = ["....c", "...cc", "..ccc"];
const CUP: [&str; 3] = ["ccc.", "cccc", "ccc."];
const PLANE: [&str; 3] = ["w....", "www..", "wwwww"];
const STONE: [&str; 2] = ["ss", "ss"];
const SPROUT: [[&str; 4]; 2] = [["g...g", ".g.g.", "..g..", "..g.."], [".g..g", "..gg.", "..g..", "..g.."]];
const UMBRELLA: [&str; 5] = [".......rrrrrrr.......", "....rrrrrrrrrrrrr....", ".rrrrrrrrrrrrrrrrrrr.", "rrrrrrrrrrrrrrrrrrrrr", "k....k....k....k....k"];
const FLOWER: [&str; 5] = [".p.", "pyp", ".p.", ".g.", ".g."];
const CAT: [[&str; 6]; 2] = [
    [".o...o....", ".ooooo...o", ".okook..o.", ".ooooooo..", "..oooooo..", "..o.o.o.o."],
    [".o...o....", ".ooooo....", ".okook...o", ".oooooooo.", "..oooooo..", "..o.o.o.o."],
];
const SHADES: [&str; 2] = ["kkkkkkkkkkk", ".kkk...kkk."];
const BIRD: [[&str; 4]; 2] = [["..uu..", ".uuku.", "uuuuuy", "..y.y."], ["......", "..uu..", ".uukuy", "uuuuu."]];
const FISH: [[&str; 4]; 2] = [["..u....u", ".uuuu.uu", "ukuuuuu.", ".uuuu.uu"], ["..u.....", ".uuuu..u", "ukuuuuuu", ".uuuu..u"]];

fn color(key: char) -> Option<&'static str> {
    match key {
        'k' => Some(K),
        'w' => Some(W),
        'b' => Some(B),
        'c' => Some(C),
        'r' => Some(R),
        'y' => Some(Y),
        'g' => Some(G),
        'p' => Some(P),
        'u' => Some(U),
        'o' => Some(O),
        's' => Some(S),
        'l' => Some(L),
        _ => None,
    }
}

fn stamp(ctx: &mut PixelCanvas, x: i32, y: i32, rows: &[&str]) {
    for (i, row) in rows.iter().enumerate() {
        for (j, key) in row.chars().enumerate() {
            if let Some(color) = color(key) {
                ctx.fill_rect((x + j as i32) as f64, (y + i as i32) as f64, 1.0, 1.0, color);
            }
        }
    }
}

fn dot(ctx: &mut PixelCanvas, x: i32, y: i32, color: &str, w: i32, h: i32) {
    ctx.fill_rect(x as f64, y as f64, w as f64, h as f64, color);
}

/** The tinker doing's object, by where the character stands. */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TinkerTarget {
    Deck,
    Lamp,
    Cabin,
    Sprout,
}

pub fn tinker_target(s: &Stage) -> TinkerTarget {
    let near = |spot: f64| (s.spot - spot).abs() < 0.01;
    if s.scene == 2 && near(0.53) {
        TinkerTarget::Deck
    } else if s.scene == 1 && near(0.52) {
        TinkerTarget::Lamp
    } else if s.scene == 3 && near(0.7) {
        TinkerTarget::Cabin
    } else {
        TinkerTarget::Sprout
    }
}

fn on(d: &Doing) -> bool {
    d.age >= EDGE && d.length - d.age >= EDGE
}

pub fn paint_props(ctx: &mut PixelCanvas, s: &Stage, body: &Body) {
    let Some(d) = &s.trick else { return };
    let c = d.clock;
    let (hx, hy) = body.hand;
    let (mx, my) = body.held;
    match d.id {
        TrickId::Read | TrickId::Doze => {
            if !on(d) || s.pose.arms != Arms::Hold {
                return;
            }
            stamp(ctx, mx - 5, (my - 1).min(body.ground - BOOK.len() as i32 - 1), &BOOK);
            if d.id == TrickId::Read && c % 3.0 > 2.6 {
                stamp(ctx, mx - 4, my - 4, &PAGE);
            }
        }
        TrickId::Drink => {
            if !on(d) || s.pose.arms == Arms::Down {
                return;
            }
            stamp(ctx, if s.pose.arms == Arms::Mouth { hx - 1 } else { mx - 2 }, if s.pose.arms == Arms::Mouth { hy - 1 } else { my - 1 }, &CUP);
        }
        TrickId::Yoyo => {
            if !on(d) {
                return;
            }
            let length = (3.0 + (6.0 * (c * 3.0).sin().abs()).round()).min((body.ground - 3 - hy).max(2) as f64) as i32;
            for i in 1..length {
                dot(ctx, hx + 1, hy + 1 + i, C, 1, 1);
            }
            dot(ctx, hx, hy + length, R, 3, 2);
        }
        TrickId::Juggle => {
            if !on(d) {
                return;
            }
            for offset in [0.0, 0.5] {
                let u = (c * 0.9 + offset) % 1.0;
                let x = (mx as f64 - 5.0 + 10.0 * if u < 0.5 { u * 2.0 } else { 2.0 - u * 2.0 }).round() as i32;
                let y = (my as f64 - 2.0 - (my - body.top + 5) as f64 * (u * std::f64::consts::PI).sin()).round() as i32;
                dot(ctx, x, y, if offset != 0.0 { Y } else { R }, 2, 2);
            }
        }
        TrickId::PaperPlane => {
            if on(d) && c < 0.9 {
                stamp(ctx, mx - 2, my - 2, &PLANE);
            }
        }
        TrickId::KickStone => {
            if c < 1.0 {
                stamp(ctx, 33, body.ground - 2, &STONE);
                return;
            }
            let x = (33.0 + (c - 1.0) * 22.0).round() as i32;
            let hop = (3.0 * ((c - 1.0) * 6.0).sin().max(0.0) * (-(c - 1.0)).exp()).round() as i32;
            if x < 47 {
                stamp(ctx, x, body.ground - 2 - hop, &STONE);
            }
        }
        TrickId::Tinker => {
            if tinker_target(s) == TinkerTarget::Sprout && d.age > 0.1 {
                let poked = usize::from(s.pose.arms == Arms::Out);
                let variant = usize::from(poked != 0 && (c * 8.0).floor() as i32 % 2 != 0);
                stamp(ctx, 34 + poked as i32, body.ground - 4, &SPROUT[variant]);
            }
        }
        TrickId::Umbrella => {
            if !on(d) {
                return;
            }
            stamp(ctx, 14, body.top - 8, &UMBRELLA);
            for y in body.top - 4..hy {
                dot(ctx, hx + 1, y, K, 1, 1);
            }
        }
        TrickId::SmellFlower => {
            if on(d) {
                stamp(ctx, hx - 2, hy - 4, &FLOWER);
            }
        }
        TrickId::PetCat => {
            let purr = (c * 3.0).floor() as usize % 2;
            let enter = (d.age / 0.6).min(1.0);
            let leave = ((d.length - d.age) / 0.6).min(1.0);
            let x = (33.0 + (1.0 - enter.min(leave)) * 14.0).round() as i32;
            if x < 46 {
                stamp(ctx, x, body.ground - 6, &CAT[purr]);
            }
        }
        TrickId::CatchSnow => {
            if on(d) && c % 2.0 > 1.2 {
                dot(ctx, hx + 1, hy - 1, L, 1, 1);
            }
        }
        TrickId::Kite => {
            if !on(d) {
                return;
            }
            let mut i = 1;
            while i < 12 {
                dot(ctx, hx + 1 + i, hy - (i as f64 * 0.9).round() as i32, C, 1, 1);
                i += 2;
            }
        }
        TrickId::Sunglasses => {
            if !on(d) {
                return;
            }
            stamp(ctx, 19, body.eyes, &SHADES);
            if c % 2.5 < 0.25 {
                dot(ctx, 21, body.eyes, W, 1, 1);
            }
        }
        TrickId::BirdOnHead => {
            let arrive = (d.age / 0.5).min(1.0);
            let leave = ((d.length - d.age) / 0.5).min(1.0);
            let away = ((1.0 - arrive.min(leave)) * 14.0).round() as i32;
            let hop = if (c * 2.5).floor() as i32 % 3 == 0 { 1 } else { 0 };
            let variant = usize::from((c * 5.0).floor() as i32 % 2 != 0 && away != 0);
            stamp(ctx, 22 + away, body.top - 4 - hop - away, &BIRD[variant]);
        }
        TrickId::Fish => {
            if on(d) {
                stamp(ctx, mx - 4, my - 2, &FISH[(c * 6.0).floor() as usize % 2]);
            }
        }
        _ => {}
    }
}
