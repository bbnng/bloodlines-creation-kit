//! Ordinary pictures in the game: in the place of a texture, as an item's small picture, or as a
//! poster on a wall.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bck_import::{PICTURE_ENDINGS, Poster, icon_files, is_picture, name_problem, open_picture, own_icon, png, poster_files, poster_width, replace_texture, restore_texture, texture_of, texture_picture};
use bck_project::{SceneEntityId, is_in_mod, remove_from_mod, write_into_mod};
use bck_vfs::mod_dir;
use image::RgbaImage;
use rune::{El, FileDialogOptions, Pixels, SurfaceFit, TextEdit, Tx, col, el, row};
use rune_kit::{ButtonVariant, Checkbox, Kit, TextInput};

use crate::EditorState;
use crate::dialogs::{Dialog, button, close, footer};
use crate::docs::Doc;
use crate::import_dialog::{labeled, length, plain};
use crate::inspector::PropTarget;
use crate::state::Tone;
use crate::theme::{hint, muted};

/// Units of the game in a centimetre.
const UNITS: f32 = bck_import::UNITS_PER_METRE / 100.0;

/// What a picture is for.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// In the place of this texture, below `materials/`.
    Texture(String),
    /// The small picture of the item with this file.
    Icon(String),
    /// On walls.
    Poster(Poster),
}

/// A picture is in the mod.
#[derive(Debug, Clone)]
pub struct MadePicture {
    /// The texture that is new, below `materials/`.
    pub texture: String,
    pub size: [u32; 2],
    pub notes: Vec<String>,
}

/// The window for a poster.
pub struct NewPoster {
    file: PathBuf,
    picture: Arc<RgbaImage>,
    shown: Pixels,
    name: TextEdit,
    /// In centimetres.
    width: TextEdit,
    /// Put it into the map afterwards.
    place: bool,
    /// Or give it to these.
    what_for: Option<(Vec<SceneEntityId>, PropTarget)>,
}

impl NewPoster {
    fn poster(&self) -> Option<Poster> {
        let width = self.width.text.trim().replace(',', ".").parse::<f32>().ok().filter(|w| (1.0..=2000.0).contains(w))? * UNITS;
        let name = self.name.text.trim();
        name_problem(name).is_none().then(|| Poster { name: format!("decals/{name}"), width })
    }
}

fn front(s: &mut EditorState) -> Option<&mut NewPoster> {
    match &mut s.dialog {
        Some(Dialog::NewPoster(p)) => Some(p),
        _ => None,
    }
}

pub fn choose_picture(tx: &mut Tx, then: impl FnOnce(&mut EditorState, PathBuf) + 'static) {
    let kinds = PICTURE_ENDINGS.map(str::to_owned).to_vec();
    let options = FileDialogOptions { title: "Choose a picture".into(), filters: vec![("Pictures (PNG, JPG, TGA, BMP)".into(), kinds)], ..Default::default() };
    tx.open_file(options, move |s: &mut EditorState, answer, _| match answer {
        Ok(Some(file)) => then(s, file),
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "The file window did not open", e.to_string()),
    });
}

/// Asks where a texture is to be saved as a PNG.
pub fn choose_place(tx: &mut Tx, texture: String) {
    let stem = texture.rsplit('/').next().unwrap_or(&texture).to_owned();
    let options = FileDialogOptions { title: "Save as a picture".into(), file_name: Some(format!("{stem}.png")), filters: vec![("PNG".into(), vec!["png".into()])], ..Default::default() };
    tx.save_file(options, move |s: &mut EditorState, answer, _| match answer {
        Ok(Some(file)) => {
            let file = file.with_extension("png");
            match s.save_picture(&texture, &file) {
                Ok(_) => s.tell(Tone::Good, format!("{} is saved", file.file_name().unwrap_or_default().to_string_lossy()), "Change it, then choose it with \u{201c}Own picture\u{201d}."),
                Err(e) => s.tell(Tone::Bad, "The picture was not saved", e),
            }
        }
        Ok(None) => {}
        Err(e) => s.tell(Tone::Bad, "The file window did not open", e.to_string()),
    });
}

