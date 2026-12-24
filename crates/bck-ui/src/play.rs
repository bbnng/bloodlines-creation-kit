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
            self.tell(Tone::Bad, "The game cannot be started", "There is no Vampire.exe in the game's folder.");
            return;
        };
        if runs("Vampire.exe") {
            self.tell(Tone::Info, "The game is already running", format!("Close it first, or type in its console: map {map}"));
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
                self.tell(Tone::Bad, "Another Mod Organizer is open", "It is not the one with these mods, and only one can run at a time. Close it, then try again.");
                return;
            }
            Some(o) => match o.play(&program, &format!("+map {map}")) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    self.tell(
                        Tone::Bad,
                        "The game cannot be started",
                        "Your mods are in Bloodlines Mod Organizer, but its program was not found. Show it to the editor under Tools > Mod Organizer, or start the game there and type in its console: map ".to_owned() + &map,
                    );
                    return;
                }
                Err(e) => Err(format!("Bloodlines Mod Organizer: {e}")),
            },
        };
        match started {
            Ok(()) if !has_blse(&folder) => self.tell(
                Tone::Bad,
                "Starting the game without your changes",
                "The Bloodlines Script Extender (BLSE) is not installed in this game, and mods need it.",
            ),
            Ok(()) => self.tell(
                Tone::Good,
                format!("Starting the game in {}", self.shown_map_name(&map)),
                "You begin right in the map, with an empty character and nothing of the story done. Need money? Type in the console (` key): FindPlayer().MoneyAdd(500)",
            ),
            Err(e) => self.tell(Tone::Bad, "The game did not start", e),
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
            Err(_) => self.tell(Tone::Info, "There is no log yet", "The Bloodlines Script Extender (BLSE) writes it when the game runs."),
        }
    }

    /// Shows the mod's folder in Windows' Explorer.
    pub fn open_mod_folder(&mut self) {
        let Some(root) = &self.settings.game else { return };
        let folder = mod_dir(root, &self.settings.mod_folder);
        if !folder.is_dir() {
            self.tell(Tone::Info, "The mod has no folder yet", "It is made when you first save something.");
        } else if !is_picture_run()
            && let Err(e) = Process::new("explorer").arg(&folder).spawn() {
            self.tell(Tone::Bad, "The folder did not open", e.to_string());
        }
    }
}
