//! Everything the editor knows, and the slow work it does in the background.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use bck_formats::fgd::{Class, Definitions};
use bck_formats::{bsp::BspMap, keyvalues, text};
use bck_import::{Made, Source};
use bck_project::catalog::Catalog;
use bck_project::voices::VoiceReport;
use bck_project::stat_sheets::is_sheet_file;
use bck_project::quests::{QuestUse, area_of, quest_uses};
use bck_project::{ExportReport, Framing, GameText, Replaced, ProjectScene, SceneEntityId, ground_model, item_class_of, load_mdl, new_items};
use bck_vfs::{Organizer, VirtualFs, find_organizer, has_blse, organizer_of, use_organizer};
use bck_viewport::{HasViewportState, Line, ViewportCamera, ViewportState};
use rune::{PointerPress, TextEdit, Tx, Waker};
use rune_kit::PaneState;

use crate::watch::{Stamp, Watched, stamp};
use crate::assistant::Assistant;
use crate::character::CharacterFacts;
use crate::dialogs::{Dialog, Next};
use crate::docs::Doc;
use crate::files_panel::Files;
use crate::find_doc::Spot;
use crate::input::Mouse;
use crate::import_dialog::After;
use crate::picture_dialog::MadePicture;
use crate::inspector::PropEdit;
use crate::map_panel::MapList;
use crate::preview::Preview;
use crate::problems_panel::Check;
use crate::recovery::Recovery;
use crate::settings::{Settings, find_game, is_game};
use crate::sound::is_sound;
use crate::text_doc;
use crate::theme::plural;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Map,
    Files,
    Problems,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Info,
    Bad,
}

/// A message in the corner of the window. Bad news stays until it is closed.
#[derive(Debug, Clone)]
pub struct Notice {
    pub id: u64,
    pub tone: Tone,
    pub title: String,
    pub body: String,
    pub until: Option<f64>,
}

/// The map that waits while a model is shown.
pub struct Parked {
    scene: ProjectScene,
    camera: ViewportCamera,
}

pub struct EditorState {
    pub settings: Settings,
    pub vfs: Arc<VirtualFs>,
    /// Map names as the game shows them (`sm_hub_1` -> `Santa Monica (Hub)`).
    pub map_names: Arc<HashMap<String, String>>,

    /// What each class of object is and can do (empty without the game's SDK).
    pub defs: Arc<Definitions>,
    /// Who sets off the selected object, and when.
    pub set_off_by: Vec<(SceneEntityId, String)>,
    links_at: Option<(Option<SceneEntityId>, u64, bck_project::assets::Generation)>,
    /// Show the properties that have their usual value.
    pub show_usual: bool,
    /// Show a character's properties one by one instead of the plain form.
    pub show_all_properties: bool,
    pub character: CharacterFacts,
    /// The property whose list of choices is open.
    pub open_choice: Option<String>,

    pub scene: ProjectScene,
    pub viewport: ViewportState,
    parked: Option<Box<Parked>>,
    pub mouse: Mouse,

    pub left: PaneState,
    pub right: PaneState,
    pub left_tab: LeftTab,
    pub map_list: MapList,
    /// The map check, while its list is open.
    pub check: Option<Check>,
    pub files: Files,
    pub prop: Option<PropEdit>,
    /// Open files, each in a tab beside the 3D view.
    pub docs: Vec<Doc>,
    /// The tab in front; `None` is the 3D view.
    pub front: Option<usize>,

    pub menu: Option<String>,
    pub context: Option<PointerPress>,
    pub dialog: Option<Dialog>,
    pub notices: Vec<Notice>,
    next_notice: u64,

    waker: Option<Waker>,
    /// Pieces of quiet work that are still going on.
    quiet: usize,
    results: (Sender<Done>, Receiver<Done>),
    /// What is being loaded, if anything.
    pub busy: Option<String>,
    class_models: HashMap<String, String>,
    /// What conversations can name; there a moment after the game's files.
    pub catalog: Option<Arc<Catalog>>,
    /// Counts how often the catalog was read.
    pub catalog_number: u64,
    /// What sets quests' stages and asks for them, from [`Self::texts`].
    pub quest_uses: Vec<QuestUse>,
    /// What is typed above the list of quests.
    pub quest_search: TextEdit,
    /// What is typed above the list of items.
    pub item_search: TextEdit,
    /// What is typed above the list of characters' stats.
    pub stat_search: TextEdit,
    /// The model beside an item or a list of files.
    pub preview: Option<Box<Preview>>,
    /// Everything written in the game, once someone searched.
    pub texts: Option<Arc<GameText>>,
    /// Counts how often they changed.
    pub texts_number: u64,
    /// What a look through the scripts gave, the number of what it saw, the number it was asked for, and
    /// the mod whose mistakes are marked.
    pub scripts: Option<Arc<crate::scripts_doc::Scripts>>,
    pub scripts_number: u64,
    pub scripts_asked: u64,
    pub scripts_of: String,
    /// What to select once its map is open.
    pub then_show: Option<Spot>,
    pub recovery: Recovery,
    pub assistant: Assistant,
    offered: bool,
    /// The game, and what of it could not be read, as the user was told last.
    told: (Option<PathBuf>, Vec<String>),
    /// The sound played last.
    pub playing: Option<String>,
    /// Where it is, in seconds, while a window shows that.
    pub play_time: Option<f32>,
    /// What came of the last recordings.
    pub made_voices: Vec<Result<VoiceReport, String>>,
    /// What came of the last picture.
    pub made_picture: Option<Result<MadePicture, String>>,
    /// To do once the game's files are read again after a picture came in.
    pub then_picture: Option<Box<dyn FnOnce(&mut Self) + Send>>,
    /// What is in front and where the camera is, to go back there when the map is read again.
    then_back: Option<(Option<usize>, ViewportCamera)>,
    /// The last replacement, to undo it.
    pub replaced: Option<Replaced>,
    /// What came of it, for an assistant.
    pub replace_said: Option<Result<Replaced, String>>,
    /// To open once the game is there.
    then_open: Option<String>,
    /// The program's arguments wait until everything is read.
    then_arguments: bool,
    /// The item to show then.
    pub then_item: Option<String>,
    /// A new model to show once the game's files are read again, and where.
    /// Size and triangles of the model an assistant is bringing in.
    pub made_model: Option<(glam::Vec3, usize)>,
    /// What became of the parts of the last character, in words.
    pub made_body: Vec<String>,
    pub then_model: Option<(String, After)>,
    /// Files of imported models, to bring them in again when they change.
    pub watched: Vec<Watched>,
    pub watch_at: f64,
    /// The model's file that was read last, and how it was then.
    pub last_read: Option<(PathBuf, Stamp)>,
    /// Whether open files are read again when the game's files are.
    reread: bool,
    shapes_at: u64,
    title: String,
}

