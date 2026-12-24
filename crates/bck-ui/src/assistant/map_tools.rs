//! Tools for the open map: finding, placing and connecting objects.

use bck_formats::blse_patch::{is_writable, wildcard_match_ci};
use bck_formats::connection::Connection;
use bck_formats::fgd::{Class, ClassKind, InOut, ValueKind};
use bck_formats::text::encode;
use bck_mcp::{Nature, Tool};
use bck_project::{Kind, KnownProblems, ProjectScene, SPECIAL_TARGETS, SceneEntity, SceneEntityId, Visibility, check_map, format_vec3, known_problems};
use glam::{Quat, Vec3};
use serde_json::{Value, json};

use super::args::{Args, boolean, integer, list_of, number, object, one_of, point, short, string, values, xyz};
use super::tools::{Run, need_game, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::add_dialog::first_properties;
use crate::inspector::is_usual;
use crate::state::LeftTab;

pub fn tools() -> Vec<(Tool, Run)> {
    use Nature::*;
    let kinds: Vec<&str> = Kind::ALL.iter().map(|k| k.label()).collect();
    let id_list = || list_of(json!({ "type": "integer" }), "Ids of the objects, from find_objects");
    let connection = || {
        json!({
            "when": string("The output that sets it off, like OnTrigger, OnPressed, OnDeath (describe_class lists them)"),
            "target": string("Name of the object that is told (may end with *; !self, !player, !activator work). Leave out if only a script runs"),
            "input": string("What it is told to do, like Open, Enable, Kill"),
            "parameter": string("A value for the input"),
            "delay": number("Seconds to wait (usual: 0)"),
            "times": integer("How often it works; -1 for always (usual)"),
            "script": string("Python to run as well, commands separated by ;. There is no pc or npc here: use FindPlayer(). Like FindPlayer().SetQuest('Title', 2); G.My_Met = 1"),
            "only_if": string("Python that has to be true at that moment, or nothing happens. Like FindPlayer().HasItem('item_g_x') and G.My_Met == 1. The target then needs a name"),
        })
    };
    let mut from = connection();
    from["from"] = integer("Id of the object it happens to");
    vec![
        tool("list_maps", "List the maps", Read, "The game's maps: file and the name the player sees.", object(&[], json!({ "search": string("Words in the name or file") })), list_maps),
        tool("open_map", "Open a map", Change, "Opens a map, as the game builds it with all mods. Object ids count from here on.", object(&["map"], json!({ "map": string("Like sm_hub_1 or maps/sm_hub_1.bsp"), "unsaved": one_of(&["save", "discard"], "What happens to unsaved changes of the map that is open now; without it they stop this") })), open_map),
        tool("find_objects", "Find objects", Read, "Lists objects of the open map: characters, items, doors, lights, triggers, logic. All conditions have to fit.", object(&[], json!({
            "text": string("Words anywhere in their properties"),
            "name": string("Their name (targetname); * and ? stand for anything"),
            "class": string("Their class, like npc_V*; * and ? stand for anything"),
            "kind": one_of(&kinds, "The sort of thing"),
            "near": xyz("Nearest to this point first"),
            "radius": number("Not farther than this from `near`"),
            "changed": boolean("Only with unsaved changes"),
            "selected": boolean("Only what the user has selected"),
            "limit": integer("How many at most (usual: 50)"),
            "skip": integer("Leave out so many first ones"),
        })), find_objects),
        tool("read_objects", "Read objects", Read, "Everything about objects: properties, what they set off (connections), what sets them off, their size.", object(&["ids"], json!({ "ids": id_list(), "all": boolean("Also list properties that have their class's usual value") })), read_objects),
        tool("list_classes", "List object classes", Read, "The classes of object there are, with what they do.", object(&[], json!({ "search": string("Words in the class or its description"), "kind": one_of(&kinds, "The sort of thing") })), list_classes),
        tool("describe_class", "Describe a class", Read, "What a class of object is, its properties with their choices, what happens to it (outputs) and what it can be told (inputs). Look here before you add or connect something.", object(&["class"], json!({ "class": string("Like prop_doorknob") })), describe_class),
        tool("add_objects", "Add objects", Change, "Puts new objects into the map. They get their class's usual properties; give what should differ.", object(&["objects"], json!({ "objects": list_of(object(&["class", "at"], json!({
            "class": string("Like npc_VHuman, item_container, light_dynamic, trigger_once"),
            "name": string("targetname, by which others find it; has to be new"),
            "at": xyz("Where. Characters stand on this point"),
            "angles": xyz("Pitch, yaw, roll in degrees; yaw 0 looks along +X, 90 along +Y"),
            "properties": values("Further properties"),
        })), "The new objects"), "drop_to_floor": boolean("Set them down on what is below them") })), add_objects),
        tool("change_objects", "Change objects", Change, "Sets or removes properties of objects.", object(&["changes"], json!({ "changes": list_of(object(&["ids"], json!({
            "ids": id_list(),
            "set": values("Properties and their new values"),
            "remove": list_of(json!({ "type": "string" }), "Properties to take out"),
        })), "What changes") })), change_objects),
        tool("move_objects", "Move objects", Change, "Moves or turns objects together, or sets them on the floor.", object(&["ids"], json!({
            "ids": id_list(),
            "to": xyz("Where the first of them goes; the others keep their distance to it"),
            "by": xyz("Or how far they go"),
            "turn": number("Turn them around the first one, in degrees, counterclockwise from above"),
            "angles": xyz("Give each exactly these angles: pitch, yaw, roll"),
            "drop_to_floor": boolean("Then set them down on what is below"),
        })), move_objects),
        tool("copy_objects", "Copy objects", Change, "Copies objects. The copies get new names, and connections among them follow.", object(&["ids", "by"], json!({ "ids": id_list(), "by": xyz("How far the copies are from the originals") })), copy_objects),
        tool("delete_objects", "Delete objects", Change, "Takes objects out of the map.", object(&["ids"], json!({ "ids": id_list() })), delete_objects),
        tool("reset_objects", "Reset objects", Change, "Gives objects back what the game's own map says about them, without any mod.", object(&["ids"], json!({ "ids": id_list() })), reset_objects),
        tool("connect_objects", "Connect objects", Change, "Makes one object set off another, or a script: when this button is pressed, that door opens.", object(&["connections"], json!({ "connections": list_of(object(&["from", "when"], from), "The new connections") })), connect_objects),
        tool("disconnect_objects", "Remove connections", Change, "Takes out connections of an object.", object(&["id", "connections"], json!({ "id": integer("The object"), "connections": list_of(json!({ "type": "integer" }), "Their numbers, as read_objects gives them") })), disconnect_objects),
        tool("check_map", "Check the map", Read, "Finds what cannot work: names nobody has, commands the target does not know, missing files. Do this after changes.", object(&[], json!({ "all": boolean("Also what the game's own map has wrong (usual: only what mods or unsaved changes brought)") })), check),
        tool("measure_space", "Measure the space", Read, "The free space around a point: how far to the floor, the ceiling and the walls in eight directions. Helps to place things.", object(&["at"], json!({ "at": xyz("The point") })), measure),
        tool("change_view", "Change the view", Change, "Hides or shows things in the editor's 3D view. Nothing of it changes the map.", object(&[], json!({
            "hide": list_of(json!({ "type": "integer" }), "Hide these objects"),
            "only": list_of(json!({ "type": "integer" }), "Hide everything else"),
            "show_all": boolean("Show everything again"),
            "markers": boolean("Boxes for lights, sounds and logic"),
            "volumes": boolean("Triggers and invisible walls"),
            "fixed_props": boolean("Props built into the map"),
            "textures": boolean("Textures"),
            "baked_light": boolean("The map's light"),
        })), change_view),
    ]
}

// ----------------------------------------------------------------------------------- helpers

/// The open map, for changes.
pub fn the_map(s: &mut EditorState) -> Result<&mut ProjectScene, String> {
    if s.map().is_none() {
        return Err("No map is open. Use open_map.".into());
    }
    s.commit_property();
    Ok(s.map_scene_mut())
}

fn a_map(s: &EditorState) -> Result<&ProjectScene, String> {
    s.map().map(|_| s.map_scene()).ok_or_else(|| "No map is open. Use open_map.".into())
}

pub fn ids(scene: &ProjectScene, list: &[Value]) -> Result<Vec<SceneEntityId>, String> {
    let find = |v: &Value| v.as_u64().and_then(|n| scene.by_number(n as usize)).ok_or_else(|| format!("There is no object {v} in the open map (any more)."));
    let mut out = list.iter().map(find).collect::<Result<Vec<_>, _>>()?;
    let mut seen = std::collections::HashSet::new();
    out.retain(|id| seen.insert(*id));
    Ok(out)
}

pub fn brief(scene: &ProjectScene, id: SceneEntityId) -> Option<Value> {
    let e = scene.get(id)?;
    let mut out = json!({ "id": ProjectScene::number_of(id), "class": e.classname, "at": point(scene.pivot(e)) });
    if !e.name.is_empty() {
        out["name"] = json!(e.name);
    }
    Some(out)
}

pub fn briefs(scene: &ProjectScene, ids: &[SceneEntityId]) -> Value {
    ids.iter().filter_map(|id| brief(scene, *id)).collect()
}

/// Whether the game can read a value back from a map patch.
pub fn check_pair(key: &str, value: &str) -> Result<(), String> {
    if key.is_empty() || !is_writable(key) || !is_writable(value) {
        return Err(format!("`{key}` = `{value}`: a map cannot hold a double quote or a line break. Use ' instead."));
    }
    encode(value).map(drop).map_err(|c| format!("`{key}`: the game cannot show the character `{c}`"))
}

/// Things that are allowed but probably not meant.
fn doubts(s: &EditorState, scene: &ProjectScene, ids: &[SceneEntityId], keys: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in ids.iter().filter_map(|id| scene.get(*id)) {
        let Some(class) = s.defs.get(&e.classname) else { continue };
        for key in keys.iter().filter(|k| !["classname", "origin", "angles", "targetname", "spawnflags"].contains(&k.to_ascii_lowercase().as_str())) {
            if class.property(key).is_none() && class.output(key).is_none() {
                out.push(format!("{} has no property `{key}` that the game's definitions know; describe_class lists them.", class.name));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn with_notes(mut out: Value, notes: Vec<String>) -> Outcome {
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }
    done(out)
}

/// Shows the user in the list what was touched.
pub fn touched(s: &mut EditorState) {
    s.prop = None;
    if s.model_shown().is_none() && s.left_tab == LeftTab::Map {
        s.selection_changed();
    }
}

// --------------------------------------------------------------------------------- looking

fn list_maps(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let maps = s.vfs.entries().filter(|e| e.path.to_ascii_lowercase().ends_with(".bsp"));
    let mut maps: Vec<(String, String)> = maps
        .map(|e| {
            let stem = e.path.rsplit('/').next().unwrap_or(&e.path);
            let stem = stem.get(..stem.len() - 4).unwrap_or(stem);
            (stem.to_owned(), s.shown_map_name(stem))
        })
        .filter(|(stem, name)| words.split_whitespace().all(|w| format!("{stem} {name}").to_lowercase().contains(w)))
        .collect();
    maps.sort();
    done(json!({ "maps": maps.into_iter().map(|(map, name)| json!({ "map": map, "name": name })).collect::<Value>() }))
}

fn about_map(s: &EditorState) -> Outcome {
    let scene = a_map(s)?;
    let map = s.map().ok_or("No map is open.")?;
    let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
    scene.active_entities().for_each(|(_, e)| *kinds.entry(e.kind().label()).or_default() += 1);
    let starts: Vec<SceneEntityId> = scene.active_entities().filter(|(_, e)| e.classname.eq_ignore_ascii_case("info_player_start")).map(|e| e.0).collect();
    let mut out = json!({
        "map": map.stem(),
        "name": s.shown_map_name(map.stem()),
        "objects": kinds,
        "player_starts": briefs(scene, &starts),
        "changes_of_mods": map.blse_patches_applied,
    });
    if !map.warnings.is_empty() {
        out["warnings"] = json!(map.warnings);
    }
    done(out)
}

fn open_map(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let wanted = a.need("map")?.replace('\\', "/");
    let path = if wanted.contains('/') { wanted.clone() } else { format!("maps/{}.bsp", wanted.trim_end_matches(".bsp")) };
    let Some(path) = s.vfs.get(&path).map(|e| e.path.clone()).filter(|p| p.to_ascii_lowercase().ends_with(".bsp")) else {
        return Err(format!("There is no map `{wanted}`. Use list_maps."));
    };
    if s.map().is_some() && s.map_scene().has_unsaved_edits() {
        match a.text("unsaved") {
            Some("discard") => {}
            Some("save") => {
                super::tools::need_mod(s)?;
                if !s.save() {
                    return Err("The changes could not be saved, so the map stays open. Use save to see why.".into());
                }
            }
            _ => return Err("The open map has unsaved changes. Say what should happen to them with `unsaved`.".into()),
        }
    }
    then(move |s| {
        s.close_model();
        s.load_map(&path);
        then(move |s| {
            if s.map().is_none_or(|m| !m.name.eq_ignore_ascii_case(&path)) {
                return Err(format!("{path} could not be opened: {}", s.notices.last().map_or(String::new(), |n| n.body.clone())));
            }
            about_map(s)
        })
    })
}

fn find_objects(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = a_map(s)?;
    let words = a.text("text").unwrap_or_default().to_lowercase();
    let words: Vec<&str> = words.split_whitespace().collect();
    let near = a.point("near");
    let reach = a.number("radius").unwrap_or(f32::MAX);
    let fits = |id: SceneEntityId, e: &SceneEntity| {
        a.text("name").is_none_or(|n| wildcard_match_ci(n, &e.name))
            && a.text("class").is_none_or(|c| wildcard_match_ci(c, &e.classname))
            && a.text("kind").is_none_or(|k| k == e.kind().label())
            && (!a.flag("changed") || e.is_modified())
            && (!a.flag("selected") || scene.is_selected(id))
            && (words.is_empty() || {
                let all = e.properties.iter().map(|(k, v)| format!("{k} {v}\n")).collect::<String>().to_lowercase();
                words.iter().all(|w| all.contains(w))
            })
    };
    let away = |e: &SceneEntity| near.map_or(0.0, |p| p.distance(scene.pivot(e)));
    let mut hits: Vec<(SceneEntityId, f32)> = scene.active_entities().filter(|(id, e)| fits(*id, e)).map(|(id, e)| (id, away(e))).filter(|h| h.1 <= reach).collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1)); // stable: without a point they stay in the map's order
    let skip = a.whole("skip").unwrap_or(0).max(0) as usize;
    let shown = hits.iter().skip(skip).take(a.limit("limit", 50, 500)).filter_map(|(id, away)| {
        let mut one = brief(scene, *id)?;
        if near.is_some() {
            one["distance"] = short(*away);
        }
        Some(one)
    });
    done(json!({ "found": hits.len(), "objects": shown.collect::<Value>() }))
}

fn read_objects(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = a_map(s)?;
    let one = |id: SceneEntityId| {
        let e = scene.get(id)?;
        let mut out = brief(scene, id)?;
        let class = s.defs.get(&e.classname);
        let usual = |key: &str, value: &str| class.and_then(|c| c.property(key)).is_some_and(|p| is_usual(p, value));
        let mut left_out = 0;
        let mut properties = serde_json::Map::new();
        let connections: Vec<(usize, &str, Connection)> = e.connections().collect();
        for (i, (key, value)) in e.properties.iter().enumerate() {
            if connections.iter().any(|c| c.0 == i) {
                continue;
            }
            if !a.flag("all") && usual(key, value) {
                left_out += 1;
                continue;
            }
            match properties.get_mut(key) {
                Some(Value::Array(several)) => several.push(json!(value)),
                Some(first) => *first = json!([first.clone(), value]),
                None => drop(properties.insert(key.clone(), json!(value))),
            }
        }
        out["properties"] = Value::Object(properties);
        if left_out > 0 {
            out["usual_properties_left_out"] = json!(left_out);
        }
        if !connections.is_empty() {
            let told = connections.iter().map(|(i, when, c)| {
                let mut t = json!({ "number": i, "when": when });
                for (key, value) in [("target", &c.target), ("input", &c.input), ("parameter", &c.parameter), ("script", &c.script), ("only_if", &c.condition)] {
                    if !value.is_empty() {
                        t[key] = json!(value);
                    }
                }
                if c.delay.parse::<f32>().is_ok_and(|d| d != 0.0) {
                    t["delay"] = json!(c.delay);
                }
                if c.times != "-1" {
                    t["times"] = json!(c.times);
                }
                t
            });
            out["connections"] = told.collect();
        }
        let by = scene.set_off_by(id);
        if !by.is_empty() {
            let by = by.iter().take(40).filter_map(|(other, when)| {
                let mut b = brief(scene, *other)?;
                b["when"] = json!(when);
                Some(b)
            });
            out["set_off_by"] = by.collect();
        }
        let (lo, hi) = scene.bounds(e);
        if e.mesh.is_some() {
            out["box"] = json!([point(lo), point(hi)]);
        }
        if e.original_properties.is_none() {
            out["unsaved"] = json!("new");
        } else if e.is_modified() {
            out["unsaved"] = json!("changed");
        }
        if scene.differs_from_game(id) {
            out["differs_from_game"] = json!(true);
        }
        Some(out)
    };
    let list = ids(scene, a.list("ids"))?;
    done(json!({ "objects": list.into_iter().take(50).filter_map(one).collect::<Value>() }))
}

fn list_classes(s: &mut EditorState, a: &Args) -> Outcome {
    if s.defs.classes.is_empty() {
        return Err("The game's definitions (SDKBinaries/vampire.fgd) are not installed. Look at objects of the same sort in a map instead.".into());
    }
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let fits = |c: &&Class| {
        let all = format!("{} {}", c.name, c.help).to_lowercase();
        !matches!(c.kind, ClassKind::Base) && words.split_whitespace().all(|w| all.contains(w)) && a.text("kind").is_none_or(|k| Kind::of(&c.name).label() == k)
    };
    let one = |c: &Class| {
        let help: String = c.help.chars().take(120).collect();
        if help.is_empty() { json!({ "class": c.name }) } else { json!({ "class": c.name, "about": help }) }
    };
    done(json!({ "classes": s.defs.classes.values().filter(fits).map(one).collect::<Value>() }))
}

fn class_of<'a>(s: &'a EditorState, name: &str) -> Result<&'a Class, String> {
    s.defs.get(name).ok_or_else(|| {
        let start: String = name.to_lowercase().chars().take(6).collect();
        let like: Vec<&str> = s.defs.classes.values().map(|c| c.name.as_str()).filter(|c| c.to_lowercase().starts_with(&start)).take(12).collect();
        let hint = if like.is_empty() { String::new() } else { format!(" Similar: {}.", like.join(", ")) };
        format!("The game's definitions have no class `{name}`.{hint} Use list_classes.")
    })
}

