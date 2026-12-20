// Each persona's scenery accents (props, sparkles) drawn into the grid in its accent colour.
// Two bitmap rows per terminal cell. Blue carries the accent strength, leaving lyrics monochrome.

use super::grid::{Grid, noise};
use super::stage::Stage;
use super::tuning::Character;

const MUSIC: [&str; 8] = ["..#######", "..#######", "..#.....#", "..#.....#", "..#.....#", "..#...###", "###...###", "###......"];
pub const NOTE: [&str; 6] = ["..##.", "..#.#", "..#..", "..#..", "###..", "###.."];
pub const CRESCENT: [&str; 9] = ["...####..", "..###....", ".###.....", "###......", "###......", "###.....#", ".###...##", "..######.", "...####.."];
const PRISM: [&str; 4] = ["...#...", "..#.#..", ".#...#.", "#######"];
const BELL: [&str; 9] = ["....#....", "...###...", "..#...#..", ".#.....#.", ".#.....#.", ".#.....#.", "#.......#", "#########", "...###..."];
const SLEEP: [&str; 5] = ["#####", "...#.", "..#..", ".#...", "#####"];
const CRYSTAL: [&str; 6] = ["..#..", ".#.#.", "#...#", "#.#.#", ".#.#.", "..#.."];
const KNOT: [&str; 12] = [
    "....###....", "...#...#...", "..####..##.", ".#....##..#", "#..##..#..#",
    "#.#..#..##.", ".##..#..#.#", "#..#..##..#", "#..##....#.", ".##..####..", "...#...#...", "....###....",
];
const FLOWER: [&str; 9] = ["....#....", ".#..#..#.", "..#...#..", "....#....", "##.###.##", "....#....", "..#...#..", ".#..#..#.", "....#...."];
const BOOK: [&str; 9] = [".###...###.", "#...#.#...#", "#....#....#", "#.##.#.##.#", "#....#....#", "#.##.#.##.#", "#....#....#", ".####.####.", ".....#....."];
const WHALE: [&str; 9] = ["...#.#........", "..#.#.#.......", "....#.........", "...#####...#.#", ".########..###", "###.######..#.", "###########.#.", ".##.....####..", "..#####......."];
const BUBBLE: [&str; 4] = [".##.", "#..#", "#..#", ".##."];
pub const STAR: [&str; 9] = ["....#....", "....#....", "...###...", "..#####..", "#########", "..#####..", "...###...", "....#....", "....#...."];
const PAIR: [&str; 6] = ["..#......", ".###.....", "#####....", ".###..#..", "..#..###.", "......#.."];

pub fn accents(character: Character) -> [f64; 3] {
    match character {
        Character::Original => [1.0, 1.0, 1.0],
        Character::Kimi => [0.77, 0.76, 1.0],
        Character::Glm => [0.57, 0.75, 0.94],
        Character::Folia => [0.44, 0.7, 1.0],
        Character::Chatgpt => [0.82, 0.74, 1.0],
        Character::Claude => [1.0, 0.59, 0.29],
        Character::Deepseek => [0.36, 0.79, 1.0],
        Character::Gemini => [0.94, 0.53, 1.0],
    }
}

fn motifs(character: Character) -> (&'static [&'static str], &'static [&'static str]) {
    match character {
        Character::Folia => (&MUSIC, &NOTE),
        Character::Chatgpt => (&KNOT, &CRYSTAL),
        Character::Claude => (&BOOK, &FLOWER),
        Character::Deepseek => (&WHALE, &BUBBLE),
        Character::Gemini => (&STAR, &PAIR),
        Character::Kimi => (&CRESCENT, &PRISM),
        Character::Glm => (&BELL, &SLEEP),
        Character::Original => (&MUSIC, &NOTE),
    }
}

/** Block art into the grid, two bitmap rows per cell, in the accent colour fading down the art. */
pub fn stamp(g: &mut Grid, x: i32, y: i32, art: &[&str], light: f64) {
    let mut row = 0;
    while row < art.len() {
        for (col, upper) in art[row].bytes().enumerate() {
            let lower = art.get(row + 1).and_then(|line| line.as_bytes().get(col)).copied().unwrap_or(b'.');
            let block = usize::from(upper == b'#') + 2 * usize::from(lower == b'#');
            if block != 0 {
                g.put(x + col as i32, y + row as i32 / 2, char::from_u32(252 + block as u32).unwrap(), light, 1.0 - row as f64 / art.len() as f64 * 0.5);
            }
        }
        row += 2;
    }
}

pub fn decorate(g: &mut Grid, s: &Stage, character: Character) {
    if character == Character::Original {
        return;
    }
    let (large, small) = motifs(character);
    let t = s.t;
    let cam = s.cam;
    let drift = if s.scene == 0 { t * 1.7 } else { cam as f64 * 0.15 };
    let high = (g.rows as f64 * 0.37).ceil() as i32;
    for i in 0..2 {
        let x = (g.cols as f64 * if i != 0 { 0.85 } else { 0.15 }).round() as i32 - large[0].len() as i32 / 2;
        let y = high + (1.0 + (t * 0.85 + i as f64 * 3.0).sin()).round() as i32;
        if s.scene == 2 {
            for row in high..y + 3 {
                g.put(x + 4, row, '|', 0.58, 1.0);
            }
        }
        stamp(g, x, y + if s.scene == 2 { 3 } else { 0 }, if i != 0 { small } else { large }, 0.76);
    }
    let count = (g.cols as f64 / 26.0).ceil() as i32;
    for i in 0..count {
        let raw = ((i as f64 + 0.5) / count as f64 * g.cols as f64 - drift % g.cols as f64 + g.cols as f64) % g.cols as f64;
        let x = raw.floor() as i32;
        let rise = (noise(i, 45) + t * 0.06) % 1.0;
        let y = (g.rows as f64 * (0.79 - 0.26 * rise)).floor() as i32;
        if (x as f64 - s.x).abs() < g.cols as f64 * 0.12 + 6.0 {
            continue;
        }
        let pulse = 0.5 + 0.16 * (t * 2.0 + i as f64).sin();
        if character == Character::Claude && s.scene != 0 {
            let bottom = g.floor + 1;
            for j in 0..3 {
                g.put(x + 4, bottom - j, '|', 0.45, 1.0);
            }
            stamp(g, x, bottom - 7, &FLOWER, pulse);
        } else if character == Character::Folia {
            let bounce = (2.0 * (t * 3.0 + i as f64).sin()).round() as i32;
            stamp(g, x, (g.rows as f64 * (0.56 + noise(i, 2) * 0.1)).floor() as i32 + bounce, if i % 3 != 0 { &NOTE } else { &MUSIC }, pulse);
        } else if character == Character::Glm {
            stamp(g, x, y, &SLEEP, (rise * std::f64::consts::PI).sin() * 0.65);
        } else if character == Character::Deepseek {
            stamp(g, x, y, &BUBBLE, (rise * std::f64::consts::PI).sin() * 0.65);
        } else {
            stamp(g, x, (g.rows as f64 * (0.55 + noise(i, 2) * 0.11) + (t + i as f64).sin()).round() as i32, small, pulse);
        }
    }
}
