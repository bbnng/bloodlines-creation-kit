//! The open map: its entities, what is selected, and every edit with undo.

use std::collections::{HashMap, HashSet};

use bck_formats::blse_patch::KeyValues;
use bck_formats::bsp::{BspEntity, parse_entity_lump, source_angles_matrix, source_matrix_angles};
use bck_vfs::VirtualFs;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use slotmap::{Key, KeyData, SlotMap, new_key_type};

use crate::assets::{Assets, Batch, Blend, FIRST_POSE, Material, Mesh, ModelLook, standing};
use crate::export::EntitySource;
use crate::load::{DecalWalls, LoadedMap};

new_key_type! {
    pub struct SceneEntityId;
}

/// What an entity is, for colors, filters and the object lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Npc,
    Item,
    Prop,
    Door,
    Brush,
    Trigger,
    Light,
    Sound,
    Effect,
    Decal,
    Node,
    Spawn,
    Logic,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Npc,
        Kind::Item,
        Kind::Prop,
        Kind::Door,
        Kind::Brush,
        Kind::Trigger,
        Kind::Light,
        Kind::Sound,
        Kind::Effect,
        Kind::Decal,
        Kind::Node,
        Kind::Spawn,
        Kind::Logic,
        Kind::Other,
    ];

    pub fn of(classname: &str) -> Self {
        let c = classname.to_ascii_lowercase();
        let starts = |list: &[&str]| list.iter().any(|p| c.starts_with(p));
        if starts(&["npc_maker"]) {
            Kind::Spawn
        } else if starts(&["npc_"]) {
            Kind::Npc
        } else if starts(&["item_", "weapon_"]) {
            Kind::Item
        } else if c.contains("door") {
            Kind::Door
        } else if starts(&["prop_"]) {
            Kind::Prop
        } else if starts(&["trigger_"]) {
            Kind::Trigger
        } else if starts(&["light"]) {
            Kind::Light
        } else if starts(&["ambient_", "env_soundscape", "func_particle"]) {
            if c.starts_with("func_") { Kind::Effect } else { Kind::Sound }
        } else if starts(&["infodecal", "info_overlay"]) {
            Kind::Decal
        } else if starts(&["info_node", "info_hint", "intersting_place", "inspection_"]) {
            Kind::Node
        } else if starts(&["info_player", "info_landmark", "info_teleport", "point_teleport", "info_target"]) {
            Kind::Spawn
        } else if starts(&["env_", "move_rope", "keyframe_rope", "params_", "point_spotlight", "point_explosion"]) {
            Kind::Effect
        } else if starts(&["func_", "momentary_"]) {
            Kind::Brush
        } else if starts(&["logic_", "math_", "filter_", "game_", "events_", "phys_", "scripted_", "aiscripted_", "camera_", "point_", "path_"]) {
            Kind::Logic
        } else {
            Kind::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Npc => "Characters",
            Kind::Item => "Items",
            Kind::Prop => "Props",
            Kind::Door => "Doors",
            Kind::Brush => "Brush objects",
            Kind::Trigger => "Triggers",
            Kind::Light => "Lights",
            Kind::Sound => "Sounds",
            Kind::Effect => "Effects",
            Kind::Decal => "Decals",
            Kind::Node => "AI nodes",
            Kind::Spawn => "Spawn points",
            Kind::Logic => "Logic",
            Kind::Other => "Other",
        }
    }

    pub fn color(self) -> [f32; 3] {
        match self {
            Kind::Npc => [0.86, 0.22, 0.30],
            Kind::Item => [0.92, 0.55, 0.20],
            Kind::Prop => [0.38, 0.62, 0.86],
            Kind::Door => [0.55, 0.42, 0.30],
            Kind::Brush => [0.50, 0.55, 0.62],
            Kind::Trigger => [0.95, 0.45, 0.15],
            Kind::Light => [0.98, 0.84, 0.32],
            Kind::Sound => [0.30, 0.78, 0.80],
            Kind::Effect => [0.80, 0.50, 0.90],
            Kind::Decal => [0.70, 0.70, 0.55],
            Kind::Node => [0.35, 0.70, 0.38],
            Kind::Spawn => [0.24, 0.90, 0.45],
            Kind::Logic => [0.62, 0.40, 0.85],
            Kind::Other => [0.60, 0.58, 0.64],
        }
    }
}

