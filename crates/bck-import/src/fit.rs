//! Laying one shape over another: by points known to be the same, or by the outline alone.

use glam::{Affine3A, Mat3, Mat3A, Mat4, Quat, Vec3, Vec4};

/// A turn, a size and a shift that lay `from` over `to`, point by point, and how far off the points
/// are after it (the middle one). A few pairs may be wrong.
pub fn lay_over(from: &[Vec3], to: &[Vec3]) -> Option<(Affine3A, f32)> {
    let mut keep: Vec<usize> = (0..from.len().min(to.len())).collect();
    let mut best = None;
    for _ in 0..6 {
        if keep.len() < 6 {
            return best;
        }
        let place = exact(&keep.iter().map(|i| (from[*i], to[*i])).collect::<Vec<_>>())?;
        let off: Vec<f32> = (0..from.len().min(to.len())).map(|i| place.transform_point3(from[i]).distance(to[i])).collect();
        let mut sorted = off.clone();
        sorted.sort_by(f32::total_cmp);
        let middle = sorted[sorted.len() / 2];
        best = Some((place, middle));
        keep = (0..off.len()).filter(|i| off[*i] <= (middle * 3.0).max(0.001)).collect();
    }
    best
}

/// The turn alone that lays points over others.
pub fn turned_onto(from: &[Vec3], to: &[Vec3]) -> Option<Mat3> {
    let place = exact(&from.iter().copied().zip(to.iter().copied()).collect::<Vec<_>>())?;
    Some(Mat3::from(place.matrix3 * (1.0 / place.matrix3.x_axis.length().max(1e-6))))
}

/// Horn's way: the turn is the strongest direction of a 4x4 table made from the pairs.
fn exact(pairs: &[(Vec3, Vec3)]) -> Option<Affine3A> {
    let n = pairs.len() as f32;
    let (a, b) = pairs.iter().fold((Vec3::ZERO, Vec3::ZERO), |(a, b), p| (a + p.0, b + p.1));
    let (a, b) = (a / n, b / n);
    let (mut s, mut spread_a, mut spread_b) = ([[0f32; 3]; 3], 0f32, 0f32);
    for (p, q) in pairs {
        let (p, q) = (*p - a, *q - b);
        spread_a += p.length_squared();
        spread_b += q.length_squared();
        for (i, row) in s.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += p[i] * q[j];
            }
        }
    }
    if spread_a < 1e-9 || spread_b < 1e-9 {
        return None;
    }
    let m = Mat4::from_cols(
        Vec4::new(s[0][0] + s[1][1] + s[2][2], s[1][2] - s[2][1], s[2][0] - s[0][2], s[0][1] - s[1][0]),
        Vec4::new(s[1][2] - s[2][1], s[0][0] - s[1][1] - s[2][2], s[0][1] + s[1][0], s[2][0] + s[0][2]),
        Vec4::new(s[2][0] - s[0][2], s[0][1] + s[1][0], s[1][1] - s[0][0] - s[2][2], s[1][2] + s[2][1]),
        Vec4::new(s[0][1] - s[1][0], s[2][0] + s[0][2], s[1][2] + s[2][1], s[2][2] - s[0][0] - s[1][1]),
    );
    // made positive, so that repeating it finds the greatest and not the most negative
    let lift = (spread_a * spread_b).sqrt() * 1.5;
    let mut m = (m + Mat4::from_diagonal(Vec4::splat(lift))) * (1.0 / lift);
    for _ in 0..24 {
        m = m * m;
        let size = m.to_cols_array().iter().fold(0f32, |a, v| a.max(v.abs()));
        m = m * (1.0 / size);
    }
    let q = [m.x_axis, m.y_axis, m.z_axis, m.w_axis].into_iter().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?.normalize();
    let turn = Quat::from_xyzw(q.y, q.z, q.w, q.x);
    let size = (spread_b / spread_a).sqrt();
    let place = Affine3A::from_scale_rotation_translation(Vec3::splat(size), turn, b - turn * (a * size));
    place.is_finite().then_some(place)
}

/// The 24 ways a box can stand on its sides.
pub fn turns() -> Vec<Mat3> {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];
    let pairs = axes.iter().flat_map(|x| axes.iter().map(move |y| (*x, *y)));
    pairs.filter(|(x, y)| x.dot(*y) == 0.0).map(|(x, y)| Mat3::from_cols(x, y, x.cross(y))).collect()
}

/// Points spread evenly over the surface, always the same ones.
pub fn sample(triangles: impl Iterator<Item = [Vec3; 3]> + Clone, count: usize) -> Vec<Vec3> {
    let area = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length();
    let step = triangles.clone().map(|t| area(&t)).sum::<f32>() / count as f32;
    let (mut out, mut sum, mut next, mut seed) = (Vec::with_capacity(count), 0f32, step * 0.5, 12345u32);
    let mut random = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for t in triangles {
        sum += area(&t);
        while next < sum && out.len() < count {
            let (u, v) = (random(), random());
            let (u, v) = if u + v > 1.0 { (1.0 - u, 1.0 - v) } else { (u, v) };
            out.push(t[0] + (t[1] - t[0]) * u + (t[2] - t[0]) * v);
            next += step;
        }
    }
    out
}

