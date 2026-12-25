//! A new look for an item: one model from Blender takes the place of all the models it has, in the
//! hand, on the ground and in the inventory. And the way back: models of the game for Blender.

use std::path::PathBuf;
use std::sync::Arc;

use bck_import::{Hold, Role, Source, UNITS_PER_METRE, Weapon, find_compiler, import_weapon, look_scene, model_parcel, model_path, name_problem, write_glb};
use bck_project::ProjectScene;
use glam::Vec3;
use rune::{El, FileDialogOptions, TextEdit, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, TextInput};

use crate::EditorState;
use crate::dialogs::{Dialog, button, close, footer};
use crate::docs::Doc;
use crate::import_dialog::{After, MADE_OF, Recipe, about, choose_file, labeled, length, new_name};
use crate::state::Tone;
use crate::steps::dropdown;
use crate::theme::{hint, muted};

/// What a recipe knows about the item it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemLook {
    /// The item's file.
    pub item: String,
    pub hold: Hold,
    /// The game's models that it takes the place of.
    pub from: Vec<(Role, String)>,
}

impl ItemLook {
    pub fn write(&self) -> String {
        let numbers = |all: &[f32]| all.iter().map(f32::to_string).collect::<Vec<_>>().join(",");
        let from: Vec<String> = self.from.iter().map(|(r, p)| format!("{}={p}", r.key())).collect();
        format!("held>{}>{}>{}>{}", self.item, numbers(&self.hold.turn.to_cols_array()), numbers(&self.hold.shift.to_array()), from.join(">"))
    }

    pub fn read(words: &str, scale: f32) -> Option<Self> {
        let mut parts = words.strip_prefix("held>")?.split('>');
        let item = parts.next()?.to_owned();
        let mut numbers = || parts.next().map(|p| p.split(',').filter_map(|n| n.parse::<f32>().ok()).collect::<Vec<_>>());
        let turn = <[f32; 9]>::try_from(numbers()?).ok()?;
        let shift = <[f32; 3]>::try_from(numbers()?).ok()?;
        let from = parts.filter_map(|p| p.split_once('=').and_then(|(k, v)| Some((Role::of(k)?, v.to_owned())))).collect();
        Some(Self { item, hold: Hold { scale, turn: glam::Mat3::from_cols_array(&turn), shift: shift.into() }, from })
    }
}

pub struct NewLook {
    pub source: Arc<Source>,
    weapon: Arc<Weapon>,
    title: String,
    recipe: Recipe,
    look: ItemLook,
    name: TextEdit,
    percent: TextEdit,
    /// Moved by hand, in centimetres: along the weapon, sideways, through it.
    moved: [TextEdit; 3],
    /// Where it was before it was moved by hand.
    base: Vec3,
    show_old: bool,
}

/// What can be saved for Blender.
#[derive(Debug, Clone)]
pub enum Export {
    Model(String),
    /// An item's file: the shape that is in the hand.
    Item(String),
}

fn front(s: &mut EditorState) -> Option<&mut NewLook> {
    match &mut s.dialog {
        Some(Dialog::NewLook(l)) => Some(l),
        _ => None,
    }
}

fn percent_of(scale: f32) -> TextEdit {
    TextEdit::new(((scale * 1000.0).round() / 10.0).to_string())
}

fn number(edit: &TextEdit) -> Option<f32> {
    let t = edit.text.trim().trim_end_matches('%').trim().replace(',', ".");
    if t.is_empty() { Some(0.0) } else { t.parse().ok().filter(|n: &f32| n.is_finite()) }
}

impl NewLook {
    pub fn scene(&self) -> ProjectScene {
        look_scene(&self.source, &self.weapon, &self.look.hold, self.show_old)
    }

    pub fn gun(&self) -> bool {
        self.weapon.gun
    }

    /// Changes with everything the picture shows.
    pub fn sign(&self) -> String {
        format!("{:p}|{:?}{}", Arc::as_ptr(&self.source), self.look.hold, self.show_old)
    }

    /// The directions of the three shifts.
    fn ways(&self) -> [Vec3; 3] {
        let (along, through) = self.weapon.axes();
        if self.weapon.gun { [along, Vec3::Z, through] } else { [along, Vec3::Y, through] }
    }

    fn hold(&mut self, hold: Hold) {
        self.look.hold = hold;
        self.base = hold.shift;
        self.moved.iter_mut().for_each(|m| *m = TextEdit::new("0"));
        self.percent = percent_of(hold.scale);
    }