/// What the viewport shows and the mouse can pick.
#[derive(Debug, Clone, PartialEq)]
pub struct Visibility {
    pub world: bool,
    pub fixed_props: bool,
    /// Boxes for things without a shape in the game (lights, sounds, logic).
    pub markers: bool,
    /// Trigger volumes and other shapes the player never sees.
    pub volumes: bool,
    pub hidden_kinds: HashSet<Kind>,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            world: true,
            fixed_props: true,
            markers: true,
            volumes: false,
            hidden_kinds: HashSet::from([Kind::Node]),
        }
    }
}

/// Which mesh an entity needs.
#[derive(Debug, Clone, PartialEq, Default)]
enum Shape {
    #[default]
    None,
    Brush(usize),
    Model(ModelLook),
    /// The decal is cut to the walls where it was placed, so its position is part of the shape.
    Decal(String, Vec3),
}

/// The part of an entity an edit can change.
#[derive(Debug, Clone, PartialEq)]
struct EntityState {
    properties: KeyValues,
    deleted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SceneEntity {
    pub properties: KeyValues,
    /// The saved state: as loaded or last exported (`None` for entities no file has).
    pub original_properties: Option<KeyValues>,
    /// Deleted entities stay in the list, so undo and the export still know them.
    pub deleted: bool,
    /// Where the entity comes from (`None` until a new one is exported).
    pub source: Option<EntitySource>,
    /// Hidden in the editor only.
    pub hidden: bool,
    // read from the properties
    pub classname: String,
    pub name: String,
    pub kind: Option<Kind>,
    pub position: Vec3,
    pub angles: Vec3,
    pub mesh: Option<usize>,
    shape: Shape,
}

impl SceneEntity {
    pub fn new(properties: KeyValues) -> Self {
        let mut ent = Self { properties, ..Self::default() };
        ent.read_properties();
        ent
    }

    pub fn kind(&self) -> Kind {
        self.kind.unwrap_or(Kind::Other)
    }

    /// The name scripts use, or the class if it has none.
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.classname } else { &self.name }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// Sets the first pair with this key, or adds one.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        match self.properties.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            Some((_, v)) => *v = value.into(),
            None => self.properties.push((key.to_owned(), value.into())),
        }
    }

    pub fn is_modified(&self) -> bool {
        !self.deleted && self.original_properties.as_ref() != Some(&self.properties)
    }

    /// World placement of the entity's mesh.
    pub fn transform(&self) -> Mat4 {
        match self.shape {
            Shape::Decal(..) => Mat4::from_translation(self.position),
            _ => Mat4::from_translation(self.position) * Mat4::from_mat3(source_angles_matrix(self.angles)),
        }
    }

    fn state(&self) -> EntityState {
        EntityState { properties: self.properties.clone(), deleted: self.deleted }
    }

    fn read_properties(&mut self) {
        self.classname = self.get("classname").unwrap_or_default().to_owned();
        self.name = self.get("targetname").unwrap_or_default().to_owned();
        self.kind = Some(Kind::of(&self.classname));
        self.position = self.get("origin").and_then(parse_vec3).unwrap_or(Vec3::ZERO);
        self.angles = self.get("angles").and_then(parse_vec3).unwrap_or(Vec3::ZERO);
    }

    fn place(&mut self, position: Vec3, angles: Vec3) {
        // Only what changed: rewriting the other one would round it and export a change nobody made.
        if position != self.position {
            self.set("origin", format_vec3(position, 2));
        }
        if angles != self.angles {
            self.set("angles", format_vec3(angles, 2));
        }
        self.read_properties(); // it is where the file will say, not a hair beside it
    }
}

