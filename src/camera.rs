use std::f32::consts::{FRAC_PI_2, PI};

use glam::{DVec3, Mat4, Vec3};

/// Data the shaders need for one frame; vectors are in model space.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub mvp: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub light: [f32; 4],
    pub up: [f32; 4],
}

/// Turntable camera orbiting a target in a Z-up world.
pub struct Camera {
    pub target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// Radius of the scene's bounding sphere around the origin.
    pub radius: f32,
    /// Rotate the model so that its +Y axis points up.
    pub y_up: bool,
    /// Transform of the mesh into (centred) file coordinates: the user's edit.
    pub edit: Mat4,
    fov_y: f32,
}

#[derive(Clone, Copy)]
pub enum View {
    Iso,
    Front,
    Right,
    Top,
}

const MAX_PITCH: f32 = FRAC_PI_2 - 0.001;

impl Camera {
    pub fn new() -> Self {
        let mut camera = Self {
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            distance: 3.0,
            radius: 1.0,
            y_up: false,
            edit: Mat4::IDENTITY,
            fov_y: 35f32.to_radians(),
        };
        camera.set_view(View::Iso, 1.0);
        camera
    }

    pub fn set_view(&mut self, view: View, aspect: f32) {
        (self.yaw, self.pitch) = match view {
            View::Iso => (-60f32.to_radians(), 25f32.to_radians()),
            View::Front => (-FRAC_PI_2, 0.0),
            View::Right => (0.0, 0.0),
            View::Top => (-FRAC_PI_2, MAX_PITCH),
        };
        self.fit(aspect);
    }

    /// Frames the whole bounding sphere.
    pub fn fit(&mut self, aspect: f32) {
        let half_fov_x = ((self.fov_y * 0.5).tan() * aspect).atan();
        let half_fov = (self.fov_y * 0.5).min(half_fov_x);
        self.target = Vec3::ZERO;
        self.distance = self.radius / half_fov.sin() * 1.05;
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw - dx * 0.008).rem_euclid(2.0 * PI);
        self.pitch = (self.pitch + dy * 0.008).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Moves the target so the point under the cursor follows the mouse.
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_height: f32) {
        let (right, up) = self.screen_axes();
        let scale = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_height.max(1.0);
        self.target += (-dx * right + dy * up) * scale;
    }

    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.85f32.powf(steps)).clamp(self.radius * 1e-4, self.radius * 1e3);
    }

    fn direction(&self) -> Vec3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cp * cy, cp * sy, sp)
    }

    fn screen_axes(&self) -> (Vec3, Vec3) {
        let forward = -self.direction();
        let right = forward.cross(Vec3::Z).normalize();
        (right, right.cross(forward))
    }

    fn model_matrix(&self) -> Mat4 {
        if self.y_up {
            Mat4::from_rotation_x(FRAC_PI_2) * self.edit
        } else {
            self.edit
        }
    }

    /// Ray through a window position, in mesh coordinates. `x` and `y` range from -1 to 1,
    /// with +y pointing up.
    pub fn ray(&self, x: f32, y: f32, aspect: f32) -> (DVec3, DVec3) {
        let (right, up) = self.screen_axes();
        let tan = (self.fov_y * 0.5).tan();
        let direction = -self.direction() + right * (x * tan * aspect) + up * (y * tan);
        let eye = self.target + self.direction() * self.distance;
        let inverse = self.model_matrix().as_dmat4().inverse();
        (
            inverse.transform_point3(eye.as_dvec3()),
            inverse.transform_vector3(direction.as_dvec3()).normalize(),
        )
    }

    pub fn uniforms(&self, aspect: f32) -> Uniforms {
        let eye = self.target + self.direction() * self.distance;
        let eye_dist = eye.length();
        let near = (eye_dist - self.radius * 1.2).max(self.radius * 1e-3).max(self.distance * 1e-3);
        let far = eye_dist + self.radius * 1.2;
        let proj = Mat4::perspective_rh(self.fov_y, aspect, near, far.max(near * 2.0));
        let view = Mat4::look_at_rh(eye, self.target, Vec3::Z);
        let model = self.model_matrix();
        let inverse = model.inverse();

        // Key light above and to the left of the camera, so it moves with the view.
        let (right, up) = self.screen_axes();
        let light = (self.direction() - 0.5 * right + 0.7 * up).normalize();

        Uniforms {
            mvp: (proj * view * model).to_cols_array_2d(),
            eye: inverse.transform_point3(eye).extend(1.0).into(),
            light: inverse.transform_vector3(light).normalize().extend(0.0).into(),
            up: inverse.transform_vector3(Vec3::Z).normalize().extend(0.0).into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DVec4};

    #[test]
    fn ray_passes_through_projected_point() {
        let mut camera = Camera::new();
        camera.radius = 40.0;
        camera.y_up = true;
        camera.edit = Mat4::from_scale_rotation_translation(
            Vec3::splat(2.0),
            glam::Quat::from_rotation_z(0.7),
            Vec3::new(1.0, -2.0, 3.0),
        );
        camera.fit(1.6);
        camera.orbit(50.0, -30.0);
        camera.pan(12.0, 20.0, 800.0);

        let point = DVec3::new(5.0, -3.0, 8.0);
        let mvp = DMat4::from_cols_array(&Mat4::from_cols_array_2d(&camera.uniforms(1.6).mvp).to_cols_array().map(f64::from));
        let clip: DVec4 = mvp * point.extend(1.0);
        let (origin, direction) = camera.ray((clip.x / clip.w) as f32, (clip.y / clip.w) as f32, 1.6);
        let off_axis = (point - origin).cross(direction).length();
        assert!(off_axis < 1e-3 && (point - origin).dot(direction) > 0.0, "{off_axis}");
    }
}
