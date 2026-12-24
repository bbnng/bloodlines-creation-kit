//! What the editor remembers between starts, and finding the game.

use std::path::{Path, PathBuf};

use crate::import_dialog::Recipe;

const RECENT_MAPS: usize = 6;
const MODELS: usize = 50;

#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub game: Option<PathBuf>,
    /// The mod folder saves go into.
    pub mod_folder: String,
    /// Last opened first.
    pub recent_maps: Vec<String>,
    /// Models brought in from other programs, the last one first.
    pub models: Vec<Recipe>,
    /// Whether AI assistants may work in the window.
    pub assistants: bool,
    /// Whether conversations are shown as a picture, not as a list.
    pub talk_tree: bool,
    /// Whether mods of Bloodlines Mod Organizer are left alone, and where its program was last.
    pub organizer_off: bool,
    pub organizer: Option<PathBuf>,
    /// False for tests and screenshots: they must not change what the user set.
    pub keep: bool,
}

/// Whether the editor only draws pictures of itself for a test. It then plays no sounds and opens no
/// other programs.
pub fn is_picture_run() -> bool {
    std::env::args().any(|a| a == "--snap")
}

pub fn folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("BloodlinesCreationKit"))
}

impl Settings {
    pub fn load() -> Self {
        let mut out = Self { keep: true, assistants: true, ..Self::default() };
        let Some(folder) = folder() else { return out };
        let text = std::fs::read_to_string(folder.join("settings.txt")).unwrap_or_default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "game" => out.game = Some(PathBuf::from(value)),
                "mod" => out.mod_folder = value.to_owned(),
                "assistants" => out.assistants = value != "off",
                "organizer" if value == "off" => out.organizer_off = true,
                "organizer" => out.organizer = Some(PathBuf::from(value)),
                "conversations" => out.talk_tree = value == "tree",
                "model" => out.models.extend(Recipe::read(value)),
                "map" => out.recent_maps.push(value.to_owned()),
                _ => {}
            }
        }
        if out.game.is_none() {
            // the first versions had a file of their own for it
            out.game = std::fs::read_to_string(folder.join("game_path.txt")).ok().map(|p| PathBuf::from(p.trim()));
        }
        out.game = out.game.filter(|g| is_game(g));
        out
    }

    pub fn save(&self) {
        let Some(folder) = folder().filter(|_| self.keep) else { return };
        let mut text = String::new();
        if let Some(game) = &self.game {
            text.push_str(&format!("game = {}\n", game.display()));
        }
        text.push_str(&format!("mod = {}\n", self.mod_folder));
        if !self.assistants {
            text.push_str("assistants = off\n");
        }
        if self.organizer_off {
            text.push_str("organizer = off\n");
        }
        if let Some(program) = &self.organizer {
            text.push_str(&format!("organizer = {}\n", program.display()));
        }
        if self.talk_tree {
            text.push_str("conversations = tree\n");
        }
        for map in &self.recent_maps {
            text.push_str(&format!("map = {map}\n"));
        }
        for model in &self.models {
            text.push_str(&format!("model = {}\n", model.write()));
        }
        // Losing these costs the user a few clicks, not work: no error dialog.
        let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join("settings.txt"), text));
    }

    pub fn imported(&mut self, recipe: Recipe) {
        self.models.retain(|m| !m.is_for_the_same(&recipe));
        self.models.insert(0, recipe);
        self.models.truncate(MODELS);
        self.save();
    }

    pub fn opened_map(&mut self, path: &str) {
        self.recent_maps.retain(|m| !m.eq_ignore_ascii_case(path));
        self.recent_maps.insert(0, path.to_owned());
        self.recent_maps.truncate(RECENT_MAPS);
        self.save();
    }
}

/// The game's folder, or the `Vampire` folder in it.
pub fn is_game(p: &Path) -> bool {
    p.join("Vampire").join("pack000.vpk").is_file() || p.join("pack000.vpk").is_file()
}

/// Looks for the game in Bloodlines Mod Organizer, in Steam's libraries and in the usual folders of every drive.
pub fn find_game() -> Option<PathBuf> {
    let drives = || ('C'..='H').map(|d| format!("{d}:\\"));
    let mut candidates: Vec<PathBuf> = bck_vfs::organized_games();
    for drive in drives() {
        for steam in [r"Program Files (x86)\Steam", "Steam", "SteamLibrary"] {
            let steam = Path::new(&drive).join(steam);
            let list = std::fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
            let libraries = list.lines().filter(|l| l.trim_start().starts_with("\"path\""));
            let libraries = libraries.filter_map(|l| l.split('"').nth(3)).map(|l| PathBuf::from(l.replace("\\\\", "\\")));
            for library in libraries.chain([steam.clone()]) {
                candidates.push(library.join(r"steamapps\common\Vampire The Masquerade - Bloodlines"));
            }
        }
    }
    for drive in drives() {
        for parent in ["Games", "GOG Games", r"Program Files (x86)\GOG Galaxy\Games", r"GOG Galaxy\Games"] {
            let Ok(folders) = std::fs::read_dir(Path::new(&drive).join(parent)) else { continue };
            candidates.extend(folders.flatten().map(|f| f.path()));
        }
    }
    candidates.into_iter().find(|p| is_game(p))
}
