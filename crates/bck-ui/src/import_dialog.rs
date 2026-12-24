//! Bringing in a model from Blender or another program: its size, what it is made of, and then it
//! stands in the map.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bck_import::{Made, Options, Solid, Source, UNITS_PER_METRE, Weapon, find_compiler, import, is_source, model_path, name_problem, scene_of};
use bck_project::{ProjectScene, SceneEntityId};
use glam::Vec3;
use rune::{El, FileDialogOptions, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, Kit, SegmentedControl, TextInput};

use crate::outfit_window::Outfit;
use crate::EditorState;
use crate::body_dialog::BodyLook;
use crate::look_dialog::ItemLook;
use crate::dialogs::{Dialog, button, close, footer};
use crate::state::Tone;
use crate::steps::dropdown;
use crate::theme::{hint, muted, plural};

/// Where the model of this window is found in place of a path.
pub const HERE: &str = "\0import";
/// More than this makes the game slow, and its compiler gives up not far above.
const MANY: usize = 20_000;

/// What the game knows things to be made of: how they sound and what bullets do to them.
pub const MADE_OF: [(&str, &str); 10] = [
    ("wood", "Wood"),
    ("metal", "Metal"),
    ("concrete", "Stone"),
    ("glass", "Glass"),
    ("plastic", "Plastic"),
    ("tile", "Tiles"),
    ("carpet", "Cloth"),
    ("cardboard", "Cardboard"),
    ("dirt", "Earth"),
    ("flesh", "Flesh"),
];
const SOLIDS: [(Solid, &str, &str); 3] = [(Solid::Simple, "Simple", "simple"), (Solid::Pieces, "Each piece", "pieces"), (Solid::Nothing, "Not at all", "nothing")];

/// How a file was imported, to do it again.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub file: PathBuf,
    pub name: String,
    pub scale: f32,
    pub solid: Solid,
    pub surface: String,
    /// It is the look of an item.
    pub look: Option<ItemLook>,
    /// It is the body of a character.
    pub body: Option<BodyLook>,
}

impl Recipe {
    pub fn new(file: PathBuf, name: String) -> Self {
        Self { file, name, scale: 1.0, solid: Solid::Simple, surface: MADE_OF[0].0.to_owned(), look: None, body: None }
    }

    /// Whether it is the same file for the same item or character.
    pub fn is_for_the_same(&self, other: &Self) -> bool {
        let of = |r: &Self| r.look.as_ref().map(|l| l.item.clone()).or(r.body.as_ref().map(|b| b.from.clone()));
        self.file == other.file && of(self) == of(other)
    }

    pub fn write(&self) -> String {
        let solid = SOLIDS.iter().find(|s| s.0 == self.solid).map_or("simple", |s| s.2);
        let solid = self.look.as_ref().map(ItemLook::write).or(self.body.as_ref().map(BodyLook::write)).unwrap_or(solid.to_owned());
        format!("{}|{}|{}|{solid}|{}", self.name, self.scale, self.surface, self.file.display())
    }

    pub fn read(line: &str) -> Option<Self> {
        let mut parts = line.splitn(5, '|');
        let (name, scale, surface, solid, file) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let scale = scale.parse().ok().filter(|s: &f32| s.is_finite() && *s > 0.0)?;
        let look = ItemLook::read(solid, scale);
        let body = BodyLook::read(solid, scale);
        let solid = if look.is_some() || body.is_some() { Solid::Simple } else { solid_of(solid)? };
        Some(Self { file: file.into(), name: name.into(), scale, surface: surface.into(), solid, look, body })
    }

    fn options(&self) -> Options {
        Options { name: self.name.clone(), scale: self.scale, solid: self.solid, surface: self.surface.clone() }
    }
}

/// What to do with a model once the game has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum After {
    /// Put it into the open map.
    Place,
    /// Show it, unless something in the map has it already.
    Show,
    /// Give it to the item with this file.
    Item(String),
    /// Give it to this character of the map, if there is one.
    Character(Option<SceneEntityId>),
    /// The player wears it.
    Outfit(Outfit),
    Nothing,
    /// Its file has changed: only what shows it already is new.
    Again,
}

pub fn solid_of(word: &str) -> Option<Solid> {
    SOLIDS.iter().find(|s| s.2 == word).map(|s| s.0)
}

pub fn surfaces() -> Vec<&'static str> {
    MADE_OF.iter().map(|m| m.0).collect()
}