fn describe_class(s: &mut EditorState, a: &Args) -> Outcome {
    let class = class_of(s, a.need("class")?)?;
    let property = |p: &bck_formats::fgd::Property| {
        let mut out = json!({ "key": p.key, "label": p.label });
        if !p.default.is_empty() {
            out["usual"] = json!(p.default);
        }
        if !p.help.is_empty() {
            out["about"] = json!(p.help);
        }
        match &p.kind {
            ValueKind::Text => {}
            ValueKind::Number => out["type"] = json!("number"),
            ValueKind::Choices(c) => out["choices"] = c.iter().map(|(v, l)| (v.clone(), json!(l))).collect::<serde_json::Map<_, _>>().into(),
            ValueKind::Flags(f) => {
                out["type"] = json!("sum of flags");
                out["flags"] = f.iter().map(|(bit, l, _)| (bit.to_string(), json!(l))).collect::<serde_json::Map<_, _>>().into();
            }
            ValueKind::Color => out["type"] = json!("red green blue [brightness]"),
            ValueKind::Target => out["type"] = json!("name of an object"),
            ValueKind::Model => out["type"] = json!("model file"),
            ValueKind::Sound => out["type"] = json!("sound file"),
            ValueKind::Resource(what) => out["type"] = json!(what),
        }
        out
    };
    let way = |i: &InOut| {
        let mut out = json!({ "name": i.name });
        if !i.parameter.is_empty() && !i.parameter.eq_ignore_ascii_case("void") {
            out["parameter"] = json!(i.parameter);
        }
        if !i.help.is_empty() {
            out["about"] = json!(i.help);
        }
        out
    };
    done(json!({
        "class": class.name,
        "about": class.help,
        "needs_brush": class.kind == ClassKind::Solid,
        "properties": class.properties.iter().map(property).collect::<Value>(),
        "outputs": class.outputs.iter().map(way).collect::<Value>(),
        "inputs": class.inputs.iter().map(way).collect::<Value>(),
    }))
}

