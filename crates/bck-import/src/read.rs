//! Reading a model from another program: triangles with their materials, in the game's units and
//! directions (Z is up, the front looks along X).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glam::{DVec3, Mat3, Mat4, Vec2, Vec3};
use image::RgbaImage;

use crate::UNITS_PER_METRE;

/// Up to four bones that carry something, each with its share of the whole.
pub type Shares = [(u16, f32); 4];
pub const NO_BONES: Shares = [(0, 0.0); 4];

/// The four strongest of all bones, with shares that make a whole.
pub fn shares(all: impl Iterator<Item = (u16, f32)>) -> Shares {
    let mut each: Vec<(u16, f32)> = Vec::new();
    for (bone, share) in all.filter(|s| s.1 > 0.0) {
        match each.iter_mut().find(|e| e.0 == bone) {
            Some(e) => e.1 += share,
            None => each.push((bone, share)),
        }
    }
    each.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    each.truncate(4);
    let sum: f32 = each.iter().map(|e| e.1).sum();
    let mut out = NO_BONES;
    if sum > 1e-4 {
        out.iter_mut().zip(each).for_each(|(o, e)| *o = (e.0, e.1 / sum));
    }
    out
}

/// A bone of the other program.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    pub at: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub at: Vec3,
    pub normal: Vec3,
    /// From the upper left corner of the texture.
    pub uv: Vec2,
    /// Which of the source's objects it belongs to.
    pub object: u16,
    /// The bones that carry it, if the file tells.
    pub bones: Shares,
}

/// Where a material's texture is.
#[derive(Debug, Clone)]
pub enum Picture {
    File(PathBuf),
    /// Inside the model's file.
    Inside(Vec<u8>),
}

impl Picture {
    pub fn open(&self) -> Result<RgbaImage, String> {
        let bytes = match self {
            Self::File(path) => std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
            Self::Inside(bytes) => bytes.clone(),
        };
        // a TGA has nothing at its start that tells what it is
        let is_tga = matches!(self, Self::File(p) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tga")));
        let image = if is_tga { image::load_from_memory_with_format(&bytes, image::ImageFormat::Tga) } else { image::load_from_memory(&bytes) };
        image.map(|i| i.into_rgba8()).map_err(|e| format!("The texture cannot be read: {e}"))
    }
}

#[derive(Debug, Clone)]
pub struct SourceMaterial {
    pub name: String,
    pub picture: Option<Picture>,
    /// A texture that the file names and that is not there.
    pub missing: Option<String>,
    pub color: [f32; 4],
    pub two_sided: bool,
    /// Whether the texture's transparency counts, if it has some.
    pub see_through: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Source {
    pub materials: Vec<SourceMaterial>,
    /// A material and its triangles.
    pub parts: Vec<(usize, Vec<[Vertex; 3]>)>,
    /// The names of its objects.
    pub objects: Vec<String>,
    pub bones: Vec<Joint>,
}

impl Source {
    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|p| p.1.len()).sum()
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let all = self.parts.iter().flat_map(|p| p.1.iter().flatten()).map(|v| v.at);
        all.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)))
    }

    fn object(&mut self, name: &str) -> u16 {
        self.objects.push(name.to_owned());
        u16::try_from(self.objects.len() - 1).unwrap_or(u16::MAX)
    }

    fn plain() -> SourceMaterial {
        SourceMaterial { name: "plain".into(), picture: None, missing: None, color: [0.7, 0.7, 0.7, 1.0], two_sided: false, see_through: false }
    }

    fn add(&mut self, material: usize, triangles: Vec<[Vertex; 3]>) {
        match self.parts.iter_mut().find(|p| p.0 == material) {
            Some(part) => part.1.extend(triangles),
            None if triangles.is_empty() => {}
            None => self.parts.push((material, triangles)),
        }
    }
}

/// From Blender's directions (its front view looks at the front) to the game's, where the front is X.
fn turned(v: Vec3) -> Vec3 {
    Vec3::new(-v.y, v.x, v.z)
}

fn face_normal(t: [Vec3; 3]) -> Vec3 {
    (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Z)
}

