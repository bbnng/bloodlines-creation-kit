//! The list of tools, and those that belong to the editor as a whole.

use std::sync::OnceLock;

use bck_mcp::{Ask, Nature, Offer, Reply, Resource, Tool};
use bck_project::{check_scripts, find_conflicts};
use bck_vfs::{blse_log, mods_of, save_order};
use serde_json::{Map, Value, json};

use super::args::{Args, boolean, integer, list_of, object, string};
use super::{Outcome, character_tools, done, file_tools, guide, item_tools, map_tools, model_tools, open_window, picture, picture_tools, quest_tools, then, voice_tools};
use crate::EditorState;
use crate::docs::Doc;
use crate::log_doc;
use crate::scripts_doc::place_of;
use crate::state::Notice;

pub type Run = fn(&mut EditorState, &Args) -> Outcome;

fn table() -> &'static [(Tool, Run)] {
    static TABLE: OnceLock<Vec<(Tool, Run)>> = OnceLock::new();
    TABLE.get_or_init(|| [own_tools(), map_tools::tools(), picture::tools(), file_tools::tools(), quest_tools::tools(), item_tools::tools(), character_tools::tools(), model_tools::tools(), picture_tools::tools(), voice_tools::tools()].into_iter().flatten().collect())
}

pub fn title(name: &str) -> &'static str {
    table().iter().find(|(t, _)| t.name == name).map_or("", |(t, _)| t.title)
}

pub fn tool(name: &'static str, title: &'static str, nature: Nature, about: &'static str, input: Value, run: Run) -> (Tool, Run) {
    (Tool { name, title, about, nature, input }, run)
}

/// Whether doing it twice is the same as once.
pub fn only_looks(ask: &Ask) -> bool {
    match ask {
        Ask::Read { .. } => true,
        Ask::Call { tool, .. } => table().iter().any(|(t, _)| t.name == tool && t.nature == Nature::Read),
    }
}

/// Everything an assistant can get here.
pub fn offer() -> Offer {
    let copy = |t: &Tool| Tool { input: t.input.clone(), ..*t };
    Offer {
        name: "bloodlines-creation-kit",
        title: "Bloodlines Creation Kit",
        version: env!("CARGO_PKG_VERSION"),
        instructions: guide::SHORT.to_owned(),
        tools: table().iter().map(|(t, _)| copy(t)).collect(),
        resources: vec![Resource {
            uri: guide::GUIDE,
            name: "Modding guide",
            about: "How maps, conversations, items, quests and scripts of the game work, and how to change them with these tools",
            mime: "text/markdown",
        }],
        templates: vec![Resource {
            uri: "bloodlines://file/{+path}",
            name: "A file of the game",
            about: "Any text file as the game reads it, with the mods' changes in it: bloodlines://file/vdata/system/quests_santamonica.txt",
            mime: "text/plain",
        }],
        prompts: guide::prompts(),
    }
}

/// Starts what an assistant asked for.
pub fn begin(s: &mut EditorState, ask: &Ask) -> Outcome {
    match ask {
        Ask::Call { tool, arguments } => {
            let (_, run) = table().iter().find(|(t, _)| t.name == tool).ok_or_else(|| format!("There is no tool `{tool}`"))?;
            run(s, &Args(arguments))
        }
        Ask::Read { uri } if uri == guide::GUIDE => Ok(super::Step::Done(Reply::text(guide::LONG))),
        Ask::Read { uri } => {
            let path = uri.strip_prefix("bloodlines://file/").ok_or_else(|| format!("There is nothing at {uri}"))?;
            Ok(super::Step::Done(Reply::text(file_tools::text_of(s, &path.replace("%20", " "))?)))
        }
    }
}

// ------------------------------------------------------------------------- helpers for all

/// Runs `work` and returns the messages it showed the user.
pub fn hearing(s: &mut EditorState, work: impl FnOnce(&mut EditorState)) -> Vec<Notice> {
    let before = s.last_notice();
    work(s);
    s.notices.iter().filter(|n| n.id > before).cloned().collect()
}

