//! Saving into a BLSE mod folder without losing anything that is already there.
//!
//! **Maps.** The editor owns one marked section at the end of `blse/maps/<map>.txt` and rebuilds it
//! on every export from the original map, so it always holds *all* of the mod's edits. Whatever
//! stands above the section (patches written by hand) is never touched.
//!
//! **Dialogue.** `blse/merge/dlg/...` holds one row per changed line; an export updates the rows
//! that were edited and leaves the others. A conversation the mod made itself is a whole file at
//! `dlg/...` in the mod, edited in place.
//!
//! Both read the result back the way BLSE does and compare it with what the editor shows before
//! anything is written.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use bck_formats::blse_patch::{
    BlseMapPatch, HasKeyValues, KeyValues, ModifyBlock, PatchOp, entity_matches, is_worldspawn,
    is_writable, missing_from, same_pairs,
};
use bck_formats::bsp::BspEntity;
use bck_formats::dlg::{self, DlgFile, DlgRow};
use bck_formats::text;
use bck_vfs::{BlseModInfo, VfsSource, VirtualFs};

use crate::data_files::with_ends;
use crate::mod_files::{
    ExportReport, clean_mod_folder, create_mod_ini, encode, mods_with, read_text, split_section, switched_off_note,
    with_section, write_file,
};
use crate::scene::{ProjectScene, SceneEntityId};

/// Where an entity comes from. This keeps an entity recognisable after it was moved, renamed or
/// saved, and tells the exporter which file it has to be written against.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntitySource {
    /// Position in the map's own entity list.
    Map(usize),
    /// The n-th `add:` block of a mod's patch file (counted separately for the hand-written part
    /// and the editor's section). `folder` is lower case.
    Mod {
        folder: String,
        by_editor: bool,
        index: usize,
    },
    /// Made in this session and not saved yet.
    New(SceneEntityId),
}

#[derive(Debug, Clone)]
pub(crate) struct Tracked {
    pub source: EntitySource,
    pub properties: KeyValues,
}

impl HasKeyValues for Tracked {
    fn key_values(&self) -> &KeyValues {
        &self.properties
    }
    fn key_values_mut(&mut self) -> &mut KeyValues {
        &mut self.properties
    }
}

// -------------------------------------------------------------------------------------- maps

fn map_patch_path(mod_dir: &Path, map_stem: &str) -> PathBuf {
    mod_dir.join("blse").join("maps").join(format!("{map_stem}.txt"))
}

struct PatchFile {
    /// Everything above the editor's section, exactly as it is in the file.
    hand_text: String,
    hand: BlseMapPatch,
    editor: BlseMapPatch,
}

impl PatchFile {
    fn parse(text: &str) -> Result<Self, String> {
        BlseMapPatch::parse(text)?; // the whole file: this is what BLSE accepts or skips
        let (hand_text, editor_text) = split_section(text);
        Ok(Self {
            hand: BlseMapPatch::parse(hand_text)?,
            editor: BlseMapPatch::parse(editor_text)?,
            hand_text: hand_text.to_owned(),
        })
    }

    fn read(path: &Path) -> Result<Option<Self>, String> {
        let Some(text) = read_text(path)? else {
            return Ok(None);
        };
        Self::parse(&text)
            .map(Some)
            .map_err(|e| format!("`{}`: {e}", path.display()))
    }

    fn apply(&self, folder: &str, entities: &mut Vec<Tracked>) -> usize {
        apply_tracked(&self.hand, folder, false, entities)
            + apply_tracked(&self.editor, folder, true, entities)
    }
}

fn apply_tracked(
    patch: &BlseMapPatch,
    folder: &str,
    by_editor: bool,
    entities: &mut Vec<Tracked>,
) -> usize {
    let folder = folder.to_ascii_lowercase();
    let mut index = 0;
    patch.apply(entities, |properties| {
        let source = EntitySource::Mod {
            folder: folder.clone(),
            by_editor,
            index,
        };
        index += 1;
        Tracked { source, properties }
    })
}

pub(crate) struct ComposedMap {
    pub entities: Vec<Tracked>,
    pub patches_applied: usize,
    pub warnings: Vec<String>,
}

/// The map's entities as the game builds them: the map's own, then every enabled mod's patch.
pub(crate) fn compose_map(base: &[BspEntity], mods: &[BlseModInfo], map_stem: &str) -> ComposedMap {
    let mut out = ComposedMap {
        entities: base
            .iter()
            .enumerate()
            .map(|(i, e)| Tracked {
                source: EntitySource::Map(i),
                properties: e.properties.clone(),
            })
            .collect(),
        patches_applied: 0,
        warnings: Vec::new(),
    };
    for m in mods.iter().filter(|m| m.enabled) {
        match PatchFile::read(&map_patch_path(&m.path, map_stem)) {
            Ok(Some(file)) => out.patches_applied += file.apply(&m.folder_name, &mut out.entities),
            Ok(None) => {}
            Err(e) => out.warnings.push(format!("Patch skipped, as BLSE will do: {e}")),
        }
    }
    out
}

/// The map before any mod and after each of them, with each mod's operations on it.
pub(crate) fn map_steps(base: &[BspEntity], mods: &[BlseModInfo], map_stem: &str) -> (Vec<Vec<Tracked>>, Vec<Vec<PatchOp>>) {
    let mut states = vec![compose_map(base, &[], map_stem).entities];
    let mut ops = Vec::new();
    for m in mods {
        let mut now = states[states.len() - 1].clone();
        let file = PatchFile::read(&map_patch_path(&m.path, map_stem)).ok().flatten(); // BLSE skips a broken one
        if let Some(file) = &file {
            file.apply(&m.folder_name, &mut now);
        }
        ops.push(file.map(|f| f.hand.ops.into_iter().chain(f.editor.ops).collect()).unwrap_or_default());
        states.push(now);
    }
    (states, ops)
}

