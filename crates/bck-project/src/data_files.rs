//! The game's data files (`vdata/...txt`): shown as the game reads them, saved as a small merge
//! file in the mod that holds only the changes.

use std::path::{Path, PathBuf};

use bck_formats::keyvalues::{self, Node, difference, merge, parse, same_content, to_text, with_entries, with_value, without};
use bck_formats::text::decode;
use bck_formats::vdata::validate_stats_txt;
use bck_vfs::{BlseModInfo, VfsSource, VirtualFs};

use crate::mod_files::{
    ExportReport, clean_mod_folder, create_mod_ini, encode, mods_with, read_text, split_section, switched_off_note,
    with_section, write_file,
};

/// An open data file. The text is what counts: edits change it in place, so comments and layout
/// stay as they are.
#[derive(Debug, Clone, Default)]
pub struct DataFile {
    text: String,
    nodes: Vec<Node>,
    /// The content as opened or saved last.
    saved: Vec<Node>,
    /// The file on disk if the text is exactly its content.
    exact: Option<PathBuf>,
}

impl DataFile {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// A file that the game does not have yet: all of it is new.
    pub fn new(text: &str) -> Result<Self, String> {
        Ok(Self { nodes: parse(text)?, text: text.to_owned(), saved: Vec::new(), exact: None })
    }

    /// Takes a new text if it is a valid file.
    pub fn set_text(&mut self, text: String) -> Result<(), String> {
        self.nodes = parse(&text)?;
        self.text = text;
        Ok(())
    }

    /// The entry at a place: its position among its neighbours, level by level.
    pub fn at(&self, place: &[usize]) -> Option<&Node> {
        let (last, way) = place.split_last()?;
        let list = way.iter().try_fold(self.nodes(), |list, i| list.get(*i).map(Node::children))?;
        list.get(*last)
    }

    /// Writes a value of a block, adds it, or takes it out.
    pub fn set(&mut self, block: &[usize], key: &str, value: Option<&str>) -> Result<(), String> {
        let node = self.at(block).ok_or("This is not in the file any more.")?;
        let there = node.children().iter().find(|n| n.named(key) && !n.is_block());
        let text = match (there, value) {
            (Some(n), Some(value)) => with_value(&self.text, n, value),
            (Some(n), None) => without(&self.text, n),
            (None, Some(value)) => with_entries(&self.text, Some(node), block.len(), &[Node::text(key, value)]),
            (None, None) => return Ok(()),
        };
        self.set_text(text)
    }

    /// Adds an entry at the end of a block.
    pub fn add(&mut self, block: &[usize], new: Node) -> Result<(), String> {
        let node = self.at(block).ok_or("This is not in the file any more.")?;
        self.set_text(with_entries(&self.text, Some(node), block.len(), &[new]))
    }

    /// Takes out an entry.
    pub fn remove(&mut self, place: &[usize]) -> Result<(), String> {
        let node = self.at(place).ok_or("This is not in the file any more.")?;
        self.set_text(without(&self.text, node))
    }

    pub fn is_changed(&self) -> bool {
        self.nodes != self.saved
    }

    pub fn saved_nodes(&self) -> &[Node] {
        &self.saved
    }
}

/// Files that are lists of `"key" "value"` pairs and blocks.
pub fn is_data_file(vfs_path: &str) -> bool {
    let path = vfs_path.to_ascii_lowercase();
    let place = ["vdata/", "scripts/", "resource/"].iter().any(|p| path.starts_with(p));
    let not_pairs = ["experience_table.txt", "masquerade.txt"].iter().any(|n| path.ends_with(n));
    place && [".txt", ".res"].iter().any(|e| path.ends_with(e)) && !not_pairs
}

fn merge_path(mod_dir: &Path, vfs_path: &str) -> PathBuf {
    mod_dir.join("blse").join("merge").join(vfs_path)
}