fn check(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = a_map(s)?;
    let known = known_problems(scene, &s.defs, &s.vfs);
    let all = if a.flag("all") { check_map(scene, &s.defs, &s.vfs, &KnownProblems::default()) } else { check_map(scene, &s.defs, &s.vfs, &known) };
    let hits: Vec<_> = all.iter().filter(|p| p.new).collect();
    let shown = hits.iter().take(100).filter_map(|p| {
        let mut one = brief(scene, p.entity)?;
        one["problem"] = json!(p.what);
        one["sort"] = json!(p.kind.label());
        Some(one)
    });
    done(json!({ "count": hits.len(), "problems": shown.collect::<Value>() }))
}

fn measure(s: &mut EditorState, a: &Args) -> Outcome {
    let at = a.point("at").unwrap_or_default();
    s.refresh();
    let scene = a_map(s)?;
    let show = Visibility { markers: false, ..Visibility::default() };
    // Someone who stands there is no wall around the point.
    let around = |e: &SceneEntity| {
        let (lo, hi) = scene.bounds(e);
        e.kind() == Kind::Npc && at.cmpge(lo - 8.0).all() && at.cmple(hi + 8.0).all()
    };
    let who: Vec<SceneEntityId> = scene.active_entities().filter(|(_, e)| around(e)).map(|e| e.0).collect();
    let free = |dir: Vec3| scene.surface(at, dir, &show, &who).map_or(Value::Null, |h| short(h.distance));
    let floor = scene.surface(at, Vec3::NEG_Z, &show, &who);
    let around = (0..8).map(|i| {
        let yaw = i as f32 * 45.0;
        let dir = Vec3::new(yaw.to_radians().cos(), yaw.to_radians().sin(), 0.0);
        (format!("{yaw}"), free(dir))
    });
    let mut out = json!({
        "to_ceiling": free(Vec3::Z),
        "free_by_yaw": around.collect::<serde_json::Map<_, _>>(),
    });
    match floor {
        Some(floor) => {
            out["floor"] = point(floor.point);
            out["to_floor"] = short(floor.distance);
        }
        None => out["note"] = json!("There is no floor below: the point is outside of the map or in a wall."),
    }
    done(out)
}

