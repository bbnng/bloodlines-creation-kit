//! Search and replace across a whole mod: what the search found is written anew, each kind of file
//! in the way the editor always saves it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bck_formats::text::{decode, encode};
use bck_vfs::{BlseModInfo, VirtualFs, mod_dir};

use crate::data_files::{data_steps, load_data, save_data, save_text};
use crate::export::{dialogue_steps, export_dialogue, load_dialogue, map_steps};
use crate::mod_files::{clean_mod_folder, files_changed_by, write_file};
use crate::scene::ProjectScene;
use crate::search::{Found, GameText, TextFile, TextSort, is_mods_own, map_entities, own_text, plain, whole_at};

/// What takes the place of what.
#[derive(Debug, Clone, Default)]
pub struct Replacement {
    pub old: String,
    pub new: String,
    /// Leaves `door_10` alone when `door_1` is replaced.
    pub whole: bool,
}

/// What a replacement did.
#[derive(Debug, Clone, Default)]
pub struct Replaced {
    pub places: usize,
    /// The game files that are other ones now.
    pub files: Vec<String>,
    pub notes: Vec<String>,
    /// The mod's files as they were before, to undo it.
    before: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl Replacement {
    fn all(&self, text: &str) -> Option<String> {
        let old = plain(self.old.trim());
        let (searched, mut out, mut from, mut kept) = (plain(text), String::new(), 0, 0);
        if old.is_empty() {
            return None;
        }
        while let Some(at) = searched[from..].find(&old).map(|i| i + from) {
            if self.whole && !whole_at(&searched, at, old.len()) {
                from = at + old.chars().next().map_or(1, char::len_utf8);
                continue;
            }
            out.push_str(&text[kept..at]);
            out.push_str(self.new.trim());
            from = at + old.len();
            kept = from;
        }
        out.push_str(&text[kept..]);
        (kept > 0 && out != text).then_some(out)
    }

    /// A line of the search as it will be, or `None` if nothing in it can be replaced: the name of a
    /// property stays.
    pub fn line(&self, sort: TextSort, text: &str) -> Option<String> {
        match text.split_once(": ").filter(|_| sort == TextSort::Map) {
            Some((key, value)) => self.all(value).map(|v| format!("{key}: {v}")),
            None if sort == TextSort::Map => None,
            None => self.all(text),
        }
    }

    /// Why nothing can be replaced with this, if so.
    pub fn problem(&self) -> Option<&'static str> {
        match self.new.trim() {
            _ if self.old.trim().is_empty() => Some("Search for something first."),
            n if n == self.old.trim() => Some("That is the same."),
            n if n.contains(['\n', '\r', '{', '}', '"']) => Some("It cannot have quotes, braces or line breaks."),
            n if encode(n).is_err() => Some("The game cannot show one of these letters."),
            _ => None,
        }
    }
}

/// Lines of the search that come from one mod: all of a file it brings, and what it changes in others.
pub fn lines_of_mod(vfs: &VirtualFs, folder: &str, texts: &GameText) -> HashSet<Found> {
    let (Some(root), Ok(folder)) = (vfs.mounted_root.as_deref(), clean_mod_folder(folder)) else { return HashSet::new() };
    let own = mod_dir(root, folder);
    let others: Vec<BlseModInfo> = vfs.current_blse_mods().into_iter().filter(|m| !m.folder_name.eq_ignore_ascii_case(folder)).collect();
    let changed: HashSet<String> = files_changed_by(root, folder).into_iter().collect();
    let mut out = HashSet::new();
    for (file, f) in texts.files.iter().enumerate() {
        let path = f.path.to_ascii_lowercase();
        if !is_mods_own(&path) && !changed.contains(&path) {
            continue;
        }
        let whole = is_mods_own(&path) || vfs.get(&f.path).is_some_and(|e| e.source.disk_path().starts_with(&own));
        let mut before: HashMap<String, usize> = HashMap::new();
        if !whole {
            for line in without(vfs, &others, f) {
                *before.entry(line).or_default() += 1;
            }
        }
        for line in 0..f.line_count() {
            let found = Found { file, line };
            match before.get_mut(&sign(f, texts, found)).filter(|n| **n > 0) {
                Some(n) => *n -= 1,
                None => drop(out.insert(found)),
            }
        }
    }
    out
}