pub fn parse_vec3(s: &str) -> Option<Vec3> {
    let mut parts = s.split_whitespace().map(|p| p.parse::<f32>().ok());
    Some(Vec3::new(parts.next()??, parts.next()??, parts.next()??))
}

/// `12.50 -3.00 0.00` -> `12.5 -3 0`
pub fn format_vec3(v: Vec3, decimals: usize) -> String {
    v.to_array()
        .map(|f| {
            let s = format!("{f:.decimals$}");
            let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
            if s == "-0" { "0".to_owned() } else { s.to_owned() }
        })
        .join(" ")
}

#[derive(Debug, Clone)]
struct Change {
    id: SceneEntityId,
    before: EntityState,
    after: EntityState,
}

#[derive(Debug, Clone)]
struct Edit {
    label: String,
    changes: Vec<Change>,
}

/// A move or rotation in progress.
#[derive(Debug, Clone)]
pub struct TransformDrag {
    items: Vec<(SceneEntityId, EntityState, Vec3, Vec3)>,
    pub pivot: Vec3,
}

#[derive(Debug, Default)]
pub struct ProjectScene {
    pub entities: SlotMap<SceneEntityId, SceneEntity>,
    /// Selected entities; the last one is the active one.
    selection: Vec<SceneEntityId>,
    pub loaded_map: Option<LoadedMap>,
    pub assets: Assets,
    /// Goes up with every visible change.
    pub entity_generation: u64,
    /// Goes up when entities appear, disappear or change their name or class.
    pub list_generation: u64,
    /// The map's own entities, before any mod: exports are built from these.
    pub(crate) base_entities: Vec<BspEntity>,
    pub(crate) brush_meshes: Vec<usize>,
    pub(crate) walls: Option<DecalWalls>,
    /// Models for classes that bring their own (from the entity definitions), lower case.
    pub class_models: HashMap<String, String>,
    undo_stack: Vec<Edit>,
    redo_stack: Vec<Edit>,
}

impl ProjectScene {
    // ------------------------------------------------------------------------- reading

    pub fn active_entities(&self) -> impl Iterator<Item = (SceneEntityId, &SceneEntity)> {
        self.entities.iter().filter(|(_, e)| !e.deleted)
    }

    pub fn get(&self, id: SceneEntityId) -> Option<&SceneEntity> {
        self.entities.get(id).filter(|e| !e.deleted)
    }

    /// The place of an entity in the opened map. It stays the same until the map is opened again.
    pub fn number_of(id: SceneEntityId) -> usize {
        (id.data().as_ffi() as u32 as usize).saturating_sub(1)
    }

    pub fn by_number(&self, number: usize) -> Option<SceneEntityId> {
        // entities are never taken out of the list, so every place is in its first use
        let id = SceneEntityId::from(KeyData::from_ffi(1 << 32 | (number as u64 + 1)));
        self.get(id).map(|_| id)
    }

    pub fn is_shown(&self, ent: &SceneEntity, show: &Visibility, selected: bool) -> bool {
        if ent.deleted || ent.hidden {
            return false;
        }
        if selected {
            return true;
        }
        if show.hidden_kinds.contains(&ent.kind()) {
            return false;
        }
        match ent.mesh.map(|m| self.assets.meshes[m].is_volume()) {
            Some(true) => show.volumes,
            Some(false) => true,
            None => show.markers,
        }
    }

    /// The box around an entity in the world.
    pub fn bounds(&self, ent: &SceneEntity) -> (Vec3, Vec3) {
        match ent.mesh {
            Some(m) => self.assets.meshes[m].bounds(&ent.transform()),
            None => (ent.position - Vec3::splat(MARKER_HALF), ent.position + Vec3::splat(MARKER_HALF)),
        }
    }

    /// The point an entity turns around and its gizmo sits on. Brush objects without an own origin
    /// are placed in world coordinates, so their middle is used.
    pub fn pivot(&self, ent: &SceneEntity) -> Vec3 {
        if ent.get("origin").is_none() && ent.mesh.is_some() {
            let (lo, hi) = self.bounds(ent);
            return (lo + hi) * 0.5;
        }
        ent.position
    }