pub fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)))
}

/// How far two shapes are from each other: the mean way from a point to the other shape.
pub fn apart(a: &[Vec3], b: &[Vec3]) -> f32 {
    let one = |a: &[Vec3], b: &[Vec3]| {
        let nearest = a.iter().map(|p| b.iter().map(|q| p.distance_squared(*q)).fold(f32::INFINITY, f32::min).sqrt());
        nearest.sum::<f32>() / a.len().max(1) as f32
    };
    one(a, b) + one(b, a)
}

/// Lays a shape over another one that may be a different thing: as long as it, turned whichever
/// way looks most alike.
pub fn outline(from: &[Vec3], to: &[Vec3]) -> Option<Affine3A> {
    outlines(from, to).into_iter().next()
}

/// Lays a shape over the same shape that may stand at a slant: each point goes to the nearest one,
/// again and again. `also` is a guess to start from.
pub fn slanted(from: &[Vec3], to: &[Vec3], also: Option<Affine3A>) -> Option<Affine3A> {
    let there = |place: &Affine3A| -> Vec<Vec3> { from.iter().map(|p| place.transform_point3(*p)).collect() };
    let mut best: Option<(f32, Affine3A)> = None;
    for mut place in also.into_iter().chain(outlines(from, to).into_iter().take(8)) {
        for _ in 0..25 {
            let off = apart(&there(&place), to);
            if best.is_none_or(|b| off < b.0) {
                best = Some((off, place));
            }
            let near: Vec<Vec3> = there(&place).iter().filter_map(|p| to.iter().min_by(|a, b| a.distance_squared(*p).total_cmp(&b.distance_squared(*p))).copied()).collect();
            let Some((next, _)) = lay_over(from, &near) else { break };
            place = next;
        }
    }
    best.map(|b| b.1)
}

/// All ways to lay a box over a box, the best first.
fn outlines(from: &[Vec3], to: &[Vec3]) -> Vec<Affine3A> {
    let (lo, hi) = bounds(to.iter().copied());
    let (from_lo, from_hi) = bounds(from.iter().copied());
    let size = (hi - lo).max_element() / (from_hi - from_lo).max_element();
    if !(size.is_finite() && size > 0.0) {
        return Vec::new();
    }
    let ways = turns().into_iter().map(|turn| {
        let (a, b) = bounds(from.iter().map(|p| turn * *p * size));
        let place = Affine3A { matrix3: Mat3A::from(turn * size), translation: ((lo + hi) * 0.5 - (a + b) * 0.5).into() };
        let there: Vec<Vec3> = from.iter().map(|p| place.transform_point3(*p)).collect();
        (apart(&there, to), place)
    });
    let mut ways: Vec<_> = ways.collect();
    ways.sort_by(|a, b| a.0.total_cmp(&b.0));
    ways.into_iter().map(|w| w.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corners() -> Vec<[Vec3; 3]> {
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        vec![[p(0., 0., 0.), p(1., 0., 0.), p(0., 0., 10.)], [p(0., 0., 10.), p(3., 0., 10.), p(0., 1., 8.)], [p(0., 0., 10.), p(3., 0., 10.), p(3., 0., 8.)]]
    }

    #[test]
    fn known_points_are_laid_over_each_other() {
        let from = sample(corners().into_iter(), 60);
        assert_eq!(from.len(), 60);
        for turn in [Quat::IDENTITY, Quat::from_rotation_z(3.1), Quat::from_euler(glam::EulerRot::XYZ, 1.0, 2.0, -2.5)] {
            let place = Affine3A::from_scale_rotation_translation(Vec3::splat(1.4), turn, Vec3::new(5.0, -60.0, 2.0));
            let mut to: Vec<Vec3> = from.iter().map(|p| place.transform_point3(*p)).collect();
            to[7] += Vec3::splat(4.0); // a wrong pair
            let (found, off) = lay_over(&from, &to).unwrap();
            assert!(off < 0.001 && found.abs_diff_eq(place, 0.003), "{off} {found:?} {place:?}");
        }
    }

    #[test]
    fn shapes_are_laid_over_each_other() {
        assert_eq!(turns().len(), 24);
        assert!(turns().iter().all(|t| (t.determinant() - 1.0).abs() < 1e-6));
        let from = sample(corners().into_iter(), 200);
        let place = Affine3A::from_scale_rotation_translation(Vec3::splat(2.0), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(1.0, 2.0, 3.0));
        let to: Vec<Vec3> = from.iter().map(|p| place.transform_point3(*p)).collect();
        assert!(outline(&from, &to).unwrap().abs_diff_eq(place, 0.02));
    }
}
