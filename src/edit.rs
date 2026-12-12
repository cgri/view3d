//! Rotation and uniform scale applied to a model, independent of any file format.

use glam::{DAffine3, DMat3, DQuat, DVec3};

/// Orientation and size relative to the loaded geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    pub rotation: DMat3,
    pub scale: f64,
}

/// Axis-aligned box.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: DVec3,
    pub max: DVec3,
}

impl Bounds {
    pub fn size(&self) -> DVec3 {
        self.max - self.min
    }

    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }
}

impl Edit {
    pub const IDENTITY: Self = Self {
        rotation: DMat3::IDENTITY,
        scale: 1.0,
    };

    /// Rotates by `degrees` about a file axis, on top of the current orientation.
    pub fn rotated(self, axis: DVec3, degrees: f64) -> Self {
        self.then(DMat3::from_axis_angle(axis, degrees.to_radians()))
    }

    /// Turns the model so that `normal` (in unedited mesh coordinates) points along `down`.
    pub fn laid_on(self, normal: DVec3, down: DVec3) -> Self {
        let current = (self.rotation * normal).normalize();
        self.then(DMat3::from_quat(DQuat::from_rotation_arc(current, down)))
    }

    pub fn scaled(self, factor: f64) -> Self {
        Self {
            scale: self.scale * factor,
            ..self
        }
    }

    pub fn matrix(&self) -> DMat3 {
        self.rotation * self.scale
    }

    fn then(self, rotation: DMat3) -> Self {
        // Remove rounding noise so that quarter turns stay exact.
        let clean = |v: DVec3| DVec3::from_array(v.to_array().map(|c| snap(c, 1e-12)));
        let r = rotation * self.rotation;
        Self {
            rotation: DMat3::from_cols(clean(r.x_axis), clean(r.y_axis), clean(r.z_axis)),
            ..self
        }
    }
}

/// Rounds values within `tolerance` of -1, 0 or 1 to that number.
pub fn snap(value: f64, tolerance: f64) -> f64 {
    let rounded = value.round();
    if rounded.abs() <= 1.0 && (value - rounded).abs() < tolerance {
        rounded + 0.0 // turns -0.0 into 0.0
    } else {
        value
    }
}

/// Maps original file coordinates to edited ones. The footprint centre and the height of the
/// underside are kept, so a part standing on the build plate still stands on it afterwards.
///
/// `original` is the file's bounding box; `edited` is the box of the edited mesh relative to
/// the original centre; `up` is the index of the vertical file axis.
pub fn placement(edit: &Edit, original: Bounds, edited: Bounds, up: usize) -> DAffine3 {
    let mut target = original.center() - edited.center();
    target[up] = original.min[up] - edited.min[up];
    DAffine3::from_mat3_translation(edit.matrix(), target) * DAffine3::from_translation(-original.center())
}

/// Parses a scale factor: `2`, `0.5`, `1,5` or `150%`.
pub fn parse_scale(input: &str) -> Option<f64> {
    let text = input.trim().replace(',', ".");
    let factor = match text.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f64>().ok()? / 100.0,
        None => text.parse::<f64>().ok()?,
    };
    (1e-6..=1e6).contains(&factor).then_some(factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_are_exact() {
        let mut edit = Edit::IDENTITY;
        for _ in 0..4 {
            edit = edit.rotated(DVec3::X, 90.0);
        }
        assert_eq!(edit, Edit::IDENTITY);
        assert_eq!(edit.rotated(DVec3::Z, 90.0).rotation * DVec3::X, DVec3::Y);
    }

    #[test]
    fn lays_any_normal_down() {
        for n in [DVec3::X, DVec3::Z, DVec3::NEG_Z, DVec3::new(1.0, 2.0, 3.0).normalize()] {
            let edit = Edit::IDENTITY.rotated(DVec3::Y, 30.0).laid_on(n, DVec3::NEG_Z);
            assert!((edit.rotation * n - DVec3::NEG_Z).length() < 1e-9, "{n}");
            assert!((edit.rotation.determinant() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn scale_input() {
        assert_eq!(parse_scale("1,5"), Some(1.5));
        assert_eq!(parse_scale("150%"), Some(1.5));
        for bad in ["", "%", "0", "-2", "1.2.3", "nan", "inf"] {
            assert_eq!(parse_scale(bad), None, "{bad}");
        }
    }
}