    /// `(added, changed, removed)` compared with the saved state.
    pub fn pending_edit_counts(&self) -> (usize, usize, usize) {
        let mut n = (0, 0, 0);
        for ent in self.entities.values() {
            match (&ent.original_properties, ent.deleted) {
                (None, false) => n.0 += 1,
                (Some(o), false) if o != &ent.properties => n.1 += 1,
                (Some(_), true) => n.2 += 1,
                _ => {}
            }
        }
        n
    }

    pub fn has_unsaved_edits(&self) -> bool {
        self.pending_edit_counts() != (0, 0, 0)
    }

    // ----------------------------------------------------------------------- selection

    pub fn selection(&self) -> &[SceneEntityId] {
        &self.selection
    }

    pub fn selected(&self) -> Option<SceneEntityId> {
        self.selection.last().copied()
    }

    pub fn is_selected(&self, id: SceneEntityId) -> bool {
        self.selection.contains(&id)
    }

    pub fn select(&mut self, ids: impl IntoIterator<Item = SceneEntityId>) {
        let mut new: Vec<SceneEntityId> = Vec::new();
        for id in ids {
            if self.get(id).is_some() && !new.contains(&id) {
                new.push(id);
            }
        }
        if new != self.selection {
            self.selection = new;
            self.entity_generation += 1;
        }
    }

    /// Adds an entity to the selection, makes it the active one, or takes it out.
    pub fn toggle_selected(&mut self, id: SceneEntityId) {
        let mut ids = self.selection.clone();
        match ids.iter().position(|s| *s == id) {
            Some(i) if i + 1 == ids.len() => {
                ids.remove(i);
            }
            Some(i) => {
                ids.remove(i);
                ids.push(id);
            }
            None => ids.push(id),
        }
        self.select(ids);
    }

    pub fn set_hidden(&mut self, ids: &[SceneEntityId], hidden: bool) {
        for id in ids {
            if let Some(ent) = self.entities.get_mut(*id) {
                ent.hidden = hidden;
            }
        }
        self.entity_generation += 1;
    }

    /// Hides everything but the selection.
    pub fn isolate_selection(&mut self) {
        for (id, ent) in &mut self.entities {
            ent.hidden = !self.selection.contains(&id);
        }
        self.entity_generation += 1;
    }

    pub fn show_all(&mut self) {
        self.entities.values_mut().for_each(|e| e.hidden = false);
        self.entity_generation += 1;
    }

    // --------------------------------------------------------------------------- edits

    /// Changes entities and records one undo step. Returns false if nothing changed.
    pub fn edit(
        &mut self,
        label: impl Into<String>,
        ids: &[SceneEntityId],
        mut change: impl FnMut(&mut SceneEntity),
    ) -> bool {
        let mut changes = Vec::new();
        for &id in ids {
            let Some(ent) = self.entities.get_mut(id) else { continue };
            let before = ent.state();
            change(ent);
            let after = ent.state();
            if before != after {
                ent.read_properties();
                changes.push(Change { id, before, after });
            }
        }
        self.record(label.into(), changes)
    }

    fn record(&mut self, label: String, changes: Vec<Change>) -> bool {
        if changes.is_empty() {
            return false;
        }
        self.changed(changes.iter().any(|c| {
            let key = |s: &EntityState, k: &str| {
                s.properties.iter().find(|(p, _)| p.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone())
            };
            c.before.deleted != c.after.deleted
                || ["classname", "targetname"].iter().any(|k| key(&c.before, k) != key(&c.after, k))
        }));
        self.undo_stack.push(Edit { label, changes });
        self.redo_stack.clear();
        true
    }

    /// Makes everything `work` does one undo step.
    pub fn as_one<R>(&mut self, label: impl Into<String>, work: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.undo_stack.len();
        let done = work(self);
        if self.undo_stack.len() > before + 1 {
            let mut changes: Vec<Change> = Vec::new();
            for change in self.undo_stack.drain(before..).flat_map(|e| e.changes) {
                match changes.iter_mut().find(|c| c.id == change.id) {
                    Some(first) => first.after = change.after,
                    None => changes.push(change),
                }
            }
            self.undo_stack.push(Edit { label: label.into(), changes });
        }
        done
    }

