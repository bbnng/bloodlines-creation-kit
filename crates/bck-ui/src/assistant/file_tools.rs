//! Tools for the game's files: data, scripts, conversations, items.

use std::path::Path;

use bck_formats::dlg::{DlgFile, DlgRow};
use bck_formats::text::{decode, encode};
use bck_mcp::{Nature, Tool};
use bck_project::shops::{Goods, goods_of, sell, sell_no_more, shop_entry, shops_in, story_words};
use bck_project::{Replacement, TextSort, class_problem, lines_of_mod, new_dialogue_problem, create_item, files_changed_by, item_class_of, template_problem};
use bck_vfs::mod_dir;
use serde_json::{Value, json};

use super::args::{Args, boolean, integer, list_of, object, one_of, string};
use super::tools::{Run, need_game, need_mod, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::data_doc::{VENDORS, merchant_problem, merchants};
use crate::docs::Doc;
use crate::sound::voice;
use crate::text_doc::TextDoc;

pub fn tools() -> Vec<(Tool, Run)> {
    use Nature::*;
    let sorts = ["map", "dialogue", "data", "script"];
    let line = |more: Value| {
        let mut fields = json!({
            "text": string("What is said, or the player's reply"),
            "female_text": string("For a female player character, if different"),
            "malkavian_text": string("For a Malkavian player character, if different"),
            "next": integer("Replies and start rules: the character's line that follows; 0 ends the conversation"),
            "condition": string("Python: the reply is only there if this is true, like G.Trip_Met == 1, or a skill check like Persuasion 4 (at least 4), or both with & between them"),
            "action": string("Python that runs, like pc.GiveItem('item_g_lockpick') or G.Trip_Met = 1"),
            "mood": string("The character's lines only: Python that runs when the line comes, mostly for the face, like npc.SetDisposition('Joy', 1). Others: Neutral, Anger, Sad, Fear, Confused, Disgust, Flirt"),
        });
        for (key, value) in more.as_object().into_iter().flatten() {
            fields[key] = value.clone();
        }
        fields
    };
    let change = object(&["do"], line(json!({
        "do": one_of(&["change", "add_line", "add_reply", "add_start", "remove"], "change: set fields of a line. add_line: something new the character says. add_reply: something the player can answer. add_start: a rule to begin with line `next` if `condition` is true; the first rule that fits counts, without one line 1 begins. remove: empty a line"),
        "line": integer("change, remove: its number. add_line: the number it should get (usual: a free one behind all others). Later changes in the same call can use it"),
        "to": integer("add_reply: the number of the character's line it answers"),
    })));
    vec![
        tool("list_files", "List files", Read, "Files of the game, mods included: models, textures, sounds, scripts, data.", object(&[], json!({
            "search": string("Words in the path, like santa monica .dlg"),
            "of_mod": boolean("Only files the chosen mod changes"),
            "limit": integer("How many at most (usual: 100)"),
        })), list_files),
        tool("read_file", "Read a file", Read, "A text file as the game reads it, with all mods' changes and unsaved edits in it: data (vdata/...txt), scripts (python/...py), materials (.vmt). For conversations use read_dialogue. Paths that begin with blse/ are the chosen mod's own files for the script extender, like blse/scripts/my_script.py.", object(&["path"], json!({
            "path": string("Like vdata/items/item_w_katana.txt"),
            "from_line": integer("The first line to give (usual: 1)"),
            "lines": integer("How many (usual: 400)"),
        })), read_file),
        tool("edit_file", "Edit a file", Change, "Replaces parts of a text file. Data files are saved as only the entries you changed, so other mods can change the same file; scripts are saved whole. Nothing is written until you use save.", object(&["path", "edits"], json!({
            "path": string("The file"),
            "edits": list_of(object(&["old", "new"], json!({
                "old": string("The text to replace, exactly as read_file gives it. It has to be there once"),
                "new": string("What comes in its place"),
                "all": boolean("Replace it everywhere"),
            })), "One after the other"),
        })), edit_file),
        tool("write_file", "Write a file", Change, "Gives a text file a whole new content, or makes a new one: a script, a material. Prefer edit_file for files that exist. Nothing is written until you use save.", object(&["path", "text"], json!({ "path": string("Where it is in the game, like python/santamonica/my_script.py or blse/scripts/my_script.py"), "text": string("The whole content") })), write_file),
        tool("replace_text", "Replace in the whole mod", Outside, "Puts another text in the place of one in many files at once: maps, conversations, data files and scripts, also the mod's own ones for the script extender. For a new name of an object, an item or a variable. Usually only in what the chosen mod has or changes. Names of properties, numbers of lines and names of files stay. Try it with `only_show` first. It writes the files right away, so save before; `undo` takes the last one back.", object(&[], json!({
            "text": string("What is there now. Case does not matter"),
            "with": string("What comes in its place"),
            "part_of_names": boolean("Also inside longer names: door_10 when the text is door_1 (usual: no)"),
            "in": one_of(&["map", "dialogue", "data", "script"], "Only there"),
            "whole_game": boolean("Also the game's own lines and those of other mods, as changes of this mod (usual: no)"),
            "only_show": boolean("Change nothing, list what would be new"),
            "undo": boolean("Take back the last replacement instead"),
        })), replace_text),
        tool("search_game", "Search the whole game", Read, "Finds text in all maps, conversations, data files and scripts: where a name, an item, a quest or a variable is used.", object(&["text"], json!({
            "text": string("What to look for"),
            "in": one_of(&sorts, "Only there"),
            "whole_names": boolean("Do not find door_10 for door_1"),
            "limit": integer("How many at most (usual: 60)"),
        })), search_game),
        tool("read_dialogue", "Read a conversation", Read, "Lines of a conversation (.dlg): what the character says, the replies to it, conditions, actions, and what is wrong. `nothing_leads_to`: lines no reply or start rule reaches; only a script could start with them. Paths: list_files with .dlg.", object(&["path"], json!({
            "path": string("Like dlg/santa monica/mercurio.dlg"),
            "from": integer("First line number"),
            "to": integer("Last line number"),
            "search": string("Only lines with all these words"),
            "limit": integer("How many at most (usual: 80)"),
        })), read_dialogue),
        tool("change_dialogue", "Change a conversation", Change, "Changes a conversation. A line of the character is followed by its replies; each reply names the character's next line. The game shows 4 replies at most. Text cannot have braces. All changes count together or, if one fails, not at all. Nothing is written until you use save.", object(&["path", "changes"], json!({ "path": string("The .dlg file"), "new": boolean("Start a new conversation at this path, like dlg/my_mod/guard.dlg. A character has it when that is its dialogname"), "changes": list_of(change, "One after the other") })), change_dialogue),
        tool("create_item", "Create an item", Outside, "Makes a new item in the chosen mod that behaves like one of the game's. Its data is then at vdata/items/<class>.txt, to change with change_item. Written at once.", object(&["class", "based_on"], json!({
            "class": string("Its new class name: item_w_ for weapons, item_g_ for things, item_a_ for clothes; a-z, 0-9 and _"),
            "based_on": string("The item it behaves like, such as item_w_katana"),
            "name": string("Its name in the game"),
        })), new_item),
        tool("sell_item", "Let a merchant sell it", Change, "Adds an item to a merchant's goods, changes from when on it is there, or takes it away. With a merchant alone: lists the goods. Without one: lists the merchants. The shop opens when a reply has the action npc.StartBarter(max(G.Story_State, 0), 0); give it a next line to come back to the talk after the shop.", object(&[], json!({
            "item": string("The item's class"),
            "merchant": string("The merchant's name"),
            "new_merchant": boolean("Make this merchant: the name is the one of a character in a map"),
            "ammunition": boolean("The rounds for this gun instead of the gun. Only who has the gun sees them"),
            "from_story": integer("There once G.Story_State is this high. 0: always, 5: end of Santa Monica, 35: Hollywood, 50: Chinatown, 65: LaCroix has the sarcophagus, 150: never. Listing the goods explains each"),
            "stop": boolean("Sell it no more"),
        })), sell_item),
    ]
}

// ----------------------------------------------------------------------------------- helpers

pub fn not_there(s: &EditorState, path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or(&name);
    let like: Vec<&str> = s.vfs.entries().map(|e| e.path.as_str()).filter(|p| !stem.is_empty() && p.to_ascii_lowercase().contains(stem)).take(5).collect();
    match like.is_empty() {
        true => format!("The game has no usable file `{path}`. Use list_files."),
        false => format!("The game has no usable file `{path}`. Similar: {}", like.join(", ")),
    }
}

fn clean(path: &str) -> String {
    path.trim().trim_start_matches(['/', '\\']).replace('\\', "/")
}

/// A file of the script extender in the chosen mod; the game itself never sees it.
fn is_own(path: &str) -> bool {
    path.to_ascii_lowercase().starts_with("blse/")
}

/// The text of a file, without opening it for the user.
pub fn text_of(s: &EditorState, path: &str) -> Result<String, String> {
    need_game(s)?;
    let path = clean(path);
    if let Some(doc) = s.docs.iter().find(|d| d.path().eq_ignore_ascii_case(&path)) {
        match doc {
            Doc::Data(d) => return Ok(d.text().to_owned()),
            Doc::Text(d) => return Ok(d.edit.text.clone()),
            _ => {}
        }
    }
    if is_own(&path) {
        let bytes = std::fs::read(own_file(s, &path)?).map_err(|e| format!("The mod has no {path} ({e})"))?;
        return Ok(decode(&bytes));
    }
    if s.vfs.get(&path).is_none() {
        return Err(not_there(s, &path));
    }
    if !Doc::can_open(&path) {
        return Err(format!("{path} is not a text file. take_picture shows models and textures."));
    }
    Ok(match Doc::open(&s.vfs, &path)? {
        Doc::Data(d) => d.text().to_owned(),
        Doc::Dialogue(d) => d.file.rows.iter().map(|r| r.to_dlg_line() + "\n").collect(),
        Doc::Text(d) => d.edit.text.clone(),
        _ => String::new(),
    })
}

fn own_file(s: &EditorState, path: &str) -> Result<std::path::PathBuf, String> {
    if path.contains(':') || path.split('/').any(|p| p.is_empty() || p.starts_with('.')) {
        return Err(format!("`{path}` is no place in a mod."));
    }
    let root = s.settings.game.as_ref().ok_or("The game's files are not open.")?;
    Ok(mod_dir(root, &need_mod(s)?).join(path))
}

/// What a mod has for the script extender itself, without what the editor writes there for other files.
fn own_files(mod_folder: &Path) -> Vec<String> {
    fn walk(root: &Path, folder: &Path, out: &mut Vec<String>) {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Some(p) = path.strip_prefix(root).ok().and_then(Path::to_str) {
                out.push(p.replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(mod_folder, &mod_folder.join("blse"), &mut out);
    out.retain(|p| !["blse/merge/", "blse/maps/"].iter().any(|s| p.to_ascii_lowercase().starts_with(s)));
    out.sort();
    out
}

/// The open file, opened if needed. What the user looks at stays in front.
pub fn doc<'a>(s: &'a mut EditorState, path: &str, may_be_new: bool) -> Result<&'a mut Doc, String> {
    need_game(s)?;
    let at = s.docs.iter().position(|d| d.path().eq_ignore_ascii_case(path));
    let at = match at {
        Some(at) => at,
        None => {
            if !Doc::can_open(path) {
                return Err(format!("{path} is not a text file."));
            }
            let new = || Doc::Text(TextDoc::new(path.to_owned(), ""));
            let doc = if is_own(path) {
                match std::fs::read(own_file(s, path)?) {
                    Ok(bytes) => Doc::Text(TextDoc::new(path.to_owned(), &decode(&bytes))),
                    Err(_) if may_be_new => new(),
                    Err(e) => return Err(format!("The mod has no {path} ({e})")),
                }
            } else {
                match s.vfs.get(path).map(|e| e.path.clone()) {
                    Some(path) => Doc::open(&s.vfs, &path)?,
                    None if may_be_new => Doc::open_or_new(&s.vfs, path)?,
                    None => return Err(not_there(s, path)),
                }
            };
            s.docs.push(doc);
            s.docs.len() - 1
        }
    };
    Ok(&mut s.docs[at])
}

/// Closes a file that was only opened to try something that then failed.
pub fn tidy(s: &mut EditorState, path: &str, was_open: bool) {
    if !was_open && let Some(at) = s.docs.iter().position(|d| d.path().eq_ignore_ascii_case(path) && d.changes() == 0) {
        s.close_doc(at);
    }
}

pub fn is_open(s: &EditorState, path: &str) -> bool {
    s.docs.iter().any(|d| d.path().eq_ignore_ascii_case(path))
}

fn for_the_game(text: &str) -> Result<(), String> {
    encode(text).map(drop).map_err(|c| format!("The game cannot show the character `{c}`."))
}

// ------------------------------------------------------------------------------------- files

fn list_files(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let fits = |p: &str| {
        let p = p.to_lowercase();
        words.split_whitespace().all(|w| p.contains(w))
    };
    let hits: Vec<String> = if a.flag("of_mod") {
        let folder = need_mod(s)?;
        let root = s.settings.game.clone().unwrap_or_default();
        let own = own_files(&mod_dir(&root, &folder));
        files_changed_by(&root, &folder).into_iter().chain(own).filter(|p| fits(p)).collect()
    } else {
        s.vfs.entries().filter(|e| fits(&e.path)).map(|e| e.path.clone()).collect()
    };
    done(json!({ "found": hits.len(), "files": hits.iter().take(a.limit("limit", 100, 2000)).collect::<Vec<_>>() }))
}

fn read_file(s: &mut EditorState, a: &Args) -> Outcome {
    let path = clean(a.need("path")?);
    let text = text_of(s, &path)?;
    let text = text.replace("\r\n", "\n");
    let all: Vec<&str> = text.lines().collect();
    let first = a.whole("from_line").unwrap_or(1).max(1) as usize - 1;
    let shown: Vec<&str> = all.iter().skip(first).take(a.limit("lines", 400, 5000)).copied().collect();
    let until = first + shown.len();
    let head = if shown.len() == all.len() { String::new() } else { format!("[lines {} to {until} of {}]\n", first + 1, all.len()) };
    Ok(super::Step::Done(bck_mcp::Reply::text(head + &shown.join("\n"))))
}

/// Puts a new text into an open file as one step.
fn put(doc: &mut Doc, text: &str) -> Result<(), String> {
    for_the_game(text)?;
    match doc {
        Doc::Dialogue(_) => Err("Use change_dialogue for conversations.".into()),
        Doc::Data(d) => {
            // the file's own line ends
            let text = if d.text().contains("\r\n") { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.to_owned() };
            bck_formats::keyvalues::parse(&text).map_err(|e| format!("The file would have a mistake: {e}"))?;
            d.restore(&text).then_some(()).ok_or_else(|| "The file could not be changed.".into())
        }
        doc => doc.restore(&text.replace("\r\n", "\n")).then_some(()).ok_or_else(|| "The file could not be changed.".into()),
    }
}

/// What the editor writes there by itself and would overwrite.
fn hands_off(path: &str) -> Result<(), String> {
    let path = path.to_ascii_lowercase();
    if path.starts_with("blse/maps/") || path.starts_with("blse/merge/") || path == "blse/items.txt" {
        return Err("The editor writes this file itself. Use the tools for maps, the game's files and items instead.".into());
    }
    Ok(())
}

fn edit_file(s: &mut EditorState, a: &Args) -> Outcome {
    let path = clean(a.need("path")?);
    hands_off(&path)?;
    let was_open = is_open(s, &path);
    let mut text = match doc(s, &path, false)? {
        Doc::Data(d) => d.text().replace("\r\n", "\n"),
        Doc::Text(d) => d.edit.text.clone(),
        _ => {
            tidy(s, &path, was_open);
            return Err("Use change_dialogue for conversations.".into());
        }
    };
    let mut edit = || {
        for (i, e) in a.objects("edits").enumerate() {
            let (old, new) = (e.raw("old").unwrap_or_default().replace("\r\n", "\n"), e.raw("new").unwrap_or_default().replace("\r\n", "\n"));
            let count = if old.is_empty() { 0 } else { text.matches(&old).count() };
            match count {
                0 => return Err(format!("Edit {}: the old text is not in the file. Nothing was changed.", i + 1)),
                1 => {}
                _ if e.flag("all") => {}
                n => return Err(format!("Edit {}: the old text is there {n} times. Give more of what is around it, or use `all`. Nothing was changed.", i + 1)),
            }
            text = text.replace(&old, &new);
        }
        Ok(())
    };
    let result = edit().and_then(|()| put(doc(s, &path, false)?, &text));
    tidy(s, &path, was_open);
    result?;
    done(with_mistakes(s, json!({ "path": path, "unsaved": true }), &text))
}

fn write_file(s: &mut EditorState, a: &Args) -> Outcome {
    let path = clean(a.need("path")?);
    hands_off(&path)?;
    if path.split('/').any(|p| p.is_empty() || p.starts_with('.')) || path.contains(':') || !path.contains('/') {
        return Err(format!("`{path}` is no place in the game's files."));
    }
    let was_open = is_open(s, &path);
    let there = if is_own(&path) { own_file(s, &path)?.is_file() } else { s.vfs.get(&path).is_some() };
    let new = !was_open && !there;
    let result = doc(s, &path, true).and_then(|d| put(d, a.raw("text").unwrap_or_default()));
    tidy(s, &path, was_open);
    result?;
    done(with_mistakes(s, json!({ "path": path, "new": new, "unsaved": true }), a.raw("text").unwrap_or_default()))
}

/// Says what is wrong with a script that was just written.
fn with_mistakes(s: &EditorState, mut out: Value, text: &str) -> Value {
    let path = out["path"].as_str().unwrap_or_default().to_owned();
    if path.to_ascii_lowercase().ends_with(".py") {
        let nothing = bck_project::ScriptWorld::default();
        let found = s.scripts.as_ref().map_or(&nothing, |s| &s.world).check_file(&path, text);
        if !found.is_empty() {
            out["problems"] = found.iter().take(20).map(|p| json!({ "line": p.line, "problem": p.what, "code": p.code })).collect();
        }
    }
    out
}

fn search_game(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let words = a.need("text")?.to_owned();
    let only = sort_of(a);
    let (whole, limit) = (a.flag("whole_names"), a.limit("limit", 60, 1000));
    if s.texts.is_none() {
        s.read_texts();
    }
    then(move |s| {
        let texts = s.texts.clone().ok_or("The game's texts could not be read.")?;
        let hits = texts.find(&words, whole, 20_000);
        let hits: Vec<_> = hits.into_iter().filter(|f| only.is_none_or(|o| texts.files[f.file].sort == o)).collect();
        let one = |f: &bck_project::Found| {
            let file = &texts.files[f.file];
            let line: String = texts.line(*f).chars().take(300).collect();
            let mut out = json!({ "file": file.path, "text": line });
            match file.sort {
                TextSort::Map => out["object"] = json!(texts.owner(*f)),
                TextSort::Dialogue => out["line"] = json!(texts.place(*f)),
                _ => {}
            }
            out
        };
        let note = "Saved state only: unsaved changes are not searched.";
        done(json!({ "found": hits.len(), "hits": hits.iter().take(limit).map(one).collect::<Value>(), "note": note }))
    })
}

fn replace_text(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let folder = need_mod(s)?;
    if a.flag("undo") {
        s.undo_replace()?;
        return then(|_| done(json!({ "note": "The files are as they were before." })));
    }
    let what = Replacement { old: a.need("text")?.to_owned(), new: a.need("with")?.to_owned(), whole: !a.flag("part_of_names") };
    if let Some(problem) = what.problem() {
        return Err(problem.into());
    }
    let (only, whole_game, only_show, limit) = (sort_of(a), a.flag("whole_game"), a.flag("only_show"), 60);
    if s.texts.is_none() {
        s.read_texts();
    }
    then(move |s| {
        let texts = s.texts.clone().ok_or("The game's texts could not be read.")?;
        let own = (!whole_game).then(|| lines_of_mod(&s.vfs, &folder, &texts));
        let mut found = texts.find(&what.old, what.whole, 20_000);
        found.retain(|f| only.is_none_or(|o| texts.files[f.file].sort == o) && own.as_ref().is_none_or(|own| own.contains(f)));
        let new = |f: &bck_project::Found| what.line(texts.files[f.file].sort, texts.line(*f));
        found.retain(|f| new(f).is_some());
        if found.is_empty() {
            return Err(format!("There is no `{}` {}that could be replaced.", what.old, if whole_game { "" } else { "in what the mod has " }));
        }
        let shown: Vec<Value> = found.iter().take(limit).map(|f| json!({ "file": texts.files[f.file].path, "new": new(f).map(|n| n.chars().take(300).collect::<String>()) })).collect();
        if only_show {
            return done(json!({ "places": found.len(), "lines": shown, "note": "Nothing is changed yet." }));
        }
        s.replace_said = None;
        s.replace_in_mod(texts, found, what)?;
        then(move |s| {
            let made = s.replace_said.take().ok_or("Nothing was replaced.")??;
            done(json!({ "places": made.places, "files": made.files, "lines": shown, "notes": made.notes, "note": "Written into the mod's folder." }))
        })
    })
}

fn sort_of(a: &Args) -> Option<TextSort> {
    a.text("in").map(|i| match i {
        "map" => TextSort::Map,
        "dialogue" => TextSort::Dialogue,
        "data" => TextSort::Data,
        _ => TextSort::Script,
    })
}

// ------------------------------------------------------------------------------ conversations

fn line_json(s: &EditorState, path: &str, file: &DlgFile, at: usize) -> Value {
    let r = &file.rows[at];
    let mut out = json!({ "line": r.id(), "text": r.male_text() });
    let who = if r.is_npc() { "character" } else if r.is_start() { "start rule" } else if r.is_automatic() { "goes on by itself" } else { "player" };
    out["who"] = json!(who);
    if r.female_text() != r.male_text() && !r.female_text().is_empty() {
        out["female_text"] = json!(r.female_text());
    }
    if let Some(text) = r.cols.get(12).filter(|t| !t.is_empty()) {
        out["malkavian_text"] = json!(text);
    }
    if !r.is_npc() {
        out["next"] = r.link_id().parse::<i32>().map_or_else(|_| json!(r.link_id()), |n| json!(n));
    }
    // a script in the condition's place of a character's line runs when the line comes
    let (condition, start) = if r.is_npc() { ("", r.condition()) } else { (r.condition(), "") };
    if !condition.is_empty() {
        out["condition"] = json!(condition);
    }
    if !start.is_empty() {
        out["mood"] = json!(start);
    }
    if !r.action().is_empty() {
        out["action"] = json!(r.action());
    }
    if r.is_npc()
        && let Some(sound) = voice(&s.vfs, path, r.id(), false)
    {
        out["voice"] = json!(sound);
    }
    let problems = file.problems(at);
    if !problems.is_empty() {
        out["problems"] = json!(problems);
    }
    if file.is_changed(r) {
        out["unsaved"] = json!(true);
    }
    out
}

fn is_dialogue(path: &str) -> Result<(), String> {
    match path.to_ascii_lowercase().ends_with(".dlg") {
        true => Ok(()),
        false => Err("Conversations are .dlg files. Use list_files to find them.".into()),
    }
}

fn read_dialogue(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let path = clean(a.need("path")?);
    is_dialogue(&path)?;
    let loaded;
    let file = match s.docs.iter().find(|d| d.path().eq_ignore_ascii_case(&path)) {
        Some(Doc::Dialogue(d)) => &d.file,
        _ => {
            if s.vfs.get(&path).is_none() {
                return Err(not_there(s, &path));
            }
            loaded = bck_project::load_dialogue(&s.vfs, &path)?;
            &loaded
        }
    };
    let (from, to) = (a.whole("from").unwrap_or(0), a.whole("to").unwrap_or(i64::MAX));
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let fits = |r: &DlgRow| {
        r.is_there() && (from..=to).contains(&i64::from(r.id())) && {
            let all = r.cols.join("\n").to_lowercase();
            words.split_whitespace().all(|w| all.contains(w))
        }
    };
    let hits: Vec<usize> = (0..file.rows.len()).filter(|i| fits(&file.rows[*i])).collect();
    let shown = hits.iter().take(a.limit("limit", 80, 1000)).map(|i| line_json(s, &path, file, *i));
    let last = file.rows.iter().filter(|r| r.is_there()).map(DlgRow::id).max().unwrap_or(0);
    let mut out = json!({ "path": path, "found": hits.len(), "last_line": last, "lines": shown.collect::<Value>() });
    let loose: Vec<i32> = crate::talk_tree::Plan::new(file).loose_lines.iter().map(|i| file.rows[*i].id()).collect();
    if !loose.is_empty() {
        out["nothing_leads_to"] = json!(loose);
    }
    done(out)
}

fn fill(row: &mut DlgRow, c: &Args) -> Result<(), String> {
    for key in ["text", "female_text", "malkavian_text", "condition", "mood", "action"] {
        let Some(value) = c.raw(key) else { continue };
        if (key == "condition" && row.is_npc()) || (key == "mood" && !row.is_npc()) {
            let whose = if row.is_npc() { "a reply or a start rule" } else { "a line of the character" };
            return Err(format!("`{key}` is for {whose}, and line {} is none", row.id()));
        }
        if value.contains(['{', '}', '\n', '\r', '\t']) {
            return Err(format!("`{key}` cannot have braces, tabs or line breaks: {value}"));
        }
        for_the_game(value)?;
        let value = value.trim().to_owned();
        match key {
            "text" => {
                if value.is_empty() {
                    return Err("A line without text is not there for the game. Use remove to take it out.".into());
                }
                row.say(&value);
            }
            "female_text" => row.set_col(2, value),
            "malkavian_text" => row.set_col(12, value),
            "condition" | "mood" => row.set_col(4, value),
            _ => row.set_col(5, value),
        }
    }
    if let Some(next) = c.whole("next") {
        if row.is_npc() {
            return Err(format!("Line {} is said by the character: what follows are its replies, so it has no `next`.", row.id()));
        }
        row.set_col(3, next.to_string());
    }
    Ok(())
}

/// Does all changes; the numbers of the lines they touched.
fn change_lines(file: &mut DlgFile, a: &Args) -> Result<Vec<i32>, String> {
    let mut lines = Vec::new();
    for (i, c) in a.objects("changes").enumerate() {
        let number = |key: &str| c.whole(key).and_then(|n| i32::try_from(n).ok());
        let there = |file: &DlgFile, key: &str| {
            let n = number(key).ok_or_else(|| format!("`{key}` is missing"))?;
            file.index_of(n).filter(|at| file.rows[*at].is_there()).ok_or_else(|| format!("There is no line {n}"))
        };
        let mut one = || -> Result<i32, String> {
            match c.need("do")? {
                "change" => {
                    let at = there(file, "line")?;
                    fill(&mut file.rows[at], &c)?;
                    Ok(file.rows[at].id())
                }
                "remove" => {
                    let at = there(file, "line")?;
                    file.rows[at].clear();
                    Ok(file.rows[at].id())
                }
                "add_line" => {
                    let at = match number("line") {
                        None => file.add_line(),
                        Some(n) if n < 1 => return Err("Line numbers start at 1".into()),
                        Some(n) if file.index_of(n).is_some_and(|at| file.rows[at].is_there()) => return Err(format!("Line {n} is there already")),
                        Some(n) => {
                            let mut row = DlgRow::empty(n);
                            row.say("New line");
                            row.set_col(3, "#".into());
                            // it must not take the replies of the line before it
                            let at = file.set_row(row);
                            if file.rows[at + 1..].iter().find(|r| r.is_there()).is_some_and(|r| !r.is_npc() && !r.is_start()) {
                                return Err(format!("Line {n} would come between a line and its replies. Pick a number behind the last line"));
                            }
                            at
                        }
                    };
                    c.need("text")?;
                    fill(&mut file.rows[at], &c)?;
                    Ok(file.rows[at].id())
                }
                "add_start" => {
                    let with = there(file, "next")?;
                    if !file.rows[with].is_npc() {
                        return Err(format!("Line {} is not said by the character", file.rows[with].id()));
                    }
                    c.need("condition")?;
                    let at = file.add_start(with);
                    fill(&mut file.rows[at], &c)?;
                    Ok(file.rows[at].id())
                }
                _ => {
                    let to = there(file, "to")?;
                    if !file.rows[to].is_npc() {
                        return Err(format!("Line {} is a reply itself; only the character's lines have replies", file.rows[to].id()));
                    }
                    let at = file.add_reply(to)?;
                    c.need("text")?;
                    fill(&mut file.rows[at], &c)?;
                    Ok(file.rows[at].id())
                }
            }
        };
        lines.push(one().map_err(|e| format!("Change {}: {e}. Nothing was changed.", i + 1))?);
    }
    Ok(lines)
}

fn change_dialogue(s: &mut EditorState, a: &Args) -> Outcome {
    let path = clean(a.need("path")?);
    is_dialogue(&path)?;
    let was_open = is_open(s, &path);
    let new = a.flag("new");
    if new && was_open {
        return Err(format!("{path} is begun already. Leave out `new` to add to it."));
    }
    if let Some(problem) = Some(()).filter(|()| new).and_then(|()| new_dialogue_problem(&s.vfs, &path)) {
        return Err(problem);
    }
    let result = match doc(s, &path, new)? {
        Doc::Dialogue(d) => d.rewrite(|file| change_lines(file, a)),
        _ => Err("This is not a conversation.".into()),
    };
    tidy(s, &path, was_open);
    let mut numbers = result?;
    let order = numbers.clone();
    numbers.sort_unstable();
    numbers.dedup();
    let Some(Doc::Dialogue(d)) = s.docs.iter().find(|d| d.path().eq_ignore_ascii_case(&path)) else {
        return done(json!({ "path": path, "note": "Nothing is different now." }));
    };
    let lines = numbers.iter().filter_map(|n| d.file.index_of(*n)).map(|at| line_json(s, &path, &d.file, at));
    done(json!({ "path": path, "numbers": order, "lines": lines.collect::<Value>() }))
}

// -------------------------------------------------------------------------------------- items

fn new_item(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let folder = need_mod(s)?;
    let (class, base) = (a.need("class")?.to_owned(), a.need("based_on")?.to_ascii_lowercase());
    if item_class_of(&format!("vdata/items/{base}.txt")).is_none() || s.vfs.get(&format!("vdata/items/{base}.txt")).is_none() {
        return Err(format!("The game has no item `{base}`. read_items lists them."));
    }
    if let Some(problem) = template_problem(&base).or_else(|| class_problem(&s.vfs, &class)) {
        return Err(problem);
    }
    let report = create_item(&s.vfs, &base, &class, a.text("name").unwrap_or_default(), &folder)?;
    s.remount();
    then(move |_| done(json!({ "class": class, "data": format!("vdata/items/{class}.txt"), "mod": folder, "notes": report.notes, "try_it": format!("In the game's console: give {class}") })))
}

fn sell_item(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let item = a.text("item").map(str::to_ascii_lowercase);
    if let Some(item) = item.as_ref().filter(|i| s.vfs.get(&format!("vdata/items/{i}.txt")).is_none()) {
        return Err(format!("The game has no item `{item}`."));
    }
    let text = text_of(s, VENDORS)?;
    let nodes = bck_formats::keyvalues::parse(&text)?;
    let all = merchants(&nodes, item.as_deref().unwrap_or_default());
    let Some(wanted) = a.text("merchant") else {
        let list = all.iter().map(|(_, name, sells)| if item.is_some() { json!({ "merchant": name, "sells_it": sells }) } else { json!({ "merchant": name }) });
        return done(json!({ "merchants": list.collect::<Value>() }));
    };
    let found = shops_in(&nodes).find(|m| m.1.eq_ignore_ascii_case(wanted));
    let Some(item) = item else {
        let (_, name, node) = found.ok_or_else(|| format!("There is no merchant `{wanted}`."))?;
        let one = |g: Goods| json!({ "item": g.item, "ammunition": g.ammo, "from_story": g.from, "that_is": story_words(g.from) });
        return done(json!({ "merchant": name, "goods": goods_of(node).into_iter().map(one).collect::<Value>() }));
    };
    let ammo = a.flag("ammunition");
    let from = a.whole("from_story").map(|n| n.clamp(0, 999) as i32);
    let note = "Not saved yet. The price comes from item_worth in the item's own file; a new player character pays 1.8 times that.";
    let front = s.front;
    let was_open = is_open(s, VENDORS);
    if a.flag("new_merchant") {
        if let Some(problem) = merchant_problem(&all, wanted) {
            return Err(problem);
        }
    } else if found.is_none() {
        return Err(format!("There is no merchant `{wanted}`; new_merchant makes one. There are: {}", all.iter().map(|m| m.1.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let sold = found.is_some_and(|f| goods_of(f.2).iter().any(|g| g.item == item && g.ammo == ammo));
    match (a.flag("stop"), sold) {
        (true, false) => return Err(format!("{wanted} does not sell it.")),
        (false, true) if from.is_none() => return Err(format!("{wanted} sells it already. `from_story` changes from when on, `stop` takes it away.")),
        _ => {}
    }
    let Doc::Data(d) = doc(s, VENDORS, true)? else { return Err("The file with the merchants cannot be read.".into()) };
    let result = d.rewrite(|file| {
        if a.flag("new_merchant") {
            let list = file.nodes().iter().position(|n| n.named("VendorData")).ok_or("The file with the merchants has no list of them.")?;
            file.add(&[list], shop_entry(wanted))?;
        }
        let place = shops_in(file.nodes()).find(|m| m.1.eq_ignore_ascii_case(wanted)).map(|m| m.0).ok_or("The merchant is not there any more.")?;
        if a.flag("stop") { sell_no_more(file, &place, &item, ammo) } else { sell(file, &place, &item, ammo, from.unwrap_or(0)) }
    });
    s.front = front;
    tidy(s, VENDORS, was_open);
    result.map_err(|e| format!("{e} Nothing was changed."))?;
    s.refresh_shops();
    let mut out = json!({ "item": item, "merchant": wanted, "note": note });
    if !a.flag("stop") {
        out["there"] = json!(story_words(from.unwrap_or(0)));
    }
    done(out)
}
