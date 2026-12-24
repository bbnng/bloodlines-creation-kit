//! Layered virtual filesystem for VTMB (Troika `packNNN.vpk` archives + loose mod overrides).

mod organizer;
pub mod vpk;
#[cfg(windows)]
mod windows;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub use organizer::{Kept, Organizer, PROGRAM as ORGANIZER_PROGRAM, find_organizer, games as organized_games, organizer_of, runs, started_from_it, use_organizer};
use thiserror::Error;
use vpk::{VpkArchive, parse_pack_index};

#[derive(Debug, Error)]
pub enum VfsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid Troika VPK `{path}`: {reason}")]
    InvalidVpk { path: PathBuf, reason: String },
    #[error("file not found in VFS: {0}")]
    NotFound(String),
    #[error("game directory does not exist: {0}")]
    MissingGameDir(PathBuf),
}

/// Where a virtual file's winning bytes live on disk.
#[derive(Debug, Clone)]
pub enum VfsSource {
    Vpk {
        layer_name: String,
        archive_name: String,
        archive_path: PathBuf,
        archive_index: u32,
        offset: u32,
        length: u32,
    },
    Loose {
        layer_name: String,
        disk_path: PathBuf,
        length: u64,
    },
}

impl VfsSource {
    pub fn size_bytes(&self) -> u64 {
        match self {
            Self::Vpk { length, .. } => *length as u64,
            Self::Loose { length, .. } => *length,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Vpk {
                layer_name,
                archive_name,
                ..
            } => format!("{layer_name} / {archive_name}"),
            Self::Loose { layer_name, .. } => format!("{layer_name} (Loose)"),
        }
    }

    /// The file on disk that holds it.
    pub fn disk_path(&self) -> &Path {
        match self {
            Self::Vpk { archive_path, .. } => archive_path,
            Self::Loose { disk_path, .. } => disk_path,
        }
    }

    fn read(&self) -> Result<Vec<u8>, VfsError> {
        match self {
            Self::Vpk { archive_path, offset, length, .. } => VpkArchive::read_slice(archive_path, *offset, *length),
            Self::Loose { disk_path, .. } => Ok(fs::read(disk_path)?),
        }
    }

    pub fn is_loose(&self) -> bool {
        matches!(self, Self::Loose { .. })
    }
}

/// An indexed virtual file in the layered VTMB filesystem.
#[derive(Debug, Clone)]
pub struct VfsEntry {
    pub path: String,
    pub source: VfsSource,
    pub overridden_count: usize,
    /// The versions below it, the lowest first.
    under: Vec<VfsSource>,
}

/// Metadata for a BLSE mod discovered under `Bin/loader/blse/mods/`.
#[derive(Debug, Clone)]
pub struct BlseModInfo {
    pub folder_name: String,
    pub display_name: String,
    pub author: Option<String>,
    pub version: Option<String>,
    pub enabled: bool,
    /// Where it is, or will be; new files go there.
    pub path: PathBuf,
    /// Everything the game sees as this folder: Bloodlines Mod Organizer can have parts of it in several
    /// mods. The last one wins.
    pub parts: Vec<PathBuf>,
}

#[derive(Debug, Default, Clone)]
pub struct VfsStats {
    pub total_files: usize,
    pub vpk_archives: usize,
    pub loose_files: usize,
    pub overridden_files: usize,
    pub blse_mods_enabled: usize,
}

/// Layered, case-insensitive VTMB virtual filesystem.
///
/// Precedence (lowest → highest):
/// 1. `Vampire/pack000.vpk` .. `pack999.vpk` (ascending archive index)
/// 2. Loose files under `Vampire/`
/// 3. Optional mod directory `packNNN.vpk`s (e.g. `Unofficial_Patch/`)
/// 4. Optional mod directory loose files
/// 5. Enabled BLSE mods in `Bin/loader/blse/mods/` according to `loadorder.txt` (later wins)
///
/// Mods that Bloodlines Mod Organizer keeps lie over the folders they have files for.
#[derive(Debug, Default)]
pub struct VirtualFs {
    /// Keyed by lowercase normalized forward-slash path for case-insensitive lookup.
    entries: BTreeMap<String, VfsEntry>,
    pub stats: VfsStats,
    pub mounted_root: Option<PathBuf>,
    pub blse_mods: Vec<BlseModInfo>,
    /// What could not be read, and why. The rest is there.
    pub problems: Vec<String>,
}

