//! Models of the game for Blender and other programs, as one `.glb` file with its textures.

use std::fmt::Write as _;
use std::io::Cursor;

use bck_project::assets::{Assets, Blend, load_mdl, model_material};
use bck_formats::mdl::MdlModel;
use bck_vfs::VirtualFs;
use glam::{Affine3A, Mat3, Quat, Vec3};
use image::RgbaImage;

use crate::UNITS_PER_METRE;
use crate::body::Body;
use crate::read::{NO_BONES, Vertex, shares};

/// Something that can be selected on its own in the other program.
#[derive(Debug, Clone)]
pub struct Object {
    pub name: String,
    /// A look and its triangles.
    pub parts: Vec<(usize, Vec<[Vertex; 3]>)>,
}

/// A bone for the other program, as it stands when the mesh is made.
#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub place: Affine3A,
}

/// What a file for Blender holds.
#[derive(Debug, Clone, Default)]
pub struct Parcel {
    pub objects: Vec<Object>,
    pub looks: Vec<Look>,
    /// Vertices hang on these, if there are some.
    pub bones: Vec<Bone>,
}

#[derive(Debug, Clone)]
pub struct Look {
    pub name: String,
    pub picture: Option<RgbaImage>,
    pub see_through: bool,
}

impl Look {
    /// A material of the game with its texture unpacked.
    pub fn of(vfs: &VirtualFs, assets: &mut Assets, name: &str) -> Self {
        let material = assets.material(vfs, name);
        let texture = material.texture.and_then(|t| assets.textures.get(t)).map(bck_project::assets::MapTexture::unpacked);
        let picture = texture.and_then(|mut t| RgbaImage::from_raw(t.width, t.height, t.mips.swap_remove(0)));
        let see_through = matches!(material.blend, Blend::Cutout | Blend::Translucent);
        // where a surface shines is said in the same place, and would look like holes
        let picture = picture.map(|mut p| {
            if !see_through {
                p.pixels_mut().for_each(|p| p.0[3] = 255);
            }
            p
        });
        Self { name: name.to_owned(), picture, see_through }
    }
}

/// The game's directions and units as glTF has them: Y up, the front along Z, metres.
fn out(v: Vec3) -> Vec3 {
    Vec3::new(v.y, v.z, v.x)
}

/// The triangle with its corners in the order that shows its outside.
pub fn facing(t: [Vertex; 3]) -> [Vertex; 3] {
    let front = (t[1].at - t[0].at).cross(t[2].at - t[0].at);
    let [a, b, c] = t;
    if front.dot(a.normal + b.normal + c.normal) < 0.0 { [a, c, b] } else { t }
}

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The parts of a file: numbers one after the other, and where each list of them is.
#[derive(Default)]
struct Store {
    bytes: Vec<u8>,
    views: Vec<String>,
    lists: Vec<String>,
}

impl Store {
    fn view(&mut self, bytes: &[u8]) -> usize {
        self.views.push(format!("{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{}}}", self.bytes.len(), bytes.len()));
        self.bytes.extend_from_slice(bytes);
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.views.len() - 1
    }