pub fn spoken(notices: &[Notice]) -> String {
    let one = |n: &Notice| if n.body.is_empty() { n.title.clone() } else { format!("{}: {}", n.title, n.body) };
    notices.iter().map(one).collect::<Vec<_>>().join("\n")
}

pub fn need_game(s: &EditorState) -> Result<(), String> {
    if s.vfs.is_empty() {
        return Err("The game's files are not open. The user has to choose the game's folder in the editor: File > Choose game folder.".into());
    }
    Ok(())
}

pub fn need_mod(s: &EditorState) -> Result<String, String> {
    let folder = s.settings.mod_folder.trim();
    if folder.is_empty() {
        return Err("No mod is chosen to save into. Ask the user which one, or for a name for a new one, then use choose_mod.".into());
    }
    Ok(folder.to_owned())
}

// ------------------------------------------------------------------------------- the tools

fn own_tools() -> Vec<(Tool, Run)> {
    use Nature::*;
    vec![
        tool("get_status", "Look at the editor", Read, "What is open in the editor: the game, the mod that saves go into, the map, open files, unsaved changes, what the user has selected and what the camera looks at. Start with this.", object(&[], json!({})), status),
        tool("choose_mod", "Choose the mod", Change, "Chooses the mod folder that saves go into. A new name makes a new mod with the first save.", object(&["folder"], json!({ "folder": string("Folder name, like my_mod") })), choose_mod),
        tool("list_mods", "List the mods", Read, "The installed mods in the order the game loads them; if two change the same thing, the later one wins.", object(&[], json!({})), list_mods),
        tool("set_mod_order", "Change the mod order", Outside, "Writes the load order: all mods, first to last, each on or off. Mods you leave out keep their place at the end.", object(&["mods"], json!({ "mods": list_of(object(&["folder"], json!({ "folder": string("Folder name"), "on": boolean("Whether the game uses it (usual: yes)") })), "First to last") })), set_mod_order),
        tool("check_conflicts", "Look for mod conflicts", Read, "What installed mods take from each other: the same value of an object, line or item set by two of them, a file that two bring, a change that no longer finds its object. Only sees what is saved.", object(&[], json!({ "mod": string("Only conflicts of this mod folder") })), check_conflicts),
        tool("check_scripts", "Check the scripts", Read, "Looks for mistakes in scripts before the game is started: code its Python 2.1 cannot read, names nobody knows, calls with too few or too many values, items, quests and objects that do not exist. Sees script files and the code in conversations, connections and quests, as they are saved.", object(&[], json!({ "all": boolean("Also the mistakes of the game itself and of other mods (usual: only those of the chosen mod)"), "path": string("Only this file") })), check_the_scripts),
        tool("save", "Save to the mod", Outside, "Saves all unsaved changes, of the map and of open files, into the chosen mod. The game's own files are never changed. Changes before this exist only in the editor.", object(&[], json!({})), save),
        tool("undo", "Undo or redo", Change, "Takes back the last steps in the map, or in an open file. Every tool call that changes something is one step.", object(&[], json!({ "steps": integer("How many (usual: 1)"), "redo": boolean("Do them again instead"), "path": string("An open file; without it the map") })), undo),
        tool("play_map", "Start the game", Outside, "Starts the real game directly in the open map, for the user to try it. Save first. Only do this if the user wants it.", object(&[], json!({})), play),
        tool("read_game_log", "Read the game's log", Read, "What the script extender (BLSE) wrote when the game last ran: errors in scripts, mods that could not be loaded. The newest lines come last.", object(&[], json!({ "search": string("Only lines with all these words"), "problems": boolean("Only lines that look like something went wrong"), "lines": integer("How many of the last ones (usual: 80)") })), read_log),
        tool("read_again", "Read everything again", Change, "Reads the game's files, the open map and open files again, after something outside the editor changed them.", object(&[], json!({})), read_again),
        tool("show_to_user", "Show it to the user", Change, "Brings something in front of the user in the editor's window: a map, a model, a file, or objects of the open map (selected, with the camera on them). Opens the window if there is none.", object(&[], json!({ "path": string("A file of the game"), "quest": string("A quest's title: opens the quest window on it"), "item": string("An item's class: opens the item window on it"), "stats": string("Name of characters' stats: opens the window with them"), "line": integer("With a conversation: the line to select"), "as_tree": boolean("With a conversation: as a picture of cards and lines, or as a list"), "objects": list_of(json!({ "type": "integer" }), "Ids of objects in the open map") })), show),
    ]
}