/// Puts a mod's `.append` and `.prepend` of a file around it.
pub(crate) fn with_ends(mut text: String, merge_dir: &Path, vfs_path: &str) -> Result<String, String> {
    if let Some(more) = read_text(&merge_dir.join(format!("{vfs_path}.append")))? {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push_str("\r\n");
        }
        text.push_str(&more);
    }
    if let Some(more) = read_text(&merge_dir.join(format!("{vfs_path}.prepend")))? {
        let gap = if more.ends_with('\n') || more.is_empty() { "" } else { "\r\n" };
        text = format!("{more}{gap}{text}");
    }
    Ok(text)
}

/// Applies the mods' merges as BLSE does: one that has a mistake is skipped. Returns how many hit.
fn apply_mods(nodes: &mut Vec<Node>, mods: &[BlseModInfo], vfs_path: &str) -> Result<usize, String> {
    let mut applied = 0;
    for m in mods.iter().filter(|m| m.enabled) {
        if let Some(changes) = read_text(&merge_path(&m.path, vfs_path))?.and_then(|t| parse(&t).ok())
            && !changes.is_empty()
        {
            merge(nodes, &changes);
            applied += 1;
        }
    }
    Ok(applied)
}

fn winning_file(vfs: &VirtualFs, vfs_path: &str) -> Result<(String, Vec<Node>), String> {
    let text = decode(&vfs.read(vfs_path).map_err(|e| e.to_string())?);
    let nodes = parse(&text)?;
    Ok((text, nodes))
}

/// The file before any mod's merge and after each of them.
pub(crate) fn data_steps(vfs: &VirtualFs, mods: &[BlseModInfo], vfs_path: &str) -> Result<Vec<Vec<Node>>, String> {
    let mut states = vec![winning_file(vfs, vfs_path)?.1];
    for m in mods {
        let mut now = states[states.len() - 1].clone();
        apply_mods(&mut now, std::slice::from_ref(m), vfs_path)?;
        states.push(now);
    }
    Ok(states)
}

/// Opens a data file with every enabled mod's changes in it.
pub fn load_data(vfs: &VirtualFs, vfs_path: &str) -> Result<DataFile, String> {
    let (text, mut nodes) = winning_file(vfs, vfs_path)?;
    let merged = apply_mods(&mut nodes, &vfs.current_blse_mods(), vfs_path)? > 0;
    let exact = match vfs.get(vfs_path).map(|e| &e.source) {
        Some(VfsSource::Loose { disk_path, .. }) if !merged => Some(disk_path.clone()),
        _ => None,
    };
    let text = if merged { to_text(&nodes) } else { text };
    let nodes = if merged { parse(&text)? } else { nodes };
    Ok(DataFile { saved: nodes.clone(), text, nodes, exact })
}

