//! A new body for a character: a model from Blender takes over the bones of one of the game, so it
//! walks, fights and talks like them.

use std::path::PathBuf;
use std::sync::Arc;

use bck_import::{Body, Face, Fitted, Hold, Hung, Source, UNITS_PER_METRE, body_scene, find_compiler, import_body, model_path, name_problem};
use bck_project::outfits::plain_hands;
use bck_project::{ProjectScene, SceneEntityId};
use glam::Vec3;
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl, TextInput};

use crate::EditorState;
use crate::dialogs::{Dialog, button, close, footer};
use crate::import_dialog::{After, Recipe, about, choose_file, labeled, length, new_name};
use crate::state::Tone;
use crate::theme::{hint, muted, plural};

/// What a recipe knows about the character it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyLook {
    /// The model whose bones it has.
    pub from: String,
    pub hold: Hold,
    /// It takes the place of that model in the whole game.
    pub everywhere: bool,
}

impl BodyLook {
    pub fn write(&self) -> String {
        let numbers = |all: &[f32]| all.iter().map(f32::to_string).collect::<Vec<_>>().join(",");
        format!("body>{}>{}>{}>{}", self.from, u8::from(self.everywhere), numbers(&self.hold.turn.to_cols_array()), numbers(&self.hold.shift.to_array()))
    }

    pub fn read(words: &str, scale: f32) -> Option<Self> {
        let mut parts = words.strip_prefix("body>")?.split('>');
        let from = parts.next()?.to_owned();
        let everywhere = parts.next()? == "1";
        let mut numbers = || parts.next().map(|p| p.split(',').filter_map(|n| n.parse::<f32>().ok()).collect::<Vec<_>>());
        let turn = <[f32; 9]>::try_from(numbers()?).ok()?;
        let shift = <[f32; 3]>::try_from(numbers()?).ok()?;
        Some(Self { from, everywhere, hold: Hold { scale, turn: glam::Mat3::from_cols_array(&turn), shift: shift.into() } })
    }
}

pub struct NewBody {
    source: Arc<Source>,
    body: Arc<Body>,
    fitted: Fitted,
    recipe: Recipe,
    look: BodyLook,
    /// Who gets it: a character in the map or the player.
    who: After,
    name: TextEdit,
    percent: TextEdit,
    show_old: bool,
    /// Counts what changed the picture.
    changes: u32,
}

fn front(s: &mut EditorState) -> Option<&mut NewBody> {
    match &mut s.dialog {
        Some(Dialog::NewBody(b)) => Some(b),
        _ => None,
    }
}

fn percent_of(scale: f32) -> TextEdit {
    TextEdit::new(((scale * 1000.0).round() / 10.0).to_string())
}

fn typed(edit: &TextEdit) -> Option<f32> {
    let t = edit.text.trim().trim_end_matches('%').trim().replace(',', ".");
    t.parse::<f32>().ok().map(|p| p / 100.0).filter(|s| s.is_finite() && *s > 0.0)
}

impl NewBody {
    /// Whether these are the hands the player sees before them.
    pub fn for_hands(&self) -> bool {
        Body::is_hands(&self.body.path)
    }

    pub fn scene(&self) -> ProjectScene {
        body_scene(&self.source, &self.body, &self.fitted, self.show_old)
    }

    /// Changes with everything the picture shows.
    pub fn sign(&self) -> String {
        format!("{:p}|{}{}", Arc::as_ptr(&self.source), self.changes, self.show_old)
    }

    fn hold(&mut self, vfs: &bck_vfs::VirtualFs, hold: Hold) {
        self.look.hold = hold;
        self.fitted = self.body.fit(vfs, &self.source, &hold);
        self.changes += 1;
    }
}

/// Chooses a file as the new body of a model, and who gets it.
pub fn choose_body(s: &mut EditorState, tx: &mut Tx, from: String, who: After) {
    choose_file(s, tx, move |s, file| s.look_for_body(file, &from, who));
}

impl EditorState {
    /// The character whose bones a new body gets: as it is without the mod that is worked on, which
    /// may have taken its place already.
    pub fn body_of(&self, from: &str) -> Result<Body, String> {
        let own = self.vfs.mounted_root.as_deref().map(|root| bck_vfs::mod_dir(root, &self.settings.mod_folder));
        let from = from.replace('\\', "/").to_ascii_lowercase();
        let made = Body::read(&self.vfs, &from, own.filter(|_| !self.settings.mod_folder.trim().is_empty()).as_deref());
        // hands made from an outfit have no file they came from, and all have the same bones
        made.or_else(|e| if Body::is_hands(&from) { Body::read(&self.vfs, plain_hands(from.contains("woman") || from.contains("fem")), None) } else { Err(e) })
    }

