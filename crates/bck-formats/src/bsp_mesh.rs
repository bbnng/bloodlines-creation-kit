//! Turns the faces of a `.bsp` into triangles: the world, each brush model (doors, triggers...),
//! sculpted terrain and decals. Everything stays in the game's own units and axes (Z is up).

use std::collections::BTreeMap;

use glam::{Vec2, Vec3};

use crate::bsp::{
    BspFace, BspMap, BspMaterialBatch, BspTexData, BspTexInfo, BspWorldVertex, LightmapAtlas,
    face_color, is_tool_material, pack_lightmap_atlas,
};

/// The triangles of one brush model, grouped by material.
#[derive(Debug, Clone, Default)]
pub struct BspMesh {
    pub vertices: Vec<BspWorldVertex>,
    pub batches: Vec<BspMaterialBatch>,
}

struct LightmapPlace {
    rect: Option<[u32; 4]>,
    atlas: Vec2,
}

impl LightmapPlace {
    /// Atlas position of a luxel coordinate, kept inside the face's patch.
    fn uv(&self, u: f32, v: f32) -> Vec2 {
        match self.rect {
            Some([ax, ay, w, h]) => {
                let u = u.clamp(0.5, w as f32 - 0.5);
                let v = v.clamp(0.5, h as f32 - 0.5);
                Vec2::new(ax as f32 + u, ay as f32 + v) / self.atlas
            }
            // the neutral patch in the atlas corner
            None => Vec2::splat(2.0) / self.atlas,
        }
    }
}

impl BspMap {
    /// All brush models of the map; index 0 is the world. Tool surfaces (triggers, clips) are left
    /// out of the world and marked `tool` in the others.
    pub fn build_meshes(&self) -> (LightmapAtlas, Vec<BspMesh>) {
        let (lightmap, rects) = pack_lightmap_atlas(&self.faces, &self.lighting);
        let atlas = Vec2::new(lightmap.width as f32, lightmap.height as f32);
        // An edge belongs to one face. In a damaged map thousands of faces can claim them all.
        let mut left = self.surfedges.len().saturating_mul(2);
        let meshes = self
            .models
            .iter()
            .enumerate()
            .map(|(index, model)| {
                let mut groups: BTreeMap<String, (bool, [f32; 3], Vec<BspWorldVertex>)> = BTreeMap::new();
                let end = (model.first_face + model.face_count).min(self.faces.len());
                for at in model.first_face.min(end)..end {
                    let face = &self.faces[at];
                    let (texinfo, texdata) = self.face_texture(face);
                    let name = texdata
                        .map(|t| t.material_name.replace('\\', "/").to_ascii_lowercase())
                        .unwrap_or_default();
                    let tool = is_tool_material(&name);
                    if tool && index == 0 {
                        continue;
                    }
                    let Some(poly) = self.face_polygon(face) else { continue };
                    let Some(rest) = left.checked_sub(poly.len()) else { break };
                    left = rest;
                    let place = LightmapPlace { rect: rects[at], atlas };
                    let (_, _, out) = groups
                        .entry(name)
                        .or_insert_with(|| (tool, face_color(texdata), Vec::new()));
                    self.add_face(face, &poly, texinfo, texdata, &place, out);
                }
                let mut mesh = BspMesh::default();
                for (material_name, (tool, fallback_color, mut verts)) in groups {
                    mesh.batches.push(BspMaterialBatch {
                        material_name,
                        first_vertex: mesh.vertices.len() as u32,
                        vertex_count: verts.len() as u32,
                        fallback_color,
                        tool,
                    });
                    mesh.vertices.append(&mut verts);
                }
                mesh
            })
            .collect();
        (lightmap, meshes)
    }

    fn face_texture(&self, face: &BspFace) -> (Option<&BspTexInfo>, Option<&BspTexData>) {
        let info = usize::try_from(face.texinfo).ok().and_then(|i| self.texinfos.get(i));
        let data = info
            .and_then(|t| usize::try_from(t.texdata).ok())
            .and_then(|i| self.texdatas.get(i));
        (info, data)
    }