    fn sized(&mut self) {
        let Some(scale) = number(&self.percent).map(|p| p / 100.0).filter(|s| *s > 0.0) else { return };
        let text = self.percent.clone();
        let hold = self.look.hold.sized(scale);
        self.hold(hold);
        self.percent = text;
    }

    fn moved(&mut self) {
        let ways = self.ways();
        let by = ways.iter().zip(&self.moved).map(|(way, edit)| *way * number(edit).unwrap_or(0.0) * UNITS_PER_METRE / 100.0);
        self.look.hold.shift = self.base + by.sum::<Vec3>();
    }

    fn turn(&mut self, axis: Vec3) {
        let (lo, hi) = self.source.bounds();
        let hold = self.look.hold.turned(axis, (lo + hi) * 0.5);
        self.hold(hold);
    }
}

pub fn choose_look(s: &mut EditorState, tx: &mut Tx, item: String) {
    choose_file(s, tx, move |s, file| s.look_for_item(file, &item));
}

pub fn choose_place(s: &mut EditorState, tx: &mut Tx, what: Export) {
    let (Export::Model(path) | Export::Item(path)) = &what;
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".mdl").trim_end_matches(".txt").to_owned();
    let folder = s.settings.models.first().and_then(|m| m.file.parent()).map(PathBuf::from).filter(|f| f.is_dir());
    let options = FileDialogOptions {
        title: "Export for Blender".into(),
        directory: folder,
        file_name: Some(format!("{stem}.glb")),
        filters: vec![("glTF".into(), vec!["glb".into()])],
        ..Default::default()
    };
    tx.save_file(options, move |s: &mut EditorState, answer, _| match answer {
        Ok(Some(file)) => {
            let file = file.with_extension("glb");
            match s.save_for_blender(&what, &file) {
                Ok(note) => s.tell(Tone::Good, format!("Exported {}", file.file_name().unwrap_or_default().to_string_lossy()), note),
                Err(e) => s.tell(Tone::Bad, "Export failed", e),
            }
        }
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "Could not open save dialog", e.to_string()),
    });
}

impl EditorState {
    /// The models an item has now, as its open tab or its file says.
    pub fn item_models(&self, item: &str) -> Vec<(Role, String)> {
        let open = self.docs.iter().find_map(|d| match d {
            Doc::Data(d) if d.path.eq_ignore_ascii_case(item) => Some(d.file().nodes().to_vec()),
            _ => None,
        });
        let nodes = open.or_else(|| bck_project::load_data(&self.vfs, item).ok().map(|f| f.nodes().to_vec())).unwrap_or_default();
        let Some(block) = nodes.iter().find(|n| n.is_block()) else { return Vec::new() };
        let of = |r: Role| Some((r, block.get(r.key())?.trim().replace('\\', "/"))).filter(|m| !m.1.is_empty());
        Role::ALL.into_iter().filter_map(of).collect()
    }

    /// The game's own models of an item, also after it got a new look.
    fn old_models(&self, item: &str) -> Vec<(Role, String)> {
        let now = self.item_models(item);
        let before = self.settings.models.iter().find(|r| {
            let made = format!("models/{}", r.name);
            r.look.as_ref().is_some_and(|l| l.item.eq_ignore_ascii_case(item)) && now.iter().any(|m| m.1.starts_with(&made))
        });
        before.and_then(|r| r.look.as_ref()).map_or(now, |l| l.from.clone())
    }

    pub fn weapon_of(&self, item: &str) -> Result<(Weapon, Vec<(Role, String)>), String> {
        let from = self.old_models(item);
        Ok((Weapon::read(&self.vfs, &from)?, from))
    }

    pub fn save_for_blender(&self, what: &Export, file: &std::path::Path) -> Result<String, String> {
        let (parcel, note) = match what {
            Export::Model(path) => {
                let parcel = model_parcel(&self.vfs, path)?;
                let mut note = "Import in Blender via File > Import > glTF 2.0.".to_owned();
                if bck_import::Body::is_one(path) {
                    note.push_str(" Keep the armature intact, edit or replace the meshes, and export the full scene with skeleton.");
                }
                (parcel, note)
            },
            Export::Item(path) => {
                let weapon = self.weapon_of(path)?.0;
                let mut note = "Import in Blender via File > Import > glTF 2.0. Align your mesh to the reference so the grip matches.".to_owned();
                if weapon.parts.len() > 1 {
                    note.push_str(" Keep the original object names for animated parts.");
                }
                (weapon.parcel(&self.vfs), note)
            }
        };
        std::fs::write(file, write_glb(&parcel)).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(note)
    }