pub fn is_source(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["fbx", "obj", "glb", "gltf"].iter().any(|k| e.eq_ignore_ascii_case(k)))
}

pub fn read(path: &Path) -> Result<Source, String> {
    let glb = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb") || e.eq_ignore_ascii_case("gltf"));
    // the reader of glTF stumbles over some damaged files
    let gltf = || std::panic::catch_unwind(|| read_gltf(path)).unwrap_or_else(|_| Err("This file is damaged.".into()));
    let mut out = if glb { gltf() } else { read_fbx(path) }?;
    let whole = |v: &Vertex| v.at.is_finite() && v.at.abs().max_element() < 1.0e6;
    for part in &mut out.parts {
        part.1.retain(|t| t.iter().all(whole));
    }
    out.parts.retain(|p| !p.1.is_empty());
    if out.parts.is_empty() {
        return Err("There is no surface in this file. Select the object in your program and export it once more.".into());
    }
    Ok(out)
}

/// Finds a texture: where the file says, or beside the model, also in the usual folders.
fn find_picture(model: &Path, named: &[&str]) -> Option<PathBuf> {
    let folder = model.parent()?;
    for name in named.iter().filter(|n| !n.is_empty()) {
        let name = name.replace('\\', "/");
        let given = Path::new(&name);
        let file = given.file_name()?;
        let places = [folder.join(given), given.to_path_buf(), folder.join(file), folder.join("textures").join(file), folder.join("Textures").join(file)];
        if let Some(found) = places.into_iter().find(|p| p.is_file()) {
            return Some(found);
        }
    }
    None
}

// --------------------------------------------------------------------------------- FBX, OBJ

