//! Tools for ordinary pictures: textures, items' small pictures and posters.

use std::path::PathBuf;

use bck_import::{Poster, UNITS_PER_METRE, is_picture, name_problem, png, texture_of, texture_picture};
use bck_project::item_form::{ItemKind, slots};
use bck_mcp::{Nature, Reply, Tool};
use serde_json::{Value, json};

use super::args::{Args, number, object, string, xyz};
use super::map_tools::{briefs, the_map, touched};
use super::tools::{Run, need_game, need_mod, tool};
use super::{Outcome, Step, done, then};
use crate::EditorState;
use crate::picture_dialog::To;

pub fn tools() -> Vec<(Tool, Run)> {
    vec![
        tool("look_at_texture", "Look at a texture", Nature::Read, "Shows a texture of the game as a picture, and can save it as a PNG to change it in another program. What only says where the surface shines is left out.", object(&["texture"], json!({
            "texture": string("A texture or a material, like materials/brick/bradwllc.tth or materials/decals/signs/closed.vmt. list_files finds them"),
            "save_as": string("Full path of a new .png file on this computer"),
        })), look_at_texture),
        tool("import_picture", "Bring in a picture", Nature::Outside, "Brings a picture (PNG, JPG, TGA, BMP) into the chosen mod right away. Say one: `texture` puts it in the place of a texture of the game, everywhere it is used (models, walls, the interface; it keeps shining in the same places). Walls and models may get a finer picture, up to 2048 and 1024 pixels: a wall's materials are then written too, so that it repeats as before. The interface and sprites keep the old size. `item` makes it the small picture of an item in the inventory and at merchants: a thing on a see-through ground gets the game's red one (then save, the item's file changes). `poster` makes a new picture for walls, and with `at` hangs it up in the open map; with the property `texture` of an infodecal, decals/<poster>, it can hang in more places.", object(&["file"], json!({
            "file": string("Full path of the picture on this computer"),
            "texture": string("The texture or material to replace, like materials/models/scenery/furniture/chair/chair.vmt"),
            "item": string("Class of an item, like item_w_my_sword"),
            "poster": string("Folder and name of a new poster, like my_mod/wanted"),
            "width": number("How wide the poster is, in units of the game (usual: 24; 39 are a metre, a door is 48 to 56)"),
            "at": xyz("Where it hangs: a point on a wall, as measure_space finds it"),
        })), import_picture),
    ]
}

fn texture(s: &EditorState, a: &Args) -> Result<String, String> {
    let named = a.need("texture")?.replace('\\', "/").to_ascii_lowercase();
    let named = if named.starts_with("materials/") { named } else { format!("materials/{named}") };
    let ways = if [".tth", ".ttz", ".vmt"].iter().any(|e| named.ends_with(e)) { vec![named.clone()] } else { vec![format!("{named}.tth"), format!("{named}.vmt")] };
    let there = ways.iter().filter(|w| s.vfs.get(w).is_some()).find_map(|w| texture_of(&s.vfs, w));
    there.ok_or_else(|| format!("{named} is no texture of the game, and no material that shows one. list_files with `search` finds them."))
}

fn look_at_texture(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let texture = texture(s, a)?;
    let picture = texture_picture(&s.vfs, &texture)?;
    let bytes = png(&picture)?;
    let mut about = json!({ "texture": format!("materials/{texture}.tth"), "size": [picture.width(), picture.height()] });
    if let Some(file) = a.text("save_as") {
        let file = PathBuf::from(file);
        if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) || !file.is_absolute() {
            return Err("`save_as` is the full path of a .png file.".into());
        }
        std::fs::write(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        about["saved"] = json!(file.display().to_string());
    }
    Ok(Step::Done(Reply::data(&about).with_png(&bytes)))
}

fn import_picture(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    need_mod(s)?;
    let file = PathBuf::from(a.need("file")?);
    if !is_picture(&file) || !file.is_file() {
        return Err(format!("{} is no picture that is there: PNG, JPG, TGA or BMP.", file.display()));
    }
    let at = a.point("at");
    let to = match (a.text("texture"), a.text("item"), a.text("poster")) {
        (Some(_), None, None) => To::Texture(texture(s, a)?),
        (None, Some(class), None) => {
            let path = format!("vdata/items/{}.txt", class.to_ascii_lowercase());
            let path = s.vfs.get(&path).map(|e| e.path.clone()).ok_or_else(|| format!("There is no item {class}. list_files with `search` finds items."))?;
            let file = bck_project::load_data(&s.vfs, &path)?;
            if !slots(ItemKind::of(class, file.nodes()), &file).iter().any(|f| f.field.id == "picture") {
                return Err(format!("{class} has no small picture that could be replaced."));
            }
            To::Icon(path)
        }
        (None, None, Some(name)) => {
            let name = name.trim().trim_start_matches("decals/");
            if let Some(problem) = name_problem(name) {
                return Err(format!("`poster`: {problem}"));
            }
            let width = a.number("width").unwrap_or(24.0);
            if !(0.4..=20.0 * UNITS_PER_METRE).contains(&width) {
                return Err("`width` is a number of units above 0, like 24.".into());
            }
            if at.is_some() {
                the_map(s)?;
            }
            To::Poster(Poster { name: format!("decals/{name}"), width })
        }
        _ => return Err("Say one of `texture`, `item` and `poster`.".into()),
    };
    if at.is_some() && !matches!(to, To::Poster(_)) {
        return Err("`at` is for a poster.".into());
    }
    s.made_picture = None;
    s.bring_picture(file, to.clone());
    then(move |s| result(s, &to, at))
}

fn result(s: &mut EditorState, to: &To, at: Option<glam::Vec3>) -> Outcome {
    let made = s.made_picture.take().ok_or("The picture was not brought in.")??;
    let mut out = json!({ "texture": format!("materials/{}.tth", made.texture), "size": made.size, "notes": made.notes });
    let note: Value = match to {
        To::Texture(_) => "Written into the mod's folder.".into(),
        To::Icon(_) => "The item's file names it now. Use save.".into(),
        To::Poster(p) => {
            if let Some(at) = at {
                let id = s.map_scene_mut().spawn("infodecal", at, &[("texture", p.name.as_str())]);
                touched(s);
                let vfs = s.vfs.clone();
                s.map_scene_mut().refresh_shapes(Some(&vfs));
                out["added"] = json!(briefs(s.map_scene(), &[id]));
                if s.map_scene().get(id).is_some_and(|e| e.mesh.is_none()) {
                    out["notes"].as_array_mut().into_iter().for_each(|n| n.push("No wall is near enough: move it onto one.".into()));
                }
            }
            format!("Written into the mod's folder. An infodecal with the texture {} shows it.", p.name).into()
        }
    };
    out["note"] = note;
    done(out)
}
