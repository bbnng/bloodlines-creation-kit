//! The tool that brings in models from other programs.

use std::path::PathBuf;
use std::sync::Arc;

use bck_import::{Hold, UNITS_PER_METRE, find_compiler, is_source, model_path, name_problem};
use bck_mcp::{Nature, Tool};
use serde_json::{Value, json};

use super::args::{Args, boolean, number, object, one_of, string};
use super::tools::{Run, need_game, need_mod, spoken, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::body_dialog::{BodyLook, said};
use crate::import_dialog::{After, Recipe, new_name, solid_of, surfaces};
use crate::look_dialog::{Export, ItemLook};
use crate::state::Notice;

const NO_COMPILER: &str = "The game's model compiler (SDKBinaries/studiomdl.exe) is missing. It comes with the Bloodlines SDK, a free download: its folder SDKBinaries belongs beside Vampire.exe.";

pub fn tools() -> Vec<(Tool, Run)> {
    vec![tool("change_item_look", "Give an item a new model", Nature::Outside, "Makes all models of a weapon or another item from one file of Blender or another program (FBX, OBJ, glTF): in a man's and a woman's hand, through the player's eyes, on the ground and in the inventory, and draws its small picture. Hands and animations stay those of the item, so begin with create_item from a weapon that is held the same way. A model that does not stand as save_for_blender writes it is turned and sized to lie over the old one. The files go into the chosen mod right away; the item's change has to be saved. Look at the result with take_picture and its `model_man`.", object(&["item", "file"], json!({
        "item": string("Class, like item_w_my_sword"),
        "file": string("Full path of the file on this computer"),
        "name": string("Folder and name below models/, like my_mod/sword (usual: from the mod and the file)"),
        "size": number("Usual: 1, as large as it was fitted. 1.2 is a fifth larger"),
        "made_of": one_of(&surfaces(), "How it sounds when it falls (usual: metal)"),
    })), change_item_look), tool("change_character_look", "Give a character a new body", Nature::Outside, "Makes a character's model from a file of Blender or another program (FBX, OBJ, glTF). It takes over the bones of a character of the game and with them all movements. Best made from what save_for_blender writes: parts that are unchanged or only reshaped stay the game's, so the face still moves when they talk and the eyes look around; a new face takes over the movements of the old one, which looks best if mouth and eyes are at about the same places; the game's own eyes, which look around, go where its objects or materials are called eyes. New parts hang on the bones as the file says, also when the skeleton is another one (Mixamo, Unreal, Rigify, VRoid); without a skeleton they move like the nearest place of the old body, so it has to stand in the same pose. The files go into the chosen mod right away. Use the model with change_objects (`model`) or add_character. With hands as `from` (models/hands/...) it makes first-person hands, also from a whole character, whose arms are taken: change_outfit gives them to the player.", object(&["file", "from"], json!({
        "file": string("Full path of the file on this computer"),
        "from": string("The character of the game whose bones it gets, like models/character/npc/unique/santa_monica/bertram/bertram.mdl. Best somebody of the same sex and build"),
        "name": string("Folder and name below models/, like character/npc/my_mod/guard (usual: from the mod and the file). It begins with character/npc/ so that it is among the looks to choose from"),
        "everywhere": boolean("Take the place of the old one in the whole game (usual: no)"),
        "size": number("Usual: 1, as large as it was fitted"),
    })), change_character_look), tool("save_for_blender", "Save a model for Blender", Nature::Outside, "Writes a model of the game as a .glb file with its textures, for Blender or another program. For an item: the shape in the hand, standing where the hand holds it; its objects are the parts that move, and keep their names. A character comes with its skeleton, each material an object; animations are not in it.", object(&["file"], json!({
        "item": string("Class of an item, like item_w_katana"),
        "model": string("Or any model, like models/scenery/furniture/chair/chair.mdl"),
        "file": string("Full path of the new .glb file"),
    })), save_for_blender), tool("import_model", "Import a model", Nature::Outside, "Makes a model of the game from a file of Blender or another program (FBX, OBJ, glTF), with its textures, and writes it into the chosen mod right away. The front is what Blender's front view shows. For things: furniture, items lying around or in the inventory; not for weapons in hands (change_item_look) or characters (change_character_look). Afterwards use it like any model of the game: `model` of a prop_dynamic, or change_item. The same name again replaces it.", object(&["file", "name"], json!({
        "file": string("Full path of the file on this computer"),
        "name": string("Folder and name below models/, without ending, like my_mod/lamp"),
        "scale": number("Usual: 1, as large as in the program it comes from"),
        "solid": one_of(&["simple", "pieces", "nothing"], "What people bump into: one shape around everything (usual), one around each separate piece, nothing"),
        "made_of": one_of(&surfaces(), "How it sounds (usual: wood)"),
    })), import_model)]
}

/// The model file of another program that is to be brought in.
fn source_file(a: &Args) -> Result<PathBuf, String> {
    let file = PathBuf::from(a.need("file")?);
    if !is_source(&file) {
        return Err("Only .fbx, .obj, .glb and .gltf files can be imported.".into());
    }
    if !file.is_file() {
        return Err(format!("There is no file {}.", file.display()));
    }
    Ok(file)
}

fn item_file(s: &EditorState, a: &Args) -> Result<String, String> {
    let class = a.need("item")?.to_ascii_lowercase();
    let path = format!("vdata/items/{class}.txt");
    s.vfs.get(&path).map(|e| e.path.clone()).ok_or_else(|| format!("There is no item {class}. list_files with `search` finds items."))
}

fn change_item_look(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    need_mod(s)?;
    let item = item_file(s, a)?;
    let file = source_file(a)?;
    let name = a.text("name").map_or_else(|| new_name(s, &file, ""), |n| n.trim().to_owned());
    if let Some(problem) = name_problem(&name) {
        return Err(format!("`name`: {problem}"));
    }
    let size = a.number("size").unwrap_or(1.0);
    if !(size.is_finite() && size > 0.0) {
        return Err("`size` is a number above 0.".into());
    }
    let surface = a.text("made_of").unwrap_or("metal").to_owned();
    if !surfaces().contains(&surface.as_str()) {
        return Err(format!("`made_of` is one of {}.", surfaces().join(", ")));
    }
    if s.settings.game.as_deref().and_then(find_compiler).is_none() {
        return Err(NO_COMPILER.into());
    }
    let (weapon, from) = s.weapon_of(&item)?;
    let before = s.last_notice();
    let own = item.clone();
    s.read_model("Reading the model", file.clone(), move |s, _, source| {
        let hold = weapon.best_hold(&source);
        let hold = hold.sized(hold.scale * size);
        let look = ItemLook { item: own, hold, from };
        let recipe = Recipe { scale: hold.scale, surface, look: Some(look), ..Recipe::new(file, name) };
        s.make_look(recipe, Arc::new(source), Arc::new(weapon), None);
    });
    then(move |s| {
        let new: Vec<Notice> = s.notices.iter().filter(|n| n.id > before).cloned().collect();
        let bad: Vec<Notice> = new.iter().filter(|n| n.tone == crate::state::Tone::Bad).cloned().collect();
        if !bad.is_empty() {
            return Err(spoken(&bad));
        }
        let models: Vec<Value> = s.item_models(&item).into_iter().map(|(role, path)| json!({ "seen": role.words(), "model": path })).collect();
        let notes: Vec<&str> = new.iter().map(|n| n.body.as_str()).filter(|b| !b.is_empty()).collect();
        done(json!({ "models": models, "notes": notes, "note": "The models are in the mod's folder; the item itself is not saved yet." }))
    })
}

fn change_character_look(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    need_mod(s)?;
    let from = a.need("from")?.replace('\\', "/").to_ascii_lowercase();
    let file = source_file(a)?;
    let name = a.text("name").map_or_else(|| new_name(s, &file, if from.starts_with("models/hands/") { "hands/" } else { "character/npc/" }), |n| n.trim().to_owned());
    if let Some(problem) = name_problem(&name) {
        return Err(format!("`name`: {problem}"));
    }
    let size = a.number("size").unwrap_or(1.0);
    if !(size.is_finite() && size > 0.0) {
        return Err("`size` is a number above 0.".into());
    }
    if s.settings.game.as_deref().and_then(find_compiler).is_none() {
        return Err(NO_COMPILER.into());
    }
    let body = s.body_of(&from)?;
    let everywhere = a.flag("everywhere");
    let before = s.last_notice();
    let path = if everywhere { body.path.clone() } else { model_path(&name) };
    s.made_body.clear();
    s.read_model("Reading the model", file.clone(), move |s, _, source| {
        let (source, body) = match s.for_body(source, body) {
            Ok(both) => both,
            Err(e) => return s.tell(crate::state::Tone::Bad, "The hands were not made", e),
        };
        let mut hold = body.best_hold(&source);
        if size != 1.0 {
            hold = body.on_its_feet(&source, Hold { scale: hold.scale * size, ..hold });
        }
        s.made_body = said(&body.fit(&s.vfs, &source, &hold)).into_iter().map(|w| w.0).collect();
        let look = BodyLook { from: body.path.clone(), hold, everywhere };
        let recipe = Recipe { scale: hold.scale, surface: "flesh".into(), body: Some(look), ..Recipe::new(file, name) };
        s.make_body(recipe, Arc::new(source), Arc::new(body), After::Nothing);
    });
    then(move |s| {
        let new: Vec<Notice> = s.notices.iter().filter(|n| n.id > before).cloned().collect();
        let bad: Vec<Notice> = new.iter().filter(|n| n.tone == crate::state::Tone::Bad).cloned().collect();
        if !bad.is_empty() || s.vfs.get(&path).is_none() {
            // without a failure the mod is switched off, which is among the news
            return Err(spoken(if bad.is_empty() { &new } else { &bad }));
        }
        let mut notes = std::mem::take(&mut s.made_body);
        notes.extend(new.iter().map(|n| n.body.clone()).filter(|b| !b.is_empty()));
        done(json!({ "model": path, "notes": notes, "note": "It is in the mod's folder. The game shows it when it is started again." }))
    })
}

fn save_for_blender(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let file = PathBuf::from(a.need("file")?);
    if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")) {
        return Err("`file` ends with .glb.".into());
    }
    if file.exists() {
        return Err(format!("{} is there already. Choose another name.", file.display()));
    }
    let what = match (a.text("model"), a.text("item")) {
        (Some(model), None) => Export::Model(model.replace('\\', "/")),
        (None, Some(_)) => Export::Item(item_file(s, a)?),
        _ => return Err("Either `item` or `model`.".into()),
    };
    let note = s.save_for_blender(&what, &file)?;
    done(json!({ "saved": file.display().to_string(), "note": note }))
}

