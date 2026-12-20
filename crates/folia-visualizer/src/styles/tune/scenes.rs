// One frame of a scene into the grid: the sky and the room or landscape behind the character.

use super::grid::{Grid, noise, terrain};
use super::landscape::landscape;
use super::mood::Pose;
use super::pet::{Doing, TrickId};
use super::stage::{Stage, stage};

fn room(g: &mut Grid, s: &Stage) {
    let cam = s.cam;
    let world = s.world;
    let t = s.t;
    let at = |p: f64| (world * p).floor() as i32 - cam;
    let f = g.floor;
    for x in 0..g.cols as i32 {
        let wx = x + cam;
        for y in 0..g.rows as i32 {
            let beam = (wx as f64 - world * 0.3 + 12.0).abs();
            let light = 0.17 + 0.47 * (-(beam * beam + ((y - f + 6) * 2) as f64 * ((y - f + 6) * 2) as f64).sqrt() / 16.0).exp();
            if y > f {
                let seam = (((x as f64 - g.cols as f64 / 2.0) / (1.0 + (y - f) as f64 / 12.0) + cam as f64).floor() as i32) % 11 == 0;
                g.put(x, y, if seam { if x > g.cols as i32 / 2 { '\\' } else { '/' } } else if y % 4 == 0 { '_' } else { '.' }, light, 0.0);
            } else {
                let wall: &[char] = if y > f - 5 {
                    &['|', ' ', ' ', ' ']
                } else {
                    match y.rem_euclid(4) {
                        0 => &['|', ' ', ' ', ' ', '.', ' ', ' ', ' '],
                        1 => &['|', ' ', ' ', '.', ':', '.', ' ', ' '],
                        2 => &['|', ' ', ' ', ' ', '.', ' ', ' ', ' '],
                        _ => &['|', ' ', ' ', ' ', ' ', ' ', ' ', ' '],
                    }
                };
                g.put(x, y, if y == f || y == f - 5 { '=' } else { wall[(wx as usize) % wall.len()] }, light, 0.0);
            }
        }
        let wire = (g.rows as f64 * 0.38 + 1.6 * (wx as f64 / 9.0).sin()).floor() as i32;
        g.put(x, wire, '-', 0.38, 0.0);
        if wx % 5 == 0 {
            g.put(x, wire + 1, '*', 0.8 + 0.2 * (wx as f64 + t).sin(), 0.0);
        }
    }
    for dx in -14..=14 {
        for dy in 0..12 {
            let rain = noise(dx, dy - (t * 11.0).floor() as i32);
            let pane = if dx % 14 == 0 { '|' } else if dy % 11 == 0 { '=' } else if rain > 0.86 { '/' } else { ' ' };
            g.put(at(0.13) + dx, f - 15 + dy, pane, 0.55, 0.0);
        }
    }
    g.art(at(0.13) - 9, f - 11, &[" .-. ", "(   )", " '-' "], 0.95);
    g.art(at(0.13) - 9, f - 1, &[".----------------.", "||||||||||||||||||", "'----------------'"], 0.65);
    let desk = at(0.3);
    g.art(
        desk - 16,
        f,
        &[
            "________________________________",
            "|                   |__________|",
            "|                   |    o     |",
            "|                   |__________|",
            "|                              |",
        ],
        0.65,
    );
    g.art(desk - 15, f - 5, &["  /__\\ ", "   :\\  ", "  .:.\\ ", " .::./ ", "...:|..", "  _|_  "], 0.9);
    g.art(desk + 10, f - 5, &["\\|/", "vYv", "\\_/"], 0.65);
    g.art(desk - 7, f - 12, &["+-------------+", "| [] ~~  *  []|", "|  ~~~  []  ~ |", "+-------------+"], 0.65);
    let deck = at(0.53) + 8;
    let spin = if s.trick.is_some_and(|trick| trick.id == TrickId::Tinker) && (s.spot - 0.53).abs() < 0.01 { 24.0 } else { 6.0 };
    let spinner = ['|', '/', '-', '\\'][(t * spin).floor() as usize % 4];
    let record = format!(" |  ( {} )  o | ", spinner);
    g.art(deck, f, &["  ___________  ", record.as_str(), " |===========| ", " |  [_] [_]  | ", " |___________| "], 0.65);
    for x in [deck - 5, deck + 16] {
        g.art(x, f, &[".--.", "|()|", "|  |", "|()|", "'--'"], 0.65);
    }
    g.art(deck + 2, f - 9, &["+---------+", "|  .\"-.  |", "| ( (@) ) |", "|  '-.-'  |", "+---------+"], 0.65);
    let k = at(0.75);
    g.art(k - 22, f, &[" ______ ", "|      |", "|    ==|", "|______|", "|      |", "|    ==|", "|      |", "|      |", "|______|"], 0.65);
    g.art(k - 12, f, &["=========================", "|     |     |     |     |", "|   o |  o  |  o  | o   |", "|_____|_____|_____|_____|"], 0.65);
    g.art(k + 6, f - 4, &["  _  ", " (_)_", "|___|D"], 0.65);
    g.art(k - 13, f - 10, &[" ________________________ ", "|     |     |     |     |", "|   o |  o  |  o  | o   |", "|_____|_____|_____|_____|"], 0.65);
    g.art(at(0.91) - 12, f, &[" ______________________ ", "/|  .--.        .--.  |\\", "||__'--'________'--'__||", "|/%%%%%%%%%%%%%%%%%%%%\\|", " ||                  || "], 0.65);
    g.art(at(0.91) + 14, f, &[" ___ ", "/___\\", "  |  ", "  |  ", "  |  ", "  |  ", "  |  ", " _|_ "], 0.65);
}

pub fn draw_scene(g: &mut Grid, scene: usize, t: f64, walk: Option<f64>, pose: Option<Pose>, trick: Option<Doing>) -> Stage {
    let s = stage(g, scene, t, walk, pose, trick);
    g.data.fill(0);
    if scene == 2 {
        room(g, &s);
    } else {
        for x in 0..g.cols as i32 {
            let wx = x + (s.cam as f64 * 0.12).floor() as i32;
            let cloud = terrain((wx as f64 + t * 2.0) / 13.0, 9);
            for y in 0..g.horizon + 6 {
                let n = noise(wx, y);
                let v = y as f64 / g.rows as f64;
                if n > 0.984 {
                    g.put(x, y, if n > 0.997 { '*' } else { '.' }, 0.63 + 0.26 * (t * 2.0 + wx as f64).sin(), 0.0);
                } else if scene == 3 && v > 0.32 && v < 0.41 + cloud * 0.09 {
                    g.put(x, y, ['|', ':', '.'][(n * 3.0).floor() as usize], cloud * 0.53, 0.0);
                } else if v > 0.4 && (v - 0.49 + cloud * 0.06).abs() < 0.023 && n < cloud {
                    g.put(x, y, ['~', '-', '='][(n * 3.0).floor() as usize], 0.41, 0.0);
                } else if n < v * 0.72 {
                    g.put(x, y, if n < 0.1 { '.' } else { ':' }, v * 0.6, 0.0);
                }
            }
        }
        landscape(g, &s);
    }
    for y in 0..g.rows {
        let fade = if (y as f64) < g.rows as f64 * 0.36 { 0.28 } else { (1.0 - ((y as f64 / g.rows as f64) - 0.8).max(0.0) * 5.0).max(0.25) };
        if fade == 1.0 {
            continue;
        }
        for x in 0..g.cols {
            let i = (y * g.cols + x) * 4 + 1;
            g.data[i] = (g.data[i] as f64 * fade) as u8;
        }
    }
    s
}