fn status(s: &mut EditorState, _: &Args) -> Outcome {
    let mut out = json!({
        "game": s.settings.game.as_ref().map(|g| g.display().to_string()),
        "mod": Some(s.settings.mod_folder.trim()).filter(|m| !m.is_empty()),
        "window": s.has_window(),
    });
    if let Some(o) = s.organizer() {
        out["mod_organizer"] = json!({ "profile": o.profile, "note": "The mods are kept in Bloodlines Mod Organizer: saves go there, and the game is started from there." });
    }
    if !s.vfs.problems.is_empty() {
        out["left_out"] = json!(s.vfs.problems);
    }
    if s.settings.game.as_deref().is_some_and(|g| !bck_vfs::has_blse(g)) {
        out["no_blse"] = json!("The Bloodlines Script Extender is not installed, and the game only uses mods with it. Tell the user.");
    }
    if s.vfs.is_empty() {
        out["note"] = json!("The game's files are not open: the user has to choose the game's folder in the editor.");
    }
    if let Some(map) = s.map() {
        let scene = s.map_scene();
        let (added, changed, removed) = scene.pending_edit_counts();
        out["map"] = json!({
            "path": map.name,
            "name": s.shown_map_name(map.stem()),
            "objects": scene.active_entities().count(),
            "unsaved": { "added": added, "changed": changed, "removed": removed },
            "undo": scene.undo_label(),
            "selected": scene.selection().iter().take(20).filter_map(|id| map_tools::brief(scene, *id)).collect::<Value>(),
        });
        if s.model_shown().is_none() {
            let cam = &s.viewport.camera;
            out["map"]["camera"] = json!({ "from": super::args::point(cam.eye()), "at": super::args::point(cam.target) });
        }
    }
    if let Some(model) = s.model_shown() {
        out["model_shown"] = json!(model);
    }
    let files: Vec<Value> = s.docs.iter().filter(|d| d.is_file()).map(|d| json!({ "path": d.path(), "unsaved": d.changes() })).collect();
    if !files.is_empty() {
        out["files"] = json!(files);
    }
    if let Some(front) = s.front_doc().filter(|d| d.is_file()) {
        out["user_looks_at"] = json!(front.path());
    }
    done(out)
}

fn choose_mod(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let folder = a.need("folder")?;
    let folder = bck_project::clean_mod_folder(folder)?.to_owned();
    let there = s.vfs.current_blse_mods().into_iter().find(|m| m.folder_name.eq_ignore_ascii_case(&folder));
    let name = there.as_ref().map_or(folder, |m| m.folder_name.clone());
    s.set_mod(&name);
    done(json!({ "mod": name, "new": there.is_none(), "on": there.is_none_or(|m| m.enabled) }))
}

fn mod_list(s: &EditorState) -> Value {
    let own = s.settings.mod_folder.trim();
    let one = |m: &bck_vfs::BlseModInfo| {
        let mut out = json!({ "folder": m.folder_name, "name": m.display_name, "on": m.enabled });
        if let Some(v) = &m.version {
            out["version"] = json!(v);
        }
        if m.folder_name.eq_ignore_ascii_case(own) {
            out["chosen"] = json!(true);
        }
        out
    };
    s.vfs.current_blse_mods().iter().map(one).collect()
}

fn list_mods(s: &mut EditorState, _: &Args) -> Outcome {
    need_game(s)?;
    done(json!({ "mods": mod_list(s) }))
}