    /// Reads a model's file and opens the window that lays it into the hand.
    pub fn look_for_item(&mut self, file: PathBuf, item: &str) {
        self.dialog = None;
        self.commit_property();
        let item = item.to_owned();
        self.read_model("Loading model", file, move |s, file, source| {
            let (weapon, from) = match s.weapon_of(&item) {
                Ok(w) => w,
                Err(e) => return s.tell(Tone::Bad, "Cannot replace this item's model", e),
            };
            let title = s.docs.iter().find_map(|d| match d {
                Doc::Data(d) if d.path.eq_ignore_ascii_case(&item) => d.title().map(str::to_owned),
                _ => None,
            });
            let title = title.unwrap_or_else(|| "the item".to_owned());
            let known = s.settings.models.iter().find(|m| m.file == file && m.look.as_ref().is_some_and(|l| l.item.eq_ignore_ascii_case(&item))).cloned();
            let hold = known.as_ref().and_then(|r| r.look.as_ref()).map_or_else(|| weapon.best_hold(&source), |l| l.hold);
            let recipe = known.unwrap_or_else(|| {
                let name = new_name(s, &file, "");
                Recipe { surface: "metal".into(), ..Recipe::new(file, name) }
            });
            let mut new = NewLook {
                source: Arc::new(source),
                weapon: Arc::new(weapon),
                title,
                name: TextEdit::new(recipe.name.clone()),
                recipe,
                look: ItemLook { item, hold, from },
                percent: TextEdit::default(),
                moved: std::array::from_fn(|_| TextEdit::default()),
                base: Vec3::ZERO,
                show_old: true,
            };
            new.hold(hold);
            s.dialog = Some(Dialog::NewLook(Box::new(new)));
        });
    }

    fn look_from_dialog(&mut self) {
        if self.settings.mod_folder.trim().is_empty() {
            return;
        }
        let Some(l) = front(self) else { return };
        let name = l.name.text.trim().to_owned();
        if name_problem(&name).is_some() || number(&l.percent).is_none_or(|p| p <= 0.0) {
            return;
        }
        let recipe = Recipe { name, scale: l.look.hold.scale, look: Some(l.look.clone()), ..l.recipe.clone() };
        let (source, weapon) = (l.source.clone(), l.weapon.clone());
        self.dialog = None;
        self.make_look(recipe, source, weapon, None);
    }

    pub fn make_look(&mut self, recipe: Recipe, source: Arc<Source>, weapon: Arc<Weapon>, after: Option<After>) {
        let Some(look) = recipe.look.clone() else { return };
        let Some(compiler) = self.settings.game.as_deref().and_then(find_compiler) else { return self.no_compiler() };
        let (vfs, folder, name, surface) = (self.vfs.clone(), self.settings.mod_folder.clone(), recipe.name.clone(), recipe.surface.clone());
        self.keep_watch(&recipe, &source);
        self.settings.imported(recipe);
        let after = after.unwrap_or_else(|| After::Item(look.item.clone()));
        self.make_in_background("Compiling item models", after, move || import_weapon(&vfs, &compiler, &source, &weapon, &look.hold, &name, &surface, &folder));
    }

    /// Writes new models into an item's file.
    pub fn wear_look(&mut self, item: &str, models: &[(Role, String)], picture: Option<&str>) {
        self.open_doc(item);
        let doc = self.docs.iter_mut().find_map(|d| match d {
            Doc::Data(d) if d.path.eq_ignore_ascii_case(item) => Some(d),
            _ => None,
        });
        if let Some(d) = doc {
            d.new_look(models, picture);
        }
    }
}

// --------------------------------------------------------------------------------- the view