fn find<'a>(list: &'a [Tracked], source: &EntitySource) -> Option<&'a Tracked> {
    list.iter().find(|t| &t.source == source)
}

/// A `match:` that fits only `list[at]`, starting with the keys a person would pick.
/// `None` if another entity has all the same pairs.
fn unique_match(list: &[Tracked], at: usize) -> Option<KeyValues> {
    let pairs = &list[at].properties;
    let first = |key: &str| pairs.iter().find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty());
    let mut picked: KeyValues = ["classname", "targetname", "origin"]
        .iter()
        .filter_map(|k| first(k).cloned())
        .collect();
    let mut others: Vec<&Tracked> = list
        .iter()
        .enumerate()
        .filter(|(i, t)| *i != at && entity_matches(&t.properties, &picked))
        .map(|(_, t)| t)
        .collect();
    for pair in pairs {
        if others.is_empty() {
            break;
        }
        let narrowed: Vec<&Tracked> = others
            .iter()
            .copied()
            .filter(|t| entity_matches(&t.properties, &vec![pair.clone()]))
            .collect();
        if narrowed.len() < others.len() {
            picked.push(pair.clone());
            others = narrowed;
        }
    }
    (others.is_empty() && !picked.is_empty()).then_some(picked)
}

/// The operations that turn `from` into `to`, and the sources of the entities they add, in order.
fn build_ops(from: &[Tracked], to: &[Tracked]) -> (Vec<PatchOp>, Vec<EntitySource>) {
    let mut ops = Vec::new();
    let mut now = from.to_vec(); // what BLSE has after the operations so far
    let mut adds: Vec<&Tracked> = Vec::new();
    for old in from {
        let wanted = find(to, &old.source);
        if wanted.is_some_and(|w| same_pairs(&w.properties, &old.properties)) {
            continue;
        }
        let Some(at) = now.iter().position(|t| t.source == old.source) else {
            continue; // already taken out with its twin
        };
        if is_worldspawn(&old.properties) {
            continue; // BLSE never changes it; the check before writing reports this
        }
        match (unique_match(&now, at), wanted) {
            (Some(match_kvs), Some(w)) => {
                let block = ModifyBlock {
                    match_kvs,
                    ..ModifyBlock::between(&now[at].properties, &w.properties)
                };
                block.apply(&mut now[at].properties);
                ops.push(PatchOp::Modify(block));
            }
            (Some(match_kvs), None) => {
                now.remove(at);
                ops.push(PatchOp::Filter(match_kvs));
            }
            (None, _) => {
                // Some maps have entities that are equal in every pair. BLSE cannot pick one of
                // them, so all of them go and the ones to keep are added back.
                let all = now[at].properties.clone();
                now.retain(|t| {
                    let hit = entity_matches(&t.properties, &all);
                    if hit {
                        adds.extend(find(to, &t.source));
                    }
                    !hit
                });
                ops.push(PatchOp::Filter(all));
            }
        }
    }
    adds.extend(to.iter().filter(|t| find(from, &t.source).is_none()));
    ops.extend(adds.iter().map(|t| PatchOp::Add(t.properties.clone())));
    (ops, adds.iter().map(|t| t.source.clone()).collect())
}

/// Same entities, in any order.
fn same_entities(a: &[Tracked], b: &[Tracked]) -> bool {
    let canonical = |list: &[Tracked]| -> Vec<KeyValues> {
        let mut out: Vec<KeyValues> = list
            .iter()
            .map(|t| {
                let mut p: KeyValues = t
                    .properties
                    .iter()
                    .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
                    .collect();
                p.sort();
                p
            })
            .collect();
        out.sort();
        out
    };
    canonical(a) == canonical(b)
}

/// Repeats on `target` the change from `before` to `after`.
fn carry_over(target: &mut KeyValues, before: &KeyValues, after: &KeyValues) {
    if same_pairs(target, before) {
        target.clone_from(after);
        return;
    }
    let mut added = missing_from(after, before);
    for gone in missing_from(before, after) {
        let same_key = |k: &str| k.eq_ignore_ascii_case(&gone.0);
        let at = target
            .iter()
            .position(|p| same_key(&p.0) && p.1 == gone.1)
            .or_else(|| {
                // the other mod gave the key another value: the edit still means this key
                let mut hits = target.iter().enumerate().filter(|(_, p)| same_key(&p.0));
                hits.next().filter(|_| hits.next().is_none()).map(|(i, _)| i)
            });
        let Some(at) = at else { continue };
        match added.iter().position(|p| same_key(&p.0)) {
            Some(i) => target[at] = added.remove(i),
            None => {
                target.remove(at);
            }
        }
    }
    target.extend(added);
}