pub struct ImportModel {
    pub source: Arc<Source>,
    size: Vec3,
    recipe: Recipe,
    name: TextEdit,
    percent: TextEdit,
    /// Put it into the map afterwards.
    place: bool,
}

impl ImportModel {
    /// The factor that the typed percentage means.
    fn scale(&self) -> Option<f32> {
        let typed = self.percent.text.trim().trim_end_matches('%').trim().replace(',', ".");
        typed.parse::<f32>().ok().map(|p| p / 100.0).filter(|s| s.is_finite() && *s > 0.0)
    }

    pub fn scene(&self) -> ProjectScene {
        scene_of(&self.source)
    }
}

fn importing(s: &mut EditorState) -> Option<&mut ImportModel> {
    match &mut s.dialog {
        Some(Dialog::ImportModel(i)) => Some(i),
        _ => None,
    }
}

/// Letters that a file of the game may have in its name.
pub fn plain(t: &str) -> String {
    let t: String = t.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    t.trim_matches('_').to_owned()
}

/// A free name for a new model: the mod's folder and the file's name, below `place`.
pub fn new_name(s: &EditorState, file: &Path, place: &str) -> String {
    let folder = Some(plain(&s.settings.mod_folder)).filter(|f| !f.is_empty()).unwrap_or("my_mod".into());
    let folder = format!("{place}{folder}");
    let stem = Some(plain(&file.file_stem().unwrap_or_default().to_string_lossy())).filter(|f| !f.is_empty()).unwrap_or("model".into());
    // another model keeps its name
    let free = |name: &String| s.vfs.get(&model_path(name)).is_none();
    let name = (1..100).map(|n| if n == 1 { format!("{folder}/{stem}") } else { format!("{folder}/{stem}_{n}") }).find(free);
    name.unwrap_or_else(|| format!("{folder}/{stem}"))
}

pub fn choose_model(s: &mut EditorState, tx: &mut Tx) {
    choose_file(s, tx, |s, file| s.look_at_model_file(file));
}

pub fn choose_file(s: &EditorState, tx: &mut Tx, then: impl FnOnce(&mut EditorState, PathBuf) + 'static) {
    let last = s.settings.models.first().and_then(|m| m.file.parent()).map(Path::to_path_buf).filter(|f| f.is_dir());
    let kinds = ["fbx", "obj", "glb", "gltf"].map(str::to_owned).to_vec();
    let options = FileDialogOptions { title: "Choose a model".into(), directory: last, filters: vec![("Models (FBX, OBJ, glTF)".into(), kinds)], ..Default::default() };
    tx.open_file(options, move |s: &mut EditorState, answer, _| match answer {
        Ok(Some(file)) => then(s, file),
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "The file window did not open", e.to_string()),
    });
}

/// Takes files that are dropped onto the window.
pub fn dropped(s: &mut EditorState, files: &[PathBuf]) {
    match files.iter().find(|f| is_source(f)) {
        Some(_) if s.vfs.is_empty() || s.busy.is_some() => {}
        Some(file) => s.look_at_model_file(file.clone()),
        None if s.vfs.is_empty() || s.busy.is_some() => {}
        None if files.iter().any(|f| crate::voice_doc::is_recording(f)) => {
            let place = s.line_to_speak();
            match (place, files.iter().find(|f| crate::voice_doc::is_recording(f))) {
                (Some((place, words)), Some(file)) => s.bring_voice(place, file.clone(), Some(words)),
                _ => s.tell(Tone::Info, "Whose voice is this?", "Choose a line of a character in a conversation, then drop the recording again."),
            }
        }
        None => match crate::picture_dialog::first_picture(files) {
            Some(picture) => crate::picture_dialog::dropped(s, picture.clone()),
            None => s.tell(Tone::Info, "This file cannot be brought in", "Models can (FBX, OBJ, glTF), pictures (PNG, JPG, TGA, BMP), and recordings while a line of a conversation is chosen."),
        },
    }
}

