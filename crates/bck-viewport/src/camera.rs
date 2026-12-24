//! The editor camera. Units are the game's (1 unit is about an inch), Z is up.

use glam::{Mat4, Vec2, Vec3};

/// Movement keys that are held down.
#[derive(Debug, Default, Clone, Copy)]
pub struct FlyKeys {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub fast: bool,
}

impl FlyKeys {
    pub fn any_movement(&self) -> bool {
        self.forward || self.backward || self.left || self.right || self.up || self.down
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// A camera that looks at `target` from `distance` away.
#[derive(Debug, Clone)]
pub struct ViewportCamera {
    pub target: Vec3,
    /// Around the up axis; 0 looks along +X.
    pub yaw: f32,
    /// Positive looks down.
    pub pitch: f32,
    pub distance: f32,
    pub fov_y_deg: f32,
    /// Units per second.
    pub fly_speed: f32,
    /// Without perspective, as in map drawings.
    pub flat: bool,
}

impl Default for ViewportCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.0, 24.0),
            yaw: 0.9,
            pitch: 0.42,
            distance: 280.0,
            fov_y_deg: 55.0,
            fly_speed: 420.0,
            flat: false,
        }
    }
}

const PITCH_LIMIT: f32 = 1.5607; // a little less than straight up or down

impl ViewportCamera {
    /// A camera on the way from this one to another; `t` goes from 0 to 1.
    pub fn toward(&self, to: &Self, t: f32) -> Self {
        let t = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3); // quick at first, then it settles
        let turn = (to.yaw - self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        Self {
            target: self.target.lerp(to.target, t),
            yaw: to.yaw - turn * (1.0 - t), // the short way around
            pitch: self.pitch + (to.pitch - self.pitch) * t,
            distance: self.distance + (to.distance - self.distance) * t,
            ..to.clone()
        }
    }

    pub fn forward(&self) -> Vec3 {
        let flat = self.pitch.cos();
        Vec3::new(flat * self.yaw.cos(), flat * self.yaw.sin(), -self.pitch.sin())
    }

    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), -self.yaw.cos(), 0.0)
    }

    pub fn up(&self) -> Vec3 {
        self.right().cross(self.forward())
    }

    pub fn eye(&self) -> Vec3 {
        self.target - self.forward() * self.distance
    }

    /// Turns around the target.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.0065;
        self.pitch = (self.pitch + dy * 0.0065).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Turns the head, the camera stays where it is.
    pub fn free_look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.orbit(dx * 0.85, dy * 0.85);
        self.target = eye + self.forward() * self.distance;
    }

    /// Moves sideways and up, so that a point at the target follows the mouse.
    pub fn pan(&mut self, dx: f32, dy: f32, view_height: f32) {
        let scale = self.units_per_pixel(self.distance.max(160.0), view_height);
        self.target += (self.up() * dy - self.right() * dx) * scale;
    }

    /// The size of a pixel at a distance from the camera.
    pub fn units_per_pixel(&self, distance: f32, view_height: f32) -> f32 {
        2.0 * distance * (self.fov_y_deg.to_radians() * 0.5).tan() / view_height.max(1.0)
    }

    /// Mouse wheel. Close to the target it pushes the target ahead, so there is no invisible stop.
    pub fn zoom(&mut self, delta: f32) {
        let ticks = (delta / 48.0).clamp(-3.0, 3.0);
        if ticks > 0.0 && self.distance <= 96.0 && !self.flat {
            self.target += self.forward() * ticks * 32.0;
            return;
        }
        self.distance = (self.distance * (1.0 - ticks * 0.11).clamp(0.7, 1.4)).clamp(16.0, 40000.0);
    }

    /// Moves with the held keys. Returns whether anything moved.
    pub fn step_fly(&mut self, dt: f32, keys: &FlyKeys) -> bool {
        let axis = |plus: bool, minus: bool| plus as i8 as f32 - minus as i8 as f32;
        let dir = self.forward() * axis(keys.forward, keys.backward)
            + self.right() * axis(keys.right, keys.left)
            + Vec3::Z * axis(keys.up, keys.down);
        let speed = self.fly_speed * if keys.fast { 3.5 } else { 1.0 };
        self.target += dir.normalize_or_zero() * speed * dt.clamp(0.0, 0.1);
        dir != Vec3::ZERO
    }

    /// For a thing shown alone: from the front, which is +x for the game's characters.
    pub fn from_front() -> Self {
        Self { yaw: std::f32::consts::PI + 0.5, ..Self::default() }
    }

    /// Looks at something from the current side.
    pub fn focus_on(&mut self, target: Vec3, distance: f32) {
        self.target = target;
        self.distance = distance.clamp(24.0, 20000.0);
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.1);
        let view = Mat4::look_to_rh(self.eye(), self.forward(), self.up());
        // Reversed depth (1 near, 0 far): keeps distant walls from flickering through each other.
        let proj = if self.flat {
            let h = self.distance * (self.fov_y_deg.to_radians() * 0.5).tan();
            Mat4::orthographic_rh(-h * aspect, h * aspect, -h, h, 30000.0, -30000.0)
        } else {
            Mat4::perspective_infinite_reverse_rh(self.fov_y_deg.to_radians(), aspect, 3.0)
        };
        proj * view
    }

    /// The ray under a point of the view (`-1..1`, y up): where it starts and its direction.
    pub fn screen_ray(&self, ndc: Vec2, aspect: f32) -> (Vec3, Vec3) {
        let half = (self.fov_y_deg.to_radians() * 0.5).tan();
        let side = self.right() * (ndc.x * half * aspect) + self.up() * (ndc.y * half);
        if self.flat {
            return (self.eye() + side * self.distance - self.forward() * 20000.0, self.forward());
        }
        (self.eye(), (self.forward() + side).normalize())
    }

    /// Where a point of the world is in the view (`-1..1`), or `None` if it is behind the camera.
    pub fn project(&self, point: Vec3, aspect: f32) -> Option<Vec2> {
        let p = self.view_proj(aspect) * point.extend(1.0);
        (p.w > 0.0).then(|| Vec2::new(p.x, p.y) / p.w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_and_projection_agree() {
        for flat in [false, true] {
            let cam = ViewportCamera { flat, ..ViewportCamera::default() };
            assert!((cam.up().z > 0.0) && cam.right().dot(cam.forward()).abs() < 1e-5);
            for ndc in [Vec2::ZERO, Vec2::new(0.7, -0.4), Vec2::new(-0.9, 0.9)] {
                let (from, dir) = cam.screen_ray(ndc, 1.6);
                let distance = if flat { 20100.0 } else { 300.0 };
                let back = cam.project(from + dir * distance, 1.6).unwrap();
                assert!(back.distance(ndc) < 1e-2, "{flat} {ndc} {back}");
            }
        }
    }

    #[test]
    fn a_glide_ends_where_it_should_and_turns_the_short_way() {
        let from = ViewportCamera { yaw: 0.1, ..ViewportCamera::default() };
        let to = ViewportCamera { yaw: std::f32::consts::TAU - 0.1, target: Vec3::X * 50.0, distance: 90.0, ..from.clone() };
        let (start, end) = (from.toward(&to, 0.0), from.toward(&to, 1.0));
        assert!((start.eye() - from.eye()).length() < 0.01 && (end.eye() - to.eye()).length() < 0.01);
        assert!((0..=20).all(|i| from.toward(&to, i as f32 / 20.0).forward().x > 0.88), "never turns around");
    }
}