fn read_fbx(path: &Path) -> Result<Source, String> {
    let name = path.to_str().ok_or("The path has characters that cannot be read.")?;
    let up = ufbx::CoordinateAxes::right_handed_z_up();
    // a damaged file can say it has more than fits into any computer
    let size = std::fs::metadata(path).map_or(0, |m| m.len() as usize);
    let limit = || ufbx::AllocatorOpts { memory_limit: size.saturating_mul(40).max(256 << 20), ..Default::default() };
    let options = ufbx::LoadOpts {
        target_axes: up,
        target_unit_meters: 1.0,
        obj_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        obj_unit_meters: 1.0,
        generate_missing_normals: true,
        ignore_animation: true,
        load_external_files: true, // the materials beside an OBJ
        ignore_missing_external_files: true,
        temp_allocator: limit(),
        result_allocator: limit(),
        ..Default::default()
    };
    let scene = ufbx::load_file(name, options).map_err(|e| format!("The file cannot be read: {}", e.description))?;
    let mut out = Source::default();
    for m in &scene.materials {
        let maps = [&m.pbr.base_color, &m.fbx.diffuse_color];
        let texture = maps.iter().find_map(|map| map.texture.as_ref());
        // a layered one has the real files below it
        let texture = texture.map(|t| t.file_textures.iter().next().unwrap_or(t));
        let named = texture.map(|t| [t.relative_filename.as_ref(), t.absolute_filename.as_ref(), t.filename.as_ref()]);
        let picture = match (texture, named) {
            (Some(t), _) if !t.content.is_empty() => Some(Picture::Inside(t.content.to_vec())),
            (_, Some(named)) => find_picture(path, &named).map(Picture::File),
            _ => None,
        };
        let missing = named.filter(|_| picture.is_none()).and_then(|n| n.into_iter().find(|n| !n.is_empty()));
        let c = maps.iter().find(|map| map.has_value).map_or([0.7, 0.7, 0.7, 1.0], |map| {
            let v = map.value_vec4;
            [v.x as f32, v.y as f32, v.z as f32, 1.0]
        });
        out.materials.push(SourceMaterial {
            name: m.element.name.to_string(),
            missing: missing.map(|n| n.rsplit(['/', '\\']).next().unwrap_or(n).to_owned()),
            picture,
            color: c,
            two_sided: false,
            see_through: m.pbr.opacity.texture.is_some() || m.fbx.transparency_color.texture.is_some() || m.fbx.transparency_factor.texture.is_some(),
        });
    }
    let own = |v: DVec3| Vec3::new(v.x as f32, v.y as f32, v.z as f32);
    let mut bone_of = HashMap::new();
    for cluster in scene.nodes.iter().filter_map(|n| n.mesh.as_ref()).flat_map(|m| m.skin_deformers.iter()).flat_map(|s| s.clusters.iter()) {
        // with everything above it, so that the whole skeleton is there
        let mut next = cluster.bone_node.as_ref().map(|n| &**n);
        let mut child: Option<usize> = None;
        while let Some(node) = next.filter(|n| !n.is_root) {
            let known = bone_of.get(&node.element.typed_id).copied();
            let i = known.unwrap_or_else(|| {
                let at = node.node_to_world.m03;
                let at = DVec3::new(at, node.node_to_world.m13, node.node_to_world.m23);
                out.bones.push(Joint { name: node.element.name.to_string(), parent: None, at: turned(own(at)) * UNITS_PER_METRE });
                bone_of.insert(node.element.typed_id, out.bones.len() - 1);
                out.bones.len() - 1
            });
            if let Some(c) = child {
                out.bones[c].parent = Some(i);
            }
            if known.is_some() {
                break;
            }
            child = Some(i);
            next = node.parent.as_ref().map(|n| &**n);
        }
    }
    let mut corners = Vec::new();
    for node in &scene.nodes {
        let Some(mesh) = node.mesh.as_ref().filter(|_| node.visible) else { continue };
        // Blender draws the bones of a file it opened with a ball, and may send it along
        if !out.bones.is_empty() && node.element.name.starts_with("Icosphere") && node.materials.is_empty() && mesh.skin_deformers.is_empty() {
            continue;
        }
        let place = node.geometry_to_world;
        let turn = ufbx::matrix_for_normals(&place);
        let mirrored = ufbx::matrix_determinant(&place) < 0.0;
        let object = out.object(&node.element.name);
        let skin = mesh.skin_deformers.iter().next();
        // the place of a corner's point as its bones hold it, and the bones
        let held = |c: usize| {
            let skin = skin?;
            let row = skin.vertices.get(*mesh.vertex_indices.get(c)? as usize)?;
            let row = skin.weights.get(row.weight_begin as usize..(row.weight_begin + row.num_weights) as usize)?;
            let all = row.iter().filter_map(|w| {
                let cluster = skin.clusters.get(w.cluster_index as usize)?;
                Some((bone_of.get(&cluster.bone_node.as_ref()?.element.typed_id).copied()?, cluster.geometry_to_world, w.weight))
            });
            let all: Vec<_> = all.collect();
            let sum: f64 = all.iter().map(|a| a.2).sum();
            (sum > 1e-4).then_some((all, sum))
        };
        let mut parts: Vec<(usize, Vec<[Vertex; 3]>)> = Vec::new();
        for (i, face) in mesh.faces.iter().enumerate() {
            let of_face = mesh.face_material.get(i).copied().unwrap_or(0) as usize;
            let material = node.materials.get(of_face).or(mesh.materials.get(of_face)).map(|m| m.element.typed_id as usize);
            let n = ufbx::triangulate_face_vec(&mut corners, mesh, *face) as usize;
            let vertex = |c: u32| {
                let c = c as usize;
                let mut at = ufbx::transform_position(&place, mesh.vertex_position[c]);
                let mut normal = ufbx::transform_direction(&turn, mesh.vertex_normal[c]);
                let mut bones = NO_BONES;
                if let Some((all, sum)) = held(c) {
                    (at, normal) = <(ufbx::Vec3, ufbx::Vec3)>::default();
                    for (_, way, share) in &all {
                        let (p, n) = (ufbx::transform_position(way, mesh.vertex_position[c]), ufbx::transform_direction(way, mesh.vertex_normal[c]));
                        for (sum_of, part) in [(&mut at, p), (&mut normal, n)] {
                            sum_of.x += part.x * share / sum;
                            sum_of.y += part.y * share / sum;
                            sum_of.z += part.z * share / sum;
                        }
                    }
                    bones = shares(all.iter().map(|a| (a.0 as u16, a.2 as f32)));
                }
                let uv = if mesh.vertex_uv.exists { mesh.vertex_uv[c] } else { ufbx::Vec2::default() };
                Vertex {
                    at: turned(own(DVec3::new(at.x, at.y, at.z))) * UNITS_PER_METRE,
                    normal: turned(own(DVec3::new(normal.x, normal.y, normal.z))).normalize_or_zero(),
                    uv: Vec2::new(uv.x as f32, 1.0 - uv.y as f32),
                    object,
                    bones,
                }
            };
            let triangles = corners[..n * 3].chunks_exact(3).map(|t| {
                let [a, b, c] = [vertex(t[0]), vertex(t[1]), vertex(t[2])];
                if mirrored { [a, c, b] } else { [a, b, c] }
            });
            let material = material.unwrap_or(usize::MAX);
            match parts.iter_mut().find(|p| p.0 == material) {
                Some(p) => p.1.extend(triangles),
                None => parts.push((material, triangles.collect())),
            }
        }
        for (material, triangles) in parts {
            out.add(material, triangles);
        }
    }
    let plain = out.materials.len();
    if out.parts.iter().any(|p| p.0 == usize::MAX) {
        out.materials.push(Source::plain());
        out.parts.iter_mut().filter(|p| p.0 == usize::MAX).for_each(|p| p.0 = plain);
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------- glTF

fn read_gltf(path: &Path) -> Result<Source, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let bad = |e: gltf::Error| format!("The file cannot be read: {e}");
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice(&bytes).map_err(bad)?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut blob = blob;
    let mut buffers = Vec::new();
    for b in document.buffers() {
        buffers.push(match b.source() {
            gltf::buffer::Source::Bin => blob.take().ok_or("A part of the file is missing.")?,
            gltf::buffer::Source::Uri(uri) => from_uri(folder, uri)?,
        });
    }
    let mut out = Source::default();
    for m in document.materials() {
        let base = m.pbr_metallic_roughness();
        let old = m.pbr_specular_glossiness();
        let texture = base.base_color_texture().or(old.as_ref().and_then(|o| o.diffuse_texture()));
        let (mut picture, mut missing) = (None, None);
        if let Some(t) = texture {
            match t.texture().source().source() {
                gltf::image::Source::View { view, .. } => {
                    let from = view.offset();
                    let bytes = buffers.get(view.buffer().index()).and_then(|b| b.get(from..from + view.length()));
                    picture = bytes.map(|b| Picture::Inside(b.to_vec()));
                }
                gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => picture = from_uri(folder, uri).ok().map(Picture::Inside),
                gltf::image::Source::Uri { uri, .. } => {
                    let name = unescaped(uri);
                    picture = find_picture(path, &[&name]).map(Picture::File);
                    missing = picture.is_none().then_some(name);
                }
            }
        }
        out.materials.push(SourceMaterial {
            name: m.name().unwrap_or("material").to_owned(),
            picture,
            missing,
            color: old.map_or(base.base_color_factor(), |o| o.diffuse_factor()),
            two_sided: m.double_sided(),
            see_through: m.alpha_mode() != gltf::material::AlphaMode::Opaque,
        });
    }
    let plain = out.materials.len();
    let scene = document.default_scene().or(document.scenes().next()).ok_or("There is no scene in this file.")?;
    // Y is up there: back to Blender's directions, then to the game's
    let to_game = |v: Vec3| turned(Vec3::new(v.x, -v.z, v.y));
    let mut nodes: Vec<(gltf::Node, Mat4, Option<usize>)> = scene.nodes().map(|n| (n, Mat4::IDENTITY, None)).collect();
    let mut placed = Vec::new();
    while let Some((node, above, parent)) = nodes.pop() {
        let place = above * Mat4::from_cols_array_2d(&node.transform().matrix());
        nodes.extend(node.children().map(|c| (c, place, Some(node.index()))));
        placed.push((node, place, parent));
    }
    let place_of: HashMap<usize, Mat4> = placed.iter().map(|p| (p.0.index(), p.1)).collect();
    let mut joints: Vec<usize> = document.skins().flat_map(|s| s.joints().map(|j| j.index()).collect::<Vec<_>>()).collect();
    joints.sort_unstable();
    joints.dedup();
    let bone_of: HashMap<usize, usize> = joints.into_iter().enumerate().map(|(i, node)| (node, i)).collect();
    out.bones = vec![Joint { name: String::new(), parent: None, at: Vec3::ZERO }; bone_of.len()];
    for (node, place, parent) in &placed {
        if let Some(i) = bone_of.get(&node.index()) {
            let at = to_game(place.w_axis.truncate()) * UNITS_PER_METRE;
            out.bones[*i] = Joint { name: node.name().unwrap_or_default().to_owned(), parent: parent.and_then(|p| bone_of.get(&p).copied()), at };
        }
    }
    for (node, place, _) in placed {
        let Some(mesh) = node.mesh() else { continue };
        // for each joint of its skin: the bone, and the way it carries the mesh
        let skin: Vec<(u16, Mat4)> = node.skin().map_or_else(Vec::new, |skin| {
            let reader = skin.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let back: Vec<Mat4> = reader.read_inverse_bind_matrices().map(|all| all.map(|m| Mat4::from_cols_array_2d(&m)).collect()).unwrap_or_default();
            let one = |(i, j): (usize, gltf::Node)| {
                let there = place_of.get(&j.index()).copied().unwrap_or(Mat4::IDENTITY);
                (bone_of.get(&j.index()).copied().unwrap_or(0) as u16, there * back.get(i).copied().unwrap_or(Mat4::IDENTITY))
            };
            skin.joints().enumerate().map(one).collect()
        });
        let turn = Mat3::from_mat4(place).inverse().transpose();
        let mirrored = place.determinant() < 0.0;
        let object = out.object(node.name().or(mesh.name()).unwrap_or_default());
        for p in mesh.primitives().filter(|p| p.mode() == gltf::mesh::Mode::Triangles) {
            let reader = p.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(points) = reader.read_positions() else { continue };
            let points: Vec<Vec3> = points.map(Vec3::from).collect();
            let weights = reader.read_joints(0).zip(reader.read_weights(0)).filter(|_| !skin.is_empty());
            let held: Vec<Option<(Mat4, Shares)>> = weights.map_or_else(Vec::new, |(joints, weights)| {
                let one = |(joints, weights): ([u16; 4], [f32; 4])| {
                    let all = || joints.iter().zip(weights).filter_map(|(j, w)| skin.get(usize::from(*j)).map(|s| (s, w)));
                    let sum: f32 = all().map(|a| a.1).sum();
                    (sum > 1e-4).then(|| (all().fold(Mat4::ZERO, |m, (s, w)| m + s.1 * (w / sum)), shares(all().map(|(s, w)| (s.0, w)))))
                };
                joints.into_u16().zip(weights.into_f32()).map(one).collect()
            });
            let of = |i: usize| held.get(i).copied().flatten();
            let normals: Vec<Vec3> = reader.read_normals().map_or_else(Vec::new, |n| {
                let turned = |(i, v): (usize, [f32; 3])| to_game(of(i).map_or(turn, |h| Mat3::from_mat4(h.0)) * Vec3::from(v)).normalize_or_zero();
                n.enumerate().map(turned).collect()
            });
            let points: Vec<Vec3> = points.iter().enumerate().map(|(i, v)| to_game(of(i).map_or(place, |h| h.0).transform_point3(*v)) * UNITS_PER_METRE).collect();
            let uvs: Vec<Vec2> = reader.read_tex_coords(0).map(|t| t.into_f32().map(Vec2::from).collect()).unwrap_or_default();
            let order: Vec<usize> = reader.read_indices().map_or_else(|| (0..points.len()).collect(), |i| i.into_u32().map(|i| i as usize).collect());
            let mut triangles = Vec::with_capacity(order.len() / 3);
            for t in order.chunks_exact(3) {
                let t = if mirrored { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] };
                let [Some(a), Some(b), Some(c)] = t.map(|i| points.get(i).copied()) else { continue };
                let flat = face_normal([a, b, c]);
                let vertex = |at: Vec3, i: usize| Vertex { at, normal: normals.get(i).copied().unwrap_or(flat), uv: uvs.get(i).copied().unwrap_or_default(), object, bones: of(i).map_or(NO_BONES, |h| h.1) };
                triangles.push([vertex(a, t[0]), vertex(b, t[1]), vertex(c, t[2])]);
            }
            out.add(p.material().index().unwrap_or(plain), triangles);
        }
    }
    if out.parts.iter().any(|p| p.0 == plain) {
        out.materials.push(Source::plain());
    }
    Ok(out)
}