    fn numbers(&mut self, rows: &[[u16; 4]]) -> usize {
        let bytes: Vec<u8> = rows.iter().flatten().flat_map(|n| n.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.lists.push(format!("{{\"bufferView\":{view},\"componentType\":5123,\"count\":{},\"type\":\"VEC4\"}}", rows.len()));
        self.lists.len() - 1
    }

    fn list<const N: usize>(&mut self, rows: &[[f32; N]], kind: &str, limits: bool) -> usize {
        let bytes: Vec<u8> = rows.iter().flatten().flat_map(|n| n.to_le_bytes()).collect();
        let view = self.view(&bytes);
        let mut said = format!("{{\"bufferView\":{view},\"componentType\":5126,\"count\":{},\"type\":\"{kind}\"", rows.len());
        if limits {
            let of = |pick: fn(f32, f32) -> f32| (0..N).map(|i| rows.iter().map(|r| r[i]).reduce(pick).unwrap_or(0.0).to_string()).collect::<Vec<_>>().join(",");
            let _ = write!(said, ",\"min\":[{}],\"max\":[{}]", of(f32::min), of(f32::max));
        }
        said.push('}');
        self.lists.push(said);
        self.lists.len() - 1
    }

    fn order(&mut self, order: &[u32]) -> usize {
        let bytes: Vec<u8> = order.iter().flat_map(|n| n.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.lists.push(format!("{{\"bufferView\":{view},\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}", order.len()));
        self.lists.len() - 1
    }
}

/// A bone's place as glTF has it.
fn out_place(place: &Affine3A) -> (Quat, Vec3) {
    // the directions as columns: what is X in the game is Z there
    let turn = Mat3::from_cols(out(Vec3::X), out(Vec3::Y), out(Vec3::Z));
    let m = turn * Mat3::from(place.matrix3) * turn.transpose();
    (Quat::from_mat3(&m).normalize(), out(place.translation.into()) / UNITS_PER_METRE)
}

/// The whole as the bytes of a `.glb` file.
pub fn write_glb(parcel: &Parcel) -> Vec<u8> {
    let Parcel { objects, looks, bones } = parcel;
    let mut store = Store::default();
    let (mut nodes, mut meshes) = (Vec::new(), Vec::new());
    for object in objects.iter().filter(|o| o.parts.iter().any(|p| !p.1.is_empty())) {
        let mut parts = Vec::new();
        for (look, triangles) in &object.parts {
            // corners that are the same in everything become one again
            let mut known = std::collections::HashMap::new();
            let mut corners: Vec<&Vertex> = Vec::new();
            let mut order = Vec::with_capacity(triangles.len() * 3);
            for v in triangles.iter().flatten() {
                let key = ([v.at.x, v.at.y, v.at.z, v.normal.x, v.normal.y, v.normal.z, v.uv.x, v.uv.y].map(f32::to_bits), v.bones.map(|b| (b.0, b.1.to_bits())));
                order.push(*known.entry(key).or_insert_with(|| {
                    corners.push(v);
                    corners.len() as u32 - 1
                }));
            }
            let at = store.list(&corners.iter().map(|v| (out(v.at) / UNITS_PER_METRE).to_array()).collect::<Vec<_>>(), "VEC3", true);
            let normal = store.list(&corners.iter().map(|v| out(v.normal).normalize_or(Vec3::Y).to_array()).collect::<Vec<_>>(), "VEC3", false);
            let uv = store.list(&corners.iter().map(|v| v.uv.to_array()).collect::<Vec<_>>(), "VEC2", false);
            let mut hung = String::new();
            if !bones.is_empty() {
                let joints = store.numbers(&corners.iter().map(|v| v.bones.map(|b| b.0)).collect::<Vec<_>>());
                let weights = store.list(&corners.iter().map(|v| if v.bones == NO_BONES { [1.0, 0.0, 0.0, 0.0] } else { v.bones.map(|b| b.1) }).collect::<Vec<_>>(), "VEC4", false);
                hung = format!(",\"JOINTS_0\":{joints},\"WEIGHTS_0\":{weights}");
            }
            let order = store.order(&order);
            parts.push(format!("{{\"attributes\":{{\"POSITION\":{at},\"NORMAL\":{normal},\"TEXCOORD_0\":{uv}{hung}}},\"indices\":{order},\"material\":{look}}}"));
        }
        let skin = if bones.is_empty() { "" } else { ",\"skin\":0" };
        nodes.push(format!("{{\"name\":{},\"mesh\":{}{skin}}}", quoted(&object.name), meshes.len()));
        meshes.push(format!("{{\"name\":{},\"primitives\":[{}]}}", quoted(&object.name), parts.join(",")));
    }
    let mut tops: Vec<usize> = (0..nodes.len()).collect();
    let mut skins = Vec::new();
    if !bones.is_empty() {
        let first = nodes.len();
        let mut back: Vec<[f32; 16]> = Vec::new();
        for (i, bone) in bones.iter().enumerate() {
            let above = bone.parent.and_then(|p| bones.get(p)).map_or(Affine3A::IDENTITY, |p| p.place);
            let (q, p) = out_place(&(above.inverse() * bone.place));
            let children: Vec<String> = bones.iter().enumerate().filter(|c| c.1.parent == Some(i)).map(|c| (first + c.0).to_string()).collect();
            let children = if children.is_empty() { String::new() } else { format!(",\"children\":[{}]", children.join(",")) };
            nodes.push(format!("{{\"name\":{},\"rotation\":[{},{},{},{}],\"translation\":[{},{},{}]{children}}}", quoted(&bone.name), q.x, q.y, q.z, q.w, p.x, p.y, p.z));
            let (q, p) = out_place(&bone.place);
            back.push(glam::Mat4::from_rotation_translation(q, p).inverse().to_cols_array());
        }
        let back = store.list(&back, "MAT4", false);
        // one thing above them all: the skeleton as an object
        let top: Vec<String> = bones.iter().enumerate().filter(|b| b.1.parent.is_none()).map(|b| (first + b.0).to_string()).collect();
        nodes.push(format!("{{\"name\":\"Skeleton\",\"children\":[{}]}}", top.join(",")));
        tops.push(nodes.len() - 1);
        let joints: Vec<String> = (0..bones.len()).map(|i| (first + i).to_string()).collect();
        skins.push(format!("{{\"name\":\"Skeleton\",\"skeleton\":{},\"inverseBindMatrices\":{back},\"joints\":[{}]}}", nodes.len() - 1, joints.join(",")));
    }
    let (mut materials, mut textures, mut images) = (Vec::new(), Vec::new(), Vec::new());
    for look in looks {
        let mut png = Vec::new();
        let written = look.picture.as_ref().is_some_and(|p| p.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).is_ok());
        let short = look.name.rsplit('/').next().unwrap_or(&look.name);
        let texture = if written {
            let view = store.view(&png);
            images.push(format!("{{\"name\":{},\"mimeType\":\"image/png\",\"bufferView\":{view}}}", quoted(short)));
            textures.push(format!("{{\"source\":{}}}", images.len() - 1));
            format!("\"baseColorTexture\":{{\"index\":{}}},", textures.len() - 1)
        } else {
            String::new()
        };
        let mask = if look.see_through { ",\"alphaMode\":\"MASK\"" } else { "" };
        materials.push(format!("{{\"name\":{},\"pbrMetallicRoughness\":{{{texture}\"metallicFactor\":0,\"roughnessFactor\":0.8}}{mask}}}", quoted(short)));
    }
    let list = |name: &str, all: &[String]| if all.is_empty() { String::new() } else { format!(",\"{name}\":[{}]", all.join(",")) };
    let numbers = tops.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let mut json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"Bloodlines Creation Kit\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[{numbers}]}}]{}{}{}{}{}{}{}{},\"buffers\":[{{\"byteLength\":{}}}]}}",
        list("nodes", &nodes),
        list("meshes", &meshes),
        list("skins", &skins),
        list("materials", &materials),
        list("textures", &textures),
        list("images", &images),
        list("accessors", &store.lists),
        list("bufferViews", &store.views),
        store.bytes.len(),
    )
    .into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut file = Vec::with_capacity(json.len() + store.bytes.len() + 28);
    file.extend_from_slice(b"glTF");
    for n in [2, 28 + json.len() + store.bytes.len(), json.len()] {
        file.extend_from_slice(&(n as u32).to_le_bytes());
    }
    file.extend_from_slice(b"JSON");
    file.extend_from_slice(&json);
    file.extend_from_slice(&(store.bytes.len() as u32).to_le_bytes());
    file.extend_from_slice(b"BIN\0");
    file.extend_from_slice(&store.bytes);
    file
}