impl VirtualFs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mounts a VTMB installation root (containing `Vampire/`, or `Vampire/` itself)
    /// and an optional mod override directory (e.g. `Unofficial_Patch/`).
    pub fn mount_game_dir(
        &mut self,
        game_root: impl AsRef<Path>,
        mod_dir: Option<&Path>,
    ) -> Result<VfsStats, VfsError> {
        let root = game_root.as_ref();
        if !root.exists() {
            return Err(VfsError::MissingGameDir(root.to_path_buf()));
        }

        self.entries.clear();
        self.stats = VfsStats::default();
        self.blse_mods.clear();
        self.problems.clear();
        self.mounted_root = Some(root.to_path_buf());

        let vampire_dir = if root.join("Vampire").is_dir() {
            root.join("Vampire")
        } else {
            root.to_path_buf()
        };

        // the editor sees those already if it was started from the organizer
        let kept = organizer_of(root).filter(|_| !started_from_it()).map(|o| o.kept()).unwrap_or_default();
        let with_kept = |dir: &Path, name: &str| {
            let over = kept.iter().filter(|k| k.on).map(|k| (k.path.join(name), k.name.clone())).filter(|k| k.0.is_dir());
            [(dir.to_owned(), name.to_owned())].into_iter().chain(over).collect::<Vec<_>>()
        };
        self.mount_layers(&with_kept(&vampire_dir, "Vampire"), false);

        if let Some(mod_path) = mod_dir
            && mod_path.is_dir()
        {
            let name = mod_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Mod");
            self.mount_layers(&with_kept(mod_path, name), false);
        }

        // the BLSE mods in `loadorder.txt` order (later wins)
        self.blse_mods = mods_of(root, None)?;
        for info in self.blse_mods.clone().iter().filter(|m| m.enabled) {
            let layer = format!("BLSE: {}", info.folder_name);
            let parts: Vec<_> = info.parts.iter().map(|p| (p.clone(), layer.clone())).collect();
            self.mount_layers(&parts, true);
            self.stats.blse_mods_enabled += 1;
        }

        self.stats.total_files = self.entries.len();
        self.stats.overridden_files = self
            .entries
            .values()
            .filter(|e| e.overridden_count > 0)
            .count();
        Ok(self.stats.clone())
    }

    /// Mounts folders that the game sees as one, each with the name it is shown by; the later one wins.
    /// First their `packNNN.vpk` archives in ascending order, then their loose files on top.
    ///
    /// In a BLSE mod folder the files at its top (`mod.ini`, `readme.txt`), `blse/`, `save/` and
    /// `cfg/config.cfg` are not the game's.
    ///
    /// One bad file must not keep the others from the user: it becomes one of the `problems`.
    fn mount_layers(&mut self, dirs: &[(PathBuf, String)], blse: bool) {
        let mut packs: BTreeMap<u32, (PathBuf, &str)> = BTreeMap::new();
        for (dir, layer) in dirs {
            for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
                if path.is_file()
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && let Some(idx) = parse_pack_index(name)
                {
                    packs.insert(idx, (path, layer));
                }
            }
        }
        for (idx, (pack_path, layer_name)) in packs {
            let archive = match VpkArchive::open(&pack_path, idx) {
                Ok(Some(archive)) => archive,
                Ok(None) => continue,
                Err(e) => {
                    let why = match e {
                        VfsError::InvalidVpk { reason, .. } => reason,
                        other => other.to_string(),
                    };
                    self.problems.push(format!("{}: {why}", pack_path.display()));
                    continue;
                }
            };
            self.stats.vpk_archives += 1;
            for item in archive.entries {
                self.insert_entry(
                    item.path,
                    VfsSource::Vpk {
                        layer_name: layer_name.to_owned(),
                        archive_name: archive.archive_name.clone(),
                        archive_path: archive.file_path.clone(),
                        archive_index: idx,
                        offset: item.offset,
                        length: item.length,
                    },
                );
            }
        }
        for (dir, layer) in dirs {
            self.walk_loose_dir(dir, dir, layer, blse);
        }
    }

    fn walk_loose_dir(&mut self, base: &Path, current: &Path, layer_name: &str, blse_filter: bool) {
        let is_root = base == current;
        let entries = match fs::read_dir(current) {
            Ok(list) => list,
            Err(e) => return self.problems.push(format!("{}: {e}", current.display())),
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else { continue };
            if file_type.is_dir() {
                if blse_filter
                    && is_root
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && (name.eq_ignore_ascii_case("blse") || name.eq_ignore_ascii_case("save"))
                {
                    continue;
                }
                self.walk_loose_dir(base, &path, layer_name, blse_filter);
            } else if file_type.is_file() {
                if blse_filter && is_root {
                    // Root files in a BLSE mod folder (mod.ini, readme.txt, etc.) are not game assets.
                    continue;
                }
                if let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && parse_pack_index(name).is_some()
                {
                    continue;
                }
                if let Ok(rel) = path.strip_prefix(base) {
                    let norm = normalize_path(&rel.to_string_lossy());
                    if norm.is_empty() {
                        continue;
                    }
                    if blse_filter && norm.eq_ignore_ascii_case("cfg/config.cfg") {
                        continue;
                    }
                    let length = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    self.stats.loose_files += 1;
                    self.insert_entry(
                        norm,
                        VfsSource::Loose {
                            layer_name: layer_name.to_owned(),
                            disk_path: path,
                            length,
                        },
                    );
                }
            }
        }
    }

    fn insert_entry(&mut self, normalized_path: String, source: VfsSource) {
        let key = normalized_path.to_ascii_lowercase();
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.under.push(std::mem::replace(&mut existing.source, source));
            existing.overridden_count += 1;
        } else {
            self.entries.insert(
                key,
                VfsEntry {
                    path: normalized_path,
                    source,
                    overridden_count: 0,
                    under: Vec::new(),
                },
            );
        }
    }

    pub fn get(&self, path: &str) -> Option<&VfsEntry> {
        let key = normalize_path(path).to_ascii_lowercase();
        self.entries.get(&key)
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, VfsError> {
        let entry = self
            .get(path)
            .ok_or_else(|| VfsError::NotFound(path.to_owned()))?;
        entry.source.read()
    }

    /// The same as if nothing was in `dir`: what a file was before a mod took its place. What only
    /// `dir` has is read from there.
    pub fn read_below(&self, path: &str, dir: &Path) -> Result<Vec<u8>, VfsError> {
        let entry = self.get(path).ok_or_else(|| VfsError::NotFound(path.to_owned()))?;
        let mut all = std::iter::once(&entry.source).chain(entry.under.iter().rev());
        all.find(|s| !s.disk_path().starts_with(dir)).unwrap_or(&entry.source).read()
    }

    /// Whether the file would be there without what is in `dir`.
    pub fn has_below(&self, path: &str, dir: &Path) -> bool {
        self.get(path).is_some_and(|e| std::iter::once(&e.source).chain(&e.under).any(|s| !s.disk_path().starts_with(dir)))
    }

    /// Reads up to `max_bytes` of a file and decodes it as lossy UTF-8 for inspector previews.
    pub fn read_text_preview(&self, path: &str, max_bytes: usize) -> Result<String, VfsError> {
        let entry = self
            .get(path)
            .ok_or_else(|| VfsError::NotFound(path.to_owned()))?;
        let bytes = match &entry.source {
            VfsSource::Vpk {
                archive_path,
                offset,
                length,
                ..
            } => {
                let to_read = (*length as usize).min(max_bytes) as u32;
                VpkArchive::read_slice(archive_path, *offset, to_read)?
            }
            VfsSource::Loose { disk_path, .. } => {
                let mut f = File::open(disk_path)?;
                let mut buf = Vec::new();
                f.by_ref().take(max_bytes as u64).read_to_end(&mut buf)?;
                buf
            }
        };
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn entries(&self) -> impl Iterator<Item = &VfsEntry> {
        self.entries.values()
    }

    /// The BLSE mods as they are on disk now: an export may have added one since the mount.
    pub fn current_blse_mods(&self) -> Vec<BlseModInfo> {
        self.mounted_root
            .as_deref()
            .and_then(|root| mods_of(root, None).ok())
            .unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The game's folder, given that or its `Vampire/` folder.
fn game_base(game_root: &Path) -> &Path {
    if game_root.join("Vampire").is_dir() { game_root } else { game_root.parent().unwrap_or(game_root) }
}

/// `Bin/loader/blse/mods` of a game, given its root or its `Vampire/` folder.
pub fn blse_mods_dir(game_root: &Path) -> PathBuf {
    game_base(game_root).join("Bin").join("loader").join("blse").join("mods")
}

/// A mod folder in all places where there is one of that name.
#[derive(Default)]
struct Place {
    name: String,
    parts: Vec<PathBuf>,
    /// Where one lies that is switched off as a whole.
    off: Option<PathBuf>,
}

/// The folders of BLSE mods by their name in lower case, in the game and in Bloodlines Mod Organizer.
fn places(game_root: &Path) -> Result<BTreeMap<String, Place>, VfsError> {
    let mut out: BTreeMap<String, Place> = BTreeMap::new();
    let mut add = |name: &str, path: PathBuf, on: bool| {
        let place = out.entry(name.to_ascii_lowercase()).or_default();
        name.clone_into(&mut place.name);
        if on { place.parts.push(path) } else { place.off = Some(path) }
    };
    let organizer = organizer_of(game_root);
    let kept = organizer.as_ref().map(|o| o.kept()).unwrap_or_default();
    let seen_twice = |name: &str| started_from_it() && kept.iter().any(|k| k.on && k.folders.iter().any(|f| f.eq_ignore_ascii_case(name)));
    let folders = |dir: &Path| -> Result<Vec<(String, PathBuf)>, VfsError> {
        let all = if dir.is_dir() { fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()? } else { Vec::new() };
        Ok(all.into_iter().map(|e| e.path()).filter(|p| p.is_dir()).filter_map(|p| Some((p.file_name()?.to_str()?.to_owned(), p))).collect())
    };
    let in_game = folders(&blse_mods_dir(game_root))?;
    in_game.into_iter().filter(|(name, _)| !seen_twice(name)).for_each(|(name, path)| add(&name, path, true));
    for k in &kept {
        for name in &k.folders {
            add(name, k.path.join("Bin/loader/blse/mods").join(name), k.on);
        }
    }
    if let Some(o) = organizer.filter(|_| !started_from_it()) {
        for (name, path) in folders(&o.overwrite().join("Bin/loader/blse/mods"))? {
            // most often only the settings a mod wrote while the game ran
            let is_mod = path.join("mod.ini").is_file() || !folders(&path)?.is_empty();
            if is_mod || kept.iter().any(|k| k.on && k.folders.iter().any(|f| f.eq_ignore_ascii_case(&name))) {
                add(&name, path, true);
            }
        }
    }
    Ok(out)
}

impl Place {
    /// The part that is the mod itself, and not something another mod adds to it.
    fn main(&self) -> Option<&PathBuf> {
        let has = |p: &&PathBuf| p.join("mod.ini").is_file();
        self.parts.iter().rev().find(has).or(self.parts.last()).or(self.off.as_ref())
    }
}

/// The folder of a BLSE mod, or where it will be if there is none yet.
pub fn mod_dir(game_root: &Path, folder: &str) -> PathBuf {
    let folder = folder.trim();
    let there = places(game_root).ok().and_then(|p| p.get(&folder.to_ascii_lowercase())?.main().cloned());
    there.unwrap_or_else(|| match organizer_of(game_root).filter(|_| !folder.is_empty()) {
        Some(o) => o.place_for(folder),
        None => blse_mods_dir(game_root).join(folder),
    })
}

/// Has to be called once a new mod has its folder: Bloodlines Mod Organizer has to know it.
pub fn announce_mod(game_root: &Path, path: &Path) -> Result<(), VfsError> {
    let Some(o) = organizer_of(game_root) else { return Ok(()) };
    if let Some(folder) = path.file_name().and_then(|n| n.to_str())
        && o.announce(path)?
    {
        let file = blse_mods_dir(game_root).join("loadorder.txt");
        let old = read_words(&file);
        if !old.lines().any(|l| order_line(l).is_some_and(|(n, _)| n.eq_ignore_ascii_case(folder))) {
            let mut order: Vec<(String, bool)> = mods_of(game_root, None)?.into_iter().map(|m| (m.folder_name, m.enabled)).collect();
            order.retain(|o| !o.0.eq_ignore_ascii_case(folder));
            order.push((folder.to_owned(), true));
            write_load_order(&blse_mods_dir(game_root), &order)?;
        }
    }
    Ok(())
}

/// Saves the order of the mods and which are on, for BLSE and for Bloodlines Mod Organizer.
pub fn save_order(game_root: &Path, order: &[(String, bool)]) -> Result<(), VfsError> {
    write_load_order(&blse_mods_dir(game_root), order)?;
    match organizer_of(game_root) {
        // when it is open it sees that itself
        Some(o) if !o.is_open() => o.follow(order),
        _ => Ok(()),
    }
}

/// What BLSE wrote when the game last ran.
pub fn blse_log(game_root: &Path) -> PathBuf {
    let own = blse_mods_dir(game_root).with_file_name("blse.log");
    // while the game runs from the organizer, it may still lie there
    let other = organizer_of(game_root).map(|o| o.overwrite().join("Bin/loader/blse/blse.log"));
    let time = |p: &PathBuf| fs::metadata(p).and_then(|m| m.modified()).ok();
    other.filter(|o| time(o).is_some() && time(o) > time(&own)).unwrap_or(own)
}

/// Whether BLSE itself is installed, in the game or as a mod that is on.
pub fn has_blse(game_root: &Path) -> bool {
    const BLSE: &str = "Bin/loader/blse.vtm";
    let kept = organizer_of(game_root).map(|o| o.kept()).unwrap_or_default();
    game_base(game_root).join(BLSE).is_file() || kept.iter().any(|k| k.on && k.path.join(BLSE).is_file())
}

/// A text file in whatever letters; empty if there is none.
pub(crate) fn read_words(file: &Path) -> String {
    fs::read(file).map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_owned()).unwrap_or_default()
}

/// A line of `loadorder.txt`: the folder and whether it is on.
fn order_line(line: &str) -> Option<(&str, bool)> {
    let line = line.split('#').next().unwrap_or_default().trim();
    let (name, on) = line.strip_prefix('-').map_or((line, true), |rest| (rest.trim(), false));
    (!name.is_empty()).then_some((name, on))
}

/// The BLSE mods of a game as they are on disk now, in the order they load.
/// `also` names a folder to list even if it does not exist yet, at the place it would load.
pub fn mods_of(game_root: &Path, also: Option<&str>) -> Result<Vec<BlseModInfo>, VfsError> {
    let mut places = places(game_root)?;
    if let Some(name) = also {
        let place = places.entry(name.to_ascii_lowercase()).or_default();
        if place.main().is_none() {
            *place = Place { name: name.to_owned(), parts: vec![mod_dir(game_root, name)], off: None };
        }
    }
    let text = read_words(&blse_mods_dir(game_root).join("loadorder.txt"));
    let mut ordered: Vec<(Place, bool)> = Vec::new();
    for (name, on) in text.lines().filter_map(order_line) {
        ordered.extend(places.remove(&name.to_ascii_lowercase()).map(|p| (p, on)));
    }
    // BLSE takes folders without a line last, by name
    ordered.extend(places.into_values().map(|p| (p, true)));
    let info = |(place, on): (Place, bool)| {
        let path = place.main()?.clone();
        let (display_name, author, version) = parse_mod_ini(&path.join("mod.ini"), &place.name);
        Some(BlseModInfo { folder_name: place.name, display_name, author, version, enabled: on && !place.parts.is_empty(), path, parts: place.parts })
    };
    Ok(ordered.into_iter().filter_map(info).collect())
}

/// Writes `loadorder.txt`: the mods in this order, each on or off. Comments at the top and lines
/// of mods that are not installed now stay.
fn write_load_order(mods_dir: &Path, order: &[(String, bool)]) -> Result<(), VfsError> {
    let file = mods_dir.join("loadorder.txt");
    let old = read_words(&file);
    let is_note = |l: &&str| l.trim().is_empty() || l.trim_start().starts_with('#');
    let mut lines: Vec<String> = old.lines().take_while(is_note).map(str::to_owned).collect();
    if lines.is_empty() {
        lines.push("# BLSE mod folders, in load order: a later line wins over an earlier one.".into());
        lines.push("# Put a '-' before a name to switch that mod off.".into());
    }
    lines.extend(order.iter().map(|(name, on)| if *on { name.clone() } else { format!("-{name}") }));
    lines.extend(old.lines().skip_while(is_note).filter_map(|l| {
        let missing = order_line(l).is_some_and(|(name, _)| !order.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)));
        missing.then(|| l.to_owned())
    }));
    fs::create_dir_all(mods_dir)?;
    let temp = mods_dir.join("loadorder.txt.bck-tmp");
    fs::write(&temp, lines.join("\r\n") + "\r\n")?;
    fs::rename(&temp, &file)?;
    Ok(())
}

