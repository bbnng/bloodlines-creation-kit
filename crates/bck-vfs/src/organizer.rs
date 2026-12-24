//! Bloodlines Mod Organizer: keeps every mod in a folder of its own, outside the game, and shows them to
//! the game only while it runs from there. The editor reads and saves those mods where they are.
//!
//! What its files mean is in its own source (`src/vtmb`, `src/profile.cpp`, `src/settings.cpp`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::RwLock;

#[cfg(windows)]
use crate::windows;
use crate::{VfsError, game_base};

pub const PROGRAM: &str = "BloodlinesModOrganizer.exe";
const SETTINGS: &str = "ModOrganizer.ini";
const OFF_ONE_BY_ONE: &str = "blse_folders_off.txt";
const BLSE_MODS: &str = "Bin/loader/blse/mods";

/// One of its instances, which looks after one game, with the profile that is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organizer {
    /// Needed to start the game with the mods; not always known.
    pub program: Option<PathBuf>,
    /// The instance's name; `None` for the one that lies beside the program.
    pub instance: Option<String>,
    pub profile: String,
    game: PathBuf,
    mods: PathBuf,
    profile_dir: PathBuf,
    overwrite: PathBuf,
}

/// A mod as it is there: it can hold any files of the game's folder.
#[derive(Debug, Clone)]
pub struct Kept {
    pub name: String,
    pub on: bool,
    pub path: PathBuf,
    /// The BLSE mod folders in it.
    pub folders: Vec<String>,
}

/// Which one each game goes with, as the editor decided when it opened the game.
static IN_USE: RwLock<Vec<(PathBuf, Organizer)>> = RwLock::new(Vec::new());

/// From now on the mods of this game are looked for and saved there too, or no longer.
pub fn use_organizer(game: &Path, organizer: Option<Organizer>) {
    let game = game_base(game).to_owned();
    let mut all = IN_USE.write().unwrap_or_else(|e| e.into_inner());
    all.retain(|(g, _)| *g != game);
    all.extend(organizer.map(|o| (game, o)));
}

/// The one that looks after this game's mods, if any.
pub fn organizer_of(game: &Path) -> Option<Organizer> {
    let game = game_base(game);
    let all = IN_USE.read().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|(g, _)| g == game).map(|(_, o)| o.clone())
}

/// Whether the editor itself was started from there: then it sees the game's folder as the game does.
pub fn started_from_it() -> bool {
    #[cfg(windows)]
    return windows::has_loaded("usvfs_x64.dll");
    #[cfg(not(windows))]
    false
}

/// Whether a program with this file name runs.
pub fn runs(program: &str) -> bool {
    #[cfg(windows)]
    return !windows::running(program).is_empty();
    #[cfg(not(windows))]
    false
}

// ----------------------------------------------------------------------------- finding it

/// The places where the program may be, the likeliest first.
fn programs(known: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    // somebody can have several copies: the open one is the one that is used
    #[cfg(windows)]
    out.extend(windows::running(PROGRAM));
    out.extend(known.map(Path::to_owned));
    #[cfg(windows)]
    {
        // it takes Nexus' links with a helper that lies beside it
        let handler = windows::registry(r"Software\Classes\nxm\shell\open\command", "");
        let helper = handler.and_then(|h| h.trim_start_matches('"').split('"').next().map(PathBuf::from));
        out.extend(helper.map(|h| h.with_file_name(PROGRAM)));
    }
    let mut seen = BTreeSet::new();
    out.retain(|p| p.is_file() && seen.insert(p.as_os_str().to_ascii_lowercase()));
    out
}

fn last_instance() -> Option<String> {
    #[cfg(windows)]
    return windows::registry(r"Software\Bloodlines Mod Organizer\Bloodlines Mod Organizer", "CurrentInstance").filter(|i| !i.is_empty());
    #[cfg(not(windows))]
    None
}

/// All instances on this computer, the one it was last used with first. `known` is where the program is,
/// if somebody said so.
pub fn instances(known: Option<&Path>) -> Vec<Organizer> {
    let local = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("BloodlinesModOrganizer"));
    instances_in(&programs(known), local.as_deref(), last_instance().as_deref())
}

