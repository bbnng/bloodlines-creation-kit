//! The handles on the active entity: arrows to move it, rings to turn it.

use glam::{Quat, Vec3};

use crate::ViewportCamera;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoMode {
    Move,
    Rotate,
}

impl GizmoAxis {
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    pub fn dir(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }

    /// Blender's axis colors.
    pub fn color(self) -> [f32; 3] {
        match self {
            Self::X => [0.92, 0.10, 0.16],
            Self::Y => [0.28, 0.70, 0.06],
            Self::Z => [0.08, 0.32, 0.92],
        }
    }

    /// Turns the Z axis onto this one.
    pub(crate) fn from_z(self) -> Quat {
        Quat::from_rotation_arc(Vec3::Z, self.dir())
    }
}

/// Length of the arrows, so that they always look the same size.
pub fn gizmo_scale(cam: &ViewportCamera, origin: Vec3) -> f32 {
    let distance = if cam.flat { cam.distance } else { cam.eye().distance(origin) };
    (distance * 0.15).max(4.0)
}

/// The handle under a ray.
pub fn pick_gizmo(cam: &ViewportCamera, mode: GizmoMode, ray: (Vec3, Vec3), origin: Vec3) -> Option<GizmoAxis> {
    let size = gizmo_scale(cam, origin);
    let mut best: Option<(f32, GizmoAxis)> = None;
    for axis in GizmoAxis::ALL {
        let away = match mode {
            GizmoMode::Move => {
                let along = axis_offset(ray, origin, axis).filter(|s| *s > size * 0.12 && *s < size * 1.15);
                along.map(|s| {
                    let point = origin + axis.dir() * s;
                    (point - ray.0).cross(ray.1).length()
                })
            }
            GizmoMode::Rotate => plane_point(ray, origin, axis).map(|p| (p.length() - size).abs()),
        };
        if let Some(away) = away.filter(|a| *a < size * 0.09)
            && best.is_none_or(|b| away < b.0)
        {
            best = Some((away, axis));
        }
    }
    best.map(|b| b.1)
}

/// How far along an axis through `origin` the ray passes closest.
pub fn axis_offset(ray: (Vec3, Vec3), origin: Vec3, axis: GizmoAxis) -> Option<f32> {
    let (from, dir) = ray;
    let axis = axis.dir();
    let across = axis.dot(dir);
    let denominator = 1.0 - across * across;
    if denominator < 1e-4 {
        return None; // looking straight along the axis
    }
    let w = from - origin;
    Some((axis.dot(w) - across * dir.dot(w)) / denominator)
}

/// Where the ray meets the plane of an axis' ring, relative to `origin`.
fn plane_point(ray: (Vec3, Vec3), origin: Vec3, axis: GizmoAxis) -> Option<Vec3> {
    let facing = ray.1.dot(axis.dir());
    if facing.abs() < 0.03 {
        return None;
    }
    let t = (origin - ray.0).dot(axis.dir()) / facing;
    (t > 0.0).then(|| ray.0 + ray.1 * t - origin)
}

/// The angle of the ray's point on an axis' ring, in radians.
pub fn ring_angle(ray: (Vec3, Vec3), origin: Vec3, axis: GizmoAxis) -> Option<f32> {
    let p = plane_point(ray, origin, axis)?;
    let turn = axis.from_z();
    Some(p.dot(turn * Vec3::Y).atan2(p.dot(turn * Vec3::X)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_found_and_measured() {
        let cam = ViewportCamera::default();
        let origin = cam.target;
        let size = gizmo_scale(&cam, origin);
        let to = |p: Vec3| (cam.eye(), (p - cam.eye()).normalize());
        for axis in GizmoAxis::ALL {
            let ray = to(origin + axis.dir() * size * 0.8);
            assert_eq!(pick_gizmo(&cam, GizmoMode::Move, ray, origin), Some(axis));
            assert!((axis_offset(ray, origin, axis).unwrap() - size * 0.8).abs() < 0.01);
            // a quarter turn on the ring reads as a quarter turn
            let at = |angle: f32| axis.from_z() * Quat::from_rotation_z(angle) * Vec3::X * size;
            let angle = |a: f32| ring_angle(to(origin + at(a)), origin, axis).unwrap();
            let turned = (angle(1.0) - angle(0.2)).rem_euclid(std::f32::consts::TAU);
            assert!((turned - 0.8).abs() < 1e-3, "{axis:?} {turned}");
        }
        assert_eq!(pick_gizmo(&cam, GizmoMode::Move, to(origin + Vec3::splat(size)), origin), None);
    }
}
