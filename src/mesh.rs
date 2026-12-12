use glam::Vec3;

/// A triangle mesh ready for upload to the GPU.
#[derive(Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    /// Per-vertex normals. When absent, the renderer shades every triangle flat.
    pub normals: Option<Vec<[f32; 3]>>,
    /// Triangle-list indices. When absent, every three consecutive positions form a triangle.
    pub indices: Option<Vec<u32>>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        match &self.indices {
            Some(indices) => indices.len() / 3,
            None => self.positions.len() / 3,
        }
    }

    /// Axis-aligned bounds of all finite positions.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for p in &self.positions {
            let p = Vec3::from(*p);
            if p.is_finite() {
                min = min.min(p);
                max = max.max(p);
            }
        }
        (min.x <= max.x).then_some((min, max))
    }

    /// Moves the bounding-box centre to the origin (keeps f32 precision high and
    /// makes orbiting intuitive). Returns the radius of the bounding sphere.
    pub fn recenter(&mut self) -> f32 {
        let Some((min, max)) = self.bounds() else {
            return 1.0;
        };
        let center = (min + max) * 0.5;
        if center != Vec3::ZERO {
            for p in &mut self.positions {
                *p = (Vec3::from(*p) - center).into();
            }
        }
        ((max - min).length() * 0.5).max(1e-6)
    }
}