fn instances_in(programs: &[PathBuf], shared: Option<&Path>, last: Option<&str>) -> Vec<Organizer> {
    let beside = programs.iter().filter_map(|p| read_instance(p.parent()?, None, Some(p.clone())));
    let folders = shared.and_then(|s| fs::read_dir(s).ok()).into_iter().flatten().flatten().map(|e| e.path());
    let named = folders.filter_map(|f| read_instance(&f, f.file_name()?.to_str().map(str::to_owned), programs.first().cloned()));
    let mut out: Vec<Organizer> = beside.chain(named).collect();
    out.sort_by_key(|o| o.instance.as_deref() != last);
    out
}

/// The one that looks after this game.
pub fn find_organizer(game: &Path, known: Option<&Path>) -> Option<Organizer> {
    let game = game_base(game);
    instances(known).into_iter().find(|o| o.is_for(game))
}

/// The games it looks after.
pub fn games() -> Vec<PathBuf> {
    instances(None).into_iter().map(|o| o.game).collect()
}

fn read_instance(folder: &Path, instance: Option<String>, program: Option<PathBuf>) -> Option<Organizer> {
    let ini = Ini::parse(&fs::read(folder.join(SETTINGS)).ok()?);
    let game = PathBuf::from(ini.get("General", "gamePath")?);
    let base = ini.get("Settings", "base_directory").filter(|b| !b.is_empty()).map_or(folder.to_owned(), PathBuf::from);
    let place = |key: &str, usual: &str| match ini.get("Settings", key).filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p.replace("%BASE_DIR%", &base.to_string_lossy())),
        None => base.join(usual),
    };
    let profile = ini.get("General", "selected_profile").filter(|p| !p.is_empty()).unwrap_or_else(|| "Default".into());
    let out = Organizer {
        program,
        instance,
        game,
        mods: place("mod_directory", "mods"),
        profile_dir: place("profiles_directory", "profiles").join(&profile),
        overwrite: place("overwrite_directory", "overwrite"),
        profile,
    };
    out.profile_dir.join("modlist.txt").is_file().then_some(out)
}

/// The settings file of a Qt program.
struct Ini(BTreeMap<(String, String), String>);

impl Ini {
    fn parse(bytes: &[u8]) -> Self {
        let (mut out, mut section) = (BTreeMap::new(), String::from("General"));
        for line in String::from_utf8_lossy(bytes).lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.to_owned();
            } else if let Some((key, value)) = line.split_once('=') {
                out.insert((section.clone(), key.trim().to_owned()), Self::value(value.trim()));
            }
        }
        Self(out)
    }

    /// `"a;b"`, `C:\\x`, `@ByteArray(...)` with a byte in each `\x..`.
    fn value(raw: &str) -> String {
        let raw = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(raw);
        let bytes = raw.strip_prefix("@ByteArray(").and_then(|r| r.strip_suffix(')'));
        let mut out: Vec<u8> = Vec::new();
        let mut chars = bytes.unwrap_or(raw).chars().peekable();
        let put = |out: &mut Vec<u8>, c: char| out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        while let Some(c) = chars.next() {
            if c != '\\' {
                put(&mut out, c);
                continue;
            }
            match chars.next() {
                Some('x') => {
                    let mut code = 0u32;
                    while let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) {
                        code = code.wrapping_mul(16) + d;
                        chars.next();
                    }
                    if bytes.is_some() { out.push(code as u8) } else { put(&mut out, char::from_u32(code).unwrap_or('?')) }
                }
                Some('n') => out.push(b'\n'),
                Some('r') => out.push(b'\r'),
                Some('t') => out.push(b'\t'),
                Some(c) => put(&mut out, c),
                None => {}
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn get(&self, section: &str, key: &str) -> Option<String> {
        self.0.get(&(section.to_owned(), key.to_owned())).cloned()
    }
}

// -------------------------------------------------------------------------------- its mods

/// A line of a profile's `modlist.txt`: the mod and whether it is on.
fn list_line(line: &str) -> Option<(&str, bool)> {
    let line = line.trim();
    let (on, name) = match line.chars().next()? {
        '#' | '*' => return None,
        '-' => (false, &line[1..]),
        '+' => (true, &line[1..]),
        _ => (true, line),
    };
    let name = name.trim();
    (!name.is_empty()).then_some((name, on))
}

fn folders_in(dir: &Path) -> Vec<String> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir());
    let mut out: Vec<String> = all.filter_map(|e| e.file_name().into_string().ok()).collect();
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out
}

