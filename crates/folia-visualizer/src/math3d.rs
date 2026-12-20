#[derive(Debug, Clone, Copy)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub fn identity() -> Self {
        Mat4([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0])
    }

    pub fn multiply(&self, other: &Mat4) -> Mat4 {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0f32;
                for k in 0..4 {
                    sum += self.0[k * 4 + row] * other.0[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Mat4(out)
    }

    pub fn transform_point(&self, p: [f64; 3]) -> [f64; 3] {
        let x = self.0[0] as f64 * p[0] + self.0[4] as f64 * p[1] + self.0[8] as f64 * p[2] + self.0[12] as f64;
        let y = self.0[1] as f64 * p[0] + self.0[5] as f64 * p[1] + self.0[9] as f64 * p[2] + self.0[13] as f64;
        let z = self.0[2] as f64 * p[0] + self.0[6] as f64 * p[1] + self.0[10] as f64 * p[2] + self.0[14] as f64;
        let w = self.0[3] as f64 * p[0] + self.0[7] as f64 * p[1] + self.0[11] as f64 * p[2] + self.0[15] as f64;
        [x / w, y / w, z / w]
    }
}