// -------------------------------------------------------------------------------- changing

fn add_objects(s: &mut EditorState, a: &Args) -> Outcome {
    the_map(s)?;
    let mut new = Vec::new();
    let (mut names, mut keys, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for o in a.objects("objects") {
        let wanted = o.need("class")?;
        let class = if s.defs.classes.is_empty() { None } else { Some(class_of(s, wanted)?) };
        let mut e = SceneEntity::default();
        e.set("classname", class.map_or(wanted, |c| c.name.as_str()));
        if let Some(name) = o.text("name") {
            if names.contains(&name.to_lowercase()) || s.map_scene().active_entities().any(|(_, e)| e.name.eq_ignore_ascii_case(name)) {
                return Err(format!("`{name}` is taken. Outputs reach everything with a name, so give new objects one of their own."));
            }
            names.push(name.to_lowercase());
            e.set("targetname", name);
        }
        e.set("origin", format_vec3(o.point("at").unwrap_or_default(), 2));
        e.set("angles", format_vec3(o.point("angles").unwrap_or_default(), 2));
        for (key, value) in class.map(first_properties).unwrap_or_default() {
            e.set(&key, value);
        }
        for (key, value) in o.pairs("properties")? {
            if !["classname", "targetname", "origin", "angles"].contains(&key.to_ascii_lowercase().as_str()) {
                keys.push(key.clone());
            }
            e.set(&key, value);
        }
        for (key, value) in &e.properties {
            check_pair(key, value)?;
        }
        if class.is_some_and(|c| c.kind == ClassKind::Solid) && !e.get("model").is_some_and(|m| m.starts_with('*')) {
            notes.push(format!("{wanted} needs a shape: set `model` to the *number of a similar object in this map, for example by copying one."));
        }
        new.push(e.properties);
    }
    let drop = a.flag("drop_to_floor");
    let vfs = s.vfs.clone();
    let count = new.len();
    let ids = s.map_scene_mut().as_one(format!("Add {count}"), |scene| {
        let ids = scene.insert("Add", new);
        if drop {
            scene.refresh_shapes(Some(&vfs)); // how far down depends on their size
            scene.drop_to_floor();
        }
        ids
    });
    touched(s);
    notes.extend(doubts(s, s.map_scene(), &ids, &keys));
    with_notes(json!({ "added": briefs(s.map_scene(), &ids) }), notes)
}

fn change_objects(s: &mut EditorState, a: &Args) -> Outcome {
    the_map(s)?;
    let mut plan = Vec::new();
    let mut keys = Vec::new();
    for c in a.objects("changes") {
        let ids = ids(s.map_scene(), c.list("ids"))?;
        let set = c.pairs("set")?;
        for (key, value) in &set {
            check_pair(key, value)?;
            keys.push(key.clone());
        }
        let remove: Vec<String> = c.list("remove").iter().filter_map(|r| r.as_str()).map(|r| r.trim().to_lowercase()).collect();
        if remove.iter().any(|r| r == "classname") {
            return Err("An object cannot be without a class.".into());
        }
        if set.is_empty() && remove.is_empty() {
            return Err("A change needs `set` or `remove`.".into());
        }
        plan.push((ids, set, remove));
    }
    let all: Vec<SceneEntityId> = plan.iter().flat_map(|p| p.0.clone()).collect();
    let changed = s.map_scene_mut().as_one("Change objects", |scene| {
        let mut changed = false;
        for (ids, set, remove) in &plan {
            changed |= scene.edit("Change objects", ids, |e| {
                set.iter().for_each(|(k, v)| e.set(k, v.clone()));
                e.properties.retain(|(k, _)| !remove.contains(&k.to_lowercase()));
            });
        }
        scene.select(all.iter().copied());
        changed
    });
    touched(s);
    let notes = doubts(s, s.map_scene(), &all, &keys);
    with_notes(json!({ "changed": changed, "objects": briefs(s.map_scene(), &all) }), notes)
}

fn move_objects(s: &mut EditorState, a: &Args) -> Outcome {
    s.refresh();
    let list = ids(the_map(s)?, a.list("ids"))?;
    let (to, by, turn, angles, drop) = (a.point("to"), a.point("by"), a.number("turn"), a.point("angles"), a.flag("drop_to_floor"));
    if to.is_none() && by.is_none() && turn.is_none() && angles.is_none() && !drop {
        return Err("Say how: to, by, turn, angles or drop_to_floor.".into());
    }
    if to.is_some() && by.is_some() {
        return Err("Either `to` or `by`.".into());
    }
    let first = list[0];
    let moved = s.map_scene_mut().as_one("Move", |scene| {
        // everything turns around the one that was selected last
        scene.select(list.iter().skip(1).copied().chain([first]));
        let mut moved = false;
        if let Some(drag) = scene.begin_transform() {
            let offset = to.map(|to| to - drag.pivot).or(by).unwrap_or_default();
            scene.update_transform(&drag, offset, Quat::from_rotation_z(turn.unwrap_or(0.0).to_radians()));
            moved |= scene.finish_transform(drag, "Move");
        }
        if let Some(angles) = angles {
            moved |= scene.set_property(&list, "angles", &format_vec3(angles, 2), None);
        }
        moved | (drop && scene.drop_to_floor())
    });
    touched(s);
    done(json!({ "moved": moved, "objects": briefs(s.map_scene(), &list) }))
}

fn copy_objects(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = the_map(s)?;
    let list = ids(scene, a.list("ids"))?;
    scene.select(list);
    let new = scene.duplicate_selected(a.point("by").unwrap_or_default());
    touched(s);
    done(json!({ "added": briefs(s.map_scene(), &new) }))
}

fn delete_objects(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = the_map(s)?;
    let list = ids(scene, a.list("ids"))?;
    let gone = briefs(scene, &list);
    // Who will miss them.
    let mut notes = Vec::new();
    for id in &list {
        let Some(name) = scene.get(*id).map(|e| e.name.clone()).filter(|n| !n.is_empty()) else { continue };
        let alone = !scene.active_entities().any(|(o, e)| !list.contains(&o) && e.name.eq_ignore_ascii_case(&name));
        let by = scene.set_off_by(*id).into_iter().filter(|(o, _)| !list.contains(o)).count();
        if alone && by > 0 {
            notes.push(format!("{by} connection(s) of other objects still name `{name}`."));
        }
    }
    scene.select(list);
    scene.delete_selected();
    touched(s);
    with_notes(json!({ "deleted": gone }), notes)
}

fn reset_objects(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = the_map(s)?;
    let list = ids(scene, a.list("ids"))?;
    scene.select(list.iter().copied());
    let changed = scene.reset_selected();
    touched(s);
    done(json!({ "changed": changed, "objects": briefs(s.map_scene(), &list) }))
}

fn connect_objects(s: &mut EditorState, a: &Args) -> Outcome {
    the_map(s)?;
    let scene = s.map_scene();
    let (mut plan, mut notes) = (Vec::new(), Vec::new());
    for c in a.objects("connections") {
        let from = ids(scene, &c.0.get("from").cloned().into_iter().collect::<Vec<_>>())?[0];
        let text = |key: &str| c.text(key).unwrap_or_default().to_owned();
        let connection = Connection {
            target: text("target"),
            input: text("input"),
            parameter: text("parameter"),
            delay: c.number("delay").map_or("0".into(), |d| d.to_string()),
            times: c.whole("times").unwrap_or(-1).to_string(),
            script: text("script"),
            condition: text("only_if"),
            rest: String::new(),
        };
        if let Some(problem) = connection.problem() {
            return Err(problem.to_owned());
        }
        let Some(e) = scene.get(from) else { continue };
        let mut when = c.need("when")?.to_owned();
        if let Some(class) = s.defs.get(&e.classname) {
            match class.output(&when) {
                Some(known) => when.clone_from(&known.name),
                None => {
                    let known: Vec<&str> = class.outputs.iter().map(|o| o.name.as_str()).collect();
                    let known = if known.is_empty() { "none at all".into() } else { known.join(", ") };
                    return Err(format!("{} has no output `{when}`. It has: {known}", class.name));
                }
            }
        }
        if !connection.target.is_empty() && !SPECIAL_TARGETS.contains(&connection.target.to_ascii_lowercase().as_str()) {
            let told = scene.called(&connection.target, from);
            let classes: Vec<&Class> = told.iter().filter_map(|id| s.defs.get(&scene.get(*id)?.classname)).collect();
            if told.is_empty() {
                notes.push(format!("Nothing in the map is called `{}` yet.", connection.target));
            } else if !classes.is_empty() && !classes.iter().any(|c| c.inputs.iter().any(|i| i.name.eq_ignore_ascii_case(&connection.input))) {
                let known: Vec<&str> = classes[0].inputs.iter().map(|i| i.name.as_str()).collect();
                notes.push(format!("{} may not know `{}`. It knows: {}", classes[0].name, connection.input, known.join(", ")));
            }
        }
        let value = connection.to_value();
        check_pair(&when, &value)?;
        plan.push((from, when, value));
    }
    s.map_scene_mut().as_one("Connect", |scene| {
        for (from, when, value) in &plan {
            scene.add_property(*from, when, value);
        }
        scene.select(plan.iter().map(|p| p.0));
    });
    touched(s);
    with_notes(json!({ "connected": plan.len() }), notes)
}

fn disconnect_objects(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = the_map(s)?;
    let id = ids(scene, &a.0.get("id").cloned().into_iter().collect::<Vec<_>>())?[0];
    let there: Vec<usize> = scene.get(id).map(|e| e.connections().map(|c| c.0).collect()).unwrap_or_default();
    let gone: Vec<usize> = a.list("connections").iter().filter_map(Value::as_u64).map(|n| n as usize).collect();
    if let Some(wrong) = gone.iter().find(|n| !there.contains(n)) {
        return Err(format!("The object has no connection with the number {wrong}. Use read_objects."));
    }
    scene.edit("Disconnect", &[id], |e| {
        let mut at = 0;
        e.properties.retain(|_| {
            at += 1;
            !gone.contains(&(at - 1))
        });
    });
    scene.select([id]);
    touched(s);
    done(json!({ "removed": gone.len() }))
}

fn change_view(s: &mut EditorState, a: &Args) -> Outcome {
    let scene = the_map(s)?;
    if a.flag("show_all") {
        scene.show_all();
    }
    if !a.list("only").is_empty() {
        let only = ids(scene, a.list("only"))?;
        let rest: Vec<SceneEntityId> = scene.active_entities().map(|e| e.0).filter(|id| !only.contains(id)).collect();
        scene.set_hidden(&rest, true);
        scene.set_hidden(&only, false);
    }
    let hide = ids(scene, a.list("hide"))?;
    scene.set_hidden(&hide, true);
    let v = &mut s.viewport;
    let switches = [
        ("markers", &mut v.show.markers),
        ("volumes", &mut v.show.volumes),
        ("fixed_props", &mut v.show.fixed_props),
        ("textures", &mut v.show_textures),
        ("baked_light", &mut v.show_baked_light),
    ];
    for (key, switch) in switches {
        *switch = a.0.get(key).and_then(Value::as_bool).unwrap_or(*switch);
    }
    done(json!({ "markers": v.show.markers, "volumes": v.show.volumes, "fixed_props": v.show.fixed_props, "textures": v.show_textures, "baked_light": v.show_baked_light }))
}