fn set_mod_order(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    if s.map_scene().has_unsaved_edits() {
        return Err("The map has unsaved changes, and the new order needs it to be read again. Save first.".into());
    }
    let root = s.settings.game.clone().unwrap_or_default();
    let installed = mods_of(&root, None).map_err(|e| e.to_string())?;
    let mut order: Vec<(String, bool)> = Vec::new();
    for m in a.objects("mods") {
        let name = m.need("folder")?;
        let there = installed.iter().find(|i| i.folder_name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("There is no mod folder `{name}`"))?;
        if order.iter().any(|o| o.0 == there.folder_name) {
            return Err(format!("`{name}` is in the list twice"));
        }
        order.push((there.folder_name.clone(), m.0.get("on").is_none_or(|on| on == true)));
    }
    let rest = installed.iter().filter(|m| !order.iter().any(|o| o.0 == m.folder_name)).map(|m| (m.folder_name.clone(), m.enabled));
    let rest: Vec<_> = rest.collect();
    order.extend(rest);
    save_order(&root, &order).map_err(|e| e.to_string())?;
    s.reload();
    then(|s| done(json!({ "mods": mod_list(s) })))
}

fn check_conflicts(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let only = a.text("mod");
    let of = |name: &str| only.is_none_or(|o| o.eq_ignore_ascii_case(name));
    let all = find_conflicts(&s.vfs, &s.vfs.current_blse_mods());
    let hits: Vec<_> = all.iter().filter(|c| of(&c.loser) || of(&c.winner)).collect();
    let shown = hits.iter().take(100).map(|c| {
        let mut one = json!({ "file": c.path, "lost": c.loser, "wins": c.winner, "about": c.sentence() });
        if !c.what.is_empty() {
            one["what"] = json!(c.what);
        }
        one
    });
    done(json!({ "count": hits.len(), "conflicts": shown.collect::<Value>() }))
}

fn check_the_scripts(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let folder = s.settings.mod_folder.trim().to_owned();
    let (all, only) = (a.flag("all") || folder.is_empty(), a.text("path").map(str::to_owned));
    s.need_catalog();
    if s.texts.is_none() {
        s.read_texts();
    }
    then(move |s| {
        let texts = s.texts.clone().ok_or("The game's texts could not be read.")?;
        let catalog = s.catalog.clone().unwrap_or_default();
        let (found, _) = check_scripts(&s.vfs, &folder, &texts, &s.defs, &catalog);
        let hits: Vec<_> = found.iter().filter(|p| (all || p.own) && only.as_ref().is_none_or(|o| o.eq_ignore_ascii_case(&p.path))).collect();
        let shown = hits.iter().take(150).map(|p| json!({ "file": p.path, "where": place_of(s, p), "sort": p.kind.label(), "problem": p.what, "code": p.code.chars().take(200).collect::<String>() }));
        done(json!({ "count": hits.len(), "problems": shown.collect::<Value>(), "note": "Saved state only: unsaved changes are not seen." }))
    })
}

fn save(s: &mut EditorState, _: &Args) -> Outcome {
    let folder = need_mod(s)?;
    s.commit_property();
    let before = s.unsaved();
    if before == 0 {
        return done(json!({ "saved": 0, "note": "There was nothing to save." }));
    }
    let said = hearing(s, |s| {
        s.save();
    });
    let left = s.unsaved();
    if left == before {
        return Err(spoken(&said));
    }
    then(move |_| done(json!({ "mod": folder, "unsaved_left": left, "messages": spoken(&said) })))
}

fn undo(s: &mut EditorState, a: &Args) -> Outcome {
    let (steps, redo) = (a.limit("steps", 1, 1000), a.flag("redo"));
    if let Some(path) = a.text("path") {
        let doc = s.docs.iter_mut().find(|d| d.path().eq_ignore_ascii_case(path)).ok_or_else(|| format!("{path} is not open"))?;
        let can = |d: &Doc| if redo { d.can_redo() } else { d.can_undo() };
        let count = (0..steps).take_while(|_| can(doc) && { doc.undo_or_redo(!redo); true }).count();
        return done(json!({ "steps": count, "unsaved": doc.changes() }));
    }
    s.commit_property();
    let scene = map_tools::the_map(s)?;
    let mut undone = Vec::new();
    for _ in 0..steps {
        let label = if redo { scene.redo_label() } else { scene.undo_label() }.map(str::to_owned);
        let Some(label) = label else { break };
        if redo { scene.redo() } else { scene.undo() };
        undone.push(label);
    }
    done(json!({ "steps": undone }))
}