    fn changed(&mut self, list: bool) {
        let entities = &self.entities;
        self.selection.retain(|id| entities.get(*id).is_some_and(|e| !e.deleted));
        self.entity_generation += 1;
        if list {
            self.list_generation += 1;
        }
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|e| e.label.as_str())
    }

    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo_stack.pop() else { return false };
        self.restore(&edit, |c| &c.before);
        self.redo_stack.push(edit);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo_stack.pop() else { return false };
        self.restore(&edit, |c| &c.after);
        self.undo_stack.push(edit);
        true
    }

    fn restore(&mut self, edit: &Edit, side: impl Fn(&Change) -> &EntityState) {
        for change in &edit.changes {
            if let Some(ent) = self.entities.get_mut(change.id) {
                let state = side(change);
                ent.properties.clone_from(&state.properties);
                ent.deleted = state.deleted;
                ent.read_properties();
            }
        }
        self.changed(true);
        self.select(edit.changes.iter().map(|c| c.id));
    }

    pub(crate) fn clear(&mut self) {
        self.entities.clear();
        self.base_entities.clear();
        self.brush_meshes.clear();
        self.walls = None;
        self.selection.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.assets.reset();
        self.entity_generation += 1;
        self.list_generation += 1;
    }

    /// Sets a property on entities. `index` picks the pair when the key exists several times
    /// (outputs) and only counts for a single entity.
    pub fn set_property(&mut self, ids: &[SceneEntityId], key: &str, value: &str, index: Option<usize>) -> bool {
        let key = key.trim();
        if key.is_empty() {
            return false;
        }
        let index = index.filter(|_| ids.len() == 1);
        self.edit(format!("Set {key}"), ids, |ent| {
            match index.and_then(|i| ent.properties.get_mut(i)) {
                Some((k, v)) if k.eq_ignore_ascii_case(key) => *v = value.to_owned(),
                _ => ent.set(key, value),
            }
        })
    }

    /// Adds a pair even if the key exists already (another output).
    pub fn add_property(&mut self, id: SceneEntityId, key: &str, value: &str) -> bool {
        self.edit(format!("Add {key}"), &[id], |ent| {
            ent.properties.push((key.trim().to_owned(), value.to_owned()));
        })
    }

    pub fn remove_property(&mut self, id: SceneEntityId, index: usize) -> bool {
        self.edit("Remove a property", &[id], |ent| {
            if ent.properties.get(index).is_some_and(|(k, _)| !k.eq_ignore_ascii_case("classname")) {
                ent.properties.remove(index);
            }
        })
    }

    pub fn delete_selected(&mut self) -> bool {
        let ids = self.selection.clone();
        self.edit(count_label("Delete", ids.len()), &ids, |ent| ent.deleted = true)
    }

    /// Whether an object of the game's map differs from it.
    pub fn differs_from_game(&self, id: SceneEntityId) -> bool {
        self.game_version(id).is_some_and(|own| self.get(id).is_some_and(|e| &e.properties != own))
    }

    fn game_version(&self, id: SceneEntityId) -> Option<&KeyValues> {
        match self.get(id)?.source.as_ref()? {
            crate::export::EntitySource::Map(i) => self.base_entities.get(*i).map(|e| &e.properties),
            _ => None,
        }
    }

    /// Gives the selected objects back what the game's own map says about them.
    pub fn reset_selected(&mut self) -> bool {
        let ids: Vec<SceneEntityId> = self.selection.iter().copied().filter(|id| self.differs_from_game(*id)).collect();
        let mut own: Vec<KeyValues> = ids.iter().filter_map(|id| self.game_version(*id).cloned()).rev().collect();
        self.edit("Back to the game's version", &ids, |ent| ent.properties = own.pop().unwrap_or_default())
    }

    /// Adds new entities as one undo step and selects them.
    pub fn insert(&mut self, label: impl Into<String>, new: Vec<KeyValues>) -> Vec<SceneEntityId> {
        let mut changes = Vec::new();
        for properties in new {
            let ent = SceneEntity::new(properties);
            let after = ent.state();
            let before = EntityState { deleted: true, ..after.clone() };
            changes.push(Change { id: self.entities.insert(ent), before, after });
        }
        let ids: Vec<SceneEntityId> = changes.iter().map(|c| c.id).collect();
        self.record(label.into(), changes);
        self.select(ids.iter().copied());
        ids
    }

    pub fn spawn(&mut self, classname: &str, position: Vec3, extra: &[(&str, &str)]) -> SceneEntityId {
        let mut properties: KeyValues = vec![
            ("classname".into(), classname.into()),
            ("origin".into(), format_vec3(position, 2)),
            ("angles".into(), "0 0 0".into()),
        ];
        properties.retain(|(k, _)| !extra.iter().any(|e| e.0.eq_ignore_ascii_case(k)));
        properties.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        self.insert(format!("Add {classname}"), vec![properties])[0]
    }

    /// Copies the selection. Names become unique, and links between the copies follow.
    pub fn duplicate_selected(&mut self, offset: Vec3) -> Vec<SceneEntityId> {
        let copies: Vec<KeyValues> = self
            .selection
            .iter()
            .filter_map(|id| self.get(*id))
            .map(|e| e.properties.clone())
            .collect();
        self.insert_copies(count_label("Duplicate", copies.len()), copies, offset)
    }

    /// The selection as text, in the format map tools use (`entity { "key" "value" }`).
    pub fn copy_text(&self) -> String {
        let mut out = String::new();
        for ent in self.selection.iter().filter_map(|id| self.get(*id)) {
            out.push_str("entity\n{\n");
            for (k, v) in &ent.properties {
                out.push_str(&format!("\t\"{k}\" \"{v}\"\n"));
            }
            out.push_str("}\n");
        }
        out
    }

    /// Adds entities from text; `at` moves their middle there, `None` keeps their places.
    pub fn paste_text(&mut self, text: &str, at: Option<Vec3>) -> Vec<SceneEntityId> {
        let new: Vec<KeyValues> = parse_entity_lump(text)
            .into_iter()
            .map(|e| e.properties)
            .filter(|p| p.iter().any(|(k, _)| k.eq_ignore_ascii_case("classname")))
            .filter(|p| !bck_formats::blse_patch::is_worldspawn(p))
            .collect();
        let places: Vec<Vec3> = new
            .iter()
            .filter_map(|p| p.iter().find(|(k, _)| k.eq_ignore_ascii_case("origin")))
            .filter_map(|(_, v)| parse_vec3(v))
            .collect();
        let offset = match at {
            Some(at) if !places.is_empty() => at - places.iter().sum::<Vec3>() / places.len() as f32,
            _ => Vec3::ZERO,
        };
        self.insert_copies(count_label("Paste", new.len()), new, offset)
    }

    fn insert_copies(&mut self, label: String, mut new: Vec<KeyValues>, offset: Vec3) -> Vec<SceneEntityId> {
        let mut taken: HashSet<String> = self.active_entities().map(|(_, e)| e.name.to_ascii_lowercase()).collect();
        let mut renamed: HashMap<String, String> = HashMap::new();
        for ent in &new {
            for (k, v) in ent {
                let old = v.to_ascii_lowercase();
                if k.eq_ignore_ascii_case("targetname") && !v.is_empty() && !renamed.contains_key(&old) && taken.contains(&old) {
                    let stem = v.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_');
                    let stem = if stem.is_empty() { v } else { stem };
                    let name = (1..).map(|i| format!("{stem}_{i}")).find(|n| !taken.contains(&n.to_ascii_lowercase()));
                    let name = name.expect("some number is free");
                    taken.insert(name.to_ascii_lowercase());
                    renamed.insert(old, name);
                }
            }
        }
        for ent in &mut new {
            for (k, v) in ent.iter_mut() {
                if k.eq_ignore_ascii_case("origin")
                    && offset != Vec3::ZERO
                    && let Some(p) = parse_vec3(v)
                {
                    *v = format_vec3(p + offset, 2);
                }
                if k.eq_ignore_ascii_case("classname") {
                    continue;
                }
                // a name on its own (parentname...) or the target of an output (`door,Open,,0,-1`)
                let (first, rest) = v.split_at(v.find(',').unwrap_or(v.len()));
                if let Some(name) = renamed.get(&first.to_ascii_lowercase()) {
                    *v = format!("{name}{rest}");
                }
            }
        }
        self.insert(label, new)
    }

    // ---------------------------------------------------------------- moving and turning

    pub fn begin_transform(&self) -> Option<TransformDrag> {
        let active = self.get(self.selected()?)?;
        Some(TransformDrag {
            pivot: self.pivot(active),
            items: self
                .selection
                .iter()
                .filter_map(|id| self.get(*id).map(|e| (*id, e.state(), e.position, e.angles)))
                .collect(),
        })
    }

    /// Shows the drag at `offset` and `turn` (around the active entity), measured from its start.
    pub fn update_transform(&mut self, drag: &TransformDrag, offset: Vec3, turn: Quat) {
        for (id, _, position, angles) in &drag.items {
            let Some(ent) = self.entities.get_mut(*id) else { continue };
            if turn == Quat::IDENTITY {
                ent.place(*position + offset, *angles);
            } else {
                let place = drag.pivot + turn * (*position - drag.pivot) + offset;
                let turned = Mat3::from_quat(turn) * source_angles_matrix(*angles);
                let place = if place.distance(*position) < 1e-3 { *position } else { place };
                ent.place(place, source_matrix_angles(turned));
            }
        }
        self.entity_generation += 1;
    }

    pub fn finish_transform(&mut self, drag: TransformDrag, label: &str) -> bool {
        let mut changes = Vec::new();
        for (id, before, position, angles) in drag.items {
            let Some(ent) = self.entities.get_mut(id) else { continue };
            if ent.position.distance(position) < 1e-3 && ent.angles.distance(angles) < 1e-3 {
                ent.properties = before.properties; // back where it was: no edit
                ent.read_properties();
                continue;
            }
            changes.push(Change { id, before, after: ent.state() });
        }
        self.entity_generation += 1;
        self.record(count_label(label, changes.len()), changes)
    }

    pub fn cancel_transform(&mut self, drag: TransformDrag) {
        for (id, before, ..) in drag.items {
            if let Some(ent) = self.entities.get_mut(id) {
                ent.properties = before.properties;
                ent.read_properties();
            }
        }
        self.entity_generation += 1;
    }

    /// Moves every selected entity straight down onto what is below it.
    pub fn drop_to_floor(&mut self) -> bool {
        let mut places: HashMap<SceneEntityId, f32> = HashMap::new();
        for &id in &self.selection {
            let Some(ent) = self.get(id) else { continue };
            let pivot = self.pivot(ent);
            // characters stand on their origin; other things rest on their lowest point
            let foot = match ent.kind() {
                Kind::Npc | Kind::Spawn => pivot.z,
                _ => self.bounds(ent).0.z,
            };
            if let Some(floor) = self.floor_below(pivot + Vec3::Z, &self.selection) {
                places.insert(id, floor - foot);
            }
        }
        let count = places.len();
        let mut changes = Vec::new();
        for (id, dz) in places {
            let Some(ent) = self.entities.get_mut(id) else { continue };
            let before = ent.state();
            ent.place(ent.position + Vec3::Z * dz, ent.angles);
            let after = ent.state();
            if dz.abs() > 0.01 && before != after {
                changes.push(Change { id, before, after });
            }
        }
        self.record(count_label("Drop to floor", count), changes)
    }

    // --------------------------------------------------------------------------- shapes

    /// Decals are cut to the walls anew: their pictures or sizes are other ones.
    pub fn cut_decals_again(&mut self) {
        self.entities.values_mut().filter(|e| matches!(e.shape, Shape::Decal(..))).for_each(|e| e.shape = Shape::None);
    }

    /// Finds the mesh for every entity whose model, skin or decal changed. Call it after edits.
    pub fn refresh_shapes(&mut self, vfs: Option<&VirtualFs>) {
        for ent in self.entities.values_mut() {
            let shape = shape_of(ent, &self.class_models);
            if shape == ent.shape {
                continue;
            }
            ent.mesh = match (&shape, vfs) {
                (Shape::Brush(n), _) => self.brush_meshes.get(*n).copied(),
                (Shape::Model(look), Some(vfs)) => self.assets.model(vfs, look),
                (Shape::Decal(texture, at), Some(vfs)) => {
                    let material = self.assets.material(vfs, texture);
                    let half = material.texture.map(|t| self.assets.texture_size(t) * material.decal_scale.clamp(0.02, 8.0) * 0.5);
                    let half = half.unwrap_or(Vec2::splat(16.0));
                    self.walls.as_ref().and_then(|w| w.decal(*at, half)).map(|vertices| {
                        let batch = Batch {
                            first_vertex: 0,
                            vertex_count: vertices.len() as u32,
                            material: Material { blend: Blend::Decal, ..material },
                            color: [0.8, 0.8, 0.8],
                        };
                        self.assets.add_mesh(Mesh {
                            name: texture.clone(),
                            vertices,
                            batches: vec![batch],
                            ..Mesh::default()
                        })
                    })
                }
                _ => None,
            };
            ent.shape = shape;
            self.entity_generation += 1;
        }
    }
}