    /// The corners of a face, clockwise seen from the front.
    fn face_polygon(&self, face: &BspFace) -> Option<Vec<Vec3>> {
        let start = usize::try_from(face.firstedge).ok()?;
        let count = usize::try_from(face.numedges).ok().filter(|n| *n >= 3)?;
        self.surfedges
            .get(start..start + count)?
            .iter()
            .map(|&edge| {
                let [a, b] = *self.edges.get(edge.unsigned_abs() as usize)?;
                self.vertices.get(if edge >= 0 { a } else { b } as usize).copied()
            })
            .collect()
    }

    fn face_plane(&self, face: &BspFace) -> Option<(Vec3, f32)> {
        let p = self.planes.get(face.planenum as usize)?;
        Some(if face.side != 0 { (-p.normal, -p.dist) } else { (p.normal, p.dist) })
    }

    fn add_face(
        &self,
        face: &BspFace,
        poly: &[Vec3],
        texinfo: Option<&BspTexInfo>,
        texdata: Option<&BspTexData>,
        place: &LightmapPlace,
        out: &mut Vec<BspWorldVertex>,
    ) {
        let project = |axis: &[f32; 4], p: Vec3| Vec3::new(axis[0], axis[1], axis[2]).dot(p) + axis[3];
        let uv = |p: Vec3| match (texinfo, texdata) {
            (Some(i), Some(d)) => Vec2::new(
                project(&i.texture_vecs[0], p) / d.width.max(1) as f32,
                project(&i.texture_vecs[1], p) / d.height.max(1) as f32,
            ),
            _ => Vec2::ZERO,
        };
        let normal = self.face_plane(face).map_or(Vec3::Z, |p| p.0);
        let color = face_color(texdata);
        if let Some(points) = self.terrain(face, poly) {
            let n = points.size;
            let normals = points.normals(normal);
            let [w, h] = place.rect.map_or([1.0, 1.0], |r| [r[2] as f32, r[3] as f32]);
            let vertex = |x: usize, y: usize| {
                let f = |i: usize| i as f32 / (n - 1) as f32;
                BspWorldVertex {
                    pos: points.moved[y * n + x],
                    normal: normals[y * n + x],
                    uv: uv(points.flat[y * n + x]),
                    lm_uv: place.uv(f(x) * (w - 1.0) + 0.5, f(y) * (h - 1.0) + 0.5),
                    color,
                    second: points.second[y * n + x],
                }
            };
            for y in 0..n - 1 {
                for x in 0..n - 1 {
                    let quad = [vertex(x, y), vertex(x, y + 1), vertex(x + 1, y + 1), vertex(x + 1, y)];
                    let order = if (x + y) % 2 == 0 { [0, 2, 1, 0, 3, 2] } else { [0, 3, 1, 1, 3, 2] };
                    out.extend(order.map(|i| quad[i]));
                }
            }
            return;
        }
        let corners: Vec<BspWorldVertex> = poly
            .iter()
            .map(|&pos| {
                let lm_uv = texinfo.map_or(place.uv(0.0, 0.0), |i| {
                    place.uv(
                        project(&i.lightmap_vecs[0], pos) - face.lightmap_mins[0] as f32 + 0.5,
                        project(&i.lightmap_vecs[1], pos) - face.lightmap_mins[1] as f32 + 0.5,
                    )
                });
                BspWorldVertex { pos, normal, uv: uv(pos), lm_uv, color, second: 0.0 }
            })
            .collect();
        for i in 1..corners.len() - 1 {
            out.extend([corners[0], corners[i + 1], corners[i]]); // counter-clockwise
        }
    }

    fn terrain(&self, face: &BspFace, poly: &[Vec3]) -> Option<Terrain> {
        let info = self.disp_infos.get(usize::try_from(face.dispinfo).ok()?)?;
        if poly.len() != 4 {
            return None;
        }
        let size = (1usize << info.power) + 1;
        let verts = self.disp_verts.get(info.first_vert..info.first_vert + size * size)?;
        let first = (0..4)
            .min_by(|a, b| poly[*a].distance_squared(info.start).total_cmp(&poly[*b].distance_squared(info.start)))?;
        let c = |i: usize| poly[(first + i) % 4];
        let mut flat = Vec::with_capacity(size * size);
        for y in 0..size {
            let fy = y as f32 / (size - 1) as f32;
            let (left, right) = (c(0).lerp(c(1), fy), c(3).lerp(c(2), fy));
            for x in 0..size {
                flat.push(left.lerp(right, x as f32 / (size - 1) as f32));
            }
        }
        let moved = flat.iter().zip(verts).map(|(p, v)| *p + v.direction * v.distance).collect();
        let second = verts.iter().map(|v| v.second).collect();
        Some(Terrain { size, flat, moved, second })
    }