fn parse_mod_ini(ini_path: &Path, fallback_name: &str) -> (String, Option<String>, Option<String>) {
    let mut display_name = fallback_name.to_owned();
    let mut author = None;
    let mut version = None;
    let text = read_words(ini_path);
    if !text.is_empty() {
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().trim_matches('"').to_owned();
                if val.is_empty() {
                    continue;
                }
                match key.as_str() {
                    "name" => display_name = val,
                    "author" => author = Some(val),
                    "version" => version = Some(val),
                    _ => {}
                }
            }
        }
    }
    (display_name, author, version)
}

/// Normalizes VTMB virtual paths: converts `\` to `/`, strips leading slashes, collapses duplicates.
pub fn normalize_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_slash = true;
    for ch in raw.chars() {
        let c = if ch == '\\' { '/' } else { ch };
        if c == '/' {
            if !prev_slash {
                out.push('/');
                prev_slash = true;
            }
        } else {
            out.push(c);
            prev_slash = false;
        }
    }
    while out.ends_with('/') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_load_order_keeps_notes_and_absent_mods() {
        let root = std::env::temp_dir().join(format!("bck-order-{}", std::process::id()));
        fs::create_dir_all(root.join("Vampire")).unwrap();
        let dir = blse_mods_dir(&root);
        fs::create_dir_all(dir.join("a")).unwrap();
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("loadorder.txt"), "# mine\r\na\r\ngone # later\r\n-b\r\n").unwrap();
        save_order(&root, &[("b".into(), true), ("a".into(), false)]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("loadorder.txt")).unwrap(), "# mine\r\nb\r\n-a\r\ngone # later\r\n");
        let mods = mods_of(&root, None).unwrap();
        assert_eq!(mods.iter().map(|m| (m.folder_name.as_str(), m.enabled)).collect::<Vec<_>>(), [("b", true), ("a", false)]);
        assert_eq!(mods_of(&root, Some("new")).unwrap()[2].path, dir.join("new"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn troika_vpk_roundtrip_and_layer_precedence() {
        let base = std::env::temp_dir().join(format!("bck-vfs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vampire = base.join("Vampire");
        let patch = base.join("Unofficial_Patch");
        fs::create_dir_all(vampire.join("materials/models")).unwrap();
        fs::create_dir_all(patch.join("vdata/system")).unwrap();

        // pack000.vpk (lowest priority)
        VpkArchive::write(
            vampire.join("pack000.vpk"),
            &[
                ("vdata\\system\\clandoc000.txt", b"base-pack000"),
                ("materials\\models\\jeanette.vmt", b"vmt-pack000"),
                ("dlg\\santa_monica\\jeanette.dlg", b"dlg-pack000"),
            ],
        )
        .unwrap();

        // pack001.vpk overrides pack000.vpk
        VpkArchive::write(
            vampire.join("pack001.vpk"),
            &[
                ("vdata\\system\\clandoc000.txt", b"override-pack001"),
                ("materials\\models\\jeanette.vmt", b"vmt-pack001"),
            ],
        )
        .unwrap();

        // pack010.vpk simulates Troika's directory-only master index (pack_type == 1)
        fs::write(vampire.join("pack010.vpk"), [0u8, 0, 0, 0, 0, 0, 0, 0, 1]).unwrap();

        // Loose file in Vampire/ overrides pack001.vpk
        fs::write(vampire.join("materials/models/jeanette.vmt"), b"vmt-loose-vampire").unwrap();

        // Loose file in Unofficial_Patch/ overrides Vampire/
        fs::write(patch.join("vdata/system/clandoc000.txt"), b"clandoc-unofficial-patch").unwrap();

        let mut vfs = VirtualFs::new();
        let stats = vfs.mount_game_dir(&base, Some(&patch)).unwrap();

        assert_eq!(stats.vpk_archives, 2);
        assert_eq!(stats.total_files, 3);
        assert_eq!(stats.overridden_files, 2);

        // Case-insensitive + backslash lookup
        assert_eq!(
            vfs.read("DLG\\Santa_Monica\\Jeanette.DLG").unwrap(),
            b"dlg-pack000"
        );
        assert_eq!(
            vfs.read("materials/models/jeanette.vmt").unwrap(),
            b"vmt-loose-vampire"
        );
        assert_eq!(
            vfs.read("vdata/system/clandoc000.txt").unwrap(),
            b"clandoc-unofficial-patch"
        );

        let clan_entry = vfs.get("vdata/system/clandoc000.txt").unwrap();
        assert_eq!(clan_entry.overridden_count, 2);
        assert!(clan_entry.source.is_loose());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn mounts_blse_mods_in_load_order_and_skips_non_asset_paths() {
        let base = std::env::temp_dir().join(format!("bck-blse-vfs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let vampire = base.join("Vampire");
        let mods = base.join("Bin/loader/blse/mods");
        fs::create_dir_all(vampire.join("materials")).unwrap();
        fs::create_dir_all(mods.join("ModA/materials")).unwrap();
        fs::create_dir_all(mods.join("ModA/blse/maps")).unwrap();
        fs::create_dir_all(mods.join("ModA/cfg")).unwrap();
        fs::create_dir_all(mods.join("ModB/materials")).unwrap();
        fs::create_dir_all(mods.join("ModDisabled/materials")).unwrap();

        fs::write(vampire.join("materials/test.vmt"), b"base").unwrap();
        fs::write(mods.join("loadorder.txt"), "# comment\nModA\n-ModDisabled\nModB\n").unwrap();
        fs::write(mods.join("ModA/mod.ini"), "name = Alpha Mod\nversion = 1.0\n").unwrap();
        fs::write(mods.join("ModA/materials/test.vmt"), b"from-mod-a").unwrap();
        fs::write(mods.join("ModA/blse/maps/sm_hub_1.txt"), b"patch").unwrap();
        fs::write(mods.join("ModA/cfg/config.cfg"), b"cfg").unwrap();
        fs::write(mods.join("ModB/materials/test.vmt"), b"from-mod-b").unwrap();
        fs::write(mods.join("ModDisabled/materials/test.vmt"), b"from-disabled").unwrap();
        // one broken file must not keep the rest away
        fs::write(mods.join("ModB/pack000.vpk"), b"no archive at all").unwrap();

        let mut vfs = VirtualFs::new();
        let stats = vfs.mount_game_dir(&base, None).unwrap();

        assert_eq!(stats.blse_mods_enabled, 2);
        assert_eq!(vfs.blse_mods.len(), 3);
        assert_eq!(vfs.blse_mods[0].display_name, "Alpha Mod");
        assert!(!vfs.blse_mods[1].enabled);
        assert!(vfs.problems.len() == 1 && vfs.problems[0].contains("pack000.vpk"), "{:?}", vfs.problems);
        assert_eq!(vfs.read("materials/test.vmt").unwrap(), b"from-mod-b");
        assert!(vfs.get("mod.ini").is_none());
        assert!(vfs.get("blse/maps/sm_hub_1.txt").is_none());
        assert!(vfs.get("cfg/config.cfg").is_none());

        let _ = fs::remove_dir_all(&base);
    }
}
