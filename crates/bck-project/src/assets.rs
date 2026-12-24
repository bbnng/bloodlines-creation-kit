//! Meshes, materials and textures of the open map. They are only ever added while a map is open,
//! so indexes stay valid and the viewport uploads just what is new.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bck_formats::anim::AnimFile;
use bck_formats::bsp::{BspWorldVertex, LightmapAtlas};
use bck_formats::bsp_mesh::BspMesh;
use bck_formats::mdl::MdlModel;
use bck_formats::text;
pub use bck_formats::tth::VtfFormat;
use bck_formats::tth::{decode_vtf, packed_mips, reconstruct_vtf, unpack};
use bck_formats::vmt::VmtMaterial;
use bck_vfs::VirtualFs;
use glam::{Affine3A, Mat4, Vec2, Vec3};

/// A texture with its smaller versions, ready for the graphics card.
#[derive(Debug, Clone)]
pub struct MapTexture {
    pub width: u32,
    pub height: u32,
    /// As the game packs it, or plain RGBA.
    pub format: VtfFormat,
    pub mips: Vec<Vec<u8>>,
}

impl MapTexture {
    /// For a graphics card that cannot read packed textures.
    pub fn unpacked(&self) -> Self {
        let level = |(i, m): (usize, &Vec<u8>)| {
            let (w, h) = ((self.width >> i).max(1), (self.height >> i).max(1));
            unpack(m, w, h, self.format).unwrap_or_else(|| vec![255; (w * h * 4) as usize])
        };
        Self { format: VtfFormat::Rgba8888, mips: self.mips.iter().enumerate().map(level).collect(), ..*self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blend {
    #[default]
    Opaque,
    /// See-through where the texture is (leaves, fences).
    Cutout,
    Translucent,
    /// Adds light (glows).
    Additive,
    /// The second texture of ground, over the first one as far as the corners say.
    Ground,
    /// Drawn on top of a wall.
    Decal,
    /// A volume the player never sees (triggers).
    Volume,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Material {
    pub texture: Option<usize>,
    /// What ground goes over into.
    pub second: Option<usize>,
    pub blend: Blend,
    pub self_lit: bool,
    pub decal_scale: f32,
}

#[derive(Debug, Clone)]
pub struct Batch {
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub material: Material,
    pub color: [f32; 3],
}

/// Triangles in their own space; entities place them with their position and rotation.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub name: String,
    pub vertices: Vec<BspWorldVertex>,
    pub batches: Vec<Batch>,
    /// Uses the map's baked light.
    pub lightmapped: bool,
    pub min: Vec3,
    pub max: Vec3,
}

impl Mesh {
    pub fn finish(mut self) -> Self {
        (self.min, self.max) = self.vertices.iter().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(lo, hi), v| (lo.min(v.pos), hi.max(v.pos)),
        );
        if self.vertices.is_empty() {
            (self.min, self.max) = (Vec3::ZERO, Vec3::ZERO);
        }
        self
    }

    pub fn is_volume(&self) -> bool {
        !self.batches.is_empty() && self.batches.iter().all(|b| b.material.blend == Blend::Volume)
    }

    /// The box around the mesh when placed with `transform`.
    pub fn bounds(&self, transform: &Mat4) -> (Vec3, Vec3) {
        box_bounds(self.min, self.max, transform)
    }
}

pub fn box_bounds(min: Vec3, max: Vec3, transform: &Mat4) -> (Vec3, Vec3) {
    (0..8).fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(lo, hi), i| {
        let pick = |bit: usize, a: f32, b: f32| if i & bit == 0 { a } else { b };
        let corner = Vec3::new(pick(1, min.x, max.x), pick(2, min.y, max.y), pick(4, min.z, max.z));
        let p = transform.transform_point3(corner);
        (lo.min(p), hi.max(p))
    })
}

/// Stands for the first animation a model has, which the game shows when nothing else is set.
pub const FIRST_POSE: &str = "";

/// How a character stands when the map says nothing about it, best first.
pub fn standing() -> Vec<String> {
    ["Stance_Neutral_Idle_1", "ACT_IDLE", "idle", "idle01", FIRST_POSE].map(str::to_owned).into()
}

/// A model as an entity wears it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelLook {
    pub path: String,
    pub skin: i32,
    /// Names of animations to stand in; the first one the model has counts. None: as it was made.
    pub poses: Vec<String>,
}