    /// The triangles of an `infodecal` at `origin`, relative to it: a `half`-sized quad on the
    /// nearest wall, cut to the wall's faces so it does not hang in the air.
    pub fn build_decal(&self, origin: Vec3, half: Vec2) -> Option<Vec<BspWorldVertex>> {
        let world = self.models.first()?;
        let faces = self.faces.get(world.first_face..world.first_face + world.face_count)?;
        let usable = |face: &BspFace| {
            !self.face_texture(face).1.is_some_and(|t| is_tool_material(&t.material_name))
        };
        // The nearest face whose outline contains the point (with a little slack).
        let mut best: Option<(f32, Vec3, f32)> = None;
        for face in faces {
            let Some((normal, dist)) = self.face_plane(face) else { continue };
            let away = (origin.dot(normal) - dist).abs();
            if away > 14.0 || best.is_some_and(|b| away >= b.0) || !usable(face) {
                continue;
            }
            let Some(poly) = self.face_polygon(face) else { continue };
            let outside = (0..poly.len())
                .map(|i| {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    (origin - a).dot(normal.cross(b - a).normalize_or_zero())
                })
                .fold(0.0f32, f32::max);
            let score = away + outside * 0.5;
            if outside <= 8.0 && best.is_none_or(|b| score < b.0) {
                best = Some((score, normal, dist));
            }
        }
        let (_, normal, dist) = best?;
        let right = if normal.z.abs() < 0.7 { Vec3::Z.cross(normal).normalize_or_zero() } else { Vec3::X };
        let up = normal.cross(right).normalize_or_zero();
        let center = origin - normal * (origin.dot(normal) - dist);

        let mut out = Vec::new();
        for face in faces {
            let Some((n, d)) = self.face_plane(face) else { continue };
            if n.dot(normal) < 0.999 || (d - dist).abs() > 0.5 || !usable(face) {
                continue;
            }
            let Some(poly) = self.face_polygon(face) else { continue };
            // the wall's outline in decal coordinates, cut to -1..1 on both axes
            let mut cut: Vec<Vec2> = poly
                .iter()
                .map(|p| Vec2::new((*p - center).dot(right), (*p - center).dot(up)) / half)
                .collect();
            for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
                cut = clip(&cut, axis, sign);
            }
            let corner = |p: Vec2| BspWorldVertex {
                pos: center + right * (p.x * half.x) + up * (p.y * half.y) + normal * 0.2 - origin,
                normal,
                uv: Vec2::new(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5),
                lm_uv: Vec2::ZERO,
                color: [1.0; 3],
                second: 0.0,
            };
            for i in 1..cut.len().saturating_sub(1) {
                out.extend([corner(cut[0]), corner(cut[i + 1]), corner(cut[i])]);
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

/// Keeps the part of a convex outline where `sign * axis <= 1`.
fn clip(poly: &[Vec2], axis: usize, sign: f32) -> Vec<Vec2> {
    let over = |p: Vec2| p[axis] * sign - 1.0;
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (da, db) = (over(a), over(b));
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            out.push(a.lerp(b, da / (da - db)));
        }
    }
    out
}

struct Terrain {
    size: usize,
    flat: Vec<Vec3>,
    moved: Vec<Vec3>,
    second: Vec<f32>,
}

impl Terrain {
    fn normals(&self, face_normal: Vec3) -> Vec<Vec3> {
        let n = self.size;
        let at = |x: usize, y: usize| self.moved[y * n + x];
        (0..n * n)
            .map(|i| {
                let (x, y) = (i % n, i / n);
                let dx = at((x + 1).min(n - 1), y) - at(x.saturating_sub(1), y);
                let dy = at(x, (y + 1).min(n - 1)) - at(x, y.saturating_sub(1));
                let normal = dx.cross(dy).normalize_or(face_normal);
                if normal.dot(face_normal) < 0.0 { -normal } else { normal }
            })
            .collect()
    }
}