/// What tells a line from others: its text and where it belongs.
fn sign(f: &TextFile, texts: &GameText, found: Found) -> String {
    match f.sort {
        TextSort::Map => format!("{}\n{}", texts.owner(found).unwrap_or_default(), texts.line(found)),
        TextSort::Dialogue => format!("{}\n{}", texts.place(found), texts.line(found)),
        TextSort::Data | TextSort::Script => texts.line(found).to_owned(),
    }
}

/// The lines of a file as other mods leave it.
fn without(vfs: &VirtualFs, others: &[BlseModInfo], f: &TextFile) -> Vec<String> {
    let mut text = GameText { files: vec![TextFile::new(&f.path, f.sort)] };
    let new = &mut text.files[0];
    match f.sort {
        TextSort::Map => {
            let Some(base) = map_entities(vfs, &f.path) else { return Vec::new() };
            let stem = f.path.rsplit('/').next().unwrap_or(&f.path);
            let steps = map_steps(&base, others, &stem[..stem.len().saturating_sub(4)]).0;
            new.add_objects(steps.last().into_iter().flatten().map(|t| &t.properties));
        }
        TextSort::Dialogue => new.add_rows(&dialogue_steps(vfs, others, &f.path).ok().and_then(|mut s| s.pop()).unwrap_or_default()),
        TextSort::Data | TextSort::Script => {
            // written out like the merged file is
            let nodes = data_steps(vfs, others, &f.path).ok().and_then(|mut s| s.pop()).unwrap_or_default();
            new.add_text(&bck_formats::keyvalues::to_text(&nodes));
        }
    }
    let all = 0..text.files[0].line_count();
    all.map(|line| sign(&text.files[0], &text, Found { file: 0, line })).collect()
}

/// Replaces in the places the search found, and saves that into the mod. All of it, or nothing.
pub fn replace(vfs: &VirtualFs, folder: &str, texts: &GameText, found: &[Found], what: &Replacement) -> Result<Replaced, String> {
    if let Some(problem) = what.problem() {
        return Err(problem.into());
    }
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let own = mod_dir(root, clean_mod_folder(folder)?);
    let mut by_file: Vec<(usize, Vec<Found>)> = Vec::new();
    for f in found {
        match by_file.iter_mut().find(|b| b.0 == f.file) {
            Some(b) => b.1.push(*f),
            None => by_file.push((f.file, vec![*f])),
        }
    }
    let mut out = Replaced::default();
    for (file, lines) in by_file {
        let f = &texts.files[file];
        let stem = f.path.rsplit('/').next().unwrap_or(&f.path);
        let stem = stem.rsplit_once('.').map_or(stem, |s| s.0).to_ascii_lowercase();
        let touched = [
            f.path.clone(),
            format!("blse/merge/{}", f.path),
            format!("blse/maps/{stem}.txt"),
            "mod.ini".into(),
        ];
        let known: HashSet<PathBuf> = out.before.iter().map(|b| b.0.clone()).collect();
        out.before.extend(touched.iter().map(|p| own.join(p)).filter(|p| !known.contains(p)).map(|p| (p.clone(), std::fs::read(&p).ok())));
        match replace_in(vfs, folder, texts, f, &lines, what) {
            Ok((0, _)) => {}
            Ok((n, notes)) => {
                out.places += n;
                out.files.push(f.path.clone());
                notes.into_iter().for_each(|n| if !out.notes.contains(&n) { out.notes.push(n) });
            }
            Err(e) => {
                out.undo()?;
                return Err(format!("{}: {e}\nNothing was replaced.", f.path));
            }
        }
    }
    if out.places == 0 {
        return Err("None of this can be replaced: names of properties and numbers of lines stay.".into());
    }
    let old = plain(what.old.trim());
    let named = files_changed_by(root, folder).into_iter().find(|p| p.rsplit('/').next().and_then(|n| n.rsplit_once('.')).is_some_and(|n| n.0 == old));
    if let Some(path) = named {
        out.notes.push(format!("The file {path} keeps its name."));
    }
    Ok(out)
}