fn import_model(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    need_mod(s)?;
    let file = source_file(a)?;
    let name = a.need("name")?.trim().to_owned();
    if let Some(problem) = name_problem(&name) {
        return Err(format!("`name`: {problem}"));
    }
    let mut recipe = Recipe::new(file.clone(), name.clone());
    if let Some(scale) = a.number("scale") {
        if !(scale.is_finite() && scale > 0.0) {
            return Err("`scale` is a number above 0.".into());
        }
        recipe.scale = scale;
    }
    if let Some(solid) = a.text("solid") {
        recipe.solid = solid_of(solid).ok_or("`solid` is one of simple, pieces, nothing.")?;
    }
    if let Some(surface) = a.text("made_of") {
        if !surfaces().contains(&surface) {
            return Err(format!("`made_of` is one of {}.", surfaces().join(", ")));
        }
        surface.clone_into(&mut recipe.surface);
    }
    if s.settings.game.as_deref().and_then(find_compiler).is_none() {
        return Err(NO_COMPILER.into());
    }
    let before = s.last_notice();
    s.made_model = None;
    let scale = recipe.scale;
    s.read_model("Reading the model", file, move |s, _, source| {
        let (lo, hi) = source.bounds();
        s.made_model = Some(((hi - lo) * scale, source.triangles()));
        s.make_model(recipe, Arc::new(source), After::Nothing);
    });
    then(move |s| {
        let new: Vec<Notice> = s.notices.iter().filter(|n| n.id > before).cloned().collect();
        let path = model_path(&name);
        let bad: Vec<Notice> = new.iter().filter(|n| n.tone == crate::state::Tone::Bad).cloned().collect();
        if !bad.is_empty() || s.vfs.get(&path).is_none() {
            // without a failure the mod is switched off, which is among the news
            return Err(spoken(if bad.is_empty() { &new } else { &bad }));
        }
        let mut out = json!({ "model": path, "note": "It is in the mod's folder. The game shows it when it is started again." });
        if let Some((size, triangles)) = s.made_model.take() {
            out["size"] = size.to_array().map(|n| json!((n * 10.0).round() / 10.0)).into_iter().collect::<Value>();
            out["height_in_metres"] = json!((size.z / UNITS_PER_METRE * 100.0).round() / 100.0);
            out["triangles"] = json!(triangles);
        }
        let notes: Vec<&str> = new.iter().map(|n| n.body.as_str()).filter(|b| !b.is_empty()).collect();
        if !notes.is_empty() {
            out["notes"] = json!(notes);
        }
        done(out)
    })
}
