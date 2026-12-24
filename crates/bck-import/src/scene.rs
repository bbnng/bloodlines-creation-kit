//! The model as the editor draws it, before the game has it.

use bck_formats::bsp::BspWorldVertex;
use bck_project::ProjectScene;
use bck_project::assets::{Batch, Blend, MapTexture, Material, Mesh, StaticInstance, VtfFormat};
use glam::{Mat4, Vec2, Vec3};
use image::imageops::{FilterType, resize};

use crate::body::{Body, Fitted};
use crate::read::{Source, Vertex};
use crate::texture::{has_holes, plain};
use crate::weapon::{Hold, Weapon};

/// Enough for a small picture.
const SIDE: u32 = 256;

pub fn scene_of(source: &Source) -> ProjectScene {
    drawn(source, &source.parts, |v| (v.at, v.normal))
}

fn drawn(source: &Source, parts: &[(usize, Vec<[Vertex; 3]>)], place: impl Fn(&Vertex) -> (Vec3, Vec3)) -> ProjectScene {
    let mut scene = ProjectScene::default();
    let mut mesh = Mesh { name: "import".into(), ..Mesh::default() };
    for (at, triangles) in parts {
        let m = &source.materials[*at];
        let picture = m.picture.as_ref().and_then(|p| p.open().ok()).unwrap_or_else(|| plain(m.color));
        let small = resize(&picture, SIDE, SIDE, FilterType::Triangle);
        let blend = if m.see_through && has_holes(&small) { Blend::Cutout } else { Blend::Opaque };
        scene.assets.textures.push(MapTexture { width: SIDE, height: SIDE, format: VtfFormat::Rgba8888, mips: vec![small.into_raw()] });
        mesh.batches.push(Batch {
            first_vertex: mesh.vertices.len() as u32,
            vertex_count: triangles.len() as u32 * 3,
            material: Material { texture: Some(scene.assets.textures.len() - 1), blend, ..Material::default() },
            color: [0.52, 0.50, 0.54],
        });
        mesh.vertices.extend(triangles.iter().flatten().map(|v| {
            let (pos, normal) = place(v);
            BspWorldVertex { pos, normal, uv: v.uv, lm_uv: Vec2::ZERO, color: [0.72, 0.70, 0.74], second: 0.0 }
        }));
    }
    let mesh = scene.assets.add_mesh(mesh.finish());
    scene.assets.statics.push(StaticInstance { mesh, transform: Mat4::IDENTITY });
    scene
}

/// A new shape in the place of an old one, which is there like a ghost.
pub fn look_scene(source: &Source, weapon: &Weapon, hold: &Hold, old: bool) -> ProjectScene {
    let mut scene = scene_of(source);
    // a blade lies on its side here: the picture is wider than high
    let lying = if weapon.gun { Mat4::IDENTITY } else { Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2) };
    scene.assets.statics[0].transform = lying * Mat4::from(hold.place());
    if old {
        ghost(&mut scene, weapon.shape.iter().flat_map(|s| s.2.iter().flatten()).map(|v| (v.at, v.normal)), lying);
    }
    scene
}

fn ghost(scene: &mut ProjectScene, corners: impl Iterator<Item = (Vec3, Vec3)>, transform: Mat4) {
    scene.assets.textures.push(MapTexture { width: 1, height: 1, format: VtfFormat::Rgba8888, mips: vec![vec![120, 170, 230, 90]] });
    let material = Material { texture: Some(scene.assets.textures.len() - 1), blend: Blend::Translucent, ..Material::default() };
    let mut mesh = Mesh { name: "old".into(), ..Mesh::default() };
    mesh.vertices.extend(corners.map(|(pos, normal)| BspWorldVertex { pos, normal, uv: Vec2::ZERO, lm_uv: Vec2::ZERO, color: [0.72, 0.70, 0.74], second: 0.0 }));
    mesh.batches.push(Batch { first_vertex: 0, vertex_count: mesh.vertices.len() as u32, material, color: [0.52, 0.50, 0.54] });
    let mesh = scene.assets.add_mesh(mesh);
    scene.assets.statics.push(StaticInstance { mesh, transform });
}

/// A new body as it stands in the game, and the old one like a ghost.
pub fn body_scene(source: &Source, body: &Body, fitted: &Fitted, old: bool) -> ProjectScene {
    let mut scene = drawn(source, &fitted.shown, |v| body.standing(v));
    if old {
        let all: Vec<_> = body.triangles().flatten().map(|v| body.standing(&v)).collect();
        ghost(&mut scene, all.into_iter(), Mat4::IDENTITY);
    }
    scene
}
