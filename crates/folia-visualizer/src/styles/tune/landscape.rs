// The outdoor scenes (flight, hills, snow) as characters: sun or moon, ridges,
// ground, trees and a campsite.

use super::grid::{Grid, noise, terrain};
use super::stage::{Stage, hill_ground};

fn halo(g: &mut Grid, t: f64) {
    let r = (g.cols as f64 * 0.21).min(g.rows as f64 * 0.174);
    for y in (g.horizon as f64 - 1.2 * r).floor() as i32..g.horizon + r as i32 {
        for x in 0..g.cols as i32 {
            let dx = (x as f64 - g.cols as f64 / 2.0) / (2.0 * r);
            let d = (dx * dx + ((y - g.horizon) as f64 / r).powi(2)).sqrt();
            let k = if dx < 0.0 { x + y } else { x - y };
            if d < 0.58 {
                g.put(x, y, if noise(x + (t * 2.0).floor() as i32, y) > 0.93 { '~' } else { ' ' }, 0.24, 0.0);
            } else if d < 1.0 && dx.abs() < 0.8 {
                g.put(x, y, if noise(x, y) > 0.97 { '^' } else { 'V' }, 0.85 - 0.4 * d, 0.0);
            } else if d < 1.16 && k % if d < 1.0 { 3 } else { 4 } == 0 {
                g.put(x, y, if dx < 0.0 { '/' } else { '\\' }, 0.44, 0.0);
            }
        }
    }
    for i in 0..6 {
        let x = ((noise(i, 22) * g.cols as f64 + t * (1.5 + i as f64 * 0.6)) % (g.cols + 18) as f64).floor() as i32;
        let len = 5 + (noise(i, 21) * 13.0).floor() as usize;
        let line = "-".repeat(len);
        g.art(x - 18, (g.horizon as f64 - r * (0.62 + i as f64 * 0.06)).floor() as i32, &[line.as_str()], 0.84);
    }
}

fn tree(g: &mut Grid, x: i32, base: i32, size: i32, pine: bool) {
    if x < -size || x > g.cols as i32 + size {
        return;
    }
    for i in 0..size {
        let w = if pine {
            (i as f64 * 0.66 - (i % 3) as f64 * 0.4).floor() as i32
        } else {
            (size as f64 * 0.65 * (std::f64::consts::PI * i as f64 / size as f64).sin()).floor() as i32
        };
        for dx in -w..=w {
            let n = noise(dx, i);
            if n > 0.1 {
                let ch = if pine {
                    ['/', '\\', 'A', '^'][(n * 4.0).floor() as usize]
                } else {
                    ['%', '@', '#', 'x'][(n * 4.0).floor() as usize]
                };
                g.put(x + dx, base - size + i - 2, ch, 0.65 - i as f64 / size as f64 * 0.43, 0.0);
            }
        }
        if i < size / 2 {
            g.put(x, base - i, '|', 0.43, 0.0);
        }
    }
}

fn camp(g: &mut Grid, s: &Stage) {
    let cabin = (s.world * 0.7).floor() as i32 - s.cam + 6;
    g.art(
        cabin - 9,
        g.floor,
        &[
            "        /\\____||___",
            "       /%%\\%%%%%%%%\\",
            "      /%%%%\\%%%%%%%%\\",
            "     /______\\________\\",
            "     | .--. | []  [] |",
            "     | | o| |        |",
            "_____|_|__|_|________|",
        ],
        0.65,
    );
    for i in 0..7 {
        g.put(cabin + 5 + (s.t + i as f64).sin().round() as i32, g.floor - 7 - i, '~', 0.6 - i as f64 / 14.0, 0.0);
    }
    let fire = (s.world * 0.32).floor() as i32 - s.cam + 18;
    g.art(fire - 4, g.floor, &["  ( ( )", " ( ^ ) )", "  )(( (", "==XXXXX=="], 0.92);
    for k in 0..17 {
        let h = (s.t * 4.0 + noise(k, 1) * 10.0) % 10.0;
        g.put(
            fire + ((h + k as f64).sin() * 2.0).round() as i32,
            g.floor - 1 - h.floor() as i32,
            if h > 4.0 { '*' } else { '^' },
            1.0 - h / 10.0,
            0.0,
        );
    }
    for i in 0..g.cols as i32 {
        let y = ((noise(i, 21) * g.rows as f64 + s.t * (2.0 + (i % 4) as f64)) % g.rows as f64).floor() as i32;
        if y as f64 > g.rows as f64 * 0.36 {
            g.put(((i as f64 + 4.0 * (i as f64 + s.t).sin()) % g.cols as f64).floor() as i32, y, if i % 4 != 0 { '.' } else { '*' }, 0.83, 0.0);
        }
    }
}

