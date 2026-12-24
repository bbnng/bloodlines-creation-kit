//! The files open in tabs beside the 3D view.

use bck_formats::dlg::DlgFile;
use bck_formats::text::decode;
use bck_project::stat_sheets::{EMPTY_FILE, is_sheet_file};
use bck_project::{DataFile, ExportReport, export_dialogue, is_data_file, load_data, load_dialogue};
use bck_vfs::VirtualFs;
use rune::{El, TextEdit};
use rune_kit::Kit;

use crate::EditorState;
use crate::conflicts_doc::{self, ConflictsDoc};
use crate::data_doc::{self, DataDoc};
use crate::dialogue::{self, DialogueDoc};
use crate::files_panel::is_text;
use crate::find_doc::{self, FindDoc};
use crate::log_doc::{self, LogDoc};
use crate::scripts_doc::{self, ScriptsDoc};
use crate::text_doc::{self, TextDoc};
use crate::voice_doc::{self, VoicesDoc};

pub enum Doc {
    Dialogue(DialogueDoc),
    Data(Box<DataDoc>),
    Text(TextDoc),
    Log(LogDoc),
    Find(FindDoc),
    Conflicts(ConflictsDoc),
    Scripts(ScriptsDoc),
    Voices(Box<VoicesDoc>),
}

impl Doc {
    pub fn can_open(path: &str) -> bool {
        is_text(&path.to_ascii_lowercase())
    }

    pub fn open(vfs: &VirtualFs, path: &str) -> Result<Self, String> {
        if path.to_ascii_lowercase().ends_with(".dlg") {
            return Ok(Self::Dialogue(DialogueDoc::new(path.to_owned(), load_dialogue(vfs, path)?)));
        }
        if is_data_file(path)
            && let Ok(file) = load_data(vfs, path)
            && file.nodes().iter().any(|n| n.is_block())
        {
            return Ok(Self::Data(Box::new(DataDoc::new(path.to_owned(), file))));
        }
        let text = decode(&vfs.read(path).map_err(|e| e.to_string())?);
        Ok(Self::Text(TextDoc::new(path.to_owned(), &text)))
    }

    /// Opens a file; one the game does not have starts empty.
    pub fn open_or_new(vfs: &VirtualFs, path: &str) -> Result<Self, String> {
        if vfs.get(path).is_some() {
            return Self::open(vfs, path);
        }
        Ok(match path.to_ascii_lowercase().ends_with(".dlg") {
            true => Self::Dialogue(DialogueDoc::new(path.to_owned(), DlgFile::default())),
            false if is_sheet_file(path) => Self::Data(Box::new(DataDoc::new(path.to_owned(), DataFile::new(EMPTY_FILE)?))),
            false => Self::Text(TextDoc::new(path.to_owned(), "")),
        })
    }

    pub fn path(&self) -> &str {
        match self {
            Self::Dialogue(d) => &d.path,
            Self::Data(d) => &d.path,
            Self::Text(d) => &d.path,
            Self::Log(d) => &d.path,
            Self::Find(d) => &d.path,
            Self::Conflicts(_) => conflicts_doc::TITLE,
            Self::Scripts(_) => scripts_doc::TITLE,
            Self::Voices(_) => voice_doc::TITLE,
        }
    }

    pub fn name(&self) -> &str {
        if let Self::Data(d) = self
            && let Some(title) = d.title()
        {
            return title;
        }
        self.path().rsplit('/').next().unwrap_or_default()
    }

    /// How many changes no file has yet.
    pub fn changes(&self) -> usize {
        match self {
            Self::Dialogue(d) => d.file.changed_row_count(),
            Self::Data(d) => d.changes(),
            Self::Text(d) => usize::from(d.is_changed()),
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => 0,
        }
    }

    pub fn can_undo(&self) -> bool {
        match self {
            Self::Dialogue(d) => d.can_undo(),
            Self::Data(d) => d.can_undo(),
            Self::Text(d) => d.edit.history_len().0 > 0,
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => false,
        }
    }

    pub fn can_redo(&self) -> bool {
        match self {
            Self::Dialogue(d) => d.can_redo(),
            Self::Data(d) => d.can_redo(),
            Self::Text(d) => d.edit.history_len().1 > 0,
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => false,
        }
    }

    /// The field that is being typed into, if its typing counts as a change of the file.
    pub fn text_in_hand(&self) -> Option<&TextEdit> {
        match self {
            Self::Dialogue(d) => d.text_in_hand(),
            Self::Data(d) => d.text_in_hand(),
            _ => None,
        }
    }

    pub fn undo_or_redo(&mut self, undo: bool) {
        match self {
            Self::Dialogue(d) => d.undo_or_redo(undo),
            Self::Data(d) => d.undo_or_redo(undo),
            Self::Text(d) if undo => d.edit.undo(),
            Self::Text(d) => d.edit.redo(),
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => {}
        }
    }

    /// Goes to a place the game-wide search found.
    pub fn reveal(&mut self, place: usize) {
        match self {
            Self::Dialogue(d) => d.reveal(place),
            Self::Data(d) => d.reveal(place),
            Self::Text(d) => d.reveal(place),
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => {}
        }
    }

    /// The changes, to bring them back after a crash.
    pub fn unsaved_text(&self) -> Option<String> {
        match self {
            Self::Dialogue(d) => Some(d.file.changed_rows().map(|r| r.to_dlg_line() + "\n").collect()),
            Self::Data(d) => Some(d.text().to_owned()),
            Self::Text(d) => Some(d.edit.text.clone()),
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => None,
        }
    }

    /// Puts changes from [`Self::unsaved_text`] back. Returns whether it worked.
    pub fn restore(&mut self, text: &str) -> bool {
        match self {
            Self::Dialogue(d) => d.restore(text),
            Self::Data(d) => d.restore(text),
            Self::Text(d) => {
                let end = d.edit.text.len();
                d.edit.set_selection(0, end);
                d.edit.insert(text);
                d.edit.text == text
            }
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => false,
        }
    }

    pub fn save(&mut self, vfs: &VirtualFs, folder: &str) -> Result<ExportReport, String> {
        match self {
            Self::Dialogue(d) => export_dialogue(vfs, &d.path, &mut d.file, folder),
            Self::Data(d) => d.save(vfs, folder),
            Self::Text(d) => d.save(vfs, folder),
            Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_) => Err("This is not a file to save.".into()),
        }
    }

    /// The middle of the window.
    pub fn view(&self, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
        match self {
            Self::Dialogue(d) => dialogue::view(d, s, k),
            Self::Data(d) => data_doc::view(d, s, k, layer),
            Self::Text(d) => text_doc::view(d, k),
            Self::Log(d) => log_doc::view(d, k),
            Self::Find(d) => find_doc::view(d, s, k),
            Self::Conflicts(d) => conflicts_doc::view(d, s, k),
            Self::Scripts(d) => scripts_doc::view(d, s, k),
            Self::Voices(d) => voice_doc::view(d, s, k, layer),
        }
    }

    /// Whether it is a file of the game, not a view of the editor.
    pub fn is_file(&self) -> bool {
        !matches!(self, Self::Log(_) | Self::Find(_) | Self::Conflicts(_) | Self::Scripts(_) | Self::Voices(_))
    }

    /// Whether there is something to show in the right panel.
    pub fn has_side(&self) -> bool {
        self.is_file()
    }

    /// The right panel.
    pub fn side_view(&self, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
        match self {
            Self::Dialogue(d) => dialogue::line_view(d, s, k, layer),
            Self::Data(d) => data_doc::side_view(d, s, k, layer),
            _ => crate::files_panel::details(s, k),
        }
    }
}