impl ModelLook {
    pub fn plain(path: &str, skin: i32) -> Self {
        Self { path: path.to_owned(), skin, poses: Vec::new() }
    }

    fn key(&self) -> Self {
        Self { path: model_key(&self.path), ..self.clone() }
    }
}

/// Which animation, and the bones it moves.
struct Pose {
    name: String,
    bones: Vec<Affine3A>,
}

/// Animation files read so far. They are big, so it only lives while models are being loaded.
#[derive(Default)]
struct Poses(Mutex<HashMap<String, Option<Arc<AnimFile>>>>);

impl Poses {
    fn file(&self, vfs: &VirtualFs, path: &str) -> Option<Arc<AnimFile>> {
        let key = model_key(path);
        if let Some(found) = self.0.lock().expect("animation files").get(&key) {
            return found.clone();
        }
        let file = vfs.read(&key).ok().and_then(|data| AnimFile::parse(data).ok()).map(Arc::new);
        self.0.lock().expect("animation files").insert(key, file.clone());
        file
    }

    /// The animation in the file or those it includes, searched in the game's order.
    fn find(&self, vfs: &VirtualFs, path: &str, wanted: &str, depth: u8) -> Option<(Arc<AnimFile>, usize)> {
        let file = self.file(vfs, path)?;
        if let Some(i) = file.find(wanted) {
            return Some((file, i));
        }
        let mut includes = file.includes.iter().filter(|_| depth < 6);
        includes.find_map(|p| self.find(vfs, p, wanted, depth + 1))
    }

    fn pose(&self, vfs: &VirtualFs, look: &ModelLook, model: &MdlModel) -> Option<Pose> {
        if look.poses.is_empty() || model.bones.is_empty() {
            return None;
        }
        let (name, (file, sequence)) = look.poses.iter().find_map(|wanted| {
            let found = match wanted.as_str() {
                FIRST_POSE => self.file(vfs, &look.path).map(|f| (f, 0)),
                _ => self.find(vfs, &look.path, wanted, 0),
            };
            Some((wanted.clone(), found?))
        })?;
        let bones = file.pose(sequence, &model.bones);
        // most props stand exactly as they were made
        let moved = bones.iter().any(|m| !m.abs_diff_eq(Affine3A::IDENTITY, 0.002));
        moved.then_some(Pose { name: name.to_ascii_lowercase(), bones })
    }
}

/// How a character stands in the game when nothing else is said: the way each bone goes from how its
/// mesh was made. Empty if it stands just like that.
pub fn stance(vfs: &VirtualFs, path: &str, model: &MdlModel) -> Vec<Affine3A> {
    let look = ModelLook { path: path.to_owned(), skin: 0, poses: standing() };
    Poses::default().pose(vfs, &look, model).map_or_else(Vec::new, |p| p.bones)
}

#[derive(Debug, Clone, Copy)]
pub struct StaticInstance {
    pub mesh: usize,
    pub transform: Mat4,
}

/// Never the same twice in the whole program: scenes replace each other in the same view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generation(u64);

impl Default for Generation {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug, Default)]
pub struct Assets {
    /// Changes when another map or model is opened: everything uploaded before is void.
    pub generation: Generation,
    pub meshes: Vec<Mesh>,
    pub textures: Vec<MapTexture>,
    pub lightmap: Option<LightmapAtlas>,
    /// Things that belong to no entity: the world and the map's fixed props.
    pub statics: Vec<StaticInstance>,
    materials: HashMap<String, Material>,
    texture_index: HashMap<String, Option<usize>>,
    models: HashMap<String, Option<MdlModel>>,
    model_meshes: HashMap<ModelLook, Option<usize>>,
    /// The same by the animation that was found: different wishes often end in one.
    posed_meshes: HashMap<(String, i32, String), usize>,
}