/// Whether there is nothing else in a mod than BLSE folders and something to read.
fn holds_only_blse(root: &Path) -> bool {
    let read = |name: &str| {
        let name = name.to_ascii_lowercase();
        let end = Path::new(&name).extension().and_then(OsStr::to_str).unwrap_or_default();
        name == "meta.ini"
            || ["readme", "license", "licence", "notice", "changelog", "changes", "credits", "copying", "manual"].iter().any(|w| name.contains(w))
            || ["md", "pdf", "url", "html", "htm", "rtf", "doc", "docx", "png", "jpg", "jpeg", "gif", "bmp"].contains(&end)
    };
    let only = |dir: PathBuf, one: &str| {
        fs::read_dir(dir).into_iter().flatten().flatten().all(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() { name.eq_ignore_ascii_case(one) } else { read(&name) }
        })
    };
    only(root.to_owned(), "Bin") && only(root.join("Bin"), "loader") && only(root.join("Bin/loader"), "blse") && only(root.join("Bin/loader/blse"), "mods")
}

fn write_whole(file: &Path, text: &str) -> Result<(), VfsError> {
    let mut temp = file.as_os_str().to_owned();
    temp.push(".bck-tmp");
    fs::write(&temp, text)?;
    fs::rename(&temp, file)?;
    Ok(())
}