impl EditorState {
    /// Reads a model's file and opens the window for it.
    pub fn look_at_model_file(&mut self, file: PathBuf) {
        self.dialog = None;
        self.commit_property();
        self.read_model("Reading the model", file, |s, file, source| {
            let recipe = s.settings.models.iter().find(|m| m.file == file && m.look.is_none() && m.body.is_none()).cloned().unwrap_or_else(|| {
                let name = new_name(s, &file, "");
                Recipe::new(file, name)
            });
            let (lo, hi) = source.bounds();
            let percent = (recipe.scale * 100.0 * 1000.0).round() / 1000.0;
            s.dialog = Some(Dialog::ImportModel(Box::new(ImportModel {
                source: Arc::new(source),
                size: hi - lo,
                name: TextEdit::new(recipe.name.clone()),
                percent: TextEdit::new(percent.to_string()),
                place: s.map().is_some() && s.vfs.get(&model_path(&recipe.name)).is_none(),
                recipe,
            })));
        });
    }

    fn import_from_dialog(&mut self) {
        let folder = self.settings.mod_folder.trim().to_owned();
        let Some(i) = importing(self).filter(|_| !folder.is_empty()) else { return };
        let name = i.name.text.trim().to_owned();
        let Some(scale) = i.scale().filter(|_| name_problem(&name).is_none()) else { return };
        let recipe = Recipe { name, scale, ..i.recipe.clone() };
        let (source, place) = (i.source.clone(), i.place);
        self.dialog = None;
        self.make_model(recipe, source, if place { After::Place } else { After::Show });
    }

    /// Makes the last model once more, after it was changed in the other program.
    pub fn import_again(&mut self) {
        let Some(recipe) = self.settings.models.first().cloned() else { return };
        self.commit_property();
        self.import_with(recipe, None);
    }

    /// Brings in a file that another program has written again.
    pub fn import_changed(&mut self, recipe: Recipe) {
        self.import_with(recipe, Some(After::Again));
    }

    fn import_with(&mut self, recipe: Recipe, after: Option<After>) {
        self.read_model("Reading the model", recipe.file.clone(), move |s, _, source| match &recipe.look {
            None if recipe.body.is_some() => match s.body_of(&recipe.body.as_ref().map(|b| b.from.clone()).unwrap_or_default()) {
                Ok(body) => match s.for_body(source, body) {
                    Ok((source, body)) => s.make_body(recipe, Arc::new(source), Arc::new(body), after.unwrap_or(After::Character(None))),
                    Err(e) => s.tell(Tone::Bad, "The hands were not made", e),
                },
                Err(e) => s.tell(Tone::Bad, "The character was not made", e),
            },
            Some(look) => match Weapon::read(&s.vfs, &look.from) {
                Ok(weapon) => s.make_look(recipe, Arc::new(source), Arc::new(weapon), after),
                Err(e) => s.tell(Tone::Bad, "The model was not made", e),
            },
            None => s.make_model(recipe, Arc::new(source), after.unwrap_or(After::Show)),
        });
    }

    pub fn no_compiler(&mut self) {
        let why = "The game's model compiler is missing: SDKBinaries\\studiomdl.exe. It comes with the Unofficial Patch, if its SDK is chosen in the installer.";
        self.tell(Tone::Bad, "The model cannot be made", why);
    }

    pub fn make_model(&mut self, recipe: Recipe, source: Arc<Source>, after: After) {
        let Some(compiler) = self.settings.game.as_deref().and_then(find_compiler) else { return self.no_compiler() };
        let (vfs, folder, options) = (self.vfs.clone(), self.settings.mod_folder.clone(), recipe.options());
        self.keep_watch(&recipe, &source);
        self.settings.imported(recipe);
        self.make_in_background("Making the model", after, move || import(&vfs, &compiler, &source, &options, &folder));
    }

    /// A model is made: the game's files are read again, then it is shown.
    pub fn model_made(&mut self, made: Result<Made, String>, after: After) {
        match made {
            Ok(made) => {
                let notes = made.report.notes.join("\n");
                let title = made.path.rsplit('/').next().unwrap_or(&made.path).to_owned();
                let (tone, words, notes) = match (&after, notes.is_empty()) {
                    (After::Again, true) => (Tone::Good, format!("{title} is as your file is now"), String::new()),
                    (After::Again, false) => (Tone::Info, format!("{title} is as your file is now"), notes),
                    // made from the game's own files, or by an assistant
                    (After::Nothing, true) => (Tone::Good, format!("{title} is in your mod"), notes),
                    (_, true) if self.watched.iter().any(|w| w.makes(&made.path)) => (Tone::Good, format!("{title} is in your mod"), "Change your file and save it again: it comes in by itself.".into()),
                    (_, none) => (if none { Tone::Good } else { Tone::Info }, format!("{title} is in your mod"), notes),
                };
                self.tell(tone, words, notes);
                if let After::Item(item) = &after {
                    self.wear_look(item, &made.models, made.picture.as_deref());
                }
                if let After::Outfit(outfit) = &after {
                    self.wear_outfit(outfit, &made.path);
                }
                self.then_model = Some((made.path, after));
                self.remount();
            }
            Err(e) => self.tell(Tone::Bad, "The model was not made", e),
        }
    }