/// Saves the changes into the mod: as `blse/merge/<path>`, or straight into the mod's own copy of
/// the file if that is what is open.
pub fn save_data(vfs: &VirtualFs, vfs_path: &str, file: &mut DataFile, mod_folder: &str) -> Result<ExportReport, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let folder = clean_mod_folder(mod_folder)?;
    if !file.is_changed() {
        return Err("Nothing has changed.".into());
    }
    if vfs.get(vfs_path).is_none() && file.exact.is_none() {
        let report = save_text(vfs, vfs_path, &file.text, mod_folder)?;
        file.exact = Some(report.path.clone());
        file.saved.clone_from(&file.nodes);
        return Ok(report);
    }
    let (mods, at) = mods_with(root, folder)?;
    let target = &mods[at];
    let mut notes: Vec<String> = switched_off_note(target).into_iter().collect();

    let is_stats = vfs_path.eq_ignore_ascii_case("vdata/system/stats.txt");
    let check_stats = |text: &str| {
        let problems = if is_stats { validate_stats_txt(text) } else { Vec::new() };
        if problems.is_empty() { Ok(()) } else { Err(format!("{}. The game would ignore the file. Nothing was saved.", problems.join("; "))) }
    };

    if let Some(own) = file.exact.as_ref().filter(|p| p.starts_with(&target.path)) {
        check_stats(&file.text)?;
        write_file(own, &encode("in the file", &file.text)?)?;
        file.saved.clone_from(&file.nodes);
        return Ok(ExportReport { path: own.clone(), saved: 1, notes });
    }

    let path = merge_path(&target.path, vfs_path);
    let old = read_text(&path)?.unwrap_or_default();
    let old_problem = |e| format!("`{}`: {e}. BLSE cannot read this file either; fix it, then save again. Nothing was saved.", path.display());
    parse(&old).map_err(old_problem)?;
    let (hand, section) = split_section(&old);

    let (_, mut before) = winning_file(vfs, vfs_path)?;
    apply_mods(&mut before, &mods[..at], vfs_path)?;
    let mut with_hand = before.clone();
    merge(&mut with_hand, &parse(hand).map_err(old_problem)?);
    let mut wanted = with_hand.clone();
    merge(&mut wanted, &parse(section).map_err(old_problem)?);

    let cannot = "This change cannot be written as a merge file. Nothing was saved.";
    merge(&mut wanted, &difference(&file.saved, &file.nodes).ok_or(cannot)?.changes);
    let new = difference(&with_hand, &wanted).ok_or(cannot)?;
    let new_text = with_section(hand, &to_text(&new.changes));

    // Read it back the way BLSE will.
    let mut check = before;
    merge(&mut check, &parse(&new_text)?);
    if !same_content(&check, &wanted) {
        return Err("The saved file would not give what you see here, so nothing was saved. Please report this as a bug.".into());
    }
    let mut in_game = check;
    apply_mods(&mut in_game, &mods[at + 1..], vfs_path)?;
    check_stats(&to_text(&in_game))?;
    write_file(&path, &encode("in the file", &new_text)?)?;
    create_mod_ini(root, target)?;
    file.saved.clone_from(&file.nodes);

    if !new.same_order {
        notes.push("New blocks come after the existing ones in the game.".into());
    }
    if target.enabled && !same_content(&in_game, &file.nodes) {
        notes.push(format!("A mod that loads after `{}` changes some of this again.", target.folder_name));
    }
    Ok(ExportReport { path, saved: 1, notes })
}

/// Saves a whole text file (a script, a material) into the mod, where it replaces the game's.
pub fn save_text(vfs: &VirtualFs, vfs_path: &str, text: &str, mod_folder: &str) -> Result<ExportReport, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let folder = clean_mod_folder(mod_folder)?;
    let path = vfs_path.to_ascii_lowercase();
    if path.starts_with("save/") || path == "cfg/config.cfg" || !path.contains('/') {
        return Err(format!("BLSE never takes `{vfs_path}` from a mod, so saving it there would do nothing."));
    }
    if path.contains([':', '\\']) || path.split('/').any(|part| part.is_empty() || part.starts_with('.')) {
        return Err(format!("`{vfs_path}` is no place in a mod."));
    }
    let (mods, at) = mods_with(root, folder)?;
    let target = &mods[at];
    let mut notes: Vec<String> = switched_off_note(target).into_iter().collect();
    let file = target.path.join(vfs_path);
    write_file(&file, &encode("in the file", text)?)?;
    create_mod_ini(root, target)?;
    if let Some(later) = mods[at + 1..].iter().find(|m| m.enabled && m.path.join(vfs_path).is_file()) {
        notes.push(format!("`{}` loads later and brings its own copy, so the game uses that one.", later.folder_name));
    }
    Ok(ExportReport { path: file, saved: 1, notes })
}

/// The name by which a person knows a block: a quest's title, a merchant's name.
pub fn block_title(node: &Node) -> Option<&str> {
    let known = ["DisplayName", "printname", "Title", "Name", "InternalName", "Tag", "ID", "Description"];
    known.iter().find_map(|k| node.get(k)).filter(|t| !t.is_empty())
}