impl Organizer {
    fn is_for(&self, game: &Path) -> bool {
        match (fs::canonicalize(&self.game), fs::canonicalize(game)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    fn list_file(&self) -> PathBuf {
        self.profile_dir.join("modlist.txt")
    }

    /// The mods of the profile, the one that loses against all others first.
    pub fn kept(&self) -> Vec<Kept> {
        let there = folders_in(&self.mods);
        let text = fs::read_to_string(self.list_file()).unwrap_or_default();
        let mut out: Vec<Kept> = Vec::new();
        let add = |name: &str, on: bool, out: &mut Vec<Kept>| {
            let path = self.mods.join(name);
            out.push(Kept { name: name.to_owned(), on, folders: folders_in(&path.join(BLSE_MODS)), path });
        };
        for (name, on) in text.lines().filter_map(list_line) {
            let known = there.iter().find(|t| t.eq_ignore_ascii_case(name));
            if let Some(name) = known.filter(|n| !out.iter().any(|k| k.name == **n)) {
                add(name, on, &mut out);
            }
        }
        // the file has the winner on top
        out.reverse();
        for name in &there {
            if !out.iter().any(|k| k.name == *name) {
                add(name, false, &mut out);
            }
        }
        out.retain(|k| !k.name.to_ascii_lowercase().ends_with("_separator"));
        out
    }

    /// Where the game's new files go when it runs from there.
    pub fn overwrite(&self) -> &Path {
        &self.overwrite
    }

    /// The copies of the program that are open: whether this one is, and whether another is.
    fn open_copies(&self) -> (bool, bool) {
        #[cfg(windows)]
        if let Some(own) = self.program.as_ref().and_then(|p| fs::canonicalize(p).ok()) {
            let is_own = |p: &PathBuf| fs::canonicalize(p).is_ok_and(|p| p == own);
            let all = windows::running(PROGRAM);
            return (all.iter().any(is_own), !all.iter().all(is_own));
        }
        (false, false)
    }

    /// Whether its window is open: then it holds the list of mods itself.
    pub fn is_open(&self) -> bool {
        self.open_copies().0
    }

    /// Whether only another copy of the program is open: that one would get what is meant for this one.
    pub fn is_other_open(&self) -> bool {
        self.open_copies() == (false, true)
    }

    fn command(&self) -> Option<Command> {
        let mut command = Command::new(self.program.as_ref()?);
        if let Some(name) = &self.instance {
            command.args(["-i", name]);
        }
        // what it says must not get between the editor and an assistant that listens to it
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        Some(command)
    }

    /// Where a BLSE mod folder goes that is not there yet: into a mod of the same name.
    pub(crate) fn place_for(&self, folder: &str) -> PathBuf {
        let mut own = self.mods.join(folder);
        for n in 2.. {
            if !own.exists() || own.join(BLSE_MODS).join(folder).is_dir() {
                break;
            }
            own = self.mods.join(format!("{folder} {n}"));
        }
        own.join(BLSE_MODS).join(folder)
    }

    /// Makes it know a mod that the editor has put into its folder: on, and stronger than all others.
    /// Does nothing with one it knows.
    pub(crate) fn announce(&self, blse_folder: &Path) -> Result<bool, VfsError> {
        let inside = blse_folder.strip_prefix(&self.mods).ok().and_then(|p| p.components().next());
        let Some(name) = inside.and_then(|c| c.as_os_str().to_str()) else { return Ok(false) };
        let text = fs::read_to_string(self.list_file()).unwrap_or_default();
        if text.lines().filter_map(list_line).any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return Ok(false);
        }
        let meta = self.mods.join(name).join("meta.ini");
        if !meta.exists() {
            fs::write(meta, "[General]\r\nversion=0.1.0\r\n")?;
        }
        let notes = text.lines().take_while(|l| l.starts_with('#')).count();
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        lines.insert(notes, format!("+{name}"));
        write_whole(&self.list_file(), &(lines.join("\r\n") + "\r\n"))?;
        if self.is_open()
            && let Some(mut command) = self.command()
        {
            command.arg("refresh").spawn()?;
        }
        Ok(true)
    }

    /// Brings the list of mods in line with an order of BLSE folders, as the program does itself when it
    /// is open. The mods with such folders change places among themselves, all others stay.
    pub(crate) fn follow(&self, order: &[(String, bool)]) -> Result<(), VfsError> {
        let kept = self.kept();
        let place = |f: &String| order.iter().position(|o| o.0.eq_ignore_ascii_case(f)).unwrap_or(order.len());
        let off_file = self.profile_dir.join(OFF_ONE_BY_ONE);
        let old = fs::read_to_string(&off_file).unwrap_or_default();
        let mut off: BTreeSet<String> = old.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect();
        let before = off.clone();
        let mut on: BTreeMap<String, bool> = BTreeMap::new();
        for k in kept.iter().filter(|k| !k.folders.is_empty()) {
            let is_on = |f: &String| k.on && !before.contains(&f.to_lowercase());
            let wanted: Vec<(&String, bool)> = k.folders.iter().map(|f| (f, order.get(place(f)).map_or_else(|| is_on(f), |o| o.1))).collect();
            if wanted.iter().all(|(f, w)| *w == is_on(f)) {
                continue;
            }
            let any = wanted.iter().any(|w| w.1);
            if !any && holds_only_blse(&k.path) {
                on.insert(k.name.clone(), false);
                off.retain(|o| !wanted.iter().any(|(f, _)| f.to_lowercase() == *o));
                continue;
            }
            if any {
                on.insert(k.name.clone(), true);
            }
            for (f, w) in wanted.iter().filter(|_| any || k.on) {
                if *w { off.remove(&f.to_lowercase()) } else { off.insert(f.to_lowercase()) };
            }
        }
        let mut sorted: Vec<&Kept> = kept.iter().filter(|k| !k.folders.is_empty()).collect();
        sorted.sort_by_key(|k| k.folders.iter().map(place).max());

        let text = fs::read_to_string(self.list_file()).unwrap_or_default();
        let find = |name: &str| kept.iter().find(|k| k.name.eq_ignore_ascii_case(name));
        let listed: BTreeSet<&str> = text.lines().filter_map(list_line).filter_map(|l| find(l.0)).map(|k| k.name.as_str()).collect();
        // the winner stands on top
        let mut next = sorted.iter().rev().filter(|k| listed.contains(k.name.as_str()));
        let lines = text.lines().map(|line| {
            let Some((name, was_on)) = list_line(line) else { return line.to_owned() };
            let k = match find(name) {
                Some(k) if !k.folders.is_empty() => next.next().copied().unwrap_or(k),
                Some(k) => k,
                None => return format!("{}{name}", if was_on { '+' } else { '-' }),
            };
            format!("{}{}", if on.get(&k.name).copied().unwrap_or(k.on) { '+' } else { '-' }, k.name)
        });
        let new = lines.collect::<Vec<_>>().join("\r\n") + "\r\n";
        if new != text {
            write_whole(&self.list_file(), &new)?;
        }
        if off.is_empty() {
            let _ = fs::remove_file(&off_file); // most often it is not there
        } else if off != before {
            write_whole(&off_file, &(off.into_iter().collect::<Vec<_>>().join("\r\n") + "\r\n"))?;
        }
        Ok(())
    }

    /// Starts the game from there, where it has the mods. `false` if nobody knows where the program is.
    pub fn play(&self, game_program: &Path, arguments: &str) -> Result<bool, VfsError> {
        let Some(mut command) = self.command() else { return Ok(false) };
        command.arg("run").arg(game_program).args(["-a", arguments]).spawn()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{VirtualFs, announce_mod, mod_dir, mods_of, save_order};

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("bck-organizer-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let place = Self(root);
            place.write("game/Vampire/materials/a.vmt", "game");
            place.write("game/Unofficial_Patch/materials/a.vmt", "patch");
            place.write("game/Bin/loader/blse/mods/loadorder.txt", "# mine\r\none\r\ntwo\r\nin_game\r\n");
            place.write("game/Bin/loader/blse/mods/in_game/materials/x.vmt", "in game");
            place.write("mods/One/Bin/loader/blse/mods/one/materials/x.vmt", "one");
            place.write("mods/One/Bin/loader/blse/mods/one/mod.ini", "name = The One\n");
            place.write("mods/Two/Bin/loader/blse/mods/two/materials/x.vmt", "two");
            place.write("mods/Two/Vampire/materials/b.vmt", "two");
            place.write("mods/HD/unofficial_patch/materials/a.vmt", "hd");
            place.write("mods/Off/Unofficial_Patch/materials/a.vmt", "off");
            place.write("mods/Tools_separator/meta.ini", "");
            place.write("profiles/Mine \u{e4}/modlist.txt", "# made by it\r\n+HD\r\n-Off\r\n+Two\r\n-Tools_separator\r\n+One\r\n+Gone\r\n");
            place
        }

        fn write(&self, path: &str, text: &str) {
            let file = self.0.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }

        fn read(&self, path: &str) -> String {
            fs::read_to_string(self.0.join(path)).unwrap()
        }

        fn game(&self) -> PathBuf {
            self.0.join("game")
        }

        fn open(&self) -> Organizer {
            let twice = |p: PathBuf| p.to_string_lossy().replace('\\', "\\\\");
            let base = self.0.to_string_lossy().replace('\\', "/");
            let ini = format!("[General]\r\ngamePath=@ByteArray({})\r\nselected_profile=@ByteArray(Mine \\xc3\\xa4)\r\n\r\n[Settings]\r\nbase_directory={base}\r\nmod_directory=%BASE_DIR%/mods\r\n", twice(self.game()));
            self.write("shared/Main/ModOrganizer.ini", &ini);
            self.write("shared/Other/ModOrganizer.ini", "[General]\r\ngamePath=C:/nowhere\r\n");
            let all = instances_in(&[], Some(&self.0.join("shared")), Some("Main"));
            assert_eq!(all.len(), 1);
            assert_eq!((all[0].instance.as_deref(), all[0].profile.as_str()), (Some("Main"), "Mine \u{e4}"));
            assert!(all[0].is_for(&self.game()));
            use_organizer(&self.game(), Some(all[0].clone()));
            all[0].clone()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            use_organizer(&self.game(), None);
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_game_is_read_as_it_runs_from_the_organizer() {
        let p = Place::new("read");
        p.open();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(p.game(), Some(&p.game().join("Unofficial_Patch"))).unwrap();
        let text = |path: &str| String::from_utf8(vfs.read(path).unwrap()).unwrap();
        assert_eq!((text("materials/a.vmt"), text("materials/b.vmt"), text("materials/x.vmt")), ("hd".into(), "two".into(), "in game".into()));
        assert_eq!(vfs.get("materials/a.vmt").unwrap().source.label(), "HD (Loose)");
        let mods: Vec<_> = vfs.blse_mods.iter().map(|m| (m.folder_name.as_str(), m.display_name.as_str(), m.enabled)).collect();
        assert_eq!(mods, [("one", "The One", true), ("two", "two", true), ("in_game", "in_game", true)]);
        assert_eq!(mod_dir(&p.game(), "ONE"), p.0.join("mods/One").join(BLSE_MODS).join("one"));
        assert_eq!(String::from_utf8(vfs.read_below("materials/x.vmt", &p.game()).unwrap()).unwrap(), "two");
    }

    #[test]
    fn a_new_mod_is_made_there_and_is_on() {
        let p = Place::new("new");
        p.open();
        let new = mod_dir(&p.game(), "fresh");
        assert_eq!(new, p.0.join("mods/fresh").join(BLSE_MODS).join("fresh"));
        p.write("mods/fresh/Bin/loader/blse/mods/fresh/mod.ini", "name = Fresh\n");
        announce_mod(&p.game(), &new).unwrap();
        announce_mod(&p.game(), &new).unwrap();
        assert_eq!(p.read("profiles/Mine \u{e4}/modlist.txt"), "# made by it\r\n+fresh\r\n+HD\r\n-Off\r\n+Two\r\n-Tools_separator\r\n+One\r\n+Gone\r\n");
        assert_eq!(p.read("game/Bin/loader/blse/mods/loadorder.txt"), "# mine\r\none\r\ntwo\r\nin_game\r\nfresh\r\n");
        // a mod of that name without such a folder is another mod
        assert_eq!(mod_dir(&p.game(), "HD"), p.0.join("mods/HD 2").join(BLSE_MODS).join("HD"));
        let last = mods_of(&p.game(), None).unwrap().pop().unwrap();
        assert_eq!((last.folder_name.as_str(), last.enabled), ("fresh", true));
    }

    #[test]
    fn the_list_of_mods_follows_the_order() {
        let p = Place::new("order");
        p.open();
        let order = [("two", true), ("in_game", false), ("one", true)].map(|(n, on)| (n.to_owned(), on));
        save_order(&p.game(), &order).unwrap();
        assert_eq!(p.read("game/Bin/loader/blse/mods/loadorder.txt"), "# mine\r\ntwo\r\n-in_game\r\none\r\n");
        assert_eq!(p.read("profiles/Mine \u{e4}/modlist.txt"), "# made by it\r\n+HD\r\n-Off\r\n+One\r\n-Tools_separator\r\n+Two\r\n+Gone\r\n");
        // one with nothing else in it is switched off as a whole, the other keeps its other files
        let order = [("two", false), ("in_game", false), ("one", false)].map(|(n, on)| (n.to_owned(), on));
        save_order(&p.game(), &order).unwrap();
        assert!(mods_of(&p.game(), None).unwrap().iter().all(|m| !m.enabled));
        assert_eq!(p.read("profiles/Mine \u{e4}/modlist.txt"), "# made by it\r\n+HD\r\n-Off\r\n-One\r\n-Tools_separator\r\n+Two\r\n+Gone\r\n");
        assert_eq!(p.read("profiles/Mine \u{e4}/blse_folders_off.txt"), "two\r\n");
        save_order(&p.game(), &[("two".into(), true), ("one".into(), true)]).unwrap();
        assert!(!p.0.join("profiles/Mine \u{e4}/blse_folders_off.txt").exists());
        assert_eq!(mods_of(&p.game(), None).unwrap().iter().filter(|m| m.enabled).count(), 2);
    }
}