/// Any model of the game as it was made, before a pose: each material an object. What has bones
/// comes with them.
pub fn model_parcel(vfs: &VirtualFs, path: &str) -> Result<Parcel, String> {
    if Body::is_one(&path.replace('\\', "/").to_ascii_lowercase())
        && let Ok(body) = Body::read(vfs, path, None)
    {
        return Ok(body.parcel(vfs));
    }
    let model = load_mdl(vfs, path).filter(|m| m.triangle_count() > 0).ok_or("The model cannot be read.")?;
    Ok(parcel_of(vfs, &model, path))
}

pub fn parcel_of(vfs: &VirtualFs, model: &MdlModel, path: &str) -> Parcel {
    let mut assets = Assets::default();
    let name = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".mdl").to_owned();
    let mut out = Parcel::default();
    let moving = model.bones.len() > 1;
    for sub in &model.submeshes {
        let corner = |v: &bck_formats::mdl::MdlVertex| {
            let bones = if moving { shares(v.bones.iter().map(|b| (u16::from(b.0), f32::from(b.1)))) } else { NO_BONES };
            Vertex { at: v.pos_src, normal: v.normal_src, uv: v.uv, object: 0, bones }
        };
        let mut triangles: Vec<[Vertex; 3]> = sub.vertices.chunks_exact(3).map(|t| [corner(&t[0]), corner(&t[1]), corner(&t[2])]).collect();
        // all the same way: a coat has an inside too, with the light of its outside
        let inside_out = triangles.iter().filter(|t| facing(**t) != **t).count() * 2 > triangles.len();
        if inside_out {
            triangles.iter_mut().for_each(|t| t.swap(1, 2));
        }
        let material = model_material(vfs, model, sub.material_index, 0);
        let at = out.looks.iter().position(|l: &Look| l.name == material).unwrap_or_else(|| {
            out.looks.push(Look::of(vfs, &mut assets, &material));
            out.looks.len() - 1
        });
        // the face and the eyes of a character can be taken alone; a chair is one thing
        let object = if moving { material.rsplit('/').next().unwrap_or(&material).to_owned() } else { name.clone() };
        match out.objects.iter_mut().find(|o| o.name == object) {
            Some(o) => o.parts.push((at, triangles)),
            None => out.objects.push(Object { name: object, parts: vec![(at, triangles)] }),
        }
    }
    if moving {
        out.bones = model.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent, place: b.from_model.inverse() }).collect();
    }
    out
}
