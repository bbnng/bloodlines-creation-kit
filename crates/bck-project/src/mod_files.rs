//! Reading and writing files in BLSE mod folders.

use std::path::{Path, PathBuf};

use bck_formats::text;
use bck_vfs::{BlseModInfo, VirtualFs, announce_mod, mod_dir, mods_of};

/// What an export did.
#[derive(Debug, Clone)]
pub struct ExportReport {
    pub path: PathBuf,
    /// Edits saved by this export.
    pub saved: usize,
    /// Things the user should know (edits another mod overrides, a mod that is switched off...).
    pub notes: Vec<String>,
}

pub(crate) fn read_text(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(text::decode(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot read `{}`: {e}", path.display())),
    }
}

pub(crate) fn encode(what: &str, value: &str) -> Result<Vec<u8>, String> {
    text::encode(value)
        .map_err(|c| format!("The game cannot show the character `{c}` ({what}). Nothing was saved."))
}

/// Writes next to the target first, so a failed write never leaves half a file.
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Cannot write `{}`: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".bck-tmp");
    std::fs::write(&temp, bytes).map_err(fail)?;
    std::fs::rename(&temp, path).map_err(fail)
}

/// The name without spaces around it, if a mod's folder can be called that.
pub fn clean_mod_folder(name: &str) -> Result<&str, String> {
    let name = name.trim().trim_matches(['/', '\\']);
    if name.is_empty() {
        return Err("Enter a target BLSE mod folder name.".into());
    }
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '#']) || name.starts_with(['.', '-']) {
        return Err(format!("`{name}` cannot be the name of a mod folder."));
    }
    Ok(name)
}

/// All mods in load order with `folder` among them, and its position.
pub(crate) fn mods_with(game_root: &Path, folder: &str) -> Result<(Vec<BlseModInfo>, usize), String> {
    let mods = mods_of(game_root, Some(folder)).map_err(|e| e.to_string())?;
    let at = mods
        .iter()
        .position(|m| m.folder_name.eq_ignore_ascii_case(folder))
        .ok_or_else(|| format!("Mod folder `{folder}` not found."))?;
    Ok((mods, at))
}

/// Makes a folder that files were just saved in a mod that BLSE and Bloodlines Mod Organizer know.
pub(crate) fn create_mod_ini(game_root: &Path, target: &BlseModInfo) -> Result<(), String> {
    announce_mod(game_root, &target.path).map_err(|e| format!("Everything is saved, but Bloodlines Mod Organizer was not told about the new mod: {e}"))?;
    let ini = target.path.join("mod.ini");
    if ini.exists() {
        return Ok(());
    }
    let name = &target.folder_name;
    let text = format!("[mod]\r\nname = {name}\r\nversion = 0.1.0\r\nauthor = Bloodlines Creation Kit\r\n");
    write_file(&ini, &encode("the mod's name", &text)?)
}

pub(crate) fn switched_off_note(target: &BlseModInfo) -> Option<String> {
    (!target.enabled).then(|| {
        format!(
            "`{}` is switched off, so the game does not use it yet: Tools > Mods.",
            target.folder_name
        )
    })
}

/// The game files a mod changes, by any of BLSE's ways, as the game calls them.
pub fn files_changed_by(game_root: &Path, folder: &str) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() { walk(&path, out) } else { out.push(path) }
        }
    }
    let Ok(folder) = clean_mod_folder(folder) else { return Vec::new() };
    let root = mod_dir(game_root, folder);
    let mut files = Vec::new();
    walk(&root, &mut files);
    let game_path = |file: &PathBuf| {
        let path = file.strip_prefix(&root).ok()?.to_str()?.replace('\\', "/");
        let lower = path.to_ascii_lowercase();
        if lower.starts_with("blse/merge/") {
            let path = &path["blse/merge/".len()..];
            return Some(path.trim_end_matches(".append").trim_end_matches(".prepend").to_owned());
        }
        if lower.starts_with("blse/maps/") {
            return Some(format!("maps/{}.bsp", path["blse/maps/".len()..].trim_end_matches(".txt")));
        }
        (!lower.starts_with("blse/") && path.contains('/')).then_some(path)
    };
    let mut out: Vec<String> = files.iter().filter_map(game_path).map(|p| p.to_ascii_lowercase()).collect();
    out.sort();
    out.dedup();
    out
}

