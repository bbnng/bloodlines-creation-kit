//! Everything the menus and shortcuts can do, in one table: a menu entry, its shortcut and the
//! list in Help cannot disagree.

use bck_viewport::{GizmoMode, ViewportCamera};
use glam::Vec3;
use rune::{FileDialogOptions, Key, KeyEvent, Tx};

use crate::EditorState;
use crate::dialogs::{Dialog, Next};
use crate::import_dialog::choose_model;
use crate::picture_dialog::choose_picture;
use crate::state::{LeftTab, Tone};

/// Where the guide is, with its pictures.
pub const GUIDE: &str = "https://github.com/bbnng/bloodlines-creation-kit/blob/main/docs/README.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    OpenMap,
    OpenGame,
    NewDialogue,
    ImportModel,
    ImportAgain,
    ImportPicture,
    Save,
    ChooseMod,
    Reload,
    Quit,
    Add,
    AddCharacter,
    Undo,
    Redo,
    Copy,
    Paste,
    PasteInPlace,
    Cut,
    ResetObject,
    Duplicate,
    Delete,
    SelectAll,
    SelectSame,
    SelectNone,
    Move,
    Rotate,
    DropToFloor,
    Snap,
    FinerGrid,
    CoarserGrid,
    Hide,
    Isolate,
    ShowAll,
    Frame,
    TopView,
    FrontView,
    SideView,
    Flat,
    ResetView,
    Textures,
    Light,
    Grid,
    Markers,
    Volumes,
    FixedProps,
    ThroughWalls,
    ShowMap,
    ShowFiles,
    CloseTab,
    NextTab,
    PreviousTab,
    LeftPanel,
    RightPanel,
    Find,
    Items,
    Stats,
    Outfits,
    Shops,
    Quests,
    Voices,
    FindUses,
    CheckMap,
    CheckScripts,
    Play,
    GameLog,
    Mods,
    ModFolder,
    Conflicts,
    Organizer,
    Assistants,
    Guide,
    Shortcuts,
    About,
}

use Command::*;

/// Commands under their menus; `None` is a separating line.
pub const MENUS: [(&str, &[Option<Command>]); 5] = [
    ("File", &[Some(OpenMap), Some(NewDialogue), Some(OpenGame), Some(Reload), None, Some(ImportModel), Some(ImportAgain), Some(ImportPicture), None, Some(Save), Some(ChooseMod), None, Some(Quit)]),
    (
        "Edit",
        &[
            Some(Undo),
            Some(Redo),
            None,
            Some(Add),
            Some(AddCharacter),
            Some(Copy),
            Some(Paste),
            Some(Duplicate),
            Some(Delete),
            None,
            Some(Move),
            Some(Rotate),
            Some(DropToFloor),
            None,
            Some(SelectAll),
            Some(SelectSame),
            Some(SelectNone),
        ],
    ),
    (
        "View",
        &[
            Some(Frame),
            Some(TopView),
            Some(FrontView),
            Some(SideView),
            Some(Flat),
            Some(ResetView),
            None,
            Some(Textures),
            Some(Light),
            Some(Grid),
            Some(FixedProps),
            Some(Markers),
            Some(Volumes),
            Some(ThroughWalls),
            None,
            Some(Hide),
            Some(Isolate),
            Some(ShowAll),
            None,
            Some(LeftPanel),
            Some(RightPanel),
        ],
    ),
    ("Tools", &[Some(Find), Some(Items), Some(Stats), Some(Outfits), Some(Shops), Some(Quests), Some(Voices), None, Some(CheckMap), Some(CheckScripts), Some(Play), Some(GameLog), None, Some(Mods), Some(Conflicts), Some(ModFolder), Some(Organizer), None, Some(Assistants)]),
    ("Help", &[Some(Guide), Some(Shortcuts), Some(About)]),
];

/// Commands that only have a key.
pub const KEYS_ONLY: [Command; 10] =
    [CloseTab, NextTab, PreviousTab, ShowMap, ShowFiles, Cut, PasteInPlace, Snap, FinerGrid, CoarserGrid];