fn play(s: &mut EditorState, _: &Args) -> Outcome {
    s.commit_property();
    if s.unsaved() > 0 {
        return Err("There are unsaved changes, which the game would not have. Save first.".into());
    }
    if s.map().is_none() {
        return Err("No map is open.".into());
    }
    let said = hearing(s, EditorState::start_game);
    done(json!({ "messages": spoken(&said) }))
}

fn read_log(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let root = s.settings.game.clone().unwrap_or_default();
    let path = blse_log(&root);
    let bytes = std::fs::read(&path).map_err(|e| format!("There is no log yet; BLSE writes it when the game runs. ({e})"))?;
    let search = a.text("search").unwrap_or_default().to_lowercase();
    let hit = |l: &&str| {
        let l = l.to_lowercase();
        search.split_whitespace().all(|w| l.contains(w)) && (!a.flag("problems") || log_doc::is_trouble(&l))
    };
    let all = String::from_utf8_lossy(&bytes);
    let hits: Vec<&str> = all.lines().filter(hit).collect();
    let shown = hits.len().saturating_sub(a.limit("lines", 80, 1000));
    done(json!({ "file": path.display().to_string(), "found": hits.len(), "lines": hits[shown..] }))
}

fn read_again(s: &mut EditorState, _: &Args) -> Outcome {
    need_game(s)?;
    if s.map_scene().has_unsaved_edits() {
        return Err("The map has unsaved changes that would be lost. Save or undo them first.".into());
    }
    s.reload();
    then(|s| status(s, &Args(&Map::new())))
}

fn show(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    if !s.has_window() {
        if s.unsaved() > 0 {
            return Err("There is no window yet, and it would not have the unsaved changes. Save first.".into());
        }
        let map = a.text("path").filter(|p| p.to_ascii_lowercase().ends_with(".bsp")).or(s.map().map(|m| m.name.as_str()));
        open_window(&s.settings, map)?;
        return done(json!({ "note": "The editor's window is opening. From the next call on you work in it; give it a few seconds." }));
    }
    let path = a.text("path").map(str::to_owned);
    if let Some(path) = &path {
        if s.vfs.get(path).is_none() {
            return Err(file_tools::not_there(s, path));
        }
        if path.to_ascii_lowercase().ends_with(".bsp") && s.map_scene().has_unsaved_edits() {
            return Err("The open map has unsaved changes. Save or undo them first.".into());
        }
        s.open(path);
    }
    if let Some(title) = a.text("quest") {
        s.open_quest(quest_tools::area(s, title)?, Some(title));
    }
    if let Some(class) = a.text("item") {
        let class = class.to_ascii_lowercase();
        if s.vfs.get(&format!("vdata/items/{class}.txt")).is_none() {
            return Err(format!("The game has no item `{class}`. read_items lists them."));
        }
        s.open_item(&class);
    }
    if let Some(stats) = a.text("stats") {
        s.need_catalog();
        if !s.catalog.as_deref().is_some_and(|c| c.sheets.get(stats).is_some()) {
            return Err(format!("There are no stats called `{stats}`. read_stats lists them."));
        }
        s.open_sheet(stats);
    }
    if let Some(tree) = a.0.get("as_tree").and_then(Value::as_bool) {
        s.settings.talk_tree = tree;
    }
    let line = a.whole("line").and_then(|n| usize::try_from(n).ok());
    if let (Some(line), Some(d)) = (line, crate::dialogue::front(s)) {
        d.reveal(line);
    }
    let objects: Vec<Value> = a.list("objects").to_vec();
    then(move |s| {
        if !objects.is_empty() {
            s.close_model();
            let ids = map_tools::ids(s.map_scene(), &objects)?;
            s.front = None;
            s.select(ids);
            s.refresh();
            s.frame_selection();
        }
        done(json!({ "shown": path, "selected": s.scene.selection().len() }))
    })
}
