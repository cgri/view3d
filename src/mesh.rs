use glam::{DMat3, DVec3, Vec3};
use rayon::prelude::*;

use crate::edit::{snap, Bounds};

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
    /// makes orbiting intuitive). Returns the bounds before the move.
    pub fn recenter(&mut self) -> Bounds {
        let (min, max) = self.bounds().unwrap_or_default();
        let center = (min + max) * 0.5;
        if center != Vec3::ZERO {
            for p in &mut self.positions {
                *p = (Vec3::from(*p) - center).into();
            }
        }
        // Derive the box from the rounded centre that was actually subtracted.
        let half = (max.as_dvec3() - min.as_dvec3()) * 0.5;
        Bounds {
            min: center.as_dvec3() - half,
            max: center.as_dvec3() + half,
        }
    }

    /// Exact bounds of the mesh after applying `matrix`.
    pub fn bounds_under(&self, matrix: &DMat3) -> Bounds {
        let (min, max) = self
            .positions
            .par_iter()
            .map(|p| *matrix * DVec3::from(p.map(f64::from)))
            .filter(|p| p.is_finite())
            .map(|p| (p, p))
            .reduce(
                || (DVec3::INFINITY, DVec3::NEG_INFINITY),
                |a, b| (a.0.min(b.0), a.1.max(b.1)),
            );
        if min.x <= max.x {
            Bounds { min, max }
        } else {
            Bounds {
                min: DVec3::ZERO,
                max: DVec3::ZERO,
            }
        }
    }

    pub fn triangle(&self, i: usize) -> [DVec3; 3] {
        [0, 1, 2].map(|k| {
            let vertex = match &self.indices {
                Some(indices) => indices[i * 3 + k] as usize,
                None => i * 3 + k,
            };
            DVec3::from(self.positions[vertex].map(f64::from))
        })
    }

    /// Unit normal, facing the viewer, of the nearest triangle hit by a ray.
    pub fn pick(&self, origin: DVec3, direction: DVec3) -> Option<DVec3> {
        let (_, normal) = (0..self.triangle_count())
            .into_par_iter()
            .filter_map(|i| {
                let [a, b, c] = self.triangle(i);
                intersect(origin, direction, a, b, c)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let normal = if normal.dot(direction) > 0.0 { -normal } else { normal };
        // Single-precision noise must not tilt faces that are meant to be axis-aligned.
        Some(DVec3::from_array(normal.to_array().map(|c| snap(c, 1e-6))).normalize())
    }
}

/// Ray/triangle intersection (Möller-Trumbore): distance and unit normal.
fn intersect(origin: DVec3, direction: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<(f64, DVec3)> {
    let (ab, ac) = (b - a, c - a);
    let p = direction.cross(ac);
    let det = ab.dot(p);
    if det == 0.0 {
        return None;
    }
    let s = origin - a;
    let u = s.dot(p) / det;
    let q = s.cross(ab);
    let v = direction.dot(q) / det;
    let t = ac.dot(q) / det;
    // The small tolerance keeps rays from slipping between adjacent triangles.
    const EPS: f64 = 1e-9;
    let hit = u >= -EPS && v >= -EPS && u + v <= 1.0 + EPS && t > 0.0;
    if !hit {
        return None;
    }
    Some((t, ab.cross(ac).try_normalize()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_nearest_face_towards_viewer() {
        // Two parallel triangles at z = 0 and z = 1, wound in opposite directions.
        let mesh = Mesh {
            positions: vec![
                [-1.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [0.0, 1.0, 0.0],
                [-1.0, -1.0, 1.0],
                [0.0, 1.0, 1.0],
                [1.0, -1.0, 1.0],
            ],
            ..Default::default()
        };
        let down = DVec3::NEG_Z;
        assert_eq!(mesh.pick(DVec3::new(0.0, 0.0, 5.0), down), Some(DVec3::Z));
        assert_eq!(mesh.pick(DVec3::new(0.0, 0.0, -5.0), DVec3::Z), Some(DVec3::NEG_Z));
        assert_eq!(mesh.pick(DVec3::new(9.0, 0.0, 5.0), down), None);
    }
}