pub fn view(s: &EditorState, k: &'static Kit, l: &NewLook, layer: &mut Vec<El>) {
    let problem = name_problem(&l.name.text);
    let no_mod = s.settings.mod_folder.trim().is_empty();
    let name = TextInput::new(&l.name)
        .label("Name")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| front(s).map(|l| &mut l.name))
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.look_from_dialog())
        .build(k)
        .key("look-name");
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None if s.vfs.get(&model_path(&l.name.text)).is_some() => hint(k, "A model with this name already exists and will be overwritten in your mod.").color(k.c.warning.fg),
        None => hint(k, format!("Output path: {}", model_path(&l.name.text))),
    };

    let bad_size = number(&l.percent).is_none_or(|p| p <= 0.0);
    let percent = TextInput::new(&l.percent)
        .label("Scale (%)")
        .width(Some(76.0))
        .invalid(bad_size)
        .on_edit_opt(|s: &mut EditorState| front(s).map(|l| &mut l.percent))
        .on_change(|s: &mut EditorState, _: &mut Tx| {
            if let Some(l) = front(s) {
                l.sized();
            }
        })
        .build(k)
        .key("look-size");
    let long = |(lo, hi): (Vec3, Vec3)| (hi - lo).max_element() / UNITS_PER_METRE;
    let old = l.weapon.shape.iter().flat_map(|p| p.2.iter().flatten()).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), v| (lo.min(v.at), hi.max(v.at)));
    let words = format!("Length: {} (original: {})", length(long(l.source.bounds()) * l.look.hold.scale), length(long(old)));
    let size = row().w_full().gap(8.0).center_y().child(percent).child(muted(k, "%")).child(hint(k, words).grow(1.0).min_w(0.0));

    let press = |label: &str, help: &str, act: fn(&mut NewLook)| {
        Button::new(label)
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .help(help)
            .on_press(move |s: &mut EditorState, _: &mut Tx| {
                if let Some(l) = front(s) {
                    act(l);
                }
            })
            .build(k)
            .key(format!("look-{label}"))
    };
    let turns = row()
        .w_full()
        .gap(6.0)
        .child(press("Flip 90°", "Rotate 90 degrees end-over-end", |l| l.turn(l.weapon.axes().1)))
        .child(press("Roll 90°", "Rotate 90 degrees around the length axis", |l| l.turn(l.weapon.axes().0)))
        .child(press("Auto-fit", "Reset alignment to match the original model", |l| {
            let hold = l.weapon.best_hold(&l.source);
            l.hold(hold);
        }));
    let names = [("Length", "Offset along barrel/blade"), ("Side", "Offset sideways"), ("Depth", "Offset perpendicular to flat side")];
    let mut shifts = row().w_full().gap(12.0);
    for (i, (label, help)) in names.into_iter().enumerate() {
        let input = TextInput::new(&l.moved[i])
            .label(label)
            .width(None)
            .invalid(number(&l.moved[i]).is_none())
            .on_edit_opt(move |s: &mut EditorState| front(s).map(|l| &mut l.moved[i]))
            .on_change(|s: &mut EditorState, _: &mut Tx| {
                if let Some(l) = front(s) {
                    l.moved();
                }
            })
            .build(k)
            .key(format!("look-move-{i}"));
        shifts = shifts.child(crate::items::half(labeled(k, &format!("{label} (cm)"), help, input)));
    }
    let known = MADE_OF.iter().find(|m| m.0 == l.recipe.surface).map_or(l.recipe.surface.as_str(), |m| m.1);
    let made_of = dropdown(
        s,
        k,
        "look-surface".into(),
        "Surface material",
        known.to_owned(),
        Some(&l.recipe.surface),
        || MADE_OF.map(|(v, l)| (v.to_owned(), l.to_owned(), String::new())).to_vec(),
        |s, v| {
            if let Some(l) = front(s) {
                v.clone_into(&mut l.recipe.surface);
            }
        },
        layer,
    );
    let mut left = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .gap(12.0)
        .child(labeled(k, "Name", "", name).child(note))
        .child(labeled(k, "Scale", "100% keeps the original scale from your 3D software", size))
        .child(labeled(k, "Orientation", "", turns))
        .child(shifts)
        .child(labeled(k, "Surface material", "Controls impact sound when dropped", row().w_full().child(made_of)));
    if no_mod {
        left = left.child(hint(k, "Select a mod first (File > Select mod).").color(k.c.warning.fg));
    }

    let show = l.show_old;
    let ghost = Checkbox::new(show)
        .label("Show reference model")
        .on_toggle(move |s: &mut EditorState| {
            if let Some(l) = front(s) {
                l.show_old = !show;
            }
        })
        .build(k)
        .key("look-old");
    let places: Vec<&str> = l.weapon.roles().map(Role::words).collect();
    let mut right = col().w(330.0).gap(8.0).child(crate::preview::view(s, k)).child(ghost).child(about(k, &l.source));
    right = right.child(hint(k, format!("Generates models for: {}.", places.join(", "))));
    if l.weapon.parts.len() > 1 {
        let parts = l.weapon.parts[1..].join(", ");
        right = right.child(hint(k, format!("Animated sub-parts preserved if named: {parts}.")));
    }
    rune_kit::Dialog::new("new-look", format!("Import item model: {}", l.title))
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
            button(k, "Import", ButtonVariant::Contrast, problem.is_some() || bad_size || no_mod, |s, _| s.look_from_dialog()),
        ]))
        .build(k, layer);
}