/// Takes a picture that is dropped onto the window: for what is in front.
pub fn dropped(s: &mut EditorState, file: PathBuf) {
    if let Some(item) = s.item_with_picture() {
        return s.bring_picture(file, To::Icon(item));
    }
    let chosen = s.files.selected.as_ref().filter(|_| s.left_tab == crate::state::LeftTab::Files && !s.editing_map()).and_then(|f| texture_of(&s.vfs, &f.path));
    match chosen {
        Some(texture) => s.bring_picture(file, To::Texture(texture)),
        None => s.ask_poster(file, None),
    }
}

impl EditorState {
    /// Whether a mod is chosen that things can go into; says so if not.
    pub fn need_a_mod(&mut self) -> bool {
        let chosen = !self.settings.mod_folder.trim().is_empty();
        if !chosen {
            self.tell(Tone::Info, "Choose a mod first", "File > Choose mod: what you make goes into its folder.");
        }
        chosen
    }

    /// The file of the item in front, if it has a small picture.
    fn item_with_picture(&self) -> Option<String> {
        match self.front_doc()? {
            Doc::Data(d) if d.has_picture() => Some(d.path.clone()),
            _ => None,
        }
    }

    pub fn save_picture(&self, texture: &str, file: &Path) -> Result<[u32; 2], String> {
        let picture = texture_picture(&self.vfs, texture)?;
        std::fs::write(file, png(&picture)?).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok([picture.width(), picture.height()])
    }

    /// Reads a picture and opens the window for a poster.
    pub fn ask_poster(&mut self, file: PathBuf, what_for: Option<(Vec<SceneEntityId>, PropTarget)>) {
        self.commit_property();
        self.dialog = None;
        self.call_in_background("Reading the picture", move || {
            let read = open_picture(&file);
            Box::new(move |s: &mut Self| match read {
                Ok(picture) => s.show_poster(file, picture, what_for),
                Err(e) => s.tell(Tone::Bad, "This picture cannot be brought in", e),
            })
        });
    }

    fn show_poster(&mut self, file: PathBuf, picture: RgbaImage, what_for: Option<(Vec<SceneEntityId>, PropTarget)>) {
        let part = |t: &str, usual: &str| Some(plain(t)).filter(|t| !t.is_empty()).unwrap_or_else(|| usual.to_owned());
        let name = format!("{}/{}", part(&self.settings.mod_folder, "my_mod"), part(&file.file_stem().unwrap_or_default().to_string_lossy(), "poster"));
        // the same picture again: as wide as before
        let before = poster_width(&self.vfs, &format!("decals/{name}"), &picture);
        let usual = if picture.width() > picture.height() { 100.0 } else { 60.0 };
        let width = before.map_or(usual, |w| (w / UNITS).round());
        let hangs = |e: &bck_project::SceneEntity| e.get("texture").is_some_and(|t| t.replace('\\', "/").eq_ignore_ascii_case(&format!("decals/{name}")));
        let place = self.map().is_some() && !self.map_scene().active_entities().any(|(_, e)| hangs(e));
        let smaller = image::imageops::thumbnail(&picture, 592.min(picture.width()), (592 * picture.height() / picture.width().max(1)).clamp(1, picture.height()));
        self.dialog = Some(Dialog::NewPoster(Box::new(NewPoster {
            file,
            shown: Pixels::from_rgba(smaller.width(), smaller.height(), smaller.into_raw()),
            picture: Arc::new(picture),
            name: TextEdit::new(name),
            width: TextEdit::new(width.to_string()),
            place,
            what_for,
        })));
    }

    fn poster_from_dialog(&mut self) {
        let Some((file, poster)) = front(self).and_then(|p| Some((p.file.clone(), p.poster()?))) else { return };
        if !self.need_a_mod() {
            return;
        }
        let Some(Dialog::NewPoster(p)) = self.dialog.take() else { return };
        let name = poster.name.clone();
        self.make_picture(file, To::Poster(poster), move |s| match p.what_for {
            Some((ids, target)) => {
                s.scene.set_property(&ids, &target.key, &name, target.index);
                s.refresh();
            }
            None if p.place => s.hang_up(&name),
            None => {}
        });
    }

    /// Puts a poster onto the wall the camera looks at.
    pub fn hang_up(&mut self, texture: &str) {
        self.close_model();
        self.front = None;
        self.commit_property();
        let at = self.point_in_front();
        self.scene.spawn("infodecal", at, &[("texture", texture)]);
        self.refresh();
        self.selection_changed();
    }