// ------------------------------------------------------------------------ the editor's section

/// The start and end of the part the editor owns in a file that may also be written by hand.
const SECTION_BEGIN: &str = "// >>> Bloodlines Creation Kit";
const SECTION_END: &str = "// <<< Bloodlines Creation Kit";
const SECTION_NOTE: &str =
    ": the editor rewrites this part on every export. Put your own changes above it.";

/// Splits off the editor's section. It only counts as one if nothing but blank space follows it;
/// otherwise the order of the file would change on the next export.
pub(crate) fn split_section(text: &str) -> (&str, &str) {
    if let Some(begin) = text.rfind(SECTION_BEGIN)
        && let Some(end) = text[begin..].find(SECTION_END)
        && text[begin + end..].lines().skip(1).all(|l| l.trim().is_empty())
    {
        return text.split_at(begin);
    }
    (text, "")
}

/// A file with the hand-written part and a new section behind it.
pub(crate) fn with_section(hand: &str, section: &str) -> String {
    let crlf = hand.is_empty() || hand.contains("\r\n");
    let gap = if hand.is_empty() || hand.ends_with('\n') { "" } else { "\n" };
    let section = section.replace("\r\n", "\n");
    let mut new = format!("{gap}{SECTION_BEGIN}{SECTION_NOTE}\n{section}{SECTION_END}\n");
    if crlf {
        new = new.replace('\n', "\r\n");
    }
    format!("{hand}{new}")
}

/// Writes whole files into a mod, each at its place below the mod's folder.
pub fn write_into_mod(vfs: &VirtualFs, mod_folder: &str, files: &[(String, Vec<u8>)]) -> Result<ExportReport, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let (mods, at) = mods_with(root, clean_mod_folder(mod_folder)?)?;
    let target = &mods[at];
    for (path, bytes) in files {
        if path.contains([':', '\\']) || path.split('/').any(|part| part.is_empty() || part.starts_with('.')) {
            return Err(format!("`{path}` is no place in a mod."));
        }
        write_file(&target.path.join(path), bytes)?;
    }
    create_mod_ini(root, target)?;
    Ok(ExportReport { path: target.path.clone(), saved: files.len(), notes: switched_off_note(target).into_iter().collect() })
}

/// Where a file is in a mod, whether it is there or not.
fn place_in_mod(vfs: &VirtualFs, mod_folder: &str, path: &str) -> Result<PathBuf, String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    if path.contains([':', '\\']) || path.split('/').any(|part| part.is_empty() || part.starts_with('.')) {
        return Err(format!("`{path}` is no place in a mod."));
    }
    Ok(mod_dir(root, clean_mod_folder(mod_folder)?).join(path))
}

/// Whether a mod itself has a whole file.
pub fn is_in_mod(vfs: &VirtualFs, mod_folder: &str, path: &str) -> bool {
    place_in_mod(vfs, mod_folder, path).is_ok_and(|p| p.is_file())
}

/// Takes whole files out of a mod, so that the game's are there again.
pub fn remove_from_mod(vfs: &VirtualFs, mod_folder: &str, paths: &[String]) -> Result<(), String> {
    for path in paths {
        let file = place_in_mod(vfs, mod_folder, path)?;
        if file.is_file() {
            std::fs::remove_file(&file).map_err(|e| format!("Cannot remove `{}`: {e}", file.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_files_are_named_as_the_game_names_them() {
        let root = std::env::temp_dir().join(format!("bck-changed-{}", std::process::id()));
        let game = root.join("Vampire");
        std::fs::create_dir_all(&game).unwrap();
        let folder = mod_dir(&root, "m");
        for file in ["mod.ini", "python/a.py", "blse/items.txt", "blse/maps/sm_hub_1.txt", "blse/merge/vdata/x.txt", "blse/merge/dlg/a b.dlg.append"] {
            let file = folder.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        assert_eq!(files_changed_by(&root, "m"), ["dlg/a b.dlg", "maps/sm_hub_1.bsp", "python/a.py", "vdata/x.txt"]);
        assert!(files_changed_by(&root, "").is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