pub const MARKER_HALF: f32 = 4.0;

fn shape_of(ent: &SceneEntity, class_models: &HashMap<String, String>) -> Shape {
    if ent.kind() == Kind::Decal {
        return match ent.get("texture").or(ent.get("material")) {
            Some(t) if !t.is_empty() => Shape::Decal(t.to_owned(), ent.position),
            _ => Shape::None,
        };
    }
    let class_model = || class_models.get(&ent.classname.to_ascii_lowercase()).map(String::as_str);
    let model = ent.get("model").filter(|m| !m.is_empty()).or_else(class_model).unwrap_or_default();
    if let Some(n) = model.strip_prefix('*').and_then(|n| n.parse().ok()) {
        return Shape::Brush(n);
    }
    if model.to_ascii_lowercase().ends_with(".mdl") {
        let skin = ent.get("skin").and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        return Shape::Model(ModelLook { path: model.to_owned(), skin, poses: poses_of(ent) });
    }
    Shape::None
}

/// The animations that show how an entity stands in the map, best first.
fn poses_of(ent: &SceneEntity) -> Vec<String> {
    let set = |key: &str| ent.get(key).map(str::trim).filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("none"));
    let chosen = set("LoopSequence").or(set("demo_sequence"));
    let mut poses: Vec<String> = chosen.map(str::to_owned).into_iter().collect();
    if ent.kind() == Kind::Npc {
        poses.extend(set("default_disposition").map(|mood| format!("Stance_{mood}_Idle_1")));
        poses.extend(standing());
    } else {
        poses.push(FIRST_POSE.to_owned());
    }
    poses
}

/// The models entities need, to load them all at once.
pub(crate) fn wanted_models<'a>(
    entities: impl Iterator<Item = &'a SceneEntity>,
    class_models: &HashMap<String, String>,
) -> (Vec<ModelLook>, Vec<String>) {
    let (mut models, mut decals) = (Vec::new(), Vec::new());
    for ent in entities {
        match shape_of(ent, class_models) {
            Shape::Model(look) => models.push(look),
            Shape::Decal(texture, _) => decals.push(texture),
            _ => {}
        }
    }
    (models, decals)
}

fn count_label(what: &str, n: usize) -> String {
    if n == 1 { what.to_owned() } else { format!("{what} ({n})") }
}
