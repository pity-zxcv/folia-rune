// RGBA8 cell texture. Printable ASCII uses its code point, block elements use the top three codes.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub data: Vec<u8>,
    pub floor: i32,
    pub horizon: i32,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            data: vec![0; cols * rows * 4],
            floor: (rows as f64 * 0.74).floor() as i32,
            horizon: (rows as f64 * 0.56).floor() as i32,
        }
    }

    pub fn put(&mut self, x: i32, y: i32, ch: char, light: f64, accent: f64) {
        if x < 0 || x as usize >= self.cols || y < 0 || y as usize >= self.rows {
            return;
        }
        let i = (y as usize * self.cols + x as usize) * 4;
        // Upstream uses charCodeAt(0): ASCII and block art are BMP code units.
        self.data[i] = ch as u8;
        self.data[i + 1] = (light * 255.0).clamp(0.0, 255.0) as u8;
        self.data[i + 2] = (accent * 255.0) as u8;
        self.data[i + 3] = 255;
    }

    pub fn art(&mut self, x: i32, bottom: i32, lines: &[&str], light: f64) {
        for (row, line) in lines.iter().enumerate() {
            for (i, ch) in line.chars().enumerate() {
                self.put(x + i as i32, bottom + row as i32 + 1 - lines.len() as i32, ch, light, 0.0);
            }
        }
    }

    pub fn wipe(&mut self, previous: &Grid, progress: f64) {
        for y in 0..self.rows {
            for x in 0..self.cols {
                if noise((x / 3) as i32, y as i32) * 0.35 + y as f64 / self.rows as f64 * 0.65 < progress {
                    continue;
                }
                let i = (y * self.cols + x) * 4;
                self.data[i] = previous.data[i];
                self.data[i + 1] = previous.data[i + 1];
                self.data[i + 2] = previous.data[i + 2];
                self.data[i + 3] = previous.data[i + 3];
            }
        }
    }
}

fn imul(a: i32, b: i32) -> i32 {
    a.wrapping_mul(b)
}

// Integer spatial noise stays anchored to the landscape during camera pans.
pub fn noise(x: i32, y: i32) -> f64 {
    let mut n = imul(x, 374761393).wrapping_add(imul(y, 668265263));
    n = imul(n ^ ((n as u32 >> 13) as i32), 1274126177);
    (((n ^ ((n as u32 >> 16) as i32)) as u32) as f64) / 4294967296.0
}

pub fn terrain(x: f64, seed: i32) -> f64 {
    let i = x.floor() as i32;
    let f = x - i as f64;
    let a = noise(i, seed);
    a + (noise(i + 1, seed) - a) * f * f * (3.0 - 2.0 * f)
}

/// FNV-1a digest used by the upstream-generated fixtures.
pub fn digest(bytes: &[u8]) -> u32 {
    let mut h = 2166136261u32;
    for byte in bytes {
        h ^= u32::from(*byte);
        h = h.wrapping_mul(16777619);
    }
    h
}
