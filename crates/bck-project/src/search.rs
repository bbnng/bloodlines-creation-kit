//! Everything written in the game's maps, dialogues, data files and scripts, to search through.

use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use bck_formats::blse_patch::{KeyValues, is_worldspawn};
use bck_formats::bsp::{BspEntity, read_entities};
use bck_formats::dlg::DlgFile;
use bck_formats::text::decode;
use bck_vfs::{VfsSource, VirtualFs, mod_dir};

use crate::data_files::{is_data_file, load_data};
use crate::export::{compose_map, load_dialogue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextSort {
    Map,
    Dialogue,
    Data,
    Script,
}

impl TextSort {
    fn of(path: &str) -> Option<Self> {
        match path.to_ascii_lowercase().as_str() {
            p if p.ends_with(".bsp") => Some(Self::Map),
            p if p.ends_with(".dlg") => Some(Self::Dialogue),
            p if p.ends_with(".py") => Some(Self::Script),
            p if p.ends_with(".txt") && (p.starts_with("vdata/") || p.starts_with("scripts/")) => Some(Self::Data),
            p if p.ends_with(".cfg") => Some(Self::Script),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextFile {
    pub path: String,
    pub sort: TextSort,
    text: String,
    /// The same text as the search compares it: lower case, `/` for `\`. Same places.
    plain: String,
    lines: Vec<Line>,
    /// For maps: what each object is called.
    owners: Vec<String>,
    /// Read as pairs of keys and values.
    pairs: bool,
}

#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    /// In a map the object, in a dialogue the line's number, otherwise where the line starts in the
    /// file.
    place: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Found {
    pub file: usize,
    pub(crate) line: usize,
}

#[derive(Debug, Default, Clone)]
pub struct GameText {
    pub files: Vec<TextFile>,
}

pub(crate) fn plain(text: &str) -> String {
    text.to_ascii_lowercase().replace('\\', "/")
}

/// Whether nothing around a place belongs to the same name.
pub(crate) fn whole_at(text: &str, at: usize, len: usize) -> bool {
    let part_of_name = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    let bytes = text.as_bytes();
    !part_of_name(at.checked_sub(1).and_then(|b| bytes.get(b))) && !part_of_name(bytes.get(at + len))
}

/// Whether a path means a file a mod has for the script extender, that the game itself never sees.
pub(crate) fn is_mods_own(path: &str) -> bool {
    path.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("blse/"))
}

/// The text of such a file.
pub(crate) fn own_text(root: &Path, folder: &str, path: &str) -> Option<String> {
    std::fs::read(mod_dir(root, folder).join(path)).ok().map(|b| decode(&b))
}

/// The scripts a mod has for the script extender.
fn own_scripts(root: &Path, folder: &str) -> Vec<TextFile> {
    fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() { walk(&path, out) } else { out.push(path) }
        }
    }
    if folder.trim().is_empty() {
        return Vec::new();
    }
    let own = mod_dir(root, folder);
    let mut all = Vec::new();
    walk(&own.join("blse").join("scripts"), &mut all);
    let read = |file: &PathBuf| {
        let path = file.strip_prefix(&own).ok()?.to_str()?.replace('\\', "/");
        let mut out = TextFile::new(&path, TextSort::of(&path)?);
        out.add_text(&own_text(root, folder, &path)?);
        out.plain = plain(&out.text);
        Some(out)
    };
    all.iter().filter_map(read).collect()
}

/// The entities of a map as its file has them, without reading the rest of it.
pub(crate) fn map_entities(vfs: &VirtualFs, path: &str) -> Option<Vec<BspEntity>> {
    match &vfs.get(path)?.source {
        VfsSource::Loose { disk_path, .. } => read_entities(&mut File::open(disk_path).ok()?),
        VfsSource::Vpk { .. } => read_entities(&mut Cursor::new(vfs.read(path).ok()?)),
    }
    .ok()
}

impl TextFile {
    pub(crate) fn new(path: &str, sort: TextSort) -> Self {
        Self { path: path.to_owned(), sort, text: String::new(), plain: String::new(), lines: Vec::new(), owners: Vec::new(), pairs: false }
    }

    fn add(&mut self, line: &str, place: usize) {
        self.lines.push(Line { start: self.text.len(), place });
        self.text.push_str(line);
        self.text.push('\n');
    }

    pub(crate) fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Whether it is kept as pairs of keys and values, and not as a text.
    pub(crate) fn is_data(&self) -> bool {
        self.sort == TextSort::Data && is_data_file(&self.path) && self.pairs
    }

    pub(crate) fn add_objects<'a>(&mut self, objects: impl Iterator<Item = &'a KeyValues>) {
        let value = |pairs: &KeyValues, key: &str| pairs.iter().find(|p| p.0.eq_ignore_ascii_case(key)).map(|p| p.1.clone());
        for pairs in objects.filter(|p| !is_worldspawn(p)) {
            let place = self.owners.len();
            let class = value(pairs, "classname").unwrap_or_default();
            self.owners.push(match value(pairs, "targetname") {
                Some(name) if !name.is_empty() => format!("{name} ({class})"),
                _ => class,
            });
            for (key, value) in pairs {
                self.add(&format!("{key}: {value}"), place);
            }
        }
    }

    pub(crate) fn add_rows(&mut self, file: &DlgFile) {
        for row in &file.rows {
            let mut said: Vec<&String> = row.cols.iter().skip(1).filter(|c| !c.is_empty() && *c != "#").collect();
            said.dedup();
            said.iter().for_each(|c| self.add(c, row.id().max(0) as usize));
        }
    }

    pub(crate) fn add_text(&mut self, text: &str) {
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            if !line.trim().is_empty() {
                self.add(line.trim(), at);
            }
            at += line.len();
        }
    }

    /// The file as mods leave it. `None` if it cannot be read.
    fn read(vfs: &VirtualFs, path: &str, sort: TextSort) -> Option<Self> {
        let mut out = Self::new(path, sort);
        match sort {
            TextSort::Map => {
                let base = map_entities(vfs, path)?;
                let stem = Path::new(path).file_stem()?.to_str()?;
                let map = compose_map(&base, &vfs.current_blse_mods(), stem);
                out.add_objects(map.entities.iter().map(|t| &t.properties));
            }
            TextSort::Dialogue => out.add_rows(&load_dialogue(vfs, path).ok()?),
            TextSort::Data | TextSort::Script => {
                let data = is_data_file(path).then(|| load_data(vfs, path).ok()).flatten().map(|f| f.text().to_owned());
                out.pairs = data.is_some();
                out.add_text(&data.map_or_else(|| vfs.read(path).ok().map(|b| decode(&b)), Some)?);
            }
        }
        out.plain = plain(&out.text);
        Some(out)
    }
}

