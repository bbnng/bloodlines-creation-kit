//! What is under the mouse: exact ray tests against the triangles on screen.

use glam::{Mat4, Vec3};

use crate::assets::Mesh;
use crate::scene::{Kind, MARKER_HALF, ProjectScene, SceneEntity, SceneEntityId, Visibility};

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    /// `None` for the world and the map's fixed props.
    pub entity: Option<SceneEntityId>,
    /// Index into `Assets::statics` for fixed things.
    pub fixed: Option<usize>,
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
    /// You can see (and click) through it: a trigger volume.
    pub see_through: bool,
}

fn ray_box(origin: Vec3, inverse: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let (a, b) = ((min - origin) * inverse, (max - origin) * inverse);
    let near = a.min(b).max_element().max(0.0);
    let far = a.max(b).min_element();
    (near <= far).then_some(near)
}

/// Distance and normal of the nearest triangle, in the mesh's own space.
fn ray_mesh(mesh: &Mesh, origin: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
    ray_box(origin, dir.recip(), mesh.min - 0.1, mesh.max + 0.1)?;
    let mut best: Option<(f32, Vec3)> = None;
    for tri in mesh.vertices.chunks_exact(3) {
        let (e1, e2) = (tri[1].pos - tri[0].pos, tri[2].pos - tri[0].pos);
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-9 {
            continue;
        }
        let s = origin - tri[0].pos;
        let u = s.dot(p) / det;
        let q = s.cross(e1);
        let v = dir.dot(q) / det;
        let t = e2.dot(q) / det;
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.01 && best.is_none_or(|b| t < b.0) {
            best = Some((t, e1.cross(e2).normalize_or_zero()));
        }
    }
    best
}

fn ray_placed(mesh: &Mesh, transform: &Mat4, origin: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
    // placements only move and turn, so distances stay the same
    let back = transform.inverse();
    let (t, normal) = ray_mesh(mesh, back.transform_point3(origin), back.transform_vector3(dir))?;
    let normal = transform.transform_vector3(normal);
    Some((t, if normal.dot(dir) > 0.0 { -normal } else { normal }))
}

impl ProjectScene {
    /// Everything a ray (with a unit direction) passes through, nearest first.
    pub fn ray_hits(&self, origin: Vec3, dir: Vec3, show: &Visibility, ignore: &[SceneEntityId]) -> Vec<Hit> {
        let mut hits = Vec::new();
        let mut add = |entity, fixed, found: Option<(f32, Vec3)>, see_through| {
            if let Some((distance, normal)) = found {
                let point = origin + dir * distance;
                hits.push(Hit { entity, fixed, distance, point, normal, see_through });
            }
        };
        for (i, s) in self.assets.statics.iter().enumerate() {
            let mesh = &self.assets.meshes[s.mesh];
            if if mesh.lightmapped { show.world } else { show.fixed_props } {
                add(None, Some(i), ray_placed(mesh, &s.transform, origin, dir), false);
            }
        }
        for (id, ent) in self.active_entities() {
            let selected = self.is_selected(id);
            if ignore.contains(&id) || !self.is_shown(ent, show, selected) {
                continue;
            }
            let found = match ent.mesh {
                Some(m) => ray_placed(&self.assets.meshes[m], &ent.transform(), origin, dir),
                None => {
                    let half = Vec3::splat(MARKER_HALF + 1.0);
                    ray_box(origin, dir.recip(), ent.position - half, ent.position + half).map(|t| (t, -dir))
                }
            };
            add(Some(id), None, found, ent.mesh.is_some_and(|m| self.assets.meshes[m].is_volume()));
        }
        // a decal lies on its wall: let it win over the wall behind it
        let key = |h: &Hit| {
            let decal = h.entity.is_some_and(|id| self.entities[id].kind() == Kind::Decal);
            h.distance - if decal { 1.0 } else { 0.0 }
        };
        hits.sort_by(|a, b| key(a).total_cmp(&key(b)));
        hits
    }

    /// The entities a click could mean, nearest first: everything up to the first solid surface.
    pub fn pick(&self, origin: Vec3, dir: Vec3, show: &Visibility, through_walls: bool) -> Vec<SceneEntityId> {
        let mut out = Vec::new();
        for hit in self.ray_hits(origin, dir, show, &[]) {
            out.extend(hit.entity);
            if !hit.see_through && !through_walls {
                break;
            }
        }
        // what you can see through comes last: a click means the thing inside the trigger
        out.sort_by_key(|id| self.entities[*id].mesh.is_some_and(|m| self.assets.meshes[m].is_volume()));
        out
    }

    /// Where a new object lands when it is put down along a ray.
    pub fn surface(&self, origin: Vec3, dir: Vec3, show: &Visibility, ignore: &[SceneEntityId]) -> Option<Hit> {
        self.ray_hits(origin, dir, show, ignore)
            .into_iter()
            .find(|h| !h.see_through && (h.entity.is_none() || h.entity.is_some_and(|id| self.entities[id].mesh.is_some())))
    }

    /// A direction to look at `point` from, about `distance` away, with nothing in between:
    /// `(yaw, pitch, distance)`, as close to the given angles as possible.
    pub fn clear_view(&self, point: Vec3, distance: f32, yaw: f32, pitch: f32, ignore: &[SceneEntityId]) -> (f32, f32, f32) {
        let show = Visibility { markers: false, ..Visibility::default() };
        // the story often swaps characters that stand in one spot: they do not block each other
        let around = |e: &SceneEntity| {
            let (lo, hi) = self.bounds(e);
            e.kind() != Kind::Brush && point.cmpge(lo).all() && point.cmple(hi).all()
        };
        let mut ignore = ignore.to_vec();
        ignore.extend(self.active_entities().filter(|(_, e)| around(e)).map(|(id, _)| id));
        let mut best = (yaw, pitch, 0.0);
        for pitch in [pitch, 0.35, 0.05, 0.6, 0.9, 1.2] {
            for step in 0..12_i32 {
                let turn = (step + 1) / 2 * if step % 2 == 0 { -1 } else { 1 };
                let yaw = yaw + turn as f32 * std::f32::consts::TAU / 12.0;
                let away = -Vec3::new(pitch.cos() * yaw.cos(), pitch.cos() * yaw.sin(), -pitch.sin());
                let free = self.surface(point, away, &show, &ignore).map_or(f32::MAX, |h| h.distance * 0.92);
                if free >= distance {
                    return (yaw, pitch, distance);
                }
                if free > best.2 {
                    best = (yaw, pitch, free);
                }
            }
        }
        (best.0, best.1, best.2.max(20.0))
    }

    pub(crate) fn floor_below(&self, from: Vec3, ignore: &[SceneEntityId]) -> Option<f32> {
        let show = Visibility { markers: false, ..Visibility::default() };
        self.surface(from, Vec3::NEG_Z, &show, ignore).map(|h| h.point.z)
    }
}