    pub fn look_for_body(&mut self, file: PathBuf, from: &str, who: After) {
        self.dialog = None;
        self.commit_property();
        let from = from.to_owned();
        self.read_model("Loading model", file, move |s, file, source| {
            let made = |r: &&Recipe| r.body.as_ref().is_some_and(|b| b.from.eq_ignore_ascii_case(&from) || model_path(&r.name).eq_ignore_ascii_case(&from));
            let known = s.settings.models.iter().filter(|m| m.file == file).find(made).cloned();
            // a character that wears it already gets it anew from the one it was made from
            let from = known.as_ref().and_then(|r| r.body.as_ref()).map_or(from.clone(), |b| b.from.clone());
            let body = match s.body_of(&from) {
                Ok(b) => b,
                Err(e) => return s.tell(Tone::Bad, "Cannot replace this character model", e),
            };
            let (source, body) = match s.for_body(source, body) {
                Ok(both) => both,
                Err(e) => return s.tell(Tone::Bad, "Could not build viewmodel hands", e),
            };
            let hold = known.as_ref().and_then(|r| r.body.as_ref()).map_or_else(|| body.best_hold(&source), |l| l.hold);
            let everywhere = known.as_ref().and_then(|r| r.body.as_ref()).is_some_and(|l| l.everywhere);
            let recipe = known.unwrap_or_else(|| {
                let name = new_name(s, &file, if Body::is_hands(&body.path) { "hands/" } else { "character/npc/" });
                Recipe { surface: "flesh".into(), ..Recipe::new(file, name) }
            });
            let fitted = body.fit(&s.vfs, &source, &hold);
            s.dialog = Some(Dialog::NewBody(Box::new(NewBody {
                source: Arc::new(source),
                fitted,
                look: BodyLook { from: body.path.clone(), hold, everywhere },
                body: Arc::new(body),
                who,
                name: TextEdit::new(recipe.name.clone()),
                percent: percent_of(hold.scale),
                recipe,
                show_old: false,
                changes: 0,
            })));
        });
    }

    fn body_from_dialog(&mut self) {
        if self.settings.mod_folder.trim().is_empty() {
            return;
        }
        let Some(b) = front(self) else { return };
        let name = b.name.text.trim().to_owned();
        if name_problem(&name).is_some() || typed(&b.percent).is_none() {
            return;
        }
        let recipe = Recipe { name, scale: b.look.hold.scale, body: Some(b.look.clone()), ..b.recipe.clone() };
        let (source, body, who) = (b.source.clone(), b.body.clone(), b.who.clone());
        self.dialog = None;
        self.make_body(recipe, source, body, who);
    }

    pub fn make_body(&mut self, recipe: Recipe, source: Arc<Source>, body: Arc<Body>, after: After) {
        let Some(look) = recipe.body.clone() else { return };
        let Some(compiler) = self.settings.game.as_deref().and_then(find_compiler) else { return self.no_compiler() };
        let (vfs, folder, name) = (self.vfs.clone(), self.settings.mod_folder.clone(), recipe.name.clone());
        self.keep_watch(&recipe, &source);
        self.settings.imported(recipe);
        self.make_in_background("Compiling character model", after, move || import_body(&vfs, &compiler, &source, &body, &look.hold, &name, look.everywhere, &folder));
    }

    /// Gives a model to a character of the map.
    pub fn wear_body(&mut self, who: SceneEntityId, path: &str) {
        self.commit_property();
        let vfs = self.vfs.clone();
        let scene = self.map_scene_mut();
        if scene.get(who).is_none_or(|e| e.get("model").is_some_and(|m| m.replace('\\', "/").eq_ignore_ascii_case(path))) {
            return;
        }
        scene.as_one("New look", |scene| {
            scene.set_property(&[who], "model", path, None);
            scene.refresh_shapes(Some(&vfs));
        });
        self.refresh();
    }
}

// --------------------------------------------------------------------------------- the view

/// What the file and the character have to do with each other, in plain words.
pub fn said(fitted: &Fitted) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    match fitted.face {
        Face::Stays => out.push(("Original head mesh preserved; facial animation and lip sync active.".to_owned(), false)),
        Face::Reshaped => out.push(("Reshaped head mesh detected; facial animation and lip sync preserved.".to_owned(), false)),
        Face::New => out.push(("Custom head mesh detected. Facial flexes will be transferred from the base head (align mouth and eyes closely for best results).".to_owned(), false)),
        Face::Gone => out.push(("Custom head differs too much from the base head; facial animation and lip sync will not work.".to_owned(), true)),
        Face::None => {}
    }
    if fitted.eyes == Some(false) {
        out.push(("Eye tracking disabled. Name eye meshes eyeball_l and eyeball_r to bind them to the game's eye rig.".to_owned(), true));
    }
    let new = plural(fitted.fresh, "new triangle");
    match fitted.hung {
        Hung::Nothing if fitted.reshaped.is_empty() => out.push(("No mesh changes detected compared to the base model.".to_owned(), false)),
        Hung::Nothing => {}
        Hung::File => out.push((format!("{new}, skinned using your file's bone weights."), false)),
        Hung::Moved => out.push((format!("{new}. Non-standard rig retargeted to the Bloodlines skeleton; inspect shoulders and hands carefully."), false)),
        Hung::Old => out.push((format!("{new} without skin weights; weights will be projected from the base body (keep the same pose)."), false)),
    }
    out
}