    /// Shows a model that has just come in: in the map, or alone.
    pub fn show_new_model(&mut self, path: &str, after: After) {
        self.map_scene_mut().assets.forget_model(path);
        self.scene.assets.forget_model(path);
        self.shapes_changed();
        if matches!(after, After::Nothing | After::Again | After::Item(_) | After::Outfit(_)) {
            return;
        }
        if let After::Character(who) = after {
            if let Some(who) = who {
                self.wear_body(who, path);
            }
            let worn = self.map().is_some() && self.map_scene().active_entities().any(|(_, e)| e.get("model").is_some_and(|m| m.replace('\\', "/").eq_ignore_ascii_case(path)));
            if !worn {
                self.show_model(path);
            }
            return;
        }
        if after == After::Show || self.map().is_none() {
            let in_map = self.map().is_some() && self.map_scene().active_entities().any(|(_, e)| e.get("model").is_some_and(|m| m.eq_ignore_ascii_case(path)));
            if !in_map {
                self.show_model(path);
            }
            return;
        }
        self.place_model(path);
    }
}

// --------------------------------------------------------------------------------- the view

pub fn labeled(k: &Kit, label: &str, help: &str, input: El) -> El {
    let label = muted(k, label);
    col().w_full().gap(4.0).child(if help.is_empty() { label } else { label.help(help.to_owned()) }).child(input)
}

pub fn view(s: &EditorState, k: &'static Kit, i: &ImportModel, layer: &mut Vec<El>) {
    let problem = name_problem(&i.name.text);
    let no_mod = s.settings.mod_folder.trim().is_empty();
    let name = TextInput::new(&i.name)
        .label("Name")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| importing(s).map(|i| &mut i.name))
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.import_from_dialog())
        .build(k)
        .key("import-name");
    let there = s.vfs.get(&model_path(&i.name.text)).is_some();
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None if there => hint(k, "There is one with this name: it is replaced in your mod.").color(k.c.warning.fg),
        None => hint(k, format!("The game finds it as {}", model_path(&i.name.text))),
    };

    let percent = TextInput::new(&i.percent)
        .label("Size in percent")
        .width(Some(76.0))
        .invalid(i.scale().is_none())
        .on_edit_opt(|s: &mut EditorState| importing(s).map(|i| &mut i.percent))
        .build(k)
        .key("import-size");
    let metres = i.size * i.scale().unwrap_or(1.0) / UNITS_PER_METRE;
    let person = metres.z / 1.83;
    let next_to = match person {
        p if p > 1.6 => format!("{p:.1} times as high as a person"),
        p if p > 0.8 => "about as high as a person".to_owned(),
        p if p > 0.1 => format!("{:.0}% of a person's height", p * 100.0),
        _ => "small beside a person".to_owned(),
    };
    let size = format!("{} wide, {} deep, {} high: {next_to}", length(metres.y), length(metres.x), length(metres.z));
    let size_row = row().w_full().gap(8.0).center_y().child(percent).child(muted(k, "%")).child(hint(k, size).grow(1.0).min_w(0.0));

    let at = SOLIDS.iter().position(|s| s.0 == i.recipe.solid);
    let solid = SegmentedControl::new(&SOLIDS.map(|s| s.1), at)
        .label("What people bump into")
        .width(None)
        .on_pick(|s: &mut EditorState, n, _| {
            if let Some(i) = importing(s) {
                i.recipe.solid = SOLIDS[n].0;
            }
        })
        .build(crate::theme::switch_kit())
        .key("import-solid");
    let known = MADE_OF.iter().find(|m| m.0 == i.recipe.surface).map_or(i.recipe.surface.as_str(), |m| m.1);
    let made_of = dropdown(
        s,
        k,
        "import-surface".into(),
        "Made of",
        known.to_owned(),
        Some(&i.recipe.surface),
        || MADE_OF.map(|(v, l)| (v.to_owned(), l.to_owned(), String::new())).to_vec(),
        |s, v| {
            if let Some(i) = importing(s) {
                v.clone_into(&mut i.recipe.surface);
            }
        },
        layer,
    );

    let mut about = about(k, &i.source);
    if !i.source.bones.is_empty() {
        about = about.child(hint(k, "It has a skeleton, which a thing does not need. For a character: select one in the map and choose Own model."));
    }

    let mut left = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .gap(12.0)
        .child(labeled(k, "Name", "", name).child(note))
        .child(labeled(k, "Size", "100% is as large as in the program it comes from", size_row))
        .child(labeled(k, "Solid", "What people and things bump into: one shape around everything, one around each separate piece, or nothing", solid))
        .child(labeled(k, "Made of", "How it sounds, and what bullets leave on it", row().w_full().child(made_of)));
    if s.map().is_some() {
        let place = i.place;
        let toggle = Checkbox::new(place).label("Put it into the map").on_toggle(move |s: &mut EditorState| {
            if let Some(i) = importing(s) {
                i.place = !place;
            }
        });
        left = left.child(toggle.build(k).key("import-place"));
    }
    if no_mod {
        left = left.child(hint(k, "Choose a mod first (File > Choose mod).").color(k.c.warning.fg));
    }
    let right = col().w(330.0).gap(8.0).child(crate::preview::view(s, k)).child(about);
    let bad = problem.is_some() || i.scale().is_none() || no_mod;
    rune_kit::Dialog::new("import-model", format!("Import {}", i.recipe.file.file_name().unwrap_or_default().to_string_lossy()))
        .open(true)
        .on_close(close)
        .width(820.0)
        .fit()
        .body_scrollable(true)
        .body_padded(true)
        .child(row().w_full().gap(20.0).child(left).child(right))
        .footer(footer([
            el().grow(1.0),
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Import", ButtonVariant::Contrast, bad, |s, _| s.import_from_dialog()),
        ]))
        .build(k, layer);
}