impl ProjectScene {
    /// Saves the pending entity edits into `<mod>/blse/maps/<map>.txt`, together with everything
    /// that mod already changes on this map.
    pub fn export_blse_map_patch(
        &mut self,
        game_root: &Path,
        mod_folder: &str,
    ) -> Result<ExportReport, String> {
        let map_name = self
            .loaded_map
            .as_ref()
            .filter(|m| !m.is_model_preview)
            .map(|m| m.name.clone())
            .ok_or("Load a .bsp map before exporting a BLSE map patch.")?;
        let map_stem = Path::new(&map_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("The map has no usable name.")?
            .to_ascii_lowercase();
        let folder = clean_mod_folder(mod_folder)?;
        if self.pending_edit_counts() == (0, 0, 0) {
            return Err("No entity edits to export yet.".into());
        }

        let (mods, at) = mods_with(game_root, folder)?;
        let target = &mods[at];
        let own = target.folder_name.to_ascii_lowercase();
        let path = map_patch_path(&target.path, &map_stem);
        let old_file = PatchFile::read(&path)
            .map_err(|e| format!("{e}. BLSE cannot read this file either; fix it, then export again. Nothing was saved."))?;

        // The entities before this mod, after its hand-written part, and after its last export.
        let before_mod = compose_map(&self.base_entities, &mods[..at], &map_stem).entities;
        let mut before_section = before_mod.clone();
        let mut wanted;
        match &old_file {
            Some(file) => {
                apply_tracked(&file.hand, &own, false, &mut before_section);
                wanted = before_section.clone();
                apply_tracked(&file.editor, &own, true, &mut wanted);
            }
            None => wanted = before_section.clone(),
        }

        // Put this session's edits on top.
        let mut saved: Vec<SceneEntityId> = Vec::new();
        let mut unreachable: Vec<&EntitySource> = Vec::new();
        for (id, ent) in &self.entities {
            let edited = match &ent.original_properties {
                Some(original) => ent.deleted || original != &ent.properties,
                None => !ent.deleted,
            };
            if !edited {
                continue;
            }
            if !ent.deleted {
                for (k, v) in &ent.properties {
                    if !is_writable(k) || !is_writable(v) {
                        return Err(format!(
                            "`{}`: `{k}` = `{v}` contains a quote or line break that a map patch cannot hold. Nothing was saved.",
                            ent.label()
                        ));
                    }
                }
            }
            let source = ent.source.clone().unwrap_or(EntitySource::New(id));
            let place = wanted.iter().position(|t| t.source == source);
            match (&ent.original_properties, place) {
                (Some(_), Some(i)) if ent.deleted => {
                    wanted.remove(i);
                }
                (Some(original), Some(i)) => {
                    carry_over(&mut wanted[i].properties, original, &ent.properties);
                }
                (Some(_), None) => {
                    unreachable.extend(&ent.source);
                    continue;
                }
                (None, Some(i)) => wanted[i].properties.clone_from(&ent.properties),
                (None, None) => wanted.push(Tracked {
                    source,
                    properties: ent.properties.clone(),
                }),
            }
            saved.push(id);
        }

        let mut notes: Vec<String> = Vec::new();
        if !unreachable.is_empty() {
            let owners: BTreeSet<&str> = unreachable
                .iter()
                .filter_map(|s| match s {
                    EntitySource::Mod { folder, .. } if *folder != own => Some(folder.as_str()),
                    _ => None,
                })
                .collect();
            notes.push(if owners.is_empty() {
                format!(
                    "{} edit(s) were not saved: the mod files changed since the map was loaded. Reload the map and repeat them.",
                    unreachable.len()
                )
            } else {
                format!(
                    "{} edit(s) were not saved: those entities are changed by {}, which loads after `{}`. Move your mod below it in loadorder.txt, or save them into that mod.",
                    unreachable.len(),
                    owners.into_iter().collect::<Vec<_>>().join(", "),
                    target.folder_name
                )
            });
        }
        if saved.is_empty() {
            return Err(notes.join(" "));
        }

        // Write the section, read the file back as BLSE will, and compare.
        let (ops, added) = build_ops(&before_section, &wanted);
        let hand_text = old_file.map(|f| f.hand_text).unwrap_or_default();
        let file_text = with_section(&hand_text, &BlseMapPatch { ops }.to_text());

        let mut check = before_mod;
        PatchFile::parse(&file_text)?.apply(&own, &mut check);
        if !same_entities(&check, &wanted) {
            return Err("The exported patch would not give the map you see here, so nothing was saved. Please report this as a bug.".into());
        }
        let bytes = encode("in an entity's values", &file_text)?;
        write_file(&path, &bytes)?;
        create_mod_ini(game_root, target)?;

        // From here on these edits are the saved state. The section was numbered anew.
        let numbered: HashMap<EntitySource, EntitySource> = added
            .into_iter()
            .enumerate()
            .map(|(index, old)| {
                let folder = own.clone();
                (old, EntitySource::Mod { folder, by_editor: true, index })
            })
            .collect();
        for (id, ent) in &mut self.entities {
            let source = ent.source.clone().unwrap_or(EntitySource::New(id));
            if let Some(new) = numbered.get(&source) {
                ent.source = Some(new.clone());
            } else if matches!(&source, EntitySource::Mod { folder, by_editor: true, .. } if *folder == own) {
                ent.source = None; // its `add:` block is gone
            }
        }
        for id in &saved {
            let ent = &mut self.entities[*id];
            ent.original_properties = (!ent.deleted).then(|| ent.properties.clone());
        }
        self.entity_generation += 1;

        if let Some(note) = switched_off_note(target) {
            notes.push(note);
        } else {
            let in_game = compose_map(&self.base_entities, &mods, &map_stem).entities;
            let overridden = saved
                .iter()
                .map(|id| &self.entities[*id])
                .filter(|e| !e.deleted)
                .filter(|e| {
                    !e.source
                        .as_ref()
                        .and_then(|s| find(&in_game, s))
                        .is_some_and(|t| same_pairs(&t.properties, &e.properties))
                })
                .count();
            if overridden > 0 {
                notes.push(format!(
                    "{overridden} of these entities are changed again by a mod that loads after `{}`.",
                    target.folder_name
                ));
            }
        }
        Ok(ExportReport {
            path,
            saved: saved.len(),
            notes,
        })
    }
}

// ---------------------------------------------------------------------------------- dialogue

/// Applies one mod's changes to a dialogue file, in BLSE's order: merge, `.append`, `.prepend`.
fn apply_dialogue_mod(text: String, mod_dir: &Path, vfs_path: &str) -> Result<String, String> {
    let merge = mod_dir.join("blse").join("merge");
    let mut text = text;
    if let Some(rows) = read_text(&merge.join(vfs_path))? {
        text = dlg::apply_merge(&text, &rows);
    }
    with_ends(text, &merge, vfs_path)
}

fn compose_dialogue(vfs: &VirtualFs, mods: &[BlseModInfo], vfs_path: &str) -> Result<String, String> {
    let bytes = vfs.read(vfs_path).map_err(|e| e.to_string())?;
    mods.iter()
        .filter(|m| m.enabled)
        .try_fold(text::decode(&bytes), |t, m| apply_dialogue_mod(t, &m.path, vfs_path))
}

/// The dialogue before any mod and after each of them.
pub(crate) fn dialogue_steps(vfs: &VirtualFs, mods: &[BlseModInfo], vfs_path: &str) -> Result<Vec<DlgFile>, String> {
    let mut text = compose_dialogue(vfs, &[], vfs_path)?;
    let mut states = vec![DlgFile::parse(&text)];
    for m in mods {
        text = apply_dialogue_mod(text, &m.path, vfs_path)?;
        states.push(DlgFile::parse(&text));
    }
    Ok(states)
}

/// Opens a `.dlg` file as the game sees it, with every enabled mod's changes in it.
pub fn load_dialogue(vfs: &VirtualFs, vfs_path: &str) -> Result<DlgFile, String> {
    let text = compose_dialogue(vfs, &vfs.current_blse_mods(), vfs_path)?;
    Ok(DlgFile::parse(&text))
}

/// Why a new conversation cannot have this path, if so.
pub fn new_dialogue_problem(vfs: &VirtualFs, vfs_path: &str) -> Option<String> {
    let path = vfs_path.to_ascii_lowercase();
    let name = path.strip_prefix("dlg/").and_then(|p| p.strip_suffix(".dlg")).unwrap_or_default();
    let fits = |part: &str| {
        !part.is_empty() && part.trim() == part && part.bytes().all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
    };
    if !name.split('/').all(fits) {
        return Some("Write it like dlg/my_mod/guard.dlg, with a-z, 0-9, _ and -.".into());
    }
    if vfs.get(vfs_path).is_some() {
        return Some(format!("{vfs_path} exists already. Pick another name."));
    }
    let owner = vfs.current_blse_mods().into_iter().find(|m| m.path.join(vfs_path).exists())?;
    Some(format!("{vfs_path} exists already, in the mod {}.", owner.folder_name))
}

/// The mod's own file of a conversation, if that is what the game reads. A new conversation has
/// none before the first save.
fn own_dialogue(vfs: &VirtualFs, target: &BlseModInfo, vfs_path: &str) -> Option<PathBuf> {
    let own = target.path.join(vfs_path);
    let read = match vfs.get(vfs_path).map(|e| &e.source) {
        None => true,
        Some(VfsSource::Loose { disk_path, .. }) => *disk_path == own,
        Some(_) => false,
    };
    (read && !target.path.join("blse").join("merge").join(vfs_path).exists()).then_some(own)
}

/// Writes the changed rows into the mod's own file, in the order of their numbers.
fn save_own_dialogue(path: &Path, changed: &[DlgRow]) -> Result<(), String> {
    let old = read_text(path)?.unwrap_or_default();
    let changes: Vec<_> = changed.iter().map(|r| (r.id(), r.is_there().then(|| r.to_dlg_line()))).collect();
    let mut new = dlg::update_merge(&old, &changes);
    if new.lines().all(|l| l.trim().is_empty() || dlg::row_number(l).is_some()) {
        let mut lines: Vec<&str> = new.lines().filter(|l| !l.trim().is_empty()).collect();
        lines.sort_by_key(|l| dlg::row_number(l));
        new = lines.iter().map(|l| format!("{l}\r\n")).collect();
    }
    let check = DlgFile::parse(&new);
    if let Some(lost) = changed.iter().find(|r| r.is_there() && !check.rows.iter().any(|c| c.cols == r.cols)) {
        return Err(format!("Line {} would not read back as written, so nothing was saved. Please report this as a bug.", lost.id()));
    }
    write_file(path, &encode("in the conversation", &new)?)
}

/// Saves the edited rows into `<mod>/blse/merge/<path>`, or into the mod's own file if the mod made
/// the conversation. Rows saved earlier stay.
pub fn export_dialogue(
    vfs: &VirtualFs,
    vfs_path: &str,
    dialogue: &mut DlgFile,
    mod_folder: &str,
) -> Result<ExportReport, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Mount a VTMB folder first.")?;
    let folder = clean_mod_folder(mod_folder)?;
    let changed: Vec<DlgRow> = dialogue.changed_rows().cloned().collect();
    if changed.is_empty() {
        return Err("No dialogue row changes to export.".into());
    }
    let (mods, at) = mods_with(root, folder)?;
    let target = &mods[at];
    if let Some(path) = own_dialogue(vfs, target, vfs_path) {
        save_own_dialogue(&path, &changed)?;
        create_mod_ini(root, target)?;
        dialogue.original_rows.clone_from(&dialogue.rows);
        return Ok(ExportReport { path, saved: changed.len(), notes: switched_off_note(target).into_iter().collect() });
    }
    let path = target.path.join("blse").join("merge").join(vfs_path);
    let without_mod = compose_dialogue(vfs, &mods[..at], vfs_path)?;
    let below = DlgFile::parse(&without_mod);