/// A script the chosen mod has for the script extender: the game itself does not know it.
fn own_doc(settings: &Settings, path: &str) -> Option<Result<Doc, String>> {
    let file = own_file(settings, path)?;
    let read = std::fs::read(file).map_err(|e| format!("The mod has no {path} ({e})"));
    Some(read.map(|b| Doc::Text(text_doc::TextDoc::new(path.to_owned(), &bck_formats::text::decode(&b)))))
}

fn own_file(settings: &Settings, path: &str) -> Option<PathBuf> {
    path.get(..5).filter(|p| p.eq_ignore_ascii_case("blse/"))?;
    Some(bck_vfs::mod_dir(settings.game.as_deref()?, &settings.mod_folder).join(path))
}

/// The file on the disk that an open document shows, unless it is in an archive.
pub fn file_of(settings: &Settings, vfs: &VirtualFs, path: &str) -> Option<PathBuf> {
    own_file(settings, path).or_else(|| vfs.get(path).filter(|e| e.source.is_loose()).map(|e| e.source.disk_path().to_owned()))
}

struct Game {
    vfs: VirtualFs,
    map_names: HashMap<String, String>,
    defs: Definitions,
    /// How items look when they lie around, by their class.
    item_models: HashMap<String, String>,
}

enum Done {
    Game(Result<Box<Game>, String>),
    Map(Result<Box<(ProjectScene, Framing)>, String>),
    Texts(GameText),
    Catalog(Catalog),
    /// A model's file was read, and what to do with it.
    Source(PathBuf, Result<Source, String>, AfterReading),
    Model(Result<Made, String>, After),
    /// Anything else, with what to do afterwards.
    Call(Box<dyn FnOnce(&mut EditorState) + Send>),
    /// The same, while nobody waits.
    Quiet(Box<dyn FnOnce(&mut EditorState) + Send>),
}

type AfterReading = Box<dyn FnOnce(&mut EditorState, PathBuf, Source) + Send>;

impl HasViewportState for EditorState {
    fn viewport(&self) -> &ViewportState {
        &self.viewport
    }
    fn viewport_mut(&mut self) -> &mut ViewportState {
        &mut self.viewport
    }
    fn scene(&self) -> &ProjectScene {
        &self.scene
    }
}

impl Default for EditorState {
    /// An editor with nothing open; it neither reads nor writes the user's settings.
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            vfs: Arc::default(),
            map_names: Arc::default(),
            defs: Arc::default(),
            set_off_by: Vec::new(),
            links_at: None,
            show_usual: false,
            show_all_properties: false,
            character: CharacterFacts::default(),
            open_choice: None,
            scene: ProjectScene::default(),
            viewport: ViewportState::default(),
            parked: None,
            mouse: Mouse::default(),
            left: PaneState::new(290.0).range(220.0, 520.0),
            right: PaneState::new(320.0).range(260.0, 560.0),
            left_tab: LeftTab::Map,
            map_list: MapList::default(),
            check: None,
            files: Files::default(),
            prop: None,
            docs: Vec::new(),
            front: None,
            menu: None,
            context: None,
            dialog: None,
            notices: Vec::new(),
            next_notice: 0,
            waker: None,
            quiet: 0,
            results: channel(),
            busy: None,
            class_models: HashMap::new(),
            catalog: None,
            catalog_number: 0,
            quest_uses: Vec::new(),
            quest_search: TextEdit::default(),
            item_search: TextEdit::default(),
            stat_search: TextEdit::default(),
            preview: None,
            texts: None,
            texts_number: 0,
            scripts: None,
            scripts_number: 1,
            scripts_asked: 0,
            scripts_of: String::new(),
            then_show: None,
            recovery: Recovery::default(),
            assistant: Assistant::default(),
            offered: false,
            told: Default::default(),
            playing: None,
            play_time: None,
            made_voices: Vec::new(),
            made_picture: None,
            replaced: None,
            then_back: None,
            replace_said: None,
            then_picture: None,
            then_open: None,
            then_arguments: false,
            then_item: None,
            then_model: None,
            watched: Vec::new(),
            watch_at: 0.0,
            last_read: None,
            made_model: None,
            made_body: Vec::new(),
            reread: false,
            shapes_at: u64::MAX,
            title: String::new(),
        }
    }
}

// ------------------------------------------------------------------------------- starting