/// What is in a source: how much, and which materials with which textures.
pub fn about(k: &Kit, source: &Source) -> El {
    let n = source.triangles();
    let mut about = col().w_full().gap(2.0).child(muted(k, format!("{}, {}", plural(n, "triangle"), plural(source.parts.len(), "material"))));
    if n > MANY {
        about = about.child(hint(k, "That is a lot for this game: its own characters have about 4000. The compiler may refuse it.").color(k.c.warning.fg));
    }
    for m in source.materials.iter().enumerate().filter(|(n, _)| source.parts.iter().any(|p| p.0 == *n)).map(|m| m.1).take(8) {
        let (words, color) = match (&m.missing, &m.picture) {
            (Some(missing), _) => (format!("{}: {missing} is not there. Put it beside the model's file.", m.name), k.c.warning.fg),
            (_, Some(_)) => (format!("{}: with its texture", m.name), k.c.text_muted),
            _ => (format!("{}: one color", m.name), k.c.text_muted),
        };
        about = about.child(text(words).font(k.ty.small).color(color).wrap_anywhere());
    }
    about
}

/// A length as people say it.
pub fn length(metres: f32) -> String {
    if metres < 1.0 { format!("{:.0} cm", (metres * 100.0).max(0.1).ceil()) } else { format!("{metres:.2} m") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_are_kept() {
        let r = Recipe { scale: 0.5, solid: Solid::Pieces, ..Recipe::new("C:/a b/x|1.fbx".into(), "m/x".into()) };
        assert_eq!(Recipe::read(&r.write()), Some(r.clone()));
        assert_eq!(Recipe::read("m/x|0|wood|simple|a"), None);
        let hold = bck_import::Hold { scale: 0.5, ..Default::default() }.turned(Vec3::Z, Vec3::new(1.0, 2.0, 3.0));
        let look = ItemLook { item: "vdata/items/item_w_x.txt".into(), hold, from: vec![(bck_import::Role::Man, "models/a b.mdl".into())] };
        let r = Recipe { solid: Solid::Simple, look: Some(look), ..r };
        assert_eq!(Recipe::read(&r.write()), Some(r.clone()));
        let body = BodyLook { from: "models/character/npc/a.mdl".into(), hold, everywhere: true };
        let r = Recipe { look: None, body: Some(body), ..r };
        assert_eq!(Recipe::read(&r.write()), Some(r));
        assert_eq!((plain("My Lamp (2)"), length(0.254), length(1.5)), ("my_lamp__2".into(), "26 cm".into(), "1.50 m".into()));
    }
}