    let mut changes: Vec<(i32, Option<String>)> = Vec::new();
    for row in &changed {
        let line = row.to_dlg_line();
        let id = dlg::row_number(&line)
            .filter(|_| DlgRow::parse(&line).is_some_and(|r| r.cols == row.cols))
            .ok_or_else(|| {
                format!("Line {} contains a brace or line break that a .dlg file cannot hold. Nothing was saved.", row.id())
            })?;
        encode(&format!("in line {id}"), &line)?;
        // Back to what the file says without this mod: the mod does not need the row.
        let same_below = below.rows.iter().find(|r| r.id() == id).is_some_and(|r| r.cols == row.cols);
        changes.push((id, (!same_below).then_some(line)));
    }

    let old = read_text(&path)?.unwrap_or_else(|| {
        format!("// Dialogue lines changed with the Bloodlines Creation Kit: {vfs_path}\r\n")
    });
    let new = dlg::update_merge(&old, &changes);
    let check = DlgFile::parse(&dlg::apply_merge(&without_mod, &new));
    for row in &changed {
        if !check.rows.iter().any(|r| r.id() == row.id() && r.cols == row.cols) {
            return Err(format!("Line {} would not read back as written, so nothing was saved. Please report this as a bug.", row.id()));
        }
    }
    let bytes = encode("in the mod's dialogue file", &new)?;
    write_file(&path, &bytes)?;
    create_mod_ini(root, target)?;
    dialogue.original_rows.clone_from(&dialogue.rows);

