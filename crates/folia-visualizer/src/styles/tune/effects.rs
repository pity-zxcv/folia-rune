// What a little doing puts into the scene, as characters in the grid like the scenery accents.

use super::actor::{head_on_sheet, sheet_base};
use super::decorations::{CRESCENT, NOTE, stamp};
use super::grid::Grid;
use super::pet::{EDGE, TrickId};
use super::props::{TinkerTarget, tinker_target};
use super::stage::{Stage, hill_ground};
use super::tuning::Character;

const HEART: [&str; 5] = [".#.#.", "#####", "#####", ".###.", "..#.."];
const PLANE: [&str; 4] = ["##...", ".####", "##...", "....."];
const KITE: [&str; 4] = [".#.", "###", "###", ".#."];
const TWINKLE: [&str; 4] = [".#.", "###", ".#.", "..."];
const DOT: [&str; 2] = ["...", ".#."];
const FLAKE: [&str; 2] = ["#", "#"];
const SPECK: [&str; 2] = ["#", "."];
const STARS: [i32; 6] = [-12, -10, 10, -14, 2, -20];

/** Below this a cell is left to the scenery: a nearly dark character would punch a hole in it. */
const FAINT: f64 = 0.05;

/** `beat` as for paint_actor, so the head is where the sprite has it. */
pub fn draw_effects(g: &mut Grid, s: &Stage, character: Character, beat: f64) {
    let Some(d) = &s.trick else { return };
    let ux = (g.cols.min(2 * g.rows) as f64) / 115.0;
    let uy = ux / 2.0;
    let base = sheet_base(&s.act) as f64;
    let at = |ax: f64, ay: f64| (s.x + (ax - 24.0) * ux, s.y - (base - ay) * uy);
    let put = |g: &mut Grid, x: f64, y: f64, ch: char, light: f64| {
        if light >= FAINT {
            g.put(x.round() as i32, y.round() as i32, ch, light, 1.0);
        }
    };
    let art = |g: &mut Grid, x: f64, y: f64, rows: &[&str], light: f64| {
        if light >= FAINT {
            stamp(g, x.round() as i32, y.round() as i32, rows, light);
        }
    };
    let head = head_on_sheet(s, character, beat);
    let persona = character != Character::Original;
    let (_, top) = at(24.0, head.0 as f64);
    let edge = if persona { 37.0 } else { 31.0 };
    let (right, _) = at(edge, head.0 as f64);
    let (out_x, out_y) = at(33.0, head.0 as f64 + if persona { 13.0 } else { 3.0 });
    let (up_x, up_y) = at(34.0, head.0 as f64 + if persona { 4.0 } else { -2.0 });
    let c = d.clock;
    let fade = (d.age / EDGE).min(1.0).min((d.length - d.age) / EDGE);
    match d.id {
        TrickId::Doze => {
            for k in 0..3 {
                let ph = (c * 0.45 + k as f64 / 3.0) % 1.0;
                put(g, right + ph * 5.0, top - 1.0 - ph * 4.0, if ph < 0.4 { 'z' } else { 'Z' }, 0.85 * (ph * std::f64::consts::PI).sin() * fade);
            }
        }
        TrickId::Hum => {
            for k in 0..2 {
                let ph = (c * 0.5 + k as f64 / 2.0) % 1.0;
                art(g, right + 1.0 + ph * 6.0 + k as f64 * 3.0, top - 3.0 - ph * 4.0, &NOTE, 0.8 * (ph * std::f64::consts::PI).sin() * fade);
            }
        }
        TrickId::Bubbles => {
            for k in 0..4 {
                let ph = (c * 0.6 + k as f64 / 4.0) % 1.0;
                let ch = if ph < 0.3 { 'o' } else if ph < 0.88 { 'O' } else { '*' };
                let (x, y) = at(edge + ph * 12.0 + (ph * 6.0 + k as f64).sin(), head.1 as f64 - ph * 16.0);
                put(g, x, y, ch, 0.75 * fade);
            }
        }
        TrickId::Scratch | TrickId::LookAround => {
            if d.id == TrickId::Scratch || (c > 1.2 && c < 2.8) {
                put(g, right + 1.0, top - 2.0, '?', (if (c * 3.0).floor() as i32 % 3 != 0 { 0.9 } else { 0.6 }) * fade);
            }
        }
        TrickId::PaperPlane => {
            if c < 1.1 {
                return;
            }
            let u = ((c - 1.1) / (d.length - 1.1).max(0.5)).min(1.0);
            let x = out_x + u * g.cols as f64 * 0.3;
            let y = out_y - 6.0 * (u * std::f64::consts::PI).sin() + u * 3.0;
            let light = 0.9 * ((1.0 - u) * 4.0).min(1.0);
            art(g, x - 2.0, y - 1.0, &PLANE, light);
        }
        TrickId::Butterfly => {
            let angle = c * 1.6 + d.variant * 6.0;
            let (x, y) = at(24.0 + angle.cos() * 15.0, head.0 as f64 - 3.0 + (angle * 1.3).sin() * 4.0);
            let open = (c * 8.0).floor() as i32 % 2 != 0;
            put(g, x, y, if open { '}' } else { ')' }, 0.9 * fade);
            put(g, x + 1.0, y, if open { '{' } else { '(' }, 0.9 * fade);
        }
        TrickId::Tinker => tinker(g, s, c, s.pose.arms == super::mood::Arms::Out, fade),
        TrickId::Umbrella => {
            let (left, rim) = at(13.0, head.0 as f64 - 4.0);
            let (edge_right, _) = at(35.0, head.0 as f64 - 4.0);
            let (_, ground) = at(24.0, base);
            for k in 0..4 {
                let ph = (c * 1.5 + k as f64 / 4.0) % 1.0;
                put(g, if k % 2 != 0 { edge_right } else { left }, rim + ph * (ground - rim), if ph < 0.5 { '\'' } else { ',' }, 0.85 * fade);
            }
            for k in 0..8 {
                put(g, s.x + (k as f64 - 3.5) * 4.0, rim - 7.0 + ((c * 8.0 + k as f64 * 1.7) % 6.0), '/', 0.6 * fade);
            }
        }
        TrickId::Stargaze => {
            for k in (0..STARS.len()).step_by(2) {
                let (x, y) = at(24.0 + STARS[k] as f64, head.0 as f64 + STARS[k + 1] as f64);
                art(g, x - 1.0, y, if ((c * 2.0 + k as f64).floor() as i32) % 3 != 0 { &TWINKLE } else { &DOT }, (0.65 + 0.3 * (c * 4.0 + k as f64).sin()) * fade);
            }
        }
        TrickId::MoonGaze => art(g, s.x + 4.0, top - 9.0, &CRESCENT, 0.85 * fade),
        TrickId::CatchSnow => {
            for k in 0..5 {
                let ph = (c * 0.5 + k as f64 * 0.37) % 1.0;
                art(g, out_x + (k as f64 - 2.0) * 2.0 + (c + k as f64).sin(), out_y - 8.0 + ph * 8.0, if k % 2 != 0 { &FLAKE } else { &SPECK }, 0.9 * (ph * std::f64::consts::PI).sin() * fade);
            }
        }
        TrickId::Kite => {
            let kx = up_x + 12.0 + (c * 1.2).sin() * 2.0;
            let ky = up_y - 8.0 + (c * 1.7).sin();
            let light = 0.9 * fade;
            art(g, kx - 1.0, ky - 1.0, &KITE, light);
            for i in 0..3 {
                put(g, kx - 2.0 - i as f64, ky + 2.0 + i as f64 * 0.6, if ((c * 4.0).floor() as i32 + i) % 2 != 0 { '~' } else { '-' }, light * 0.8);
            }
            let steps = (((kx - up_x).powi(2) + (ky - up_y).powi(2)).sqrt() / 2.0).round().max(2.0) as i32;
            for i in 1..steps {
                put(g, up_x + (kx - up_x) * i as f64 / steps as f64, up_y + (ky + 1.0 - up_y) * i as f64 / steps as f64, '.', 0.5 * fade);
            }
        }
        TrickId::HeartHands => {
            let ph = ((c - 0.3) / 2.0).clamp(0.0, 1.0);
            art(g, s.x - 2.0, top - 2.0 - ph * 5.0, &HEART, 0.9 * (1.0 - ph * 0.5) * fade);
        }
        TrickId::Fireflies => {
            for k in 0..6 {
                let angle = c * (0.8 + k as f64 * 0.15) + k as f64;
                let pulse = (c * 4.0 + k as f64 * 1.3).sin().max(0.0);
                let (x, y) = at(24.0 + angle.cos() * 19.0, head.0 as f64 + 10.0 + angle.sin() * 8.0);
                put(g, x, y, if pulse > 0.6 { '*' } else { '.' }, (0.35 + 0.6 * pulse) * fade);
            }
        }
        _ => {}
    }
}