/// The menu of a selected entity.
pub const ENTITY_MENU: [Option<Command>; 13] = [
    Some(Frame),
    Some(DropToFloor),
    None,
    Some(Copy),
    Some(Duplicate),
    Some(Delete),
    Some(ResetObject),
    None,
    Some(FindUses),
    Some(SelectSame),
    Some(Hide),
    Some(Isolate),
    Some(ShowAll),
];

impl Command {
    pub fn label(self) -> &'static str {
        match self {
            OpenMap => "Open map…",
            OpenGame => "Choose game folder…",
            NewDialogue => "New conversation…",
            ImportModel => "Import model…",
            ImportAgain => "Import the last model again",
            ImportPicture => "Poster from a picture…",
            Save => "Save to mod",
            ChooseMod => "Choose mod…",
            Reload => "Read everything again",
            Quit => "Exit",
            Add => "Add object…",
            AddCharacter => "Add character…",
            Undo => "Undo",
            Redo => "Redo",
            Copy => "Copy",
            Paste => "Paste",
            PasteInPlace => "Paste at the same place",
            Cut => "Cut",
            ResetObject => "Back to the game's version",
            Duplicate => "Duplicate",
            Delete => "Delete",
            SelectAll => "Select everything visible",
            SelectSame => "Select all of this class",
            SelectNone => "Select nothing",
            Move => "Move",
            Rotate => "Rotate",
            DropToFloor => "Drop to the floor",
            Snap => "Snap to the grid",
            FinerGrid => "Finer grid",
            CoarserGrid => "Coarser grid",
            Hide => "Hide selected",
            Isolate => "Hide everything else",
            ShowAll => "Show hidden things",
            Frame => "Go to selection",
            TopView => "From above",
            FrontView => "From the front",
            SideView => "From the side",
            Flat => "Without perspective",
            ResetView => "Reset the view",
            Textures => "Textures",
            Light => "Baked light",
            Grid => "Grid",
            Markers => "Lights, sounds and logic",
            Volumes => "Triggers and invisible walls",
            FixedProps => "Built-in props",
            ThroughWalls => "Select through walls",
            ShowMap => "Map panel",
            ShowFiles => "Files panel",
            CloseTab => "Close the open file",
            NextTab => "Next open file",
            PreviousTab => "Previous open file",
            LeftPanel => "Left panel",
            RightPanel => "Right panel",
            Find => "Search and replace…",
            Items => "Items",
            Stats => "Stats of characters",
            Outfits => "Player's outfits",
            Shops => "Merchants",
            Quests => "Quests",
            Voices => "Voices and lip sync",
            FindUses => "Where is its name used",
            CheckMap => "Check map",
            CheckScripts => "Check scripts",
            Play => "Play this map",
            GameLog => "Log of the last game",
            Mods => "Mods…",
            ModFolder => "Show the mod's folder",
            Conflicts => "Conflicts between mods",
            Organizer => "Mod Organizer…",
            Assistants => "AI assistants…",
            Guide => "Guide",
            Shortcuts => "Keyboard and mouse",
            About => "About",
        }
    }

    pub fn keys(self) -> &'static str {
        match self {
            OpenMap => "Ctrl+O",
            ImportModel => "Ctrl+M",
            ImportAgain => "Ctrl+Shift+M",
            Save => "Ctrl+S",
            Reload => "Ctrl+R",
            Add => "Shift+A",
            AddCharacter => "Shift+C",
            Undo => "Ctrl+Z",
            Redo => "Ctrl+Y",
            Copy => "Ctrl+C",
            Paste => "Ctrl+V",
            PasteInPlace => "Ctrl+Shift+V",
            Cut => "Ctrl+X",
            Duplicate => "Shift+D",
            Delete => "X",
            SelectAll => "Ctrl+A",
            SelectSame => "Shift+G",
            SelectNone => "Esc",
            Move => "G",
            Rotate => "R",
            DropToFloor => "End",
            Snap => "Shift+Tab",
            FinerGrid => "[",
            CoarserGrid => "]",
            Hide => "H",
            Isolate => "Shift+H",
            ShowAll => "Alt+H",
            Frame => "F",
            TopView => "7",
            FrontView => "1",
            SideView => "3",
            Flat => "5",
            ResetView => "Home",
            ShowMap => "Ctrl+1",
            ShowFiles => "Ctrl+2",
            CloseTab => "Ctrl+W",
            NextTab => "Ctrl+Tab",
            PreviousTab => "Ctrl+Shift+Tab",
            LeftPanel => "Ctrl+B",
            RightPanel => "Ctrl+Shift+B",
            Find => "Ctrl+F",
            Items => "Ctrl+E",
            Stats => "Ctrl+T",
            Outfits => "Ctrl+U",
            Shops => "Ctrl+G",
            Quests => "Ctrl+J",
            Voices => "Ctrl+L",
            CheckMap => "Ctrl+K",
            CheckScripts => "Ctrl+Shift+K",
            Play => "F5",
            Guide => "F1",
            Shortcuts => "Ctrl+/",
            _ => "",
        }
    }

    /// The command of a key press.
    pub fn of(ev: &KeyEvent) -> Option<Self> {
        let key = match &ev.key {
            Key::Text(t) => t.to_uppercase(),
            Key::Command(c) => c.to_uppercase().to_string(),
            Key::Function(n) => format!("F{n}"),
            Key::Delete => "X".into(),
            Key::Escape => "Esc".into(),
            Key::Tab => "Tab".into(),
            Key::Home => "Home".into(),
            Key::End => "End".into(),
            _ => return None,
        };
        let key = if key == "." { "F".into() } else { key };
        let mut pressed = String::new();
        let ctrl = ev.mods.ctrl || ev.mods.cmd || matches!(ev.key, Key::Command(_));
        for (held, name) in [(ctrl, "Ctrl+"), (ev.mods.alt, "Alt+"), (ev.mods.shift, "Shift+")] {
            if held {
                pressed.push_str(name);
            }
        }
        pressed.push_str(&key);
        if pressed == "Ctrl+Shift+Z" {
            return Some(Redo);
        }
        let all = MENUS.iter().flat_map(|m| m.1.iter().flatten()).chain(&KEYS_ONLY);
        all.copied().find(|c| c.keys() == pressed)
    }

    pub fn enabled(self, s: &EditorState) -> bool {
        let editing = s.editing_map();
        let selected = editing && s.scene.selected().is_some();
        match self {
            OpenMap => !s.vfs.is_empty() && s.busy.is_none(),
            Reload | ImportModel | ImportPicture => !s.vfs.is_empty() && s.busy.is_none(),
            ImportAgain => !s.settings.models.is_empty() && !s.settings.mod_folder.trim().is_empty() && s.busy.is_none(),
            CheckMap | Play => s.map().is_some() && s.busy.is_none(),
            FindUses => selected && s.scene.selected().and_then(|id| s.scene.get(id)).is_some_and(|e| !e.name.is_empty()),
            GameLog | Mods | Conflicts | Organizer | CheckScripts | Find | Items | Stats | Outfits | Shops | Quests | Voices | NewDialogue => !s.vfs.is_empty(),
            ModFolder => !s.settings.mod_folder.trim().is_empty(),
            OpenGame => s.busy.is_none(),
            Save => s.unsaved() > 0 || s.prop.as_ref().is_some_and(|p| p.is_changed()),
            ChooseMod => !s.vfs.is_empty(),
            CloseTab => s.front.is_some(),
            NextTab | PreviousTab => !s.docs.is_empty(),
            Undo => s.can_undo(),
            Redo => s.can_redo(),
            ResetObject => editing && s.scene.selection().iter().any(|id| s.scene.differs_from_game(*id)),
            Copy | Cut | Duplicate | Delete | SelectSame | SelectNone | Move | Rotate | DropToFloor | Hide | Isolate => selected,
            Add | AddCharacter | Paste | PasteInPlace | SelectAll | ShowAll => editing,
            Frame => s.tree_shown() || (s.scene.selected().is_some() && s.front.is_none()),
            _ => true,
        }
    }

    /// For commands that switch something: whether it is on.
    pub fn checked(self, s: &EditorState) -> Option<bool> {
        let v = &s.viewport;
        Some(match self {
            Textures => v.show_textures,
            Light => v.show_baked_light,
            Grid => v.show_grid,
            Markers => v.show.markers,
            Volumes => v.show.volumes,
            FixedProps => v.show.fixed_props,
            ThroughWalls => v.through_walls,
            Flat => v.camera.flat,
            LeftPanel => s.left.is_open(),
            RightPanel => s.right.is_open(),
            _ => return None,
        })
    }

    pub fn run(self, s: &mut EditorState, tx: &mut Tx) {
        if !self.enabled(s) {
            return;
        }
        match self {
            OpenMap => s.dialog = Some(Dialog::open_map(s)),
            NewDialogue => s.dialog = Some(Dialog::new_dialogue(s, None)),
            OpenGame => choose_game(tx),
            ImportModel => choose_model(s, tx),
            ImportAgain => s.import_again(),
            ImportPicture => choose_picture(tx, |s, file| s.ask_poster(file, None)),
            Save => {
                s.save();
            }
            ChooseMod => s.dialog = Some(Dialog::choose_mod(s, None)),
            Reload => {
                if s.map_scene().has_unsaved_edits() {
                    s.dialog = Some(Dialog::Unsaved(Next::Reload));
                } else {
                    s.reload();
                }
            }
            Quit => {
                if s.unsaved() > 0 {
                    s.dialog = Some(Dialog::Unsaved(Next::Quit));
                } else {
                    tx.quit();
                }
            }
            Add => s.dialog = Some(Dialog::Add(Default::default())),
            AddCharacter => s.choose_character(),
            Undo | Redo => s.undo_or_redo(self == Undo),
            Copy => {
                tx.copy(s.scene.copy_text());
            }
            Cut => {
                s.commit_property();
                tx.copy(s.scene.copy_text());
                s.scene.delete_selected();
                s.prop = None;
            }
            ResetObject => {
                s.prop = None;
                s.scene.reset_selected();
            }
            Paste | PasteInPlace => tx.read_clipboard(move |s: &mut EditorState, content, _| {
                let at = (self == Paste).then(|| s.point_in_front());
                if s.scene.paste_text(content.text(), at).is_empty() {
                    s.tell(Tone::Info, "Nothing to paste", "Copy entities in this editor or in Hammer first.");
                }
                s.selection_changed();
            }),
            Duplicate => {
                s.commit_property();
                s.scene.duplicate_selected(Vec3::ZERO);
                s.selection_changed();
                s.start_transform(GizmoMode::Move, None, false);
            }
            Delete => {
                s.commit_property();
                s.scene.delete_selected();
                s.prop = None;
            }
            SelectAll => {
                let show = &s.viewport.show;
                let ids: Vec<_> =
                    s.scene.active_entities().filter(|(_, e)| s.scene.is_shown(e, show, false)).map(|e| e.0).collect();
                s.scene.select(ids);
                s.prop = None;
            }
            SelectSame => {
                let class = s.scene.selected().and_then(|id| s.scene.get(id)).map(|e| e.classname.clone());
                let ids: Vec<_> = s
                    .scene
                    .active_entities()
                    .filter(|(_, e)| Some(&e.classname) == class.as_ref())
                    .map(|e| e.0)
                    .collect();
                s.scene.select(ids);
                s.prop = None;
            }
            SelectNone => s.select([]),
            Move => {
                s.viewport.gizmo = GizmoMode::Move;
                s.start_transform(GizmoMode::Move, None, false);
            }
            Rotate => {
                s.viewport.gizmo = GizmoMode::Rotate;
                s.start_transform(GizmoMode::Rotate, None, false);
            }
            DropToFloor => {
                if !s.scene.drop_to_floor() {
                    s.tell(Tone::Info, "Nothing moved", "It already rests on something, or there is no floor below it.");
                }
            }
            Snap => s.viewport.snap = !s.viewport.snap,
            FinerGrid => s.viewport.grid = (s.viewport.grid / 2.0).max(1.0),
            CoarserGrid => s.viewport.grid = (s.viewport.grid * 2.0).min(512.0),
            Hide => {
                let ids = s.scene.selection().to_vec();
                s.scene.set_hidden(&ids, true);
                s.select([]);
            }
            Isolate => s.scene.isolate_selection(),
            ShowAll => s.scene.show_all(),
            Frame if s.tree_shown() => {
                if let Some(d) = crate::dialogue::front(s) {
                    d.show_in_tree(true);
                }
            }
            Frame => s.go_to_selection(),
            TopView => s.glide(|s| look(s, 90.0, 89.0)),
            FrontView => s.glide(|s| look(s, 90.0, 0.0)),
            SideView => s.glide(|s| look(s, 180.0, 0.0)),
            Flat => s.viewport.camera.flat = !s.viewport.camera.flat,
            ResetView => {
                let (lo, hi) = s.whole_map();
                s.viewport.camera = ViewportCamera::default();
                s.viewport.camera.focus_on((lo + hi) * 0.5, (hi - lo).length().clamp(200.0, 6000.0) * 0.6);
            }
            Textures => s.viewport.show_textures = !s.viewport.show_textures,
            Light => s.viewport.show_baked_light = !s.viewport.show_baked_light,
            Grid => s.viewport.show_grid = !s.viewport.show_grid,
            Markers => s.viewport.show.markers = !s.viewport.show.markers,
            Volumes => s.viewport.show.volumes = !s.viewport.show.volumes,
            FixedProps => s.viewport.show.fixed_props = !s.viewport.show.fixed_props,
            ThroughWalls => s.viewport.through_walls = !s.viewport.through_walls,
            ShowMap | ShowFiles => {
                s.left_tab = if self == ShowMap { LeftTab::Map } else { LeftTab::Files };
                s.left.set_open(true);
            }
            CloseTab => {
                if let Some(i) = s.front {
                    s.ask_to_close(i);
                }
            }
            NextTab | PreviousTab => {
                // the 3D view is the first of them
                let (n, at) = (s.docs.len() + 1, s.front.map_or(0, |i| i + 1));
                let to = if self == NextTab { (at + 1) % n } else { (at + n - 1) % n };
                s.commit_property();
                s.front = to.checked_sub(1);
            }
            LeftPanel => s.left.toggle(),
            RightPanel => s.right.toggle(),
            Find => s.find_in_game(None),
            Items => s.open_items(),
            Stats => s.open_stats(),
            Outfits => s.open_outfits(),
            Voices => s.open_voices(None),
            Shops => s.open_shops(),
            Quests => s.open_quests(),
            FindUses => {
                let name = s.scene.selected().and_then(|id| s.scene.get(id)).map(|e| e.name.clone());
                s.find_in_game(name.as_deref());
            }
            CheckMap => s.start_check(),
            CheckScripts => s.open_scripts(),
            Play => s.play(),
            GameLog => s.open_log(),
            Mods => s.open_mods(),
            ModFolder => s.open_mod_folder(),
            Conflicts => s.open_conflicts(),
            Organizer => s.dialog = Some(Dialog::Organizer),
            Assistants => s.show_assistants(),
            // a test must not open a browser
            Guide => match if crate::settings::is_picture_run() { Ok(()) } else { tx.open_url(GUIDE) } {
                Ok(()) => s.tell(Tone::Info, "The guide opens in your browser", GUIDE),
                Err(e) => s.tell(Tone::Bad, "The guide could not be opened", format!("{GUIDE}\n{e}")),
            },
            Shortcuts => s.dialog = Some(Dialog::Shortcuts),
            About => s.dialog = Some(Dialog::About),
        }
    }
}