fn argument(name: &str) -> Option<String> {
    let args = rune::extra_args();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Screenshots load everything before the first frame, unless `--as-window` tests the real start.
fn at_once() -> bool {
    crate::settings::is_picture_run() && !rune::extra_args().iter().any(|a| a == "--as-window")
}

impl EditorState {
    /// The state the program starts with. Screenshots load everything before the first frame.
    pub fn start() -> Self {
        let mut s = Self::default();
        if at_once() {
            s.open_from_arguments();
        }
        s
    }

    /// Called once the window is there: from now on slow work runs in the background.
    pub fn setup(&mut self, waker: Waker) {
        if at_once() {
            return;
        }
        self.waker = Some(waker);
        self.settings = Settings::load();
        let test = |name: &str| rune::extra_args().iter().any(|a| a == name);
        self.settings.keep &= !std::env::args().any(|a| a == "--snap") || test("--keep-settings");
        self.open_to_assistants();
        self.open_from_arguments();
    }

    /// `--game <folder> [--map maps/x.bsp] [--mdl models/x.mdl] [--open <any file>]`
    /// `[--mod <folder>] [--cam x,y,z,yaw,pitch,distance] [--select <name>] [--files <search>] [--drop <file of another program>]`
    fn open_from_arguments(&mut self) {
        let given = argument("--game").map(PathBuf::from);
        let Some(game) = given.or_else(|| self.settings.game.clone()).or_else(find_game) else { return };
        if let Some(folder) = argument("--mod") {
            self.settings.mod_folder = folder;
        }
        self.then_open = argument("--map");
        self.mount(game);
        if self.busy.is_some() {
            self.then_arguments = true;
        } else {
            self.show_arguments();
        }
    }

    /// The part of the arguments that needs the game's files and the map.
    fn show_arguments(&mut self) {
        for file in ["--mdl", "--open"].into_iter().filter_map(argument) {
            self.open(&file);
        }
        if let Some(search) = argument("--files") {
            self.left_tab = LeftTab::Files;
            self.files.search(&self.vfs, &search);
        }
        if let Some(name) = argument("--select") {
            let hits = self.scene.active_entities().filter(|(_, e)| e.name == name || e.classname == name);
            let hits: Vec<SceneEntityId> = hits.map(|(id, _)| id).take(1).collect();
            self.scene.select(hits);
            self.frame_selection();
        }
        let camera: Vec<f32> = argument("--cam")
            .iter()
            .flat_map(|c| c.split(','))
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        if let [x, y, z, yaw, pitch, distance] = camera[..] {
            let cam = &mut self.viewport.camera;
            cam.target = glam::Vec3::new(x, y, z);
            (cam.yaw, cam.pitch) = (yaw.to_radians(), pitch.to_radians());
            cam.distance = distance.max(1.0);
        }
        if let Some(file) = argument("--drop") {
            crate::import_dialog::dropped(self, &[file.into()]);
        }
    }

    // --------------------------------------------------------------------------- slow work

    fn in_background(&mut self, what: impl Into<String>, work: impl FnOnce() -> Done + Send + 'static) {
        let Some(waker) = self.waker.clone() else {
            return self.finish(work());
        };
        self.busy = Some(what.into());
        let results = self.results.0.clone();
        std::thread::spawn(move || {
            let _ = results.send(work()); // fails only when the window is gone
            waker();
        });
    }

    /// Reads a model from another program, then goes on with it.
    pub fn read_model(&mut self, what: &str, file: PathBuf, then: impl FnOnce(&mut Self, PathBuf, Source) + Send + 'static) {
        self.last_read = Some((file.clone(), stamp(&file)));
        self.in_background(what, move || {
            let source = bck_import::read(&file);
            Done::Source(file, source, Box::new(then))
        });
    }

    pub fn make_in_background(&mut self, what: &str, after: After, work: impl FnOnce() -> Result<Made, String> + Send + 'static) {
        self.in_background(what, move || Done::Model(work(), after));
    }

    /// Does slow work, then what it says.
    pub fn call_in_background(&mut self, what: impl Into<String>, work: impl FnOnce() -> Box<dyn FnOnce(&mut Self) + Send> + Send + 'static) {
        self.in_background(what, move || Done::Call(work()));
    }

    /// The same without showing it or keeping anybody waiting.
    pub fn quietly(&mut self, work: impl FnOnce() -> Box<dyn FnOnce(&mut Self) + Send> + Send + 'static) {
        if let Some(waker) = self.waker.clone() {
            self.quiet += 1;
            let results = self.results.0.clone();
            std::thread::spawn(move || {
                let _ = results.send(Done::Quiet(work())); // fails only when the window is gone
                waker();
            });
        } else {
            self.finish(Done::Quiet(work()));
        }
    }

    /// Objects of an item look as its file says now.
    fn item_saved(&mut self, class: &str) {
        let Some(model) = bck_project::load_data(&self.vfs, &format!("vdata/items/{class}.txt")).ok().and_then(|d| ground_model(d.nodes())) else { return };
        self.map_scene_mut().class_models.insert(class.to_owned(), model.clone());
        self.class_models.insert(class.to_owned(), model);
        self.shapes_changed();
    }

    /// The models of objects have to be found again.
    pub fn shapes_changed(&mut self) {
        self.shapes_at = u64::MAX;
    }

    /// Runs at the start of every frame and after every action.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        while let Ok(done) = self.results.1.try_recv() {
            if !matches!(done, Done::Catalog(_) | Done::Quiet(_)) {
                self.busy = None;
            }
            if matches!(done, Done::Quiet(_)) {
                self.quiet -= 1;
            }
            self.finish(done);
            changed = true;
        }
        if self.busy.is_none() && std::mem::take(&mut self.then_arguments) {
            self.show_arguments();
        }
        for notice in self.notices.iter_mut().filter(|n| n.tone != Tone::Bad && n.until.is_none()) {
            notice.until = Some(now + 8.0);
            tx.wake_after(std::time::Duration::from_secs_f64(8.05));
        }
        let before = self.notices.len();
        self.notices.retain(|n| n.until.is_none_or(|t| t > now));
        changed |= self.notices.len() != before;
        changed |= self.refresh();
        changed |= self.assist(now, tx);
        self.keep_unsaved(now, tx);
        self.look_at_files(now, tx);
        changed |= self.follow_sound(tx);

        if let Some(Doc::Text(d)) = self.front_doc_mut()
            && let Some(line) = d.scroll_to.take()
        {
            tx.scroll_to_y(text_doc::SCROLL, line.saturating_sub(6) as f32 * text_doc::LINE_HEIGHT);
        }

        let title = self.window_title();
        if title != self.title {
            tx.set_title(title.clone());
            self.title = title;
        }
        if self.quiet > 0 {
            // The wake at the end of the work can get lost.
            tx.wake_after(std::time::Duration::from_millis(250));
        }
        changed
    }

    /// Brings what depends on the entities up to date after an edit.
    pub fn refresh(&mut self) -> bool {
        let mut changed = self.refresh_shapes();
        let selected = self.scene.selected().filter(|_| self.scene.selection().len() == 1);
        let key = (selected, self.scene.entity_generation, self.scene.assets.generation);
        if self.links_at != Some(key) {
            self.links_at = Some(key);
            self.refresh_links(selected);
            changed = true;
        }
        changed | self.refresh_quests() | self.refresh_items() | self.refresh_stats() | self.refresh_shops() | self.refresh_character() | self.refresh_preview() | self.refresh_check() | self.refresh_scripts() | self.refresh_voices() | self.map_list.refresh(&self.scene)
    }

    /// Objects get the shape that their values name now.
    pub fn refresh_shapes(&mut self) -> bool {
        if self.shapes_at == self.scene.entity_generation {
            return false;
        }
        self.scene.refresh_shapes(Some(&self.vfs));
        self.shapes_at = self.scene.entity_generation;
        true
    }

    /// Finds what the selected object is connected with and draws lines to it.
    fn refresh_links(&mut self, selected: Option<SceneEntityId>) {
        let scene = &self.scene;
        self.set_off_by = selected.map(|id| scene.set_off_by(id)).unwrap_or_default();
        self.viewport.lines.clear();
        let Some((id, ent)) = selected.and_then(|id| Some((id, scene.get(id)?))) else { return };
        let here = scene.pivot(ent);
        let mut add = |other: SceneEntityId, color: [f32; 4]| {
            if let Some(there) = scene.get(other).map(|e| scene.pivot(e)).filter(|p| p.distance(here) > 1.0) {
                self.viewport.lines.push(Line { from: here, to: there, color });
            }
        };
        let targets: BTreeSet<SceneEntityId> = ent.connections().flat_map(|(_, _, c)| scene.called(&c.target, id)).collect();
        targets.into_iter().for_each(|t| add(t, [0.95, 0.55, 0.12, 0.9]));
        let sources: BTreeSet<SceneEntityId> = self.set_off_by.iter().map(|s| s.0).collect();
        sources.into_iter().for_each(|t| add(t, [0.25, 0.65, 0.95, 0.9]));
    }

    fn window_title(&self) -> String {
        let star = if self.unsaved() > 0 { "*" } else { "" };
        match self.map() {
            Some(map) => format!("{}{star} - Bloodlines Creation Kit", map.stem()),
            None => "Bloodlines Creation Kit".into(),
        }
    }

    // --------------------------------------------------------------------------- the game

    /// Opens a game folder.
    pub fn mount(&mut self, folder: PathBuf) {
        if !is_game(&folder) {
            self.tell(Tone::Bad, "That is not the game's folder", format!("No Vampire\\pack000.vpk in {}", folder.display()));
            return;
        }
        self.settings.game = Some(folder);
        self.settings.save();
        self.remount();
    }

    /// Reads the files again, after the editor added some.
    pub fn remount(&mut self) {
        if let Some(folder) = self.settings.game.clone() {
            let (off, known) = (self.settings.organizer_off, self.settings.organizer.clone());
            self.in_background("Reading the game's files", move || {
                // each time: another profile may be chosen there now
                use_organizer(&folder, if off { None } else { find_organizer(&folder, known.as_deref()) });
                Done::Game(read_game(&folder).map(Box::new))
            });
        }
    }

    /// Says once what of the game cannot be read or is not installed.
    fn tell_what_is_missing(&mut self) {
        let Some(folder) = self.settings.game.clone() else { return };
        if self.vfs.problems != self.told.1 {
            self.told.1.clone_from(&self.vfs.problems);
            let all = &self.told.1;
            let mut text = all.iter().take(4).cloned().collect::<Vec<_>>().join("\n");
            if all.len() > 4 {
                text.push_str(&format!("\nand {} more", all.len() - 4));
            }
            if !all.is_empty() {
                self.tell(Tone::Bad, "Some files cannot be read and are left out", text);
            }
        }
        if self.told.0.as_ref() == Some(&folder) {
            return;
        }
        if !has_blse(&folder) {
            self.tell(Tone::Info, "BLSE is not installed in this game", "You can work and save, but the game only uses mods with the Bloodlines Script Extender.");
        }
        if self.defs.classes.is_empty() {
            self.tell(
                Tone::Info,
                "The game's SDK is not installed",
                "The list of objects, their explanations and your own models need it. The Unofficial Patch brings it: run its installer again and choose the SDK. Keep a copy of your mods first, and install BLSE again afterwards.",
            );
        }
        self.told.0 = Some(folder);
    }

    /// Bloodlines Mod Organizer, if it looks after this game's mods.
    pub fn organizer(&self) -> Option<Organizer> {
        organizer_of(self.settings.game.as_deref()?)
    }

    /// Reads the names of items and quests, without anybody waiting for it.
    fn read_catalog(&mut self) {
        let vfs = self.vfs.clone();
        if let Some(waker) = self.waker.clone() {
            let results = self.results.0.clone();
            std::thread::spawn(move || {
                let _ = results.send(Done::Catalog(Catalog::read(&vfs))); // fails only when the window is gone
                waker();
            });
        } else if at_once() {
            self.finish(Done::Catalog(Catalog::read(&vfs)));
        }
    }

    /// Reads them now if that has not happened: without a window nobody did.
    pub fn need_catalog(&mut self) {
        if self.catalog.is_none() {
            self.finish(Done::Catalog(Catalog::read(&self.vfs)));
        }
    }

    /// Reads everything written in the game, for searching.
    pub fn read_texts(&mut self) {
        const WHAT: &str = "Reading the game's texts";
        if self.busy.as_deref() == Some(WHAT) {
            return;
        }
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        self.in_background(WHAT, move || Done::Texts(GameText::read(&vfs, &folder)));
    }

    /// Reads the game's files, the open map and the open files again.
    pub fn reload(&mut self) {
        self.dialog = None;
        self.close_model();
        self.then_open = self.map().map(|m| m.name.clone());
        self.reread = true;
        self.remount();
    }

    /// The same after the mod's files were written anew. The map only if it is another one now.
    pub fn read_after_replace(&mut self, map: Option<String>) {
        if map.is_some() {
            self.close_model();
            self.then_back = Some((self.front, self.viewport.camera.clone()));
        }
        self.then_open = map;
        self.reread = true;
        self.remount();
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Game(Ok(game)) => {
                self.vfs = Arc::new(game.vfs);
                if let Some(program) = self.organizer().and_then(|o| o.program).filter(|p| Some(p) != self.settings.organizer.as_ref()) {
                    self.settings.organizer = Some(program);
                    self.settings.save();
                }
                self.map_names = Arc::new(game.map_names);
                self.defs = Arc::new(game.defs);
                self.class_models = self.defs.classes.iter().filter_map(|(name, c)| Some((name.clone(), default_model(c)?))).collect();
                self.class_models.extend(game.item_models);
                self.map_scene_mut().class_models = self.class_models.clone();
                self.shapes_changed();
                self.files.rebuild(&self.vfs);
                self.read_catalog();
                if std::mem::take(&mut self.reread) {
                    for doc in self.docs.iter_mut().filter(|d| d.is_file() && d.changes() == 0) {
                        let own = own_doc(&self.settings, doc.path());
                        if let Ok(new) = own.unwrap_or_else(|| Doc::open(&self.vfs, doc.path())) {
                            *doc = new;
                        }
                    }
                }
                self.texts = None;
                self.forget_scripts();
                self.quest_uses.clear();
                if self.docs.iter().any(|d| matches!(d, Doc::Find(_)) || tells_uses(d.path())) {
                    self.read_texts();
                }
                if let Some(map) = self.then_open.take() {
                    self.load_map(&map);
                }
                if let Some(class) = self.then_item.take() {
                    self.open_item(&class);
                }
                if let Some(then) = self.then_picture.take() {
                    then(self);
                }
                if let Some((model, after)) = self.then_model.take() {
                    self.show_new_model(&model, after);
                }
                self.tell_what_is_missing();
                if !std::mem::replace(&mut self.offered, true) {
                    self.offer_unsaved();
                }
            }
            Done::Map(Ok(loaded)) => {
                let (scene, (look_at, distance)) = *loaded;
                self.parked = None;
                self.scene = scene;
                self.viewport.camera = ViewportCamera::default();
                self.look_at(look_at, distance);
                self.shapes_at = u64::MAX;
                self.prop = None;
                self.front = None;
                self.check = None;
                self.left_tab = LeftTab::Map;
                self.bring_back_map();
                self.refresh();
                if let Some(map) = self.scene.loaded_map.clone() {
                    self.settings.opened_map(&map.name);
                    if !map.warnings.is_empty() {
                        self.tell(Tone::Bad, "Some mod changes are not shown", map.warnings.join("\n"));
                    }
                    if let Some((front, camera)) = self.then_back.take() {
                        self.front = front;
                        self.viewport.camera = camera;
                    }
                    if let Some(spot) = self.then_show.take().filter(|s| s.path.eq_ignore_ascii_case(&map.name)) {
                        self.select_nth(spot.place);
                    }
                }
            }
            Done::Texts(texts) => {
                self.take_texts(Arc::new(texts));
            }
            Done::Catalog(catalog) => {
                self.catalog = Some(Arc::new(catalog));
                self.catalog_number += 1;
            }
            Done::Source(file, Ok(source), then) => then(self, file, source),
            Done::Source(_, Err(e), _) => self.tell(Tone::Bad, "This model cannot be brought in", e),
            Done::Model(made, after) => self.model_made(made, after),
            Done::Call(then) | Done::Quiet(then) => then(self),
            Done::Game(Err(e)) => self.tell(Tone::Bad, "Cannot read the game's files", e),
            Done::Map(Err(e)) => self.tell(Tone::Bad, "Cannot open the map", e),
        }
    }

    pub fn take_texts(&mut self, texts: Arc<GameText>) {
        self.texts = Some(texts);
        self.texts_came_new();
    }

    fn texts_came_new(&mut self) {
        self.texts_number += 1;
        self.quest_uses = self.texts.as_deref().map(quest_uses).unwrap_or_default();
        for doc in &mut self.docs {
            if let Doc::Find(d) = doc {
                d.forget();
                d.refresh(self.texts.as_deref());
            }
        }
        self.need_own_lines();
    }

    /// The open map's name as the game shows it, or its file name.
    pub fn shown_map_name(&self, stem: &str) -> String {
        self.map_names.get(&stem.to_ascii_lowercase()).cloned().unwrap_or_else(|| stem.to_owned())
    }

    // ----------------------------------------------------------------------- opening things

    /// Opens whatever a game file is best looked at with.
    pub fn open(&mut self, path: &str) {
        self.select_file(path);
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".bsp") {
            self.open_map(path);
        } else if lower.ends_with(".mdl") {
            self.show_model(path);
        } else if is_sound(path) {
            self.play_sound(path);
        } else if lower.ends_with(".lip") {
            let sound = ["mp3", "wav"].map(|e| format!("{}{e}", &path[..path.len() - 3])).into_iter().find(|p| self.vfs.get(p).is_some());
            match sound {
                Some(sound) => self.open_voices(Some(&sound)),
                None => self.tell(Tone::Info, "There is no sound to it", path.to_owned()),
            }
        } else if Doc::can_open(path) {
            self.open_doc(path);
        }
    }

    pub fn can_open(path: &str) -> bool {
        [".bsp", ".mdl"].iter().any(|e| path.to_ascii_lowercase().ends_with(e)) || Doc::can_open(path) || is_sound(path) || path.to_ascii_lowercase().ends_with(".lip")
    }

    /// Opens a map, after asking about changes that would be lost.
    pub fn open_map(&mut self, path: &str) {
        self.close_model();
        if self.scene.has_unsaved_edits() {
            self.dialog = Some(Dialog::Unsaved(Next::OpenMap(path.to_owned())));
        } else {
            self.load_map(path);
        }
    }

    pub fn load_map(&mut self, path: &str) {
        self.dialog = None;
        let (vfs, path) = (self.vfs.clone(), path.to_owned());
        let class_models = self.class_models.clone();
        let stem = Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or(&path).to_owned();
        self.in_background(format!("Opening {stem}"), move || {
            let load = || {
                let bytes = vfs.read(&path).map_err(|e| e.to_string())?;
                let bsp = BspMap::parse(&bytes).map_err(|e| e.to_string())?;
                let mut scene = ProjectScene::default();
                scene.class_models = class_models;
                let framing = scene.load_bsp(path, bsp, Some(&vfs));
                Ok(Box::new((scene, framing)))
            };
            Done::Map(load())
        });
    }

    /// Shows a model alone; the map comes back with [`Self::close_model`].
    pub fn show_model(&mut self, path: &str) {
        let Some(model) = load_mdl(&self.vfs, path) else {
            self.tell(Tone::Bad, "Cannot show this model", format!("{path} is damaged or its .vtx file is missing."));
            return;
        };
        let mut scene = ProjectScene::default();
        let (look_at, distance) = scene.load_standalone_mdl(path.to_owned(), &model, &self.vfs);
        let map = std::mem::replace(&mut self.scene, scene);
        let camera = std::mem::replace(&mut self.viewport.camera, ViewportCamera::from_front());
        self.viewport.camera.focus_on(look_at, distance);
        self.parked.get_or_insert_with(|| Box::new(Parked { scene: map, camera }));
        self.shapes_at = u64::MAX;
        self.prop = None;
        self.front = None;
    }

    pub fn close_model(&mut self) {
        if let Some(parked) = self.parked.take() {
            self.scene = parked.scene;
            self.viewport.camera = parked.camera;
            self.shapes_at = u64::MAX;
        }
    }

    /// The path of the model shown alone, if any.
    pub fn model_shown(&self) -> Option<&str> {
        self.scene.loaded_map.as_ref().filter(|m| m.is_model_preview).map(|m| m.name.as_str())
    }

    /// The open map, also while a model is shown.
    pub fn map(&self) -> Option<&bck_project::LoadedMap> {
        self.map_scene().loaded_map.as_ref()
    }

    pub fn map_scene(&self) -> &ProjectScene {
        self.parked.as_ref().map_or(&self.scene, |p| &p.scene)
    }

    pub fn map_scene_mut(&mut self) -> &mut ProjectScene {
        self.parked.as_mut().map_or(&mut self.scene, |p| &mut p.scene)
    }

    /// The camera of the map, also while a model is shown.
    pub fn map_camera(&self) -> &ViewportCamera {
        self.parked.as_ref().map_or(&self.viewport.camera, |p| &p.camera)
    }

    /// Whether the entities on screen can be edited.
    pub fn editing_map(&self) -> bool {
        self.parked.is_none() && self.scene.loaded_map.is_some() && self.front.is_none()
    }

    pub fn front_doc(&self) -> Option<&Doc> {
        self.docs.get(self.front?)
    }

    pub fn front_doc_mut(&mut self) -> Option<&mut Doc> {
        self.docs.get_mut(self.front?)
    }

    pub fn open_doc(&mut self, path: &str) {
        self.open_doc_as(path, false);
    }

    /// Opens a file in front; with `new` also one that does not exist yet.
    pub fn open_doc_as(&mut self, path: &str, new: bool) {
        if let Some(i) = self.docs.iter().position(|d| d.path().eq_ignore_ascii_case(path)) {
            self.front = Some(i);
            return;
        }
        let own = own_doc(&self.settings, path);
        match own.unwrap_or_else(|| if new { Doc::open_or_new(&self.vfs, path) } else { Doc::open(&self.vfs, path) }) {
            Ok(doc) => {
                self.docs.push(doc);
                self.front = Some(self.docs.len() - 1);
                if tells_uses(path) && self.texts.is_none() {
                    self.read_texts();
                }
            }
            Err(e) => self.tell(Tone::Bad, "Cannot open the file", e),
        }
    }

    /// Closes a file, after asking about changes that would be lost.
    pub fn ask_to_close(&mut self, i: usize) {
        let Some(doc) = self.docs.get(i) else { return };
        if doc.changes() > 0 {
            self.dialog = Some(crate::dialogs::Dialog::CloseFile(doc.path().to_owned()));
        } else {
            self.close_doc(i);
        }
    }

    pub fn close_doc(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        self.docs.remove(i);
        self.front = match self.front {
            Some(f) if f > i => Some(f - 1),
            Some(f) if f == i => f.checked_sub(1),
            other => other,
        };
    }

    // ------------------------------------------------------------------------------ saving

    /// Changes in the map and the open files that no file has yet.
    pub fn unsaved(&self) -> usize {
        let (added, changed, removed) = self.map_scene().pending_edit_counts();
        added + changed + removed + self.docs.iter().map(|d| d.changes()).sum::<usize>()
    }

    /// Saves everything into the chosen mod. Returns whether nothing is left unsaved.
    pub fn save(&mut self) -> bool {
        if self.settings.mod_folder.trim().is_empty() {
            self.dialog = Some(Dialog::choose_mod(self, Some(Next::Save)));
            return false;
        }
        self.commit_property();
        if self.unsaved() == 0 {
            return true;
        }
        let folder = self.settings.mod_folder.clone();
        let vfs = self.vfs.clone();
        let mut reports: Vec<Result<ExportReport, String>> = Vec::new();
        let mut broken = Vec::new();
        if let Some(root) = &vfs.mounted_root
            && self.map_scene().has_unsaved_edits()
        {
            reports.push(self.map_scene_mut().export_blse_map_patch(root, &folder));
        }
        let whole = |d: &Doc| matches!(d, Doc::Text(_)) || vfs.get(d.path()).is_none();
        let whole_files = self.docs.iter().any(|d| d.changes() > 0 && whole(d));
        let data = self.docs.iter().any(|d| matches!(d, Doc::Data(_)) && d.changes() > 0);
        let mut changed: Vec<String> = self.map().filter(|_| !reports.is_empty()).map(|m| m.name.clone()).into_iter().collect();
        for doc in self.docs.iter_mut().filter(|d| d.changes() > 0) {
            changed.push(doc.path().to_owned());
            reports.push(doc.save(&vfs, &folder));
        }
        if let Some(texts) = self.texts.as_mut().filter(|_| !whole_files) {
            Arc::make_mut(texts).reread(&vfs, &changed);
            self.texts_came_new();
            self.forget_scripts();
        }
        for class in changed.iter().filter_map(|p| item_class_of(p)) {
            self.item_saved(&class);
        }
        if whole_files {
            self.remount(); // so that the file list knows them
        } else if data {
            self.read_catalog();
        }
        let nothing = bck_project::ScriptWorld::default();
        for doc in &self.docs {
            if let Doc::Text(d) = doc
                && changed.contains(&d.path)
                && d.path.to_ascii_lowercase().ends_with(".py")
                && let Some(p) = nothing.check_file(&d.path, &d.edit.text).first()
            {
                broken.push(format!("{}, line {}: {}", doc.name(), p.line.unwrap_or(1), p.what));
            }
        }
        let saved: usize = reports.iter().flatten().map(|r| r.saved).sum();
        let mut notes: Vec<String> = reports.iter().flatten().flat_map(|r| r.notes.clone()).collect();
        let errors: Vec<String> = reports.iter().filter_map(|r| r.as_ref().err().cloned()).collect();
        if saved > 0 {
            if reports.first().is_some_and(|r| r.as_ref().is_ok_and(|r| r.path.components().any(|c| c.as_os_str() == "maps"))) {
                notes.push("Load the map fresh to see it in the game: saves made on this map keep the old state.".into());
            }
            let mut said = HashSet::new();
            notes.retain(|n| said.insert(n.clone())); // the same for many files
            self.tell(Tone::Good, format!("Saved {} into {folder}", plural(saved, "change")), notes.join("\n"));
        }
        if !broken.is_empty() {
            self.tell(Tone::Bad, "Saved, but the game cannot run this script", broken.join("\n"));
        }
        if !errors.is_empty() {
            self.tell(Tone::Bad, "Not everything was saved", errors.join("\n"));
        }
        if self.files.is_only_mine() {
            self.show_only_mine(true);
        }
        errors.is_empty() && self.unsaved() == 0
    }

    // ------------------------------------------------------------------------------- small

    /// Whether there is a window, or only an assistant.
    pub fn has_window(&self) -> bool {
        self.waker.is_some()
    }

    pub fn waker(&self) -> Option<Waker> {
        self.waker.clone()
    }

    /// The number of the newest message.
    pub fn last_notice(&self) -> u64 {
        self.next_notice
    }

    pub fn tell(&mut self, tone: Tone, title: impl Into<String>, body: impl Into<String>) {
        self.next_notice += 1;
        let (title, body) = (title.into(), body.into());
        self.notices.retain(|n| n.title != title); // the same news again replaces the old
        self.notices.push(Notice { id: self.next_notice, tone, title, body, until: None });
        let extra = self.notices.len().saturating_sub(4);
        self.notices.drain(..extra);
    }

    /// Selects entities and shows them in the list.
    pub fn select(&mut self, ids: impl IntoIterator<Item = SceneEntityId>) {
        self.commit_property();
        self.scene.select(ids);
        self.selection_changed();
    }

    pub fn selection_changed(&mut self) {
        self.prop = None;
        if let Some(id) = self.scene.selected() {
            if self.left_tab == LeftTab::Files {
                self.left_tab = LeftTab::Map;
            }
            self.map_list.reveal(&self.scene, id);
        }
    }

    /// Moves the camera so that the selection fills the view.
    /// Whether a conversation is in front, shown as a picture.
    pub fn tree_shown(&self) -> bool {
        self.settings.talk_tree && matches!(self.front_doc(), Some(Doc::Dialogue(_)))
    }

    /// What a class is in plain words; an item has its name in the game.
    pub fn plain_name(&self, class: &str) -> String {
        let item = class.starts_with("item_").then(|| self.catalog.as_deref()?.items.iter().find(|i| i.value.eq_ignore_ascii_case(class))).flatten();
        item.map(|i| i.name.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| crate::words::class_name(class))
    }

    /// Moves the camera in a way the eye can follow, unless it is far.
    pub fn glide(&mut self, go: impl FnOnce(&mut Self)) {
        let from = self.viewport.camera.clone();
        go(self);
        let to = &self.viewport.camera;
        let far = from.target.distance(to.target) > 3000.0;
        self.viewport.glide = (!far).then_some((from, 0.0));
    }

    /// Goes to what is selected.
    pub fn go_to_selection(&mut self) {
        self.glide(Self::frame_selection);
    }

    pub fn frame_selection(&mut self) {
        let boxes: Vec<_> = self
            .scene
            .selection()
            .iter()
            .filter_map(|id| self.scene.get(*id))
            .map(|e| self.scene.bounds(e))
            .collect();
        let Some(first) = boxes.first().copied() else { return };
        let (lo, hi) = boxes.iter().fold(first, |a, b| (a.0.min(b.0), a.1.max(b.1)));
        self.look_at((lo + hi) * 0.5, ((hi - lo).length() * 1.4).max(90.0));
    }

    /// Looks at a point from a side where no wall is in between.
    pub fn look_at(&mut self, point: glam::Vec3, distance: f32) {
        let cam = &mut self.viewport.camera;
        let ignore = self.scene.selection();
        (cam.yaw, cam.pitch, cam.distance) = self.scene.clear_view(point, distance, cam.yaw, cam.pitch, ignore);
        cam.target = point;
    }

    pub fn edit_new(edit: &str) -> TextEdit {
        let mut e = TextEdit::new(edit);
        let end = e.text.len();
        e.set_selection(0, end);
        e
    }
}

