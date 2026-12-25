//! Trying things out: starting the game on the open map, its log, the mod's folder.

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

use bck_vfs::{blse_log, has_blse, mod_dir, runs, started_from_it};

use crate::EditorState;
use crate::dialogs::{Dialog, Next};
use crate::docs::Doc;
use crate::log_doc::LogDoc;
use crate::settings::is_picture_run;
use crate::state::Tone;

/// The folder with the game's program, given that or its `Vampire` folder.
fn program_folder(game: &Path) -> Option<PathBuf> {
    [Some(game), game.parent()].into_iter().flatten().find(|f| f.join("Vampire.exe").is_file()).map(Path::to_owned)
}

impl EditorState {
    /// Starts the game right in the open map, after asking about unsaved changes.
    pub fn play(&mut self) {
        self.commit_property();
        if self.unsaved() > 0 {
            self.dialog = Some(Dialog::Unsaved(Next::Play));
        } else {
            self.start_game();
        }
    }

    pub fn start_game(&mut self) {
        let Some(map) = self.map().map(|m| m.stem().to_owned()) else { return };
        let Some(folder) = self.settings.game.as_deref().and_then(program_folder) else {
            self.tell(Tone::Bad, "Cannot launch game", "Vampire.exe was not found in the selected game folder.");
            return;
        };
        if runs("Vampire.exe") {
            self.tell(Tone::Info, "Game is already running", format!("Close it first, or run `map {map}` in the in-game console."));
            return;
        }
        let program = folder.join("Vampire.exe");
        let alone = || {
            let mut game = Process::new(&program);
            game.current_dir(&folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            if folder.join("Unofficial_Patch").is_dir() {
                game.args(["-game", "Unofficial_Patch"]);
            }
            if is_picture_run() {
                return Ok(());
            }
            game.args(["+map", &map]).spawn().map(|_| ()).map_err(|e| e.to_string())
        };
        // the game only has the organizer's mods if it is started from there
        let started = match self.organizer().filter(|_| !started_from_it()) {
            None => alone(),
            Some(_) if is_picture_run() => Ok(()),
            Some(o) if o.is_other_open() => {
                self.tell(Tone::Bad, "Another Mod Organizer instance is open", "Close the other Bloodlines Mod Organizer window and try again.");
                return;
            }
            Some(o) => match o.play(&program, &format!("+map {map}")) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    self.tell(
                        Tone::Bad,
                        "Cannot launch game",
                        "Bloodlines Mod Organizer executable not found. Locate it in Tools > Mod Organizer, or launch from BMO and run `map ".to_owned() + &map + "` in the console.",
                    );
                    return;
                }
                Err(e) => Err(format!("Bloodlines Mod Organizer: {e}")),
            },
        };
        match started {
            Ok(()) if !has_blse(&folder) => self.tell(
                Tone::Bad,
                "Launching without BLSE",
                "Bloodlines Script Extender (BLSE) is not installed, so mods will not load.",
            ),
            Ok(()) => self.tell(
                Tone::Good,
                format!("Launching {}", self.shown_map_name(&map)),
                "Loading directly into the map with a blank test character. Console tip (` key): FindPlayer().MoneyAdd(500)",
            ),
            Err(e) => self.tell(Tone::Bad, "Failed to launch game", e),
        }
    }

    /// Opens what BLSE wrote when the game last ran.
    pub fn open_log(&mut self) {
        let Some(root) = self.settings.game.clone() else { return };
        match LogDoc::open(blse_log(&root), &self.settings.mod_folder) {
            Ok(log) => {
                self.docs.retain(|d| !matches!(d, Doc::Log(_)));
                self.docs.push(Doc::Log(log));
                self.front = Some(self.docs.len() - 1);
            }
            Err(_) => self.tell(Tone::Info, "No game log found", "BLSE generates blse.log when the game runs."),
        }
    }

    /// Shows the mod's folder in Windows' Explorer.
    pub fn open_mod_folder(&mut self) {
        let Some(root) = &self.settings.game else { return };
        let folder = mod_dir(root, &self.settings.mod_folder);
        if !folder.is_dir() {
            self.tell(Tone::Info, "Mod folder does not exist yet", "It is created automatically on your first save.");
        } else if !is_picture_run()
            && let Err(e) = Process::new("explorer").arg(&folder).spawn() {
            self.tell(Tone::Bad, "Could not open folder", e.to_string());
        }
    }
}
