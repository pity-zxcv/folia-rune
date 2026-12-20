// Minimal 48×48 RGBA canvas implementing the axis-aligned Canvas2D operations tune uses.

#[derive(Clone, Copy, Debug)]
struct Affine {
    a: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Affine {
    fn identity() -> Self {
        Self { a: 1.0, d: 1.0, tx: 0.0, ty: 0.0 }
    }

    fn point(self, x: f64, y: f64) -> (f64, f64) {
        (self.a * x + self.tx, self.d * y + self.ty)
    }
}

#[derive(Clone, Copy, Debug)]
struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

#[derive(Clone, Copy, Debug)]
struct State {
    transform: Affine,
    clip: Option<Clip>,
}

#[derive(Clone, Debug)]
pub struct PixelCanvas {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
    transform: Affine,
    clip: Option<Clip>,
    stack: Vec<State>,
    path: Option<(f64, f64, f64, f64)>,
}

impl PixelCanvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height * 4],
            transform: Affine::identity(),
            clip: None,
            stack: Vec::new(),
            path: None,
        }
    }

    pub fn clear_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for yy in y.max(0)..(y + h).min(self.height as i32) {
            for xx in x.max(0)..(x + w).min(self.width as i32) {
                let i = (yy as usize * self.width + xx as usize) * 4;
                self.data[i..i + 4].fill(0);
            }
        }
    }

    pub fn save(&mut self) {
        self.stack.push(State { transform: self.transform, clip: self.clip });
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.stack.pop() {
            self.transform = state.transform;
            self.clip = state.clip;
        }
    }

    pub fn translate(&mut self, x: f64, y: f64) {
        self.transform.tx += self.transform.a * x;
        self.transform.ty += self.transform.d * y;
    }

    pub fn scale(&mut self, x: f64, y: f64) {
        self.transform.a *= x;
        self.transform.d *= y;
    }

    pub fn begin_path(&mut self) {
        self.path = None;
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.path = Some((x, y, w, h));
    }

    pub fn clip_rect(&mut self) {
        if let Some((x, y, w, h)) = self.path.take() {
            let clip = self.device_rect(x, y, w, h);
            self.clip = Some(match self.clip {
                Some(old) => Clip {
                    x0: old.x0.max(clip.x0),
                    y0: old.y0.max(clip.y0),
                    x1: old.x1.min(clip.x1),
                    y1: old.y1.min(clip.y1),
                },
                None => clip,
            });
        }
    }

    fn device_rect(&self, x: f64, y: f64, w: f64, h: f64) -> Clip {
        let (xa, ya) = self.transform.point(x, y);
        let (xb, yb) = self.transform.point(x + w, y + h);
        Clip {
            x0: xa.min(xb).floor() as i32,
            y0: ya.min(yb).floor() as i32,
            x1: xa.max(xb).ceil() as i32,
            y1: ya.max(yb).ceil() as i32,
        }
    }

    pub fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: &str) {
        let rect = self.device_rect(x, y, w, h);
        let (r, g, b, a) = color_rgba(color);
        let x0 = rect.x0.max(0).max(self.clip.map(|c| c.x0).unwrap_or(0));
        let y0 = rect.y0.max(0).max(self.clip.map(|c| c.y0).unwrap_or(0));
        let x1 = rect.x1.min(self.width as i32).min(self.clip.map(|c| c.x1).unwrap_or(self.width as i32));
        let y1 = rect.y1.min(self.height as i32).min(self.clip.map(|c| c.y1).unwrap_or(self.height as i32));
        for yy in y0..y1 {
            for xx in x0..x1 {
                let i = (yy as usize * self.width + xx as usize) * 4;
                self.data[i] = r;
                self.data[i + 1] = g;
                self.data[i + 2] = b;
                self.data[i + 3] = a;
            }
        }
    }

    pub fn solid(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32 && self.data[(y as usize * self.width + x as usize) * 4 + 3] > 0
    }
}

fn color_rgba(color: &str) -> (u8, u8, u8, u8) {
    if let Some(body) = color.strip_prefix("rgb(").and_then(|text| text.strip_suffix(')')) {
        let mut channels = [0u8; 3];
        let mut alpha = 1.0f64;
        let mut parts = body.split_whitespace().filter(|part| *part != "/");
        for channel in &mut channels {
            *channel = parts.next().and_then(|part| part.parse::<f64>().ok()).unwrap_or(0.0).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(part) = parts.next() {
            alpha = part.trim_end_matches('%').parse::<f64>().unwrap_or(1.0);
            if part.ends_with('%') {
                alpha /= 100.0;
            }
        }
        return (channels[0], channels[1], channels[2], (alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    let value = color.strip_prefix('#').unwrap_or(color);
    if value.len() == 3 {
        let mut out = [0u8; 3];
        for (i, ch) in value.bytes().enumerate() {
            let n = (ch as char).to_digit(16).unwrap_or(0) as u8;
            out[i] = n * 17;
        }
        (out[0], out[1], out[2], 255)
    } else {
        (
            u8::from_str_radix(value.get(0..2).unwrap_or("0"), 16).unwrap_or(0),
            u8::from_str_radix(value.get(2..4).unwrap_or("0"), 16).unwrap_or(0),
            u8::from_str_radix(value.get(4..6).unwrap_or("0"), 16).unwrap_or(0),
            255,
        )
    }
}