pub fn landscape(g: &mut Grid, s: &Stage) {
    let scene = s.scene;
    let t = s.t;
    let cam = s.cam;
    let world = s.world;
    let flight = scene == 0;
    let snow = scene == 3;
    let scroll = if flight { t * g.cols as f64 * 0.04 } else { cam as f64 };
    if flight {
        halo(g, t);
    } else {
        g.art((g.cols as f64 * 0.79 - cam as f64 * 0.08).floor() as i32, (g.rows as f64 * 0.44).floor() as i32, &[" ,--.", "/@@( ", "|@@( ", " \\@@) ", "  -- "], 0.92);
    }

    for x in 0..g.cols as i32 {
        let wx = x + scroll.floor() as i32;
        let far = x + (scroll * 0.35).floor() as i32;
        let ground = if scene == 1 { hill_ground(g, wx as f64) } else { g.floor };
        let ridge = (g.horizon as f64 + g.rows as f64 * if flight { 0.07 } else { 0.02 }
            - g.rows as f64 * ((if snow { 0.16 } else { 0.08 }) * terrain(far as f64 / 26.0, 1) + 0.035 * terrain(far as f64 / 7.0, 2)))
            .floor() as i32;
        let near = (g.horizon as f64 + g.rows as f64 * (0.13 - terrain((x as f64 + scroll * 0.65) / 18.0, 3) * 0.06)).floor() as i32;
        for y in ridge..g.rows as i32 {
            let n = noise(if y >= near { wx } else { far }, y);
            if y < near {
                let ch = if y == ridge { '^' } else { ['x', 'X', 'o', '=', '#', '%', '/', '\\', '|'][(n * 9.0).floor() as usize] };
                g.put(x, y, ch, (if snow && y - ridge < 3 { 0.78 } else { 0.46 }) - (y - ridge) as f64 * 0.017, 0.0);
            } else if y < ground || flight {
                let ch = if y == near { 'A' } else { [' ', '/', '\\', '|', ',', ' ', ' ', '#'][(n * 7.0).floor() as usize] };
                g.put(x, y, ch, 0.27 + n * 0.22, 0.0);
            } else {
                let glow = if snow { 0.5 * (-((wx as f64 - world * 0.32 - 18.0).powi(2) + (2.0 * (y - ground) as f64).powi(2)).sqrt() / 16.0).exp() } else { 0.0 };
                let ch = if y == ground { '_' } else { [' ', ' ', '.', ',', ':', '~'][(n * 6.0).floor() as usize] };
                g.put(x, y, ch, 0.22 + glow + n * 0.25, 0.0);
            }
        }
        if scene == 1 && wx % 7 == 0 {
            g.art(x, ground, &["|------", "|      "], 0.55);
        }
    }
    if flight {
        return;
    }
    for p in [0.04, 0.09, 0.23, 0.44, 0.61, 0.79, 0.95] {
        let x = (p * world).floor() as i32;
        let base = if snow { g.floor } else { hill_ground(g, x as f64) };
        tree(g, x - cam, base, (g.rows as f64 * (0.15 + noise(x, 4) * 0.11)).floor() as i32, snow);
    }
    if snow {
        camp(g, s);
    } else {
        let x = (world * 0.52).floor() as i32 + 9;
        g.art(x - cam, hill_ground(g, x as f64), &[" _ ", "(o)", " | ", " | ", " | ", " | ", " | ", "_|_"], 0.94);
    }
}