/** The scenery a tinkering hand sets going. */
fn tinker(g: &mut Grid, s: &Stage, age: f64, poking: bool, fade: f64) {
    let target = tinker_target(s);
    if target == TinkerTarget::Lamp {
        let x = (s.world * 0.52).floor() as i32 + 9;
        let light = 0.7 + 0.3 * fade;
        if light >= FAINT {
            g.put(x - s.cam + 1, hill_ground(g, x as f64) - 6, if poking && (age * 8.0).floor() as i32 % 2 != 0 { 'O' } else { '*' }, light, 1.0);
        }
    } else if target == TinkerTarget::Cabin {
        let cabin = (s.world * 0.7).floor() as i32 - s.cam + 6;
        let light = if poking { 1.0 } else { 0.7 };
        for x in [cabin + 5, cabin + 9] {
            if light * fade >= FAINT {
                g.put(x, g.floor - 2, '#', light * fade, 1.0);
                g.put(x + 1, g.floor - 2, '#', light * fade, 1.0);
            }
        }
        for k in 0..3 {
            let ph = (age * 0.7 + k as f64 / 3.0) % 1.0;
            let light = 0.6 * (ph * std::f64::consts::PI).sin() * fade;
            if light >= FAINT {
                g.put(cabin + 6 + (ph * 3.0).round() as i32, g.floor - 9 - (ph * 6.0).round() as i32, 'O', light, 1.0);
            }
        }
    } else if target == TinkerTarget::Deck {
        let deck = (s.world * 0.53).floor() as i32 - s.cam + 8;
        for k in 0..2 {
            let ph = (age * 0.6 + k as f64 / 2.0) % 1.0;
            let light = 0.8 * (ph * std::f64::consts::PI).sin() * fade;
            if light >= FAINT {
                stamp(g, deck + 8 + k * 4, (g.floor as f64 - 6.0 - ph * 5.0).round() as i32, &NOTE, light);
            }
        }
    }
}
