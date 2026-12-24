//! Opening a map or a single model.

use bck_formats::blse_patch::{KeyValues, is_worldspawn};
use bck_formats::bsp::{BspEntity, BspMap, BspWorldVertex, source_angles_matrix};
use bck_formats::mdl::MdlModel;
use bck_vfs::{BlseModInfo, VirtualFs};
use glam::{Mat4, Vec2, Vec3};
use std::path::Path;

use crate::assets::{ModelLook, StaticInstance, standing};
use crate::export::compose_map;
use crate::scene::{ProjectScene, SceneEntity, wanted_models};

/// Facts about what is open.
#[derive(Debug, Clone, Default)]
pub struct LoadedMap {
    /// The path inside the game (`maps/sm_hub_1.bsp`).
    pub name: String,
    pub is_model_preview: bool,
    pub world_triangles: usize,
    pub fixed_props: usize,
    pub blse_patches_applied: usize,
    /// Mod patch files that could not be applied.
    pub warnings: Vec<String>,
}

impl LoadedMap {
    /// `sm_hub_1`
    pub fn stem(&self) -> &str {
        Path::new(&self.name).file_stem().and_then(|s| s.to_str()).unwrap_or(&self.name)
    }
}

/// The walls of the map, kept to cut decals to them.
#[derive(Debug)]
pub struct DecalWalls(BspMap);

impl DecalWalls {
    pub(crate) fn decal(&self, at: Vec3, half: Vec2) -> Option<Vec<BspWorldVertex>> {
        self.0.build_decal(at, half)
    }
}

/// Where to put the camera for something new: what to look at and from how far.
pub type Framing = (Vec3, f32);

impl ProjectScene {
    /// Opens a map: its geometry, fixed props and entities, with every enabled mod's changes.
    pub fn load_bsp(&mut self, map_name: String, mut bsp: BspMap, vfs: Option<&VirtualFs>) -> Framing {
        let mods = vfs.map(VirtualFs::current_blse_mods).unwrap_or_default();
        self.load_entities(&map_name, std::mem::take(&mut bsp.entities), &mods);

        let (lightmap, meshes) = bsp.build_meshes();
        let statics = std::mem::take(&mut bsp.static_props);
        if let Some(vfs) = vfs {
            let (mut models, mut materials) = wanted_models(self.entities.values(), &self.class_models);
            models.extend(statics.iter().map(|p| ModelLook::plain(&p.model_name, p.skin)));
            materials.extend(meshes.iter().flat_map(|m| &m.batches).filter(|b| !b.tool).map(|b| b.material_name.clone()));
            self.assets.preload(vfs, &models, &materials);
        }
        self.assets.lightmap = Some(lightmap);
        let world_triangles = meshes.first().map_or(0, |m| m.vertices.len() / 3);
        for (i, mesh) in meshes.into_iter().enumerate() {
            let index = self.assets.add_brush_model(vfs, format!("*{i}"), mesh);
            self.brush_meshes.push(index);
        }
        if let Some(&world) = self.brush_meshes.first() {
            self.assets.statics.push(StaticInstance { mesh: world, transform: Mat4::IDENTITY });
        }
        let mut fixed_props = 0;
        for prop in statics {
            if let Some(mesh) = vfs.and_then(|v| self.assets.model(v, &ModelLook::plain(&prop.model_name, prop.skin))) {
                let turn = Mat4::from_mat3(source_angles_matrix(prop.angles_deg));
                let transform = Mat4::from_translation(prop.origin_src) * turn;
                self.assets.statics.push(StaticInstance { mesh, transform });
                fixed_props += 1;
            }
        }
        // only the wall geometry is needed from here on
        bsp.lighting = Vec::new();
        self.walls = Some(DecalWalls(bsp));
        self.refresh_shapes(vfs);

        self.loaded_map = Some(LoadedMap {
            world_triangles,
            fixed_props,
            ..self.loaded_map.take().unwrap_or_default()
        });
        let start = self.active_entities().find(|(_, e)| e.classname.eq_ignore_ascii_case("info_player_start"));
        match start {
            Some((_, e)) => (e.position + Vec3::Z * 48.0, 320.0),
            None => {
                let (lo, hi) = self.active_entities().fold(
                    (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                    |(lo, hi), (_, e)| (lo.min(e.position), hi.max(e.position)),
                );
                if lo.is_finite() { ((lo + hi) * 0.5, 1200.0) } else { (Vec3::ZERO, 1200.0) }
            }
        }
    }

    /// Opens only the objects of a map: enough to change and save them, not to look at them.
    pub(crate) fn load_entities(&mut self, map_name: &str, base: Vec<BspEntity>, mods: &[BlseModInfo]) {
        self.clear();
        let stem = Path::new(map_name).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        self.base_entities = base;
        let composed = compose_map(&self.base_entities, mods, stem);
        for tracked in composed.entities {
            if is_worldspawn(&tracked.properties) {
                continue; // BLSE cannot change it
            }
            let mut ent = SceneEntity::new(tracked.properties);
            ent.original_properties = Some(ent.properties.clone());
            ent.source = Some(tracked.source);
            self.entities.insert(ent);
        }
        self.loaded_map = Some(LoadedMap { name: map_name.to_owned(), blse_patches_applied: composed.patches_applied, warnings: composed.warnings, ..LoadedMap::default() });
    }

    /// Shows a single `.mdl` file.
    pub fn load_standalone_mdl(&mut self, path: String, model: &MdlModel, vfs: &VirtualFs) -> Framing {
        self.clear();
        let mut frame = (Vec3::ZERO, 100.0);
        let look = ModelLook { path: path.clone(), skin: 0, poses: standing() };
        self.assets.preload(vfs, std::slice::from_ref(&look), &[]);
        if let Some(mesh) = self.assets.model(vfs, &look) {
            self.assets.statics.push(StaticInstance { mesh, transform: Mat4::IDENTITY });
            let m = &self.assets.meshes[mesh];
            frame = ((m.min + m.max) * 0.5, ((m.max - m.min).length() * 1.3).clamp(12.0, 4000.0));
        }
        self.loaded_map = Some(LoadedMap {
            name: path,
            is_model_preview: true,
            world_triangles: model.triangle_count(),
            ..LoadedMap::default()
        });
        frame
    }

    /// A few boxes, for tests that need no game.
    pub fn demo() -> Self {
        let mut scene = Self::default();
        let ent = |class: &str, name: &str, origin: &str| -> KeyValues {
            [("classname", class), ("targetname", name), ("origin", origin)]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into()
        };
        for props in [
            ent("prop_dynamic", "street_lamp", "0 0 8"),
            ent("npc_VVampire", "jeanette", "-60 30 8"),
            ent("light_spot", "asylum_neon", "60 -40 40"),
        ] {
            let mut new = SceneEntity::new(props);
            new.original_properties = Some(new.properties.clone());
            scene.entities.insert(new);
        }
        scene.loaded_map = Some(LoadedMap { name: "maps/demo.bsp".into(), ..LoadedMap::default() });
        scene.list_generation = 1;
        scene.entity_generation = 1;
        scene
    }
}