    let mut notes: Vec<String> = switched_off_note(target).into_iter().collect();
    if notes.is_empty() {
        let in_game = DlgFile::parse(&compose_dialogue(vfs, &mods, vfs_path)?);
        let overridden = changed
            .iter()
            .filter(|row| !in_game.rows.iter().any(|r| r.id() == row.id() && r.cols == row.cols))
            .count();
        if overridden > 0 {
            notes.push(format!(
                "{overridden} of these lines are changed again by a mod that loads after `{}`.",
                target.folder_name
            ));
        }
    }
    Ok(ExportReport {
        path,
        saved: changed.len(),
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_formats::bsp::BspMap;
    use bck_vfs::blse_mods_dir;
    use glam::{Quat, Vec3};

    /// A throwaway game folder; the tests never write anywhere else.
    struct Game(PathBuf);
    impl Game {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("bck-export-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("Vampire")).unwrap();
            Self(root)
        }
        fn write(&self, path: &str, bytes: &[u8]) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        fn mod_file(&self, path: &str) -> PathBuf {
            blse_mods_dir(&self.0).join(path)
        }
        fn write_mod(&self, path: &str, bytes: &[u8]) {
            self.write(&format!("Bin/loader/blse/mods/{path}"), bytes);
        }
        fn vfs(&self) -> VirtualFs {
            let mut vfs = VirtualFs::new();
            vfs.mount_game_dir(&self.0, None).unwrap();
            vfs
        }
        fn load(&self, map: &BspMap) -> ProjectScene {
            let mut scene = ProjectScene::default();
            scene.load_bsp("maps/Test_1.bsp".into(), map.clone(), Some(&self.vfs()));
            scene
        }
        fn export(&self, scene: &mut ProjectScene, folder: &str) -> ExportReport {
            scene.export_blse_map_patch(&self.0, folder).unwrap()
        }
    }
    impl Drop for Game {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn map(entities: &[&[(&str, &str)]]) -> BspMap {
        map_of(
            entities
                .iter()
                .map(|e| BspEntity {
                    properties: e.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
                })
                .collect(),
        )
    }
    fn map_of(entities: Vec<BspEntity>) -> BspMap {
        BspMap {
            version: 17,
            map_revision: 1,
            entities,
            static_props: vec![],
            planes: vec![],
            texdatas: vec![],
            vertices: vec![],
            texinfos: vec![],
            faces: vec![],
            lighting: vec![],
            edges: vec![],
            surfedges: vec![],
            models: vec![],
            disp_infos: vec![],
            disp_verts: vec![],
        }
    }
    fn street() -> BspMap {
        map(&[
            &[("classname", "worldspawn")],
            &[
                ("classname", "logic_relay"),
                ("targetname", "relay"),
                ("origin", "0 0 0"),
                ("OnTrigger", "door,Open,,0,-1"),
                ("OnTrigger", "lamp,TurnOff,,0,-1"),
            ],
            &[("classname", "npc_VBum"), ("targetname", "bum"), ("origin", "10 0 0")],
            &[("classname", "light"), ("origin", "5 5 5")],
            &[("classname", "light"), ("origin", "5 5 5")],
        ])
    }
    fn named(scene: &ProjectScene, name: &str) -> SceneEntityId {
        scene.active_entities().find(|(_, e)| e.name == name).expect(name).0
    }
    fn shift(scene: &mut ProjectScene, id: SceneEntityId, by: f32) {
        let before = scene.selection().to_vec();
        scene.select([id]);
        let drag = scene.begin_transform().unwrap();
        scene.update_transform(&drag, Vec3::X * by * 32.0, Quat::IDENTITY);
        scene.finish_transform(drag, "Move");
        scene.select(before);
    }
    fn duplicate(scene: &mut ProjectScene, id: SceneEntityId) {
        scene.select([id]);
        assert_eq!(scene.duplicate_selected(Vec3::X * 16.0).len(), 1);
    }
    fn shown(scene: &ProjectScene) -> Vec<Tracked> {
        scene
            .active_entities()
            .map(|(id, e)| Tracked {
                source: EntitySource::New(id),
                properties: e.properties.clone(),
            })
            .collect()
    }

    #[test]
    fn exporting_again_after_a_reload_keeps_earlier_edits() {
        let game = Game::new("again");
        let map = street();
        let mut scene = game.load(&map);
        let bum = named(&scene, "bum");
        shift(&mut scene, bum, 1.0);
        let relay = named(&scene, "relay");
        duplicate(&mut scene, relay);
        game.export(&mut scene, "MyMod");
        assert_eq!(scene.pending_edit_counts(), (0, 0, 0));
        assert!(scene.export_blse_map_patch(&game.0, "MyMod").is_err(), "nothing new to save");

        let mut scene = game.load(&map);
        assert_eq!(scene.pending_edit_counts(), (0, 0, 0));
        let relay = named(&scene, "relay");
        shift(&mut scene, relay, 2.0);
        // the copy saved last time is moved, not added a second time
        let copy = named(&scene, "relay_1");
        shift(&mut scene, copy, 3.0);
        game.export(&mut scene, "mymod");
        let again = game.load(&map);
        assert!(same_entities(&shown(&scene), &shown(&again)));
        assert_eq!(again.entities[named(&again, "bum")].get("origin"), Some("42 0 0"));
        assert_eq!(again.active_entities().count(), 5);
    }

    #[test]
    fn repeated_outputs_survive() {
        let game = Game::new("outputs");
        let map = street();
        let mut scene = game.load(&map);
        let relay = named(&scene, "relay");
        shift(&mut scene, relay, 1.0);
        let second = scene.entities[relay].properties.iter().rposition(|(k, _)| k == "OnTrigger");
        scene.set_property(&[relay], "OnTrigger", "lamp,TurnOn,,0,-1", second);
        game.export(&mut scene, "MyMod");
        let again = game.load(&map);
        let outputs: Vec<&str> = again.entities[named(&again, "relay")]
            .properties
            .iter()
            .filter(|(k, _)| k == "OnTrigger")
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(outputs, ["door,Open,,0,-1", "lamp,TurnOn,,0,-1"]);
    }

    #[test]
    fn identical_twins_are_edited_one_at_a_time() {
        let game = Game::new("twins");
        let map = street();
        let mut scene = game.load(&map);
        let light = scene.active_entities().find(|(_, e)| e.classname == "light").unwrap().0;
        for by in [1.0, 1.0] {
            shift(&mut scene, light, by);
            game.export(&mut scene, "MyMod");
            let again = game.load(&map);
            assert!(same_entities(&shown(&scene), &shown(&again)));
            assert_eq!(again.active_entities().count(), 4);
        }
    }

    #[test]
    fn undo_after_an_export_undoes_it_in_the_file_too() {
        let game = Game::new("undo");
        let map = street();
        let mut scene = game.load(&map);
        let untouched = shown(&scene);
        let bum = named(&scene, "bum");
        shift(&mut scene, bum, 1.0);
        duplicate(&mut scene, bum);
        scene.select([bum]);
        scene.delete_selected();
        game.export(&mut scene, "MyMod");
        assert!(same_entities(&shown(&scene), &shown(&game.load(&map))));
        while scene.undo() {}
        game.export(&mut scene, "MyMod");
        assert!(same_entities(&untouched, &shown(&game.load(&map))));
        let text = std::fs::read_to_string(game.mod_file("MyMod/blse/maps/test_1.txt")).unwrap();
        assert!(!text.contains('{'), "nothing left to patch: {text}");
    }

    #[test]
    fn hand_written_patches_and_other_mods_stay_as_they_are() {
        let game = Game::new("hand");
        let map = street();
        let hand = b"// caf\xe9: mine\nmodify: { match: { \"targetname\" \"b*\" } insert: { \"skin\" \"2\" } }";
        game.write_mod("MyMod/blse/maps/test_1.txt", hand);
        game.write_mod("Zed/blse/maps/test_1.txt", br#"add: { "classname" "npc_Zed" "origin" "1 1 1" "targetname" "zed" } modify: { match: { "targetname" "bum" } replace: { "origin" "0 0 9" } }"#);
        let zed = std::fs::read(game.mod_file("Zed/blse/maps/test_1.txt")).unwrap();

        let mut scene = game.load(&map);
        let (bum, z) = (named(&scene, "bum"), named(&scene, "zed"));
        scene.set_property(&[bum], "skin", "3", None);
        shift(&mut scene, z, 1.0);
        let report = game.export(&mut scene, "MyMod");
        assert_eq!(report.saved, 1);
        assert!(report.notes.iter().any(|n| n.contains("zed") && n.contains("loads after")), "{report:?}");
        assert_eq!(scene.pending_edit_counts(), (0, 1, 0), "the edit that was not saved stays pending");

        let file = std::fs::read(game.mod_file("MyMod/blse/maps/test_1.txt")).unwrap();
        assert!(file.starts_with(hand));
        assert_eq!(std::fs::read(game.mod_file("Zed/blse/maps/test_1.txt")).unwrap(), zed);
        let again = game.load(&map);
        let bum = &again.entities[named(&again, "bum")];
        assert_eq!((bum.get("skin"), bum.get("origin")), (Some("3"), Some("0 0 9")));
        // the mod's own patch does not bake in what the other mod did
        assert!(!text::decode(&file).contains("0 0 9"));
    }

    #[test]
    fn a_broken_patch_file_is_reported_and_left_alone() {
        let game = Game::new("broken");
        let map = street();
        let broken = b"filter: { \"targetname\" }";
        game.write_mod("MyMod/blse/maps/test_1.txt", broken);
        let mut scene = game.load(&map);
        assert_eq!(scene.loaded_map.as_ref().unwrap().warnings.len(), 1);
        let bum = named(&scene, "bum");
        shift(&mut scene, bum, 1.0);
        assert!(scene.export_blse_map_patch(&game.0, "MyMod").unwrap_err().contains("line 1"));
        assert_eq!(std::fs::read(game.mod_file("MyMod/blse/maps/test_1.txt")).unwrap(), broken);
        // values and names that cannot be written
        scene.set_property(&[bum], "message", "say \"hi\"", None);
        assert!(scene.export_blse_map_patch(&game.0, "Other").unwrap_err().contains("quote"));
        assert!(!game.mod_file("Other").exists());
        for bad in ["", "..", "a/b", "../x"] {
            assert!(scene.export_blse_map_patch(&game.0, bad).is_err(), "{bad}");
        }
    }

    const ROW: &str = "{\t1\t}{\tcaf\u{e9} it\u{2019}s\t}{\tx\t}{\t#\t}{\t}{\t}{\t}{\t}{\t}{\t}{\t}{\t}{\t}\r\n";

    #[test]
    fn a_new_conversation_is_the_mods_own_file() {
        let game = Game::new("dlg-new");
        game.write("Vampire/dlg/a.dlg", b"{ 1 }{ Hi }{ Hi }{ # }{ }{ }\r\n");
        let path = "dlg/my mod/guard.dlg";
        let vfs = game.vfs();
        for bad in ["guard.dlg", "dlg/../x.dlg", "dlg/a.txt", "dlg//x.dlg", "dlg/ x.dlg", "dlg/\u{e4}.dlg", "dlg/.dlg", "dlg/A.dlg"] {
            assert!(new_dialogue_problem(&vfs, bad).is_some(), "{bad}");
        }
        assert_eq!(new_dialogue_problem(&vfs, path), None);
        let mut d = DlgFile::default();
        let first = d.add_line();
        let reply = d.add_reply(first).unwrap();
        let second = d.add_line();
        assert_eq!((d.rows[first].id(), d.rows[reply].id(), d.rows[second].id()), (1, 2, 11));
        export_dialogue(&vfs, path, &mut d, "MyMod").unwrap();
        // again before the file list was read anew, and after it
        d.rows[second].say("Off with you!");
        export_dialogue(&vfs, path, &mut d, "MyMod").unwrap();
        let vfs = game.vfs();
        assert!(new_dialogue_problem(&vfs, path).is_some());
        let mut d = load_dialogue(&vfs, path).unwrap();
        assert_eq!((d.rows.len(), d.rows[2].male_text()), (3, "Off with you!"));
        d.rows[1].clear();
        d.add_reply(2).unwrap();
        export_dialogue(&vfs, path, &mut d, "MyMod").unwrap();
        let text = read_text(&game.mod_file("MyMod").join(path)).unwrap().unwrap();
        assert_eq!(text.lines().filter_map(dlg::row_number).collect::<Vec<_>>(), [1, 11, 12]);
        assert!(!game.mod_file("MyMod/blse/merge").exists());
        // another mod only changes lines of it
        let mut d = load_dialogue(&vfs, path).unwrap();
        d.rows[0].say("Halt!");
        export_dialogue(&vfs, path, &mut d, "Other").unwrap();
        assert!(game.mod_file("Other/blse/merge").join(path).exists() && !game.mod_file("Other").join(path).exists());
    }

    #[test]
    fn dialogue_exports_add_up_and_keep_every_letter() {
        let game = Game::new("dlg");
        let rows = ROW.to_owned() + &ROW.replace("\t1\t", "\t2\t") + &ROW.replace("\t1\t", "\t3\t");
        let path = "dlg/santa monica/nurse.dlg";
        game.write(&format!("Vampire/{path}"), &text::encode(&rows).unwrap());
        let vfs = game.vfs();
        let mut d = load_dialogue(&vfs, path).unwrap();
        d.rows[0].set_col(2, "y".into());
        export_dialogue(&vfs, path, &mut d, "MyMod").unwrap();
        assert!(export_dialogue(&vfs, path, &mut d, "MyMod").is_err(), "nothing new to save");
        // opened again later, another line is changed
        let mut d = load_dialogue(&vfs, path).unwrap();
        assert_eq!(d.rows[0].female_text(), "y");
        d.rows[1].set_col(1, "“Señor…”".into());
        export_dialogue(&vfs, path, &mut d, "MyMod").unwrap();
        let file = std::fs::read(game.mod_file("MyMod/blse/merge/dlg/santa monica/nurse.dlg")).unwrap();
        let has = |b: &[u8]| file.windows(b.len()).any(|w| w == b);
        assert!(has(b"{\t1\t}{\tcaf\xe9 it\x92s\t}{\ty\t}") && has(b"\x93Se\xf1or\x85\x94") && !has(b"\t3\t"));
        // a line put back to the game's text leaves the mod's file
        let mut d = load_dialogue(&vfs, path).unwrap();
        d.rows[0].set_col(2, "x".into());
        export_dialogue(&vfs, path, &mut d, "MyMod").unwrap();
        let text = read_text(&game.mod_file("MyMod/blse/merge/dlg/santa monica/nurse.dlg")).unwrap().unwrap();
        assert!(!text.contains("{\t1\t}") && text.contains("{\t2\t}"));
        // what the game's code page or row format cannot hold is refused
        for bad in ["zażółć", "a } b"] {
            d.rows[2].set_col(1, bad.into());
            assert!(export_dialogue(&vfs, path, &mut d, "MyMod").is_err());
        }
    }

    // The `real_` tests run over a real install (read only):
    // `BCK_GAME=<folder> cargo test -p bck-project -- --ignored`. The maps are split over four tests
    // that run at the same time. With `BCK_DUMP=<folder>` they leave each map's entities, patch and
    // expected result there.
    const MAP_PARTS: usize = 4;

    #[test]
    #[ignore = "needs a VTMB install in BCK_GAME"]
    fn real_maps_part_1() {
        real_maps(0);
    }
    #[test]
    #[ignore = "needs a VTMB install in BCK_GAME"]
    fn real_maps_part_2() {
        real_maps(1);
    }
    #[test]
    #[ignore = "needs a VTMB install in BCK_GAME"]
    fn real_maps_part_3() {
        real_maps(2);
    }
    #[test]
    #[ignore = "needs a VTMB install in BCK_GAME"]
    fn real_maps_part_4() {
        real_maps(3);
    }

    fn real_install() -> VirtualFs {
        let root = PathBuf::from(std::env::var("BCK_GAME").expect("BCK_GAME"));
        let mut real = VirtualFs::new();
        real.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        real
    }
    fn paths(vfs: &VirtualFs, end: &str) -> Vec<String> {
        vfs.entries().map(|e| e.path.clone()).filter(|p| p.to_ascii_lowercase().ends_with(end)).collect()
    }

    fn real_maps(part: usize) {
        let dump = std::env::var("BCK_DUMP").ok().map(PathBuf::from);
        let real = real_install();
        let mut seed = 1 + part as u32;
        let mut random = move |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % n
        };
        let entity_text = |list: &[Tracked]| {
            let mut out = String::new();
            for t in list {
                out.push_str("{\n");
                for (k, v) in &t.properties {
                    out.push_str(&format!("\"{k}\" \"{v}\"\n"));
                }
                out.push_str("}\n");
            }
            text::encode(&out).unwrap()
        };
        let (mut maps, mut edits, mut regrouped) = (0, 0, 0);
        for path in paths(&real, ".bsp").into_iter().skip(part).step_by(MAP_PARTS) {
            let Ok(bsp) = BspMap::parse(&real.read(&path).unwrap()) else { continue };
            let map = map_of(bsp.entities);
            let game = Game::new(&format!("real-{part}"));
            let mut scene = game.load(&map);
            if scene.entities.is_empty() {
                continue;
            }
            for round in 0..4 {
                for _ in 0..25 {
                    let ids: Vec<SceneEntityId> = scene.active_entities().map(|(id, _)| id).collect();
                    let id = ids[random(ids.len())];
                    scene.select([id]);
                    match random(6) {
                        0 | 1 => shift(&mut scene, id, 1.0 + random(9) as f32),
                        2 => duplicate(&mut scene, id),
                        3 => drop(scene.delete_selected()),
                        4 => drop(scene.undo()),
                        _ => {
                            let i = random(scene.entities[id].properties.len());
                            let (k, v) = scene.entities[id].properties[i].clone();
                            if !["classname", "origin"].contains(&k.as_str()) {
                                scene.set_property(&[id], &k, &format!("{v}7"), Some(i));
                            }
                        }
                    }
                }
                // twins: the hardest case, so always edit one if the map has any
                let ids: Vec<SceneEntityId> = scene.active_entities().map(|(id, _)| id).collect();
                let twin = ids.iter().enumerate().find(|(i, a)| {
                    ids[i + 1..].iter().any(|b| {
                        same_pairs(&scene.entities[**a].properties, &scene.entities[*b].properties)
                    })
                });
                if let Some((_, id)) = twin {
                    shift(&mut scene, *id, 5.0);
                    regrouped += 1;
                }
                let report = game.export(&mut scene, "MyMod");
                assert!(report.notes.is_empty(), "{path}: {report:?}");
                edits += report.saved;
                let again = game.load(&map);
                assert!(same_entities(&shown(&scene), &shown(&again)), "{path} round {round}");
                if round % 2 == 0 {
                    scene = again;
                }
            }
            maps += 1;
            if let Some(dump) = &dump {
                let base = compose_map(&map.entities, &[], "test_1").entities;
                let end = compose_map(&map.entities, &game.vfs().current_blse_mods(), "test_1").entities;
                let dir = dump.join(path.replace('/', "_"));
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("base.txt"), entity_text(&base)).unwrap();
                std::fs::write(dir.join("expected.txt"), entity_text(&end)).unwrap();
                std::fs::copy(game.mod_file("MyMod/blse/maps/test_1.txt"), dir.join("patch.txt")).unwrap();
            }
        }
        println!("part {part}: {maps} maps, {edits} edits, {regrouped} twins");
        assert!(maps > 50 / MAP_PARTS);
    }

    #[test]
    #[ignore = "needs a VTMB install in BCK_GAME"]
    fn real_dialogue() {
        let real = real_install();
        let (mut files, mut lines, mut problems) = (0, 0, 0);
        let mut kinds = std::collections::BTreeMap::new();
        let mut slowest = (std::time::Duration::ZERO, 0);
        for path in paths(&real, ".dlg") {
            let bytes = real.read(&path).unwrap();
            let game = Game::new("real-dlg");
            game.write(&format!("Vampire/{path}"), &bytes);
            let vfs = game.vfs();
            let source = text::decode(&bytes);
            let rows: Vec<&str> = source.lines().filter(|l| DlgRow::parse(l).is_some()).collect();
            let mut d = load_dialogue(&vfs, &path).unwrap();
            assert!(d.rows.iter().zip(&rows).all(|(r, l)| r.to_dlg_line() == *l), "{path}");
            let start = std::time::Instant::now();
            for i in 0..d.rows.len() {
                for p in d.problems(i) {
                    problems += 1;
                    let kind = kinds.entry(p.chars().take(24).collect::<String>()).or_insert(0);
                    *kind += 1;
                    if *kind <= 8 {
                        println!("{path} {}: {p}", d.rows[i].id());
                    }
                }
            }
            slowest = slowest.max((start.elapsed(), d.rows.len()));
            if d.rows.is_empty() {
                continue;
            }
            // every line's female text changed, half of the file in each of two sessions
            for half in 0..2 {
                let mut again = load_dialogue(&vfs, &path).unwrap();
                for row in again.rows.iter_mut().skip(half).step_by(2) {
                    row.set_col(2, "Changed.".into());
                }
                if again.changed_row_count() > 0 {
                    lines += export_dialogue(&vfs, &path, &mut again, "MyMod").unwrap().saved;
                }
            }
            let end = load_dialogue(&vfs, &path).unwrap();
            d.rows.iter_mut().for_each(|r| r.set_col(2, "Changed.".into()));
            assert!(end.rows.iter().zip(&d.rows).all(|(a, b)| a.cols == b.cols), "{path}");
            files += 1;
        }
        println!("{files} dialogue files, {lines} lines, {problems} problems in the game's own: {kinds:#?}");
        println!("checking took at most {:?} for {} lines", slowest.0, slowest.1);
        assert!(files > 100);
    }
}