fn look(s: &mut EditorState, yaw: f32, pitch: f32) {
    s.viewport.camera.yaw = yaw.to_radians();
    s.viewport.camera.pitch = pitch.to_radians();
}

pub fn choose_game(tx: &mut Tx) {
    let options = FileDialogOptions { title: "Choose the folder of Vampire: The Masquerade - Bloodlines".into(), ..Default::default() };
    tx.open_folder(options, |s: &mut EditorState, answer, _| match answer {
        Ok(Some(folder)) => s.mount(folder),
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "The folder window did not open", e.to_string()),
    });
}

impl EditorState {
    fn can_undo(&self) -> bool {
        match self.front_doc() {
            Some(doc) => doc.can_undo(),
            None => self.model_shown().is_none() && self.scene.undo_label().is_some(),
        }
    }

    fn can_redo(&self) -> bool {
        match self.front_doc() {
            Some(doc) => doc.can_redo(),
            None => self.model_shown().is_none() && self.scene.redo_label().is_some(),
        }
    }

    fn undo_or_redo(&mut self, undo: bool) {
        match self.front_doc_mut() {
            Some(doc) => doc.undo_or_redo(undo),
            None => {
                self.prop = None;
                if undo { self.scene.undo() } else { self.scene.redo() };
            }
        }
    }