impl Replaced {
    /// Puts the mod's files back.
    pub fn undo(&self) -> Result<(), String> {
        for (path, bytes) in &self.before {
            match bytes {
                Some(bytes) if std::fs::read(path).is_ok_and(|now| now == *bytes) => {}
                Some(bytes) => write_file(path, bytes)?,
                None if path.is_file() => std::fs::remove_file(path).map_err(|e| format!("Cannot remove `{}`: {e}", path.display()))?,
                None => {}
            }
        }
        Ok(())
    }
}

const OTHER: &str = "The file is another one than when it was searched. Search again.";

/// Returns how many lines are new.
fn replace_in(vfs: &VirtualFs, folder: &str, texts: &GameText, f: &TextFile, lines: &[Found], what: &Replacement) -> Result<(usize, Vec<String>), String> {
    let new: Vec<(usize, &str, String)> = lines.iter().filter_map(|l| Some((texts.place(*l), texts.line(*l), what.line(f.sort, texts.line(*l))?))).collect();
    if new.is_empty() {
        return Ok((0, Vec::new()));
    }
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let report = match f.sort {
        TextSort::Map => {
            let mut scene = ProjectScene::default();
            scene.load_entities(&f.path, map_entities(vfs, &f.path).ok_or("The map cannot be read.")?, &vfs.current_blse_mods());
            let ids: Vec<_> = scene.entities.keys().collect();
            for (place, old, new) in &new {
                let (Some(id), Some((key, value)), Some((_, new))) = (ids.get(*place), old.split_once(": "), new.split_once(": ")) else { return Err(OTHER.into()) };
                let at = scene.get(*id).and_then(|e| e.properties.iter().position(|(k, v)| k == key && v.trim_end() == value)).ok_or(OTHER)?;
                scene.set_property(&[*id], key, new, Some(at));
            }
            scene.export_blse_map_patch(root, folder)?
        }
        TextSort::Dialogue => {
            let mut file = load_dialogue(vfs, &f.path)?;
            for (id, old, new) in &new {
                let at = file.rows.iter().position(|r| r.id() == *id as i32 && r.cols.iter().any(|c| c == old)).ok_or(OTHER)?;
                let row = &mut file.rows[at];
                // its number, and that of the next line, are no words
                for col in (1..row.cols.len()).filter(|c| *c != 3) {
                    if row.cols[col] == *old {
                        row.set_col(col, new.clone());
                    }
                }
            }
            if file.changed_row_count() == 0 {
                return Ok((0, Vec::new()));
            }
            export_dialogue(vfs, &f.path, &mut file, folder)?
        }
        TextSort::Data | TextSort::Script => {
            let mut data = f.is_data().then(|| load_data(vfs, &f.path)).transpose()?;
            let mut text = match &data {
                Some(d) => d.text().to_owned(),
                None if is_mods_own(&f.path) => own_text(root, folder, &f.path).ok_or("It cannot be read.")?,
                None => decode(&vfs.read(&f.path).map_err(|e| e.to_string())?),
            };
            let mut places = new.clone();
            places.sort_by_key(|p| std::cmp::Reverse(p.0));
            for (at, old, new) in &places {
                let rest = text.get(*at..).ok_or(OTHER)?;
                let line = rest.split('\n').next().unwrap_or_default();
                if line.trim() != *old {
                    return Err(OTHER.into());
                }
                let start = at + line.len() - line.trim_start().len();
                text.replace_range(start..start + old.len(), new);
            }
            match &mut data {
                Some(d) => {
                    d.set_text(text)?;
                    save_data(vfs, &f.path, d, folder)?
                }
                None => save_text(vfs, &f.path, &text, folder)?,
            }
        }
    };
    Ok((new.len(), report.notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn words_in_a_line() {
        let r = |old: &str, new: &str, whole| Replacement { old: old.into(), new: new.into(), whole };
        let door = r("door_1", "gate", true);
        assert_eq!(door.line(TextSort::Script, "a(Door_1, 'door_10') # door_1").as_deref(), Some("a(gate, 'door_10') # gate"));
        assert_eq!(r("door_1", "gate", false).line(TextSort::Script, "door_10").as_deref(), Some("gate0"));
        assert_eq!(door.line(TextSort::Map, "door_1: x"), None);
        assert_eq!(door.line(TextSort::Map, "OnUse: door_1,Open").as_deref(), Some("OnUse: gate,Open"));
        assert_eq!(r("a/b", "c", false).line(TextSort::Data, "\"A\\B\"").as_deref(), Some("\"c\""));
        assert!(door.problem().is_none() && r("a", "a", false).problem().is_some() && r("a", "\"", false).problem().is_some());
    }

    #[test]
    fn a_mods_own_lines_are_replaced_and_come_back() {
        let root = std::env::temp_dir().join(format!("bck-replace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Vampire")).unwrap();
        let own = mod_dir(&root, "m");
        for (path, text) in [
            ("Vampire/vdata/a.txt", "A\r\n{\r\n\t\"x\" \"knife\"\r\n\t\"y\" \"1\"\r\n}\r\n"),
            ("Vampire/dlg/a.dlg", "{ 1 }{ A knife? }{ A knife? }{ # }{ }{ }\n{ 2 }{ No. }{ No. }{ 1 }{ }{ }\n"),
            ("Vampire/python/a.py", "knife = 1\n"),
        ] {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), text).unwrap();
        }
        for (path, text) in [
            ("blse/merge/vdata/a.txt", "A { \"y\" \"a knife\" }"),
            ("blse/merge/dlg/a.dlg", "{ 2 }{ No knife. }{ No knife. }{ 1 }{ }{ Take(\"knife\") }\n"),
            ("blse/scripts/s.py", "def f():\n\tgive('knife')\n"),
            ("python/m/own.py", "# knife\n"),
        ] {
            fs::create_dir_all(own.join(path).parent().unwrap()).unwrap();
            fs::write(own.join(path), text).unwrap();
        }
        let mount = || {
            let mut vfs = VirtualFs::new();
            vfs.mount_game_dir(&root, None).unwrap();
            let texts = GameText::read(&vfs, "m");
            (vfs, texts)
        };
        let (vfs, texts) = mount();
        let all = texts.find("knife", true, 99);
        let mine = lines_of_mod(&vfs, "m", &texts);
        let found: Vec<Found> = all.iter().copied().filter(|f| mine.contains(f)).collect();
        // the game's own three lines are not among them
        let shown: Vec<&str> = found.iter().map(|f| texts.line(*f)).collect();
        assert_eq!((all.len(), shown), (8, vec!["No knife.", "Take(\"knife\")", "\"y\"\t\"a knife\"", "give('knife')", "# knife"]));

        let what = Replacement { old: "KNIFE".into(), new: "item_w_sword".into(), whole: true };
        let done = replace(&vfs, "m", &texts, &found, &what).unwrap();
        assert_eq!((done.places, done.files.len()), (5, 4));
        let (vfs, texts) = mount();
        assert_eq!(texts.find("knife", true, 99).len(), 3);
        let new = texts.find("item_w_sword", true, 99);
        let mine = lines_of_mod(&vfs, "m", &texts);
        assert!(new.len() == 5 && new.iter().all(|f| mine.contains(f)));
        assert_eq!(fs::read_to_string(own.join("blse/scripts/s.py")).unwrap(), "def f():\n\tgive('item_w_sword')\n");
        assert!(fs::read_to_string(own.join("blse/merge/dlg/a.dlg")).unwrap().contains("Take(\"item_w_sword\")"));

        // a place in the game's own file is a change of the mod
        let script = texts.find("knife = 1", false, 9);
        replace(&vfs, "m", &texts, &script, &what).unwrap().undo().unwrap();
        assert!(!own.join("python/a.py").exists());
        done.undo().unwrap();
        assert_eq!(fs::read_to_string(own.join("blse/scripts/s.py")).unwrap(), "def f():\n\tgive('knife')\n");
        assert_eq!(mount().1.find("item_w_sword", true, 9).len(), 0);
        // the search is of before
        assert!(replace(&vfs, "m", &texts, &new, &Replacement { new: "x".into(), old: "item_w_sword".into(), whole: true }).unwrap_err().contains("Search again"));
        fs::remove_dir_all(&root).unwrap();
    }
}