impl GameText {
    /// Reads all of it, with the scripts this mod has for the script extender; takes a few seconds the
    /// first time.
    pub fn read(vfs: &VirtualFs, mod_folder: &str) -> Self {
        let mut wanted: Vec<(TextSort, &str)> = vfs.entries().filter_map(|e| Some((TextSort::of(&e.path)?, e.path.as_str()))).collect();
        wanted.sort_unstable();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 6));
        let mut files: Vec<TextFile> = std::thread::scope(|scope| {
            let part = |start: usize| {
                let wanted = &wanted;
                move || wanted.iter().skip(start).step_by(threads).filter_map(|(sort, path)| TextFile::read(vfs, path, *sort)).collect::<Vec<_>>()
            };
            let running: Vec<_> = (0..threads).map(|i| scope.spawn(part(i))).collect();
            running.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        files.extend(vfs.mounted_root.as_deref().map(|root| own_scripts(root, mod_folder)).unwrap_or_default());
        files.sort_by(|a, b| (a.sort, &a.path).cmp(&(b.sort, &b.path)));
        Self { files }
    }

    /// Reads some files again, after they were saved.
    pub fn reread(&mut self, vfs: &VirtualFs, paths: &[String]) {
        for f in self.files.iter_mut().filter(|f| paths.iter().any(|p| p.eq_ignore_ascii_case(&f.path))) {
            if let Some(new) = TextFile::read(vfs, &f.path, f.sort) {
                *f = new;
            }
        }
    }

    /// The first thing written at the place of a line: in a dialogue what is said there.
    pub fn first_there(&self, found: Found) -> &str {
        let (f, place) = (&self.files[found.file], self.place(found));
        let before = f.lines[..found.line].iter().rev().take_while(|l| l.place == place).count();
        self.line(Found { line: found.line - before, ..found })
    }

    /// The function of a script that a line stands in.
    pub fn function(&self, found: Found) -> Option<&str> {
        let lines = (0..=found.line).rev().map(|line| self.line(Found { line, ..found }));
        let def = lines.filter_map(|l| l.strip_prefix("def ")).next()?;
        def.split('(').next().map(str::trim)
    }

    /// Lines with the words in this order, at most `limit`. `whole` leaves out `door_10` for `door_1`.
    pub fn find(&self, words: &str, whole: bool, limit: usize) -> Vec<Found> {
        let words = plain(words.trim());
        let mut out = Vec::new();
        if words.is_empty() {
            return out;
        }
        for (file, f) in self.files.iter().enumerate() {
            let mut from = 0;
            while let Some(at) = f.plain[from..].find(&words).map(|i| i + from) {
                if whole && !whole_at(&f.plain, at, words.len()) {
                    from = at + words.chars().next().map_or(1, char::len_utf8);
                    continue;
                }
                let line = f.lines.partition_point(|l| l.start <= at) - 1;
                out.push(Found { file, line });
                if out.len() >= limit {
                    return out;
                }
                match f.lines.get(line + 1) {
                    Some(next) => from = next.start,
                    None => break,
                }
            }
        }
        out
    }

    pub fn line(&self, found: Found) -> &str {
        let f = &self.files[found.file];
        let end = f.lines.get(found.line + 1).map_or(f.text.len(), |l| l.start);
        f.text[f.lines[found.line].start..end].trim_end()
    }

    /// The object in the map, the dialogue line's number, or where the line starts in the file.
    pub fn place(&self, found: Found) -> usize {
        self.files[found.file].lines[found.line].place
    }

    /// The object a place in a map means.
    pub fn owner_at(&self, path: &str, place: usize) -> Option<&str> {
        self.files.iter().find(|f| f.path == path)?.owners.get(place).map(String::as_str)
    }

    /// Whose line it is, for objects in maps.
    pub fn owner(&self, found: Found) -> Option<&str> {
        self.files[found.file].owners.get(self.place(found)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_lines_and_whole_names() {
        let mut f = TextFile::new("maps/a.bsp", TextSort::Map);
        f.owners = vec!["door_1 (func_door)".into(), "button".into()];
        f.add("targetname: Door_1", 0);
        f.add("OnPressed: door_10,Open door_1\\x", 1);
        f.add("OnPressed: door_10,Open", 1);
        f.plain = plain(&f.text);
        let text = GameText { files: vec![f] };
        let all = text.find("door_1", false, 99);
        assert_eq!(all.len(), 3);
        let whole = text.find("DOOR_1", true, 99);
        assert_eq!(whole, all[..2]);
        assert_eq!((text.line(whole[1]), text.place(whole[1]), text.owner(whole[1])), ("OnPressed: door_10,Open door_1\\x", 1, Some("button")));
        assert_eq!(text.find("door_1/x", true, 99).len(), 1);
        assert_eq!(text.find("door", false, 2).len(), 2);
        assert!(text.find(" ", false, 9).is_empty());
    }

    #[test]
    #[ignore = "needs the game"]
    fn real_text() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let start = std::time::Instant::now();
        let text = GameText::read(&vfs, "");
        let bytes: usize = text.files.iter().map(|f| f.text.len()).sum();
        println!("{} files, {} KB in {:?}", text.files.len(), bytes / 1024, start.elapsed());
        let start = std::time::Instant::now();
        let hits = text.find("item_w_katana", true, 5000);
        println!("{} hits in {:?}", hits.len(), start.elapsed());
        for h in hits.iter().take(12) {
            println!("{} | {:?} | {}", text.files[h.file].path, text.owner(*h), text.line(*h));
        }
        assert!(hits.len() > 5);
    }
}