    /// Brings a picture into the mod.
    pub fn bring_picture(&mut self, file: PathBuf, to: To) {
        if self.need_a_mod() {
            self.make_picture(file, to, |_| {});
        }
    }

    fn make_picture(&mut self, file: PathBuf, to: To, then: impl FnOnce(&mut Self) + Send + 'static) {
        self.watch_picture(&file, &to);
        self.picture_again(file, to, false, then);
    }

    /// Makes the picture's files. `again`: only because the picture has changed.
    pub fn picture_again(&mut self, file: PathBuf, to: To, again: bool, then: impl FnOnce(&mut Self) + Send + 'static) {
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        self.call_in_background("Bringing in the picture", move || {
            let make = || -> Result<MadePicture, String> {
                let picture = open_picture(&file)?;
                let (texture, size, mut notes, files) = match &to {
                    To::Texture(t) => {
                        let new = replace_texture(&vfs, t, &picture)?;
                        (t.clone(), new.size, new.notes, new.files)
                    }
                    To::Icon(item) => {
                        let class = item.rsplit('/').next().unwrap_or(item).trim_end_matches(".txt");
                        let (name, files) = icon_files(&own_icon(&vfs, &picture), &format!("{}_{}", plain(&folder), plain(class)));
                        (name, [100, 64], Vec::new(), files)
                    }
                    To::Poster(p) => (p.name.clone(), [picture.width(), picture.height()], Vec::new(), poster_files(&picture, p)),
                };
                notes.extend(write_into_mod(&vfs, &folder, &files)?.notes);
                Ok(MadePicture { texture, size, notes })
            };
            let made = make();
            Box::new(move |s: &mut Self| s.picture_made(made, &to, again, then))
        });
    }

    fn picture_made(&mut self, made: Result<MadePicture, String>, to: &To, again: bool, then: impl FnOnce(&mut Self) + Send + 'static) {
        self.made_picture = Some(made.clone());
        let made = match made {
            Ok(made) => made,
            Err(e) => return self.tell(Tone::Bad, "The picture was not brought in", e),
        };
        let name = made.texture.rsplit('/').next().unwrap_or(&made.texture);
        let title = if again { format!("{name} is as your file is now") } else { format!("{name} is in your mod") };
        let mut notes = made.notes.join("\n");
        if notes.is_empty() && !again {
            notes = "Change your picture and save it again: it comes in by itself.".into();
        }
        self.tell(if made.notes.is_empty() { Tone::Good } else { Tone::Info }, title, notes);
        let (to, texture) = (to.clone(), made.texture);
        self.then_picture = Some(Box::new(move |s: &mut Self| {
            s.show_new_texture(&texture);
            if let To::Icon(item) = &to {
                s.wear_look(item, &[], Some(&texture));
            }
            then(s);
        }));
        self.remount();
    }

    /// Everything that shows a texture shows what its file is now.
    fn show_new_texture(&mut self, texture: &str) {
        let vfs = self.vfs.clone();
        let map = self.map_scene_mut();
        map.assets.reread_material(texture);
        map.assets.reread_texture(&vfs, texture);
        map.cut_decals_again();
        // a model that is shown alone has its own
        self.scene.assets.reread_texture(&vfs, texture);
        self.shapes_changed();
        if let Some(path) = self.files.selected.as_ref().map(|f| f.path.clone()) {
            self.select_file(&path);
        }
    }

    /// Takes the mod's own picture away, so that the game's is seen again.
    pub fn take_picture_away(&mut self, texture: &str) {
        self.watched.retain(|w| !w.is_for_texture(texture));
        let folder = self.settings.mod_folder.clone();
        let back = self.vfs.mounted_root.as_deref().map(|root| restore_texture(&self.vfs, &mod_dir(root, &folder), texture)).unwrap_or_default();
        let done = remove_from_mod(&self.vfs, &folder, &back.remove).and_then(|()| match back.write.is_empty() {
            true => Ok(()),
            false => write_into_mod(&self.vfs, &folder, &back.write).map(|_| ()),
        });
        match done {
            Ok(()) => {
                let texture = texture.to_owned();
                self.then_picture = Some(Box::new(move |s: &mut Self| s.show_new_texture(&texture)));
                self.remount();
            }
            Err(e) => self.tell(Tone::Bad, "The picture is still there", e),
        }
    }