/// `%20` and the like as letters.
fn unescaped(uri: &str) -> String {
    let mut out = Vec::new();
    let mut rest = uri.as_bytes();
    while let [first, more @ ..] = rest {
        let hex = (*first == b'%').then(|| more.get(..2)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(*first));
        rest = if hex.is_some() { &more[2..] } else { more };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_uri(folder: &Path, uri: &str) -> Result<Vec<u8>, String> {
    match uri.strip_prefix("data:") {
        Some(data) => data.split_once(";base64,").and_then(|d| base64(d.1)).ok_or_else(|| "A part of the file cannot be read.".into()),
        None => {
            let name = unescaped(uri);
            std::fs::read(folder.join(&name)).map_err(|e| format!("{name}, which belongs to the model, cannot be read: {e}"))
        }
    }
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut held) = (0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A box, 1 wide (X), 2 deep (Y), 3 high (Z) in Blender's directions, as an OBJ that Blender writes.
    pub fn box_obj() -> String {
        let mut out = String::from("mtllib box.mtl\no Box\n");
        for (x, y, z) in [(0, 0, 0), (1, 0, 0), (1, 2, 0), (0, 2, 0), (0, 0, 3), (1, 0, 3), (1, 2, 3), (0, 2, 3)] {
            out += &format!("v {x} {z} {}\n", -y);
        }
        out += "vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl wood\n";
        for f in [[4, 3, 2, 1], [5, 6, 7, 8], [1, 2, 6, 5], [2, 3, 7, 6], [3, 4, 8, 7], [4, 1, 5, 8]] {
            out += &format!("f {}/1 {}/2 {}/3 {}/4\n", f[0], f[1], f[2], f[3]);
        }
        out
    }

    #[test]
    fn a_box_from_blender_stands_the_right_way() {
        let folder = std::env::temp_dir().join(format!("bck-read-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("box.obj");
        std::fs::write(&path, box_obj()).unwrap();
        std::fs::write(folder.join("box.mtl"), "newmtl wood\nKd 0.5 0.25 0\nmap_Kd C:\\old\\wood.png\n").unwrap();
        let s = read(&path).unwrap();
        assert_eq!((s.triangles(), s.parts.len(), s.materials[0].name.as_str(), s.materials[0].missing.as_deref()), (12, 1, "wood", Some("wood.png")));
        // the front (-Y) is the game's X now, and what was right in the front view is Y
        let (lo, hi) = s.bounds();
        let close = |a: Vec3, b: Vec3| (a / UNITS_PER_METRE - b).abs().max_element() < 1e-3;
        assert!(close(lo, Vec3::new(-2.0, 0.0, 0.0)) && close(hi, Vec3::new(0.0, 1.0, 3.0)), "{lo} {hi}");
        for t in &s.parts[0].1 {
            assert!(face_normal(t.map(|v| v.at)).dot(t[0].normal) > 0.99);
            let middle = (lo + hi) * 0.5;
            assert!((t[0].at - middle).dot(t[0].normal) > 0.0, "it shows its outside");
        }
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((unescaped("a%20b%zz"), base64("SGkh").as_deref(), base64("SGk=").as_deref()), ("a b%zz".into(), Some(&b"Hi!"[..]), Some(&b"Hi"[..])));
        assert!(is_source(Path::new("a.GLB")) && !is_source(Path::new("a.blend")));
    }
}