/// Runs `work` for every item on all processor cores, keeping the order.
pub fn parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(items.len().max(1));
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else { return out };
                        out.push((i, work(item)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("worker thread")).collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

impl Assets {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Loads every model and material at once, on all cores. Later single lookups are then free.
    pub fn preload(&mut self, vfs: &VirtualFs, models: &[ModelLook], materials: &[String]) {
        let mut paths: Vec<String> = models.iter().map(|m| model_key(&m.path)).collect();
        paths.sort();
        paths.dedup();
        paths.retain(|p| !self.models.contains_key(p));
        for (path, model) in paths.iter().zip(parallel(&paths, |p| load_mdl(vfs, p))) {
            self.models.insert(path.clone(), model);
        }

        let mut names: HashSet<String> = materials.iter().map(|m| material_key(m)).collect();
        for look in models {
            if let Some(Some(model)) = self.models.get(&model_key(&look.path)) {
                names.extend(model.submeshes.iter().map(|s| model_material(vfs, model, s.material_index, look.skin)));
            }
        }
        let mut names: Vec<String> = names.into_iter().filter(|n| !self.materials.contains_key(n)).collect();
        names.sort();
        let infos = parallel(&names, |n| resolve_vmt(vfs, n, 0));

        let mut textures: Vec<String> = infos.iter().flat_map(|i| [Some(i.base_texture.clone()), i.second.clone()]).flatten().collect();
        textures.sort();
        textures.dedup();
        textures.retain(|t| !self.texture_index.contains_key(t));
        for (name, texture) in textures.iter().zip(parallel(&textures, |t| load_texture(vfs, t))) {
            self.add_texture(name, texture);
        }
        for (name, info) in names.iter().zip(&infos) {
            self.add_material(name, info);
        }

        let mut looks: Vec<ModelLook> = models.iter().map(ModelLook::key).collect();
        looks.sort_by(|a, b| (&a.path, a.skin, &a.poses).cmp(&(&b.path, b.skin, &b.poses)));
        looks.dedup();
        looks.retain(|l| !self.model_meshes.contains_key(l));
        let files = Poses::default();
        let poses = parallel(&looks, |l| files.pose(vfs, l, self.models.get(&l.path)?.as_ref()?));
        for (look, pose) in looks.into_iter().zip(poses) {
            self.add_model(vfs, look, pose);
        }
    }

    fn add_texture(&mut self, name: &str, texture: Option<MapTexture>) -> Option<usize> {
        let index = texture.map(|t| {
            self.textures.push(t);
            self.textures.len() - 1
        });
        self.texture_index.insert(name.to_owned(), index);
        index
    }

    fn add_material(&mut self, name: &str, info: &VmtInfo) -> Material {
        let texture = self.texture_index.get(&info.base_texture).copied().flatten();
        let second = info.second.as_ref().and_then(|t| self.texture_index.get(t).copied().flatten());
        let material = Material {
            texture,
            second,
            blend: info.blend,
            self_lit: info.self_lit,
            decal_scale: info.decal_scale,
        };
        self.materials.insert(name.to_owned(), material);
        material
    }

    pub fn material(&mut self, vfs: &VirtualFs, name: &str) -> Material {
        let key = material_key(name);
        if let Some(m) = self.materials.get(&key) {
            return *m;
        }
        let info = resolve_vmt(vfs, &key, 0);
        for texture in [Some(&info.base_texture), info.second.as_ref()].into_iter().flatten() {
            if !self.texture_index.contains_key(texture) {
                self.add_texture(texture, load_texture(vfs, texture));
            }
        }
        self.add_material(&key, &info)
    }

    pub fn texture_size(&self, index: usize) -> Vec2 {
        self.textures.get(index).map_or(Vec2::splat(64.0), |t| Vec2::new(t.width as f32, t.height as f32))
    }

    pub fn add_mesh(&mut self, mesh: Mesh) -> usize {
        self.meshes.push(mesh.finish());
        self.meshes.len() - 1
    }

    pub fn add_brush_model(&mut self, vfs: Option<&VirtualFs>, name: String, mut source: BspMesh) -> usize {
        let mut batches: Vec<Batch> = source
            .batches
            .iter()
            .map(|b| Batch {
                first_vertex: b.first_vertex,
                vertex_count: b.vertex_count,
                material: match vfs {
                    _ if b.tool => Material { blend: Blend::Volume, ..Material::default() },
                    Some(vfs) => self.material(vfs, &b.material_name),
                    None => Material::default(),
                },
                color: b.fallback_color,
            })
            .collect();
        for i in 0..batches.len() {
            let Batch { first_vertex, vertex_count, material, color } = batches[i].clone();
            let Some(second) = material.second else { continue };
            // once more on top, only where some of it shows
            let start = source.vertices.len();
            let own = first_vertex as usize..(first_vertex + vertex_count) as usize;
            let over: Vec<_> = source.vertices[own].chunks_exact(3).filter(|t| t.iter().any(|v| v.second > 0.0)).flatten().copied().collect();
            source.vertices.extend(over.into_iter().map(|v| BspWorldVertex { color: [v.second; 3], ..v }));
            let material = Material { texture: Some(second), second: None, blend: Blend::Ground, ..material };
            batches.push(Batch { first_vertex: start as u32, vertex_count: (source.vertices.len() - start) as u32, material, color });
        }
        self.add_mesh(Mesh { name, vertices: source.vertices, batches, lightmapped: true, ..Mesh::default() })
    }

    /// The mesh of a `.mdl` file with one of its skins and poses, or `None` if it cannot be loaded.
    pub fn model(&mut self, vfs: &VirtualFs, look: &ModelLook) -> Option<usize> {
        let look = look.key();
        if let Some(found) = self.model_meshes.get(&look) {
            return *found;
        }
        let model = self.models.entry(look.path.clone()).or_insert_with(|| load_mdl(vfs, &look.path));
        let pose = model.as_ref().and_then(|m| Poses::default().pose(vfs, &look, m));
        self.add_model(vfs, look, pose)
    }

    fn add_model(&mut self, vfs: &VirtualFs, look: ModelLook, pose: Option<Pose>) -> Option<usize> {
        let same = (look.path.clone(), look.skin, pose.as_ref().map_or_else(String::new, |p| p.name.clone()));
        let index = self.posed_meshes.get(&same).copied().or_else(|| {
            let model = self.models.remove(&look.path)?;
            let index = model.as_ref().map(|m| {
                let mesh = self.model_mesh(vfs, &look, m, pose.as_ref());
                self.add_mesh(mesh)
            });
            self.models.insert(look.path.clone(), model);
            index
        });
        if let Some(index) = index {
            self.posed_meshes.insert(same, index);
        }
        self.model_meshes.insert(look, index);
        index
    }

    fn model_mesh(&mut self, vfs: &VirtualFs, look: &ModelLook, model: &MdlModel, pose: Option<&Pose>) -> Mesh {
        let mut mesh = Mesh { name: look.path.clone(), ..Mesh::default() };
        for part in &model.submeshes {
            let material = self.material(vfs, &model_material(vfs, model, part.material_index, look.skin));
            mesh.batches.push(Batch {
                first_vertex: mesh.vertices.len() as u32,
                vertex_count: part.vertices.len() as u32,
                material,
                color: [0.52, 0.50, 0.54],
            });
            mesh.vertices.extend(part.vertices.iter().map(|v| {
                let (pos, normal) = pose.map_or((v.pos_src, v.normal_src), |p| MdlModel::posed(v, &p.bones));
                BspWorldVertex { pos, normal, uv: v.uv, lm_uv: Vec2::ZERO, color: [0.72, 0.70, 0.74], second: 0.0 }
            }));
        }
        mesh
    }

    /// Reads a model and its materials from its files again when it is needed next.
    pub fn forget_model(&mut self, path: &str) {
        let key = model_key(path);
        let own = format!("{}/", key.trim_end_matches(".mdl"));
        self.models.remove(&key);
        self.model_meshes.retain(|look, _| look.path != key);
        self.posed_meshes.retain(|(p, ..), _| *p != key);
        self.materials.retain(|name, _| !name.contains(&own));
        self.texture_index.retain(|name, _| !name.contains(&own));
    }

    /// Reads a texture again whose file is another one now. `name` is its place below `materials/`.
    pub fn reread_texture(&mut self, vfs: &VirtualFs, name: &str) {
        let key = texture_key(name);
        match self.texture_index.get(&key).copied() {
            Some(Some(index)) => {
                if let Some(new) = load_texture(vfs, &key) {
                    self.textures[index] = new;
                    // how large it is drawn may have changed with it
                    self.materials.retain(|_, m| m.texture != Some(index) && m.second != Some(index));
                    self.generation = Generation::default();
                }
            }
            Some(None) => {
                self.texture_index.remove(&key);
                self.materials.clear();
            }
            None => {}
        }
    }

    /// Reads a material again whose file is another one now.
    pub fn reread_material(&mut self, name: &str) {
        self.materials.remove(&material_key(name));
    }

    pub fn has_model(&self, path: &str) -> bool {
        self.models.get(&model_key(path)).is_some_and(Option::is_some)
    }
}

fn model_key(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase()
}

/// Loads a `.mdl` with the triangle file beside it.
pub fn load_mdl(vfs: &VirtualFs, path: &str) -> Option<MdlModel> {
    let path = model_key(path);
    let mdl = vfs.read(&path).ok()?;
    let stem = path.strip_suffix(".mdl")?;
    let vtx = ["dx80.vtx", "dx7_2bone.vtx", "sw.vtx"]
        .iter()
        .find_map(|end| vfs.read(&format!("{stem}.{end}")).ok())?;
    MdlModel::parse(&mdl, &vtx).ok()
}

/// The material of a part of a model, as [`MapAssets::material`] takes it.
pub fn model_material(vfs: &VirtualFs, model: &MdlModel, slot: usize, skin: i32) -> String {
    let Some(name) = model.material_for_skin(slot, skin) else {
        return String::new();
    };
    let candidates = model.material_candidates(name);
    let found = candidates.iter().find(|c| vfs.get(&format!("materials/{c}.vmt")).is_some());
    material_key(found.or(candidates.first()).map_or(name, |c| c.as_str()))
}

/// `Materials\Brick\Wall01.vmt` -> `brick/wall01`
pub fn material_key(name: &str) -> String {
    let name = name.replace('\\', "/").to_ascii_lowercase();
    let name = name.trim_start_matches('/');
    let name = name.strip_prefix("materials/").unwrap_or(name);
    let name = name.strip_suffix(".vmt").unwrap_or(name);
    name.to_owned()
}

#[derive(Default)]
struct VmtInfo {
    base_texture: String,
    second: Option<String>,
    blend: Blend,
    self_lit: bool,
    decal_scale: f32,
}

/// The texture a material shows, below `materials/`, and how it lies over what is behind it.
pub fn shown_texture(vfs: &VirtualFs, material: &str) -> Option<(String, Blend)> {
    let info = resolve_vmt(vfs, &material_key(material), 0);
    (!info.base_texture.starts_with(WATER)).then_some((info.base_texture, info.blend))
}

/// Everything that is known of a material's look: also what it takes over from others.
fn resolve_vmt(vfs: &VirtualFs, name: &str, depth: u8) -> VmtInfo {
    let plain = strip_cubemap_prefix(name);
    let read = |n: &str| vfs.read(&format!("materials/{n}.vmt")).ok();
    let Some(bytes) = read(name).or_else(|| read(&plain)) else {
        return VmtInfo { base_texture: plain, decal_scale: 1.0, ..VmtInfo::default() };
    };
    let vmt = VmtMaterial::parse(&text::decode(&bytes));
    if vmt.shader.eq_ignore_ascii_case("water") && vmt.base_texture.is_none() {
        return VmtInfo { base_texture: water_color(&vmt), blend: Blend::Translucent, self_lit: true, decal_scale: 1.0, second: None };
    }
    let parent = vmt
        .include
        .as_deref()
        .filter(|_| depth < 4)
        .map(|inc| resolve_vmt(vfs, &material_key(inc), depth + 1));
    let blend = if vmt.additive {
        Blend::Additive
    } else if vmt.translucent {
        Blend::Translucent
    } else if vmt.alpha_test {
        Blend::Cutout
    } else {
        parent.as_ref().map_or(Blend::Opaque, |p| p.blend)
    };
    let second = vmt.properties.iter().find(|(k, _)| k == "$basetexture2" && vmt.shader.eq_ignore_ascii_case("worldvertextransition"));
    VmtInfo {
        second: second.map(|(_, t)| texture_key(t)),
        base_texture: vmt
            .base_texture
            .map(|t| texture_key(&t))
            .or_else(|| parent.as_ref().map(|p| p.base_texture.clone()))
            .unwrap_or(plain),
        blend,
        self_lit: vmt.self_lit || parent.as_ref().is_some_and(|p| p.self_lit),
        decal_scale: vmt.decal_scale.or(parent.map(|p| p.decal_scale)).unwrap_or(1.0),
    }
}

/// Stands for a texture of one see-through color: `#water 20 30 30`.
const WATER: &str = "#water";

/// The game paints water with live reflections and no texture. Its tint is all there is to show.
fn water_color(vmt: &VmtMaterial) -> String {
    let tint = vmt.properties.iter().find(|(k, _)| k == "$refracttint").map_or("", |(_, v)| v.as_str());
    let tint: Vec<f32> = tint.trim_matches(['[', ']', ' ']).split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let [r, g, b] = tint[..] else { return format!("{WATER} 38 56 60") };
    let part = |tint: f32, deep: f32| (tint.clamp(0.0, 1.0) * deep) as u8;
    format!("{WATER} {} {} {}", part(r, 40.0), part(g, 60.0), part(b, 64.0))
}

pub fn texture_key(name: &str) -> String {
    let key = material_key(name);
    key.strip_suffix(".vtf").or(key.strip_suffix(".tth")).unwrap_or(&key).to_owned()
}

/// Maps rename materials that got a baked reflection: `maps/la_hub_1/brick/wall_-128_64_32`.
pub fn strip_cubemap_prefix(name: &str) -> String {
    let Some((_, rest)) = name.strip_prefix("maps/").and_then(|r| r.split_once('/')) else {
        return name.to_owned();
    };
    let mut parts: Vec<&str> = rest.split('_').collect();
    let at = parts.len().saturating_sub(3);
    if at > 0 && parts[at..].iter().all(|p| p.parse::<i32>().is_ok()) {
        parts.truncate(at);
    }
    parts.join("_")
}

/// The texture's file as the engine sees it, from the game's packed pair or a plain `.vtf`.
fn read_vtf(vfs: &VirtualFs, name: &str) -> Option<Vec<u8>> {
    let stem = texture_key(name);
    if let Ok(tth) = vfs.read(&format!("materials/{stem}.tth")) {
        let ttz = vfs.read(&format!("materials/{stem}.ttz")).ok();
        if let Ok(vtf) = reconstruct_vtf(&tth, ttz.as_deref()) {
            return Some(vtf);
        }
    }
    vfs.read(&format!("materials/{stem}.vtf")).ok()
}

fn load_texture(vfs: &VirtualFs, name: &str) -> Option<MapTexture> {
    if let Some(color) = name.strip_prefix(WATER) {
        let mut pixel: Vec<u8> = color.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        pixel.resize(3, 0);
        pixel.push(190);
        return Some(MapTexture { width: 1, height: 1, format: VtfFormat::Rgba8888, mips: vec![pixel] });
    }
    let vtf = read_vtf(vfs, name)?;
    if let Some(t) = packed_mips(&vtf) {
        return Some(MapTexture { width: t.width, height: t.height, format: t.format, mips: t.mips });
    }
    let texture = decode_vtf(&vtf).ok()?;
    let (width, height) = (texture.width.max(1), texture.height.max(1));
    if texture.rgba.len() < (width * height * 4) as usize {
        return None;
    }
    let mut mips = vec![texture.rgba];
    let (mut w, mut h) = (width, height);
    while w > 1 || h > 1 {
        let smaller = half_size(&mips[mips.len() - 1], w as usize, h as usize);
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
        mips.push(smaller);
    }
    Some(MapTexture { width, height, format: VtfFormat::Rgba8888, mips })
}

/// Averages 2x2 pixels in linear light, so distant textures keep their brightness.
fn half_size(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    use std::sync::LazyLock;
    static TO_LINEAR: LazyLock<[f32; 256]> =
        LazyLock::new(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(2.2)));
    static TO_SRGB: LazyLock<Vec<u8>> = LazyLock::new(|| {
        (0..=4096).map(|i| ((i as f32 / 4096.0).powf(1.0 / 2.2) * 255.0).round() as u8).collect()
    });
    let (to_linear, to_srgb) = (&*TO_LINEAR, &*TO_SRGB);
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = ((x * 2).min(w - 1), (y * 2).min(h - 1));
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let at = [y0 * w + x0, y0 * w + x1, y1 * w + x0, y1 * w + x1].map(|i| i * 4);
            for c in 0..3 {
                let sum: f32 = at.iter().map(|i| to_linear[src[i + c] as usize]).sum();
                out.push(to_srgb[(sum * 1024.0) as usize]);
            }
            out.push((at.iter().map(|i| src[i + 3] as u32).sum::<u32>() / 4) as u8);
        }
    }
    out
}