    /// Whether the mod itself has a texture that the game has too.
    pub fn has_own_picture(&self, texture: &str) -> bool {
        let path = format!("materials/{texture}.tth");
        is_in_mod(&self.vfs, &self.settings.mod_folder, &path) && self.vfs.get(&path).is_some_and(|e| e.overridden_count > 0)
    }
}

// --------------------------------------------------------------------------------- the view

/// A picture as wide as there is room, not larger than it is.
pub fn shown(k: &Kit, pixels: &Pixels, [width, height]: [u32; 2], room: f32) -> El {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (room / w).min(260.0 / h).min(if w.max(h) < 64.0 { 3.0 } else { 1.0 });
    let picture = el().size((w * scale).round(), (h * scale).round()).pixels_fit(pixels, SurfaceFit::Fill);
    row().w_full().padding(8.0).center().radius(k.radius.md).fill(k.c.bg_deep).child(picture)
}

pub fn view(s: &EditorState, k: &'static Kit, p: &NewPoster, layer: &mut Vec<El>) {
    let problem = name_problem(&p.name.text);
    let poster = p.poster();
    let no_mod = s.settings.mod_folder.trim().is_empty();
    let name = TextInput::new(&p.name)
        .label("Name")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| front(s).map(|p| &mut p.name))
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.poster_from_dialog())
        .build(k)
        .key("poster-name");
    let there = poster.as_ref().is_some_and(|p| s.vfs.get(&format!("materials/{}.vmt", p.name)).is_some());
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None if there => hint(k, "There is one with this name: it is replaced in your mod.").color(k.c.warning.fg),
        None => hint(k, format!("The game finds it as decals/{}", p.name.text.trim())),
    };
    let width = TextInput::new(&p.width)
        .label("Width in centimetres")
        .width(Some(76.0))
        .invalid(problem.is_none() && poster.is_none())
        .on_edit_opt(|s: &mut EditorState| front(s).map(|p| &mut p.width))
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.poster_from_dialog())
        .build(k)
        .key("poster-width");
    let high = poster.as_ref().map(|q| q.width / UNITS / 100.0 * p.picture.height() as f32 / p.picture.width().max(1) as f32);
    let words = high.map_or("From 1 to 2000.".to_owned(), |h| format!("and {} high. A door is about 2.40 m high.", length(h)));
    let mut left = col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .gap(12.0)
        .child(labeled(k, "Name", "", name).child(note))
        .child(labeled(k, "Width", "", row().w_full().gap(8.0).center_y().child(width).child(muted(k, "cm")).child(hint(k, words).grow(1.0).min_w(0.0))));
    if s.map().is_some() && p.what_for.is_none() {
        let place = p.place;
        let toggle = Checkbox::new(place).label("Put it onto the wall the camera looks at").on_toggle(move |s: &mut EditorState| {
            if let Some(p) = front(s) {
                p.place = !place;
            }
        });
        left = left.child(toggle.build(k).key("poster-place"));
    }
    if no_mod {
        left = left.child(hint(k, "Choose a mod first (File > Choose mod).").color(k.c.warning.fg));
    }
    let size = [p.picture.width(), p.picture.height()];
    let right = col().w(300.0).gap(8.0).child(shown(k, &p.shown, size, 284.0)).child(hint(k, format!("{} x {}. What is see-through in the picture is see-through on the wall.", size[0], size[1])));
    rune_kit::Dialog::new("new-poster", format!("Poster from {}", p.file.file_name().unwrap_or_default().to_string_lossy()))
        .open(true)
        .on_close(close)
        .width(760.0)
        .fit()
        .body_scrollable(true)
        .body_padded(true)
        .child(row().w_full().gap(20.0).child(left).child(right))
        .footer(footer([
            el().grow(1.0),
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Import", ButtonVariant::Contrast, poster.is_none() || no_mod, |s, _| s.poster_from_dialog()),
        ]))
        .build(k, layer);
}

/// Whether one of these files is a picture.
pub fn first_picture(files: &[PathBuf]) -> Option<&PathBuf> {
    files.iter().find(|f| is_picture(f))
}