    /// Where new things go: on the surface in the middle of the view, or in front of the camera.
    pub fn point_in_front(&self) -> Vec3 {
        let size = self.viewport.size();
        let (from, dir) = self.viewport.ray(size.x * 0.5, size.y * 0.5);
        match self.scene.surface(from, dir, &self.viewport.show, &[]) {
            Some(hit) if hit.distance < 4000.0 => from + dir * hit.distance,
            _ => from + dir * 200.0,
        }
    }

    fn whole_map(&self) -> (Vec3, Vec3) {
        let assets = &self.scene.assets;
        match assets.statics.first() {
            Some(world) => assets.meshes[world.mesh].bounds(&world.transform),
            None => (Vec3::splat(-256.0), Vec3::splat(256.0)),
        }
    }
}

/// Keys before a text field gets them. Undo goes to the field while it has typing of its own to take
/// back; then to the file: a new line's field has the focus, and one wants to take back the line.
pub fn on_key_first(s: &mut EditorState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Enter ends a move, also when the menu it was started from still has the focus
    if s.mouse.transform.is_some() && s.dialog.is_none() {
        return s.transform_key(ev);
    }
    let command = Command::of(ev).filter(|c| s.dialog.is_none() && c.enabled(s));
    let Some(command) = command else { return false };
    if matches!(command, NextTab | PreviousTab | CloseTab) {
        command.run(s, tx);
        return true;
    }
    if !matches!(command, Undo | Redo) {
        return false;
    }
    let field = match s.front_doc() {
        Some(doc) => doc.text_in_hand(),
        None => s.prop.as_ref().map(|p| &p.text).filter(|t| t.focused),
    };
    let Some((undo, redo)) = field.map(|e| e.history_len()) else { return false };
    if (command == Undo && undo > 0) || (command == Redo && redo > 0) {
        return false;
    }
    command.run(s, tx);
    true
}

/// Keys that no text field took.
pub fn on_key(s: &mut EditorState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.modifiers(ev.mods);
    if s.transform_key(ev) {
        return true;
    }
    if s.dialog.is_some() {
        return false;
    }
    let plain = !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.logo);
    // While the right button is held, or without Shift, these keys fly.
    if s.front.is_none() && plain && (s.mouse.flying || !ev.mods.shift) && s.fly_key(&ev.key, true) {
        tx.live_only();
        return true;
    }
    match Command::of(ev) {
        Some(command) if command.enabled(s) => {
            command.run(s, tx);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_two_commands_share_a_key() {
        let mut seen = HashSet::new();
        for c in MENUS.iter().flat_map(|m| m.1.iter().flatten()).chain(&KEYS_ONLY) {
            assert!(c.keys().is_empty() || seen.insert(c.keys()), "{c:?} {}", c.keys());
            assert!(!["W", "A", "S", "D", "Q", "E"].contains(&c.keys()), "{c:?} takes a flying key");
        }
    }
}
