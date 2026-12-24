//! The small shapes that stand for things without a model: a bulb for a light, a horn for a sound.
//! Each fits into a box from -1 to 1 and looks alike from every side.

use bck_project::Kind;
use glam::{Mat3, Vec3};

type Triangles = Vec<[Vec3; 2]>;

/// Turns an outline around Z. It goes from the lowest point to the highest, as (radius, height).
fn turned(outline: &[(f32, f32)], sides: usize) -> Triangles {
    let around = |i: usize| {
        let a = i as f32 / sides as f32 * std::f32::consts::TAU;
        Vec3::new(a.cos(), a.sin(), 0.0)
    };
    let mut out = Vec::new();
    for (low, high) in outline.iter().zip(&outline[1..]) {
        for i in 0..sides {
            let (a, b) = (around(i), around(i + 1));
            // few sides are meant to be seen, many to look round
            let flat = (a + b).normalize();
            let normal = |at: Vec3| {
                let at = if sides < 8 { flat } else { at };
                (at * (high.1 - low.1) + Vec3::Z * (low.0 - high.0)).normalize_or(Vec3::Z)
            };
            let point = |at: Vec3, p: &(f32, f32)| [at * p.0 + Vec3::Z * p.1, normal(at)];
            let [p, q, r, s] = [point(a, low), point(b, low), point(b, high), point(a, high)];
            out.extend([p, q, r, p, r, s]);
        }
    }
    out
}

fn rotated(shape: Triangles, by: Mat3) -> Triangles {
    shape.into_iter().map(|v| v.map(|p| by * p)).collect()
}

/// The part of a ball between two heights, from below.
fn ball(radius: f32, middle: f32, from: f32, to: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..=10).map(move |i| {
        let a = (from + (to - from) * i as f32 / 10.0) * std::f32::consts::PI - std::f32::consts::FRAC_PI_2;
        (radius * a.cos(), middle + radius * a.sin())
    })
}

pub fn shape(kind: Kind) -> Triangles {
    match kind {
        Kind::Light => {
            let base = [(0.0, -1.0), (0.24, -1.0), (0.34, -0.86), (0.34, -0.46), (0.4, -0.36)];
            turned(&base.into_iter().chain(ball(0.68, 0.3, 0.2, 1.0)).collect::<Vec<_>>(), 20)
        }
        Kind::Sound => turned(
            &[(0.0, -0.9), (0.42, -0.9), (0.42, -0.3), (0.3, -0.3), (0.4, 0.1), (0.95, 0.85), (0.86, 0.85), (0.3, 0.12), (0.0, 0.1)],
            20,
        ),
        Kind::Effect => {
            let ray = || turned(&[(0.0, -1.0), (0.24, 0.0), (0.0, 1.0)], 4);
            let mut out = ray();
            out.extend(rotated(ray(), Mat3::from_rotation_x(std::f32::consts::FRAC_PI_2)));
            out.extend(rotated(ray(), Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2)));
            out
        }
        Kind::Logic => {
            let nut = turned(&[(0.52, -0.25), (0.98, -0.25), (0.98, 0.25), (0.52, 0.25), (0.52, -0.25)], 6);
            rotated(nut, Mat3::from_rotation_z(0.7) * Mat3::from_rotation_y(1.05))
        }
        Kind::Spawn => {
            turned(&[(0.0, -1.0), (0.5, 0.05)].into_iter().chain(ball(0.56, 0.42, 0.3, 1.0)).collect::<Vec<_>>(), 20)
        }
        Kind::Npc => turned(
            &[(0.0, -1.0), (0.6, -1.0), (0.6, -0.8), (0.34, -0.5), (0.22, 0.2), (0.4, 0.26), (0.16, 0.34)]
                .into_iter()
                .chain(ball(0.36, 0.62, 0.15, 1.0))
                .collect::<Vec<_>>(),
            20,
        ),
        Kind::Node => turned(&[(0.0, -0.6), (0.6, 0.0), (0.0, 0.6)], 4),
        _ => cube(),
    }
}

fn cube() -> Triangles {
    // a little smaller than its box, as the others are
    let half = 0.8;
    let mut out = Vec::with_capacity(36);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
        let a = Vec3::new(axis.y, axis.z, axis.x);
        let b = axis.cross(a);
        for (u, v) in [(-1., -1.), (1., -1.), (1., 1.), (-1., -1.), (1., 1.), (-1., 1.)] {
            out.push([(axis + a * u + b * v) * half, axis]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mark_fits_its_box_and_faces_out() {
        for kind in Kind::ALL {
            let shape = shape(kind);
            assert!(!shape.is_empty() && shape.len() % 3 == 0);
            for t in shape.chunks(3) {
                let face = (t[1][0] - t[0][0]).cross(t[2][0] - t[0][0]);
                assert!(t.iter().all(|v| v[0].abs().max_element() < 1.05 && v[1].is_normalized()), "{kind:?}");
                assert!(face.length() < 1e-5 || face.dot(t[0][1]) > -1e-4, "{kind:?} {t:?}");
            }
        }
    }
}