/// Whether a value may be typed into a data file, with the reason if not.
pub fn value_problem(value: &str) -> Option<&'static str> {
    (!keyvalues::is_writable(value)).then_some("Write \\\" for a quote inside a text.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_formats::keyvalues::Value;
    use bck_vfs::blse_mods_dir;
    use std::fs;

    struct Game(PathBuf);
    impl Game {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("bck-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("Vampire")).unwrap();
            Self(root)
        }
        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bck_formats::text::encode(text).unwrap()).unwrap();
        }
        fn mod_text(&self, path: &str) -> String {
            decode(&fs::read(blse_mods_dir(&self.0).join(path)).unwrap())
        }
        fn vfs(&self) -> VirtualFs {
            let mut vfs = VirtualFs::new();
            vfs.mount_game_dir(&self.0, None).unwrap();
            vfs
        }
    }
    impl Drop for Game {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const QUESTS: &str = "// all quests\r\nQuestTable\r\n{\r\n\tQuest\r\n\t{\r\n\t\t\"Title\"\t\"A\"\r\n\t\t\"DisplayName\"\t\"Café\"\r\n\t}\r\n\tQuest\r\n\t{\r\n\t\t\"Title\"\t\"B\"\r\n\t\t\"DisplayName\"\t\"Second\"\r\n\t}\r\n}\r\n";
    const PATH: &str = "vdata/system/quests.txt";

    #[test]
    fn saving_twice_keeps_both_changes_and_what_was_written_by_hand() {
        let game = Game::new("twice");
        game.write(&format!("Vampire/{PATH}"), QUESTS);
        let hand = "// mine\r\nQuestTable { +Quest { \"Title\" \"Hand\" } }\r\n";
        game.write(&format!("Bin/loader/blse/mods/m/blse/merge/{PATH}"), hand);
        let vfs = game.vfs();
        for (title, name) in [("A", "First"), ("B", "Other")] {
            let mut file = load_data(&vfs, PATH).unwrap();
            assert!(!file.is_changed());
            let quests = file.nodes()[0].children();
            let quest = quests.iter().find(|q| q.get("Title") == Some(title)).unwrap();
            let shown = quest.children().iter().find(|n| n.named("DisplayName")).unwrap();
            let text = with_value(file.text(), shown, name);
            file.set_text(text).unwrap();
            let report = save_data(&vfs, PATH, &mut file, "m").unwrap();
            assert!(report.notes.is_empty() && !file.is_changed());
        }
        let saved = game.mod_text(&format!("m/blse/merge/{PATH}"));
        assert!(saved.starts_with(hand) && saved.contains("First") && saved.contains("Other"), "{saved}");
        let now = load_data(&vfs, PATH).unwrap();
        let names: Vec<_> = now.nodes()[0].children().iter().map(|q| q.get("DisplayName")).collect();
        assert_eq!(names, [Some("First"), Some("Other"), None]);
        assert_eq!(fs::read(game.0.join("Vampire").join(PATH)).unwrap(), bck_formats::text::encode(QUESTS).unwrap());
    }

    #[test]
    fn whole_files_go_to_their_place_in_the_mod() {
        let game = Game::new("text");
        game.write("Vampire/python/a.py", "x = 1\n");
        let vfs = game.vfs();
        save_text(&vfs, "python/a.py", "x = 2\n", "m").unwrap();
        assert_eq!(game.mod_text("m/python/a.py"), "x = 2\n");
        assert!(save_text(&vfs, "cfg/config.cfg", "", "m").is_err());
        assert!(save_text(&vfs, "python/a.py", "x = '\u{4e00}'", "m").is_err());
        for out in ["../a/b.py", "python/../../../x.py", "C:/x.py", "/python/a.py", "python\\a/b.py"] {
            assert!(save_text(&vfs, out, "", "m").is_err(), "{out}");
        }
    }

    #[test]
    fn the_mods_own_copy_is_edited_in_place() {
        let game = Game::new("own");
        let path = "vdata/items/item_w_x.txt";
        game.write(&format!("Bin/loader/blse/mods/m/{path}"), "// my sword\nWeaponData { \"printname\" \"X\" }\n");
        let vfs = game.vfs();
        let mut file = load_data(&vfs, path).unwrap();
        let text = with_value(file.text(), &file.nodes()[0].children()[0], "Y");
        file.set_text(text).unwrap();
        save_data(&vfs, path, &mut file, "m").unwrap();
        assert_eq!(game.mod_text(&format!("m/{path}")), "// my sword\nWeaponData { \"printname\" \"Y\" }\n");
        assert!(!blse_mods_dir(&game.0).join("m/blse/merge").exists());
        // another mod changes it by a merge instead
        let text = with_value(file.text(), &file.nodes()[0].children()[0], "Z");
        file.set_text(text).unwrap();
        save_data(&vfs, path, &mut file, "n").unwrap();
        assert!(game.mod_text(&format!("n/blse/merge/{path}")).contains("\"Z\""));
        assert!(file.set_text("a {".into()).is_err() && file.text().contains("\"Z\""));
    }

    /// Every data file of a real install (`BCK_GAME`): change, remove and add entries, save, and
    /// read back. With `BCK_DUMP` the files are left there.
    #[test]
    #[ignore = "needs the game"]
    fn real_data_files() {
        let root = PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let dump = std::env::var("BCK_DUMP").ok().map(|d| PathBuf::from(d).with_file_name("data"));
        let paths: Vec<String> = vfs.entries().map(|e| e.path.clone()).filter(|p| p.starts_with("vdata/") && is_data_file(p)).collect();
        let (mut done, mut unreadable) = (0, 0);
        let game = Game::new("real");
        for path in &paths {
            let Ok((text, nodes)) = winning_file(&vfs, path) else {
                unreadable += 1;
                continue;
            };
            game.write(&format!("Vampire/{path}"), &text);
            let blocks: Vec<&Node> = nodes.iter().filter(|n| n.children().len() > 2).collect();
            if blocks.is_empty() {
                continue;
            }
            let copy = game.vfs();
            let mut file = load_data(&copy, path).unwrap();
            for step in 0..3_usize {
                // the deepest block on a path that depends on the file
                let nodes = file.nodes().to_vec();
                let (mut block, mut depth) = (nodes.iter().find(|n| n.is_block()).unwrap(), 1);
                let mut turn = path.len() + step;
                while let Some(inner) = {
                    let inner: Vec<&Node> = block.children().iter().filter(|c| !c.children().is_empty()).collect();
                    (!inner.is_empty() && depth < 4).then(|| inner[turn % inner.len()])
                } {
                    (block, depth, turn) = (inner, depth + 1, turn / 2 + 1);
                }
                let texts: Vec<&Node> = block.children().iter().filter(|c| matches!(c.value, Value::Text(_))).collect();
                let new = match (step, texts.is_empty()) {
                    (0, false) => with_value(file.text(), texts[turn % texts.len()], "changed by a test"),
                    (1, false) => without(file.text(), texts[turn % texts.len()]),
                    _ => with_entries(file.text(), Some(block), depth, &[Node::block("Added", vec![Node::text("k", "v")])]),
                };
                file.set_text(new).unwrap_or_else(|e| panic!("{path} {step}: {e}"));
                if !file.is_changed() {
                    continue;
                }
                let edited = file.nodes().to_vec();
                let before = to_text(file.saved_nodes());
                save_data(&copy, path, &mut file, "m").unwrap_or_else(|e| panic!("{path} {step}: {e}\n{before}\n=====\n{}", file.text()));
                assert!(same_content(load_data(&copy, path).unwrap().nodes(), &edited), "{path} {step}");
                done += 1;
            }
            if let Some(dump) = &dump {
                let name = path.replace('/', "~");
                fs::create_dir_all(dump).unwrap();
                let put = |kind: &str, bytes: Vec<u8>| fs::write(dump.join(format!("{name}.{kind}")), bytes).unwrap();
                put("base", bck_formats::text::encode(&text).unwrap());
                put("merge", fs::read(blse_mods_dir(&game.0).join("m/blse/merge").join(path)).unwrap_or_default());
                put("want", bck_formats::text::encode(&to_text(load_data(&copy, path).unwrap().nodes())).unwrap());
            }
            fs::remove_dir_all(blse_mods_dir(&game.0)).ok();
        }
        println!("{} data files, {done} saves, {unreadable} unreadable", paths.len());
        assert!(done > 500);
    }
}