pub fn view(s: &EditorState, k: &'static Kit, b: &NewBody, layer: &mut Vec<El>) {
    let problem = name_problem(&b.name.text);
    let no_mod = s.settings.mod_folder.trim().is_empty();
    let name = TextInput::new(&b.name)
        .label("Name")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| front(s).map(|b| &mut b.name))
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.body_from_dialog())
        .build(k)
        .key("body-name");
    let everywhere = b.look.everywhere;
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None if everywhere => hint(k, "Textures save under this path; the model replaces the original path."),
        None if s.vfs.get(&model_path(&b.name.text)).is_some() => hint(k, "A model with this name already exists and will be overwritten in your mod.").color(k.c.warning.fg),
        None => hint(k, format!("Output path: {}", model_path(&b.name.text))),
    };

    let use_it = SegmentedControl::new(&["New model", "Replace globally"], Some(usize::from(everywhere)))
        .label("Target")
        .width(None)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(b) = front(s) {
                b.look.everywhere = i == 1;
            }
        })
        .build(crate::theme::switch_kit())
        .key("body-use");
    let who = match &b.who {
        _ if everywhere => "Replaces this model for every NPC in the game that uses it.".to_owned(),
        After::Character(Some(_)) => "Applies to the selected NPC (and can be assigned to others later).".to_owned(),
        After::Outfit(outfit) => format!("Assigns to player outfit: {}. Save afterward.", outfit.words()),
        _ => "Adds as a selectable character model in your mod.".to_owned(),
    };

    let bad_size = typed(&b.percent).is_none();
    let percent = TextInput::new(&b.percent)
        .label("Scale (%)")
        .width(Some(76.0))
        .invalid(bad_size)
        .on_edit_opt(|s: &mut EditorState| front(s).map(|b| &mut b.percent))
        .on_change(|s: &mut EditorState, _: &mut Tx| {
            let vfs = s.vfs.clone();
            if let Some(b) = front(s)
                && let Some(scale) = typed(&b.percent)
            {
                let hold = b.body.on_its_feet(&b.source, Hold { scale, ..b.look.hold });
                b.hold(&vfs, hold);
            }
        })
        .build(k)
        .key("body-size");
    let (lo, hi) = b.source.bounds();
    let high = (hi - lo).z * b.look.hold.scale / UNITS_PER_METRE;
    let words = if b.for_hands() { String::new() } else { format!("Height: {} (original: {})", length(high), length(b.body.height() / UNITS_PER_METRE)) };
    let turn = Button::new("Rotate 90°")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .help("Rotate 90 degrees (model should face the camera)")
        .on_press(|s: &mut EditorState, _: &mut Tx| {
            let vfs = s.vfs.clone();
            if let Some(b) = front(s) {
                let hold = b.body.on_its_feet(&b.source, b.look.hold.turned(Vec3::Z, Vec3::ZERO));
                b.hold(&vfs, hold);
            }
        })
        .build(k)
        .key("body-turn");
    let size = row().w_full().gap(8.0).center_y().child(percent).child(muted(k, "%")).child(hint(k, words).grow(1.0).min_w(0.0)).child(turn);

    let mut left = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .gap(12.0)
        .child(labeled(k, "Name", "", name).child(note))
        .child(labeled(k, "Scale", "100% keeps the original scale from your 3D software", size))
        .child(labeled(k, "Apply as", "", use_it).child(hint(k, who)));
    let mut facts = col().w_full().gap(6.0);
    for (words, warn) in said(&b.fitted) {
        facts = facts.child(text(words).font(k.ty.small).color(if warn { k.c.warning.fg } else { k.c.text_muted }).wrap_anywhere());
    }
    left = left.child(facts);
    if no_mod {
        left = left.child(hint(k, "Select a mod first (File > Select mod).").color(k.c.warning.fg));
    }

    let show = b.show_old;
    let ghost = Checkbox::new(show)
        .label("Show reference model")
        .on_toggle(move |s: &mut EditorState| {
            if let Some(b) = front(s) {
                b.show_old = !show;
            }
        })
        .build(k)
        .key("body-old");
    let right = col().w(330.0).gap(8.0).child(crate::preview::view(s, k)).child(ghost).child(about(k, &b.source));
    let old = b.look.from.rsplit('/').next().unwrap_or(&b.look.from).trim_end_matches(".mdl");
    rune_kit::Dialog::new("new-body", format!("Import character model (rig: {old})"))
        .open(true)
        .on_close(close)
        .width(820.0)
        .fit()
        .body_scrollable(true)
        .body_padded(true)
        .child(row().w_full().gap(20.0).child(left).child(right))
        .footer(footer([
            rune::el().grow(1.0),
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Import", ButtonVariant::Contrast, problem.is_some() || bad_size || no_mod, |s, _| s.body_from_dialog()),
        ]))
        .build(k, layer);
}