/// Whether the file's window lists the places that name what is in it.
fn tells_uses(path: &str) -> bool {
    area_of(path).is_some() || item_class_of(path).is_some() || is_sheet_file(path) || path.eq_ignore_ascii_case(crate::data_doc::VENDORS)
}

/// The model the game gives a class that names none, as far as the definitions say.
fn default_model(class: &Class) -> Option<String> {
    let fixed = class.model.clone().filter(|m| !m.starts_with("models/editor/"));
    fixed.or_else(|| class.property("model").map(|p| p.default.clone())).filter(|m| m.to_ascii_lowercase().ends_with(".mdl"))
}

fn read_game(folder: &Path) -> Result<Game, String> {
    let patch = [Some(folder), folder.parent()].into_iter().flatten().map(|f| f.join("Unofficial_Patch"));
    let patch = patch.into_iter().find(|p| p.is_dir());
    let mut vfs = VirtualFs::new();
    vfs.mount_game_dir(folder, patch.as_deref()).map_err(|e| e.to_string())?;
    let names = vfs.read("vdata/system/mapnames_localized.txt").map(|b| text::decode(&b)).unwrap_or_default();
    let map_names = keyvalues::parse(&names)
        .unwrap_or_default()
        .iter()
        .flat_map(|n| n.children())
        .filter_map(|n| Some((n.key.to_ascii_lowercase(), n.as_text()?.to_owned())))
        .collect();
    let sdk = bck_import::sdk_folders(folder);
    let read = |name: &str| sdk.iter().find_map(|dir| std::fs::read(dir.join(name)).ok()).map(|b| text::decode(&b));
    let mut defs = Definitions::default();
    if let Some(main) = read("vampire.fgd") {
        defs.read(&main, &read);
    }
    // new items are objects too, with everything the one they behave like has
    let data = |class: &str| bck_project::load_data(&vfs, &format!("vdata/items/{class}.txt")).ok();
    for (class, like) in new_items(&vfs) {
        let name = data(&class).and_then(|d| d.nodes().iter().find_map(|n| n.get("printname").map(str::to_owned))).unwrap_or_default();
        if let Some(base) = defs.get(&like).cloned() {
            let help = format!("{name}. An item of a mod, that behaves like {like}.");
            defs.classes.insert(class.clone(), Class { name: class, help, ..base });
        }
    }
    let items: Vec<String> = vfs.entries().filter_map(|e| item_class_of(&e.path)).collect();
    let item_models = items.into_iter().filter_map(|c| ground_model(data(&c)?.nodes()).map(|m| (c, m))).collect();
    Ok(Game { vfs, map_names, defs, item_models })
}
