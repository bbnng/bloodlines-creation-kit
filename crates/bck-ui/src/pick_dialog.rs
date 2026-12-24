//! Choosing a file of the game for a property: a model, a sound, a dialogue.

use bck_formats::fgd::ValueKind;
use bck_import::{texture_of, texture_picture};
use bck_project::SceneEntityId;
use bck_vfs::VirtualFs;
use rune::{El, Pixels, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Kit};

use crate::outfit_window::Outfit;
use crate::EditorState;
use crate::dialogs::{Dialog, button, close, footer};
use crate::inspector::PropTarget;
use crate::picture_dialog::{To, choose_picture};
use crate::theme::{self, empty, line, list_row, muted, plural};

/// More rows than this need another word in the search.
const SHOWN: usize = 300;

/// Which files a property can name, and how it writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Model,
    /// The model of a person.
    Character,
    /// The hands of the player.
    Hands,
    Sound,
    Dialogue,
    SoundScheme,
    Sprite,
    Decal,
    /// A picture of the inventory.
    Picture,
}

impl FileKind {
    pub fn of(key: &str, kind: &ValueKind) -> Option<Self> {
        match kind {
            _ if key.eq_ignore_ascii_case("dialogname") => Some(Self::Dialogue), // defined as a list with nothing in it
            ValueKind::Model => Some(Self::Model),
            ValueKind::Sound => Some(Self::Sound),
            ValueKind::Resource(r) => match r.as_str() {
                "vdialog" => Some(Self::Dialogue),
                "vsndscheme" => Some(Self::SoundScheme),
                "sprite" => Some(Self::Sprite),
                "decal" => Some(Self::Decal),
                _ => None,
            },
            // the definitions list some files by hand; the picker has them all
            ValueKind::Choices(list) => {
                list.iter().any(|(v, _)| v.to_ascii_lowercase().ends_with(".mdl")).then_some(Self::Model)
            }
            _ => None,
        }
    }

    pub fn is_model(self) -> bool {
        matches!(self, Self::Model | Self::Character | Self::Hands)
    }

    pub fn is_picture(self) -> bool {
        matches!(self, Self::Sprite | Self::Decal | Self::Picture)
    }

    fn title(self) -> &'static str {
        match self {
            Self::Model => "Choose a model",
            Self::Character => "Choose a look",
            Self::Sound => "Choose a sound",
            Self::Dialogue => "Choose a conversation",
            Self::SoundScheme => "Choose a sound scheme",
            Self::Sprite => "Choose a glow or sprite",
            Self::Decal => "Choose a picture for the wall",
            Self::Picture => "Choose a picture",
            Self::Hands => "Choose hands",
        }
    }

    /// The folder and endings of the files, and whether a value has both or neither.
    fn files(self) -> (&'static str, &'static [&'static str], bool) {
        match self {
            Self::Model => ("models/", &[".mdl"], true),
            Self::Character => ("models/character/", &[".mdl"], true),
            Self::Hands => ("models/hands/", &[".mdl"], true),
            Self::Sound => ("sound/", &[".wav", ".mp3"], false),
            Self::Dialogue => ("dlg/", &[".dlg"], true),
            Self::SoundScheme => ("sound/schemes/", &[".txt"], true),
            Self::Sprite => ("materials/sprites/", &[".vmt"], true),
            Self::Decal => ("materials/decals/", &[".vmt"], false),
            Self::Picture => ("materials/hud/", &[".vmt"], false),
        }
    }

    /// The property's value for a file, or `None` if it is of another sort.
    fn value(self, path: &str) -> Option<&str> {
        let (folder, ends, whole) = self.files();
        let lower = path.to_ascii_lowercase();
        if !lower.starts_with(folder) || !ends.iter().any(|e| lower.ends_with(e)) {
            return None;
        }
        if self == Self::Character && !crate::character::is_person(path) {
            return None;
        }
        Some(match self {
            _ if whole => path,
            Self::Decal | Self::Picture => &path["materials/".len()..path.len() - ".vmt".len()],
            _ => &path[folder.len()..],
        })
    }

    /// The file a property's value names.
    pub fn path(self, value: &str) -> String {
        let value = value.trim().replace('\\', "/");
        match self {
            Self::Sound => format!("sound/{}", value.trim_start_matches(['*', '#', '@', '>', '<', '^', ')', '('])),
            Self::Decal | Self::Picture => format!("materials/{value}.vmt"),
            _ => value,
        }
    }
}

/// What the chosen file is for.
pub enum For {
    Objects(Vec<SceneEntityId>, PropTarget),
    /// Somebody new, where the camera looks.
    NewCharacter,
    /// A value of the item in front, by its number in the form.
    Item(usize),
    /// The player's body for a clan and an armor.
    Outfit(Outfit),
}

pub struct PickFile {
    kind: FileKind,
    what_for: For,
    search: TextEdit,
    chosen: Option<String>,
    /// The chosen picture, to show it.
    picture: Option<(String, Option<(Pixels, [u32; 2])>)>,
}

impl PickFile {
    pub fn new(kind: FileKind, what_for: For, value: &str) -> Self {
        Self { kind, what_for, search: TextEdit::default(), chosen: Some(value.replace('\\', "/")).filter(|v| !v.is_empty()), picture: None }
    }

    /// The chosen model, to show it.
    pub fn model(&self) -> Option<String> {
        self.chosen.clone().filter(|_| self.kind.is_model())
    }

    /// Reads the chosen picture. Returns whether it is another one than before.
    pub fn refresh_picture(&mut self, vfs: &VirtualFs) -> bool {
        let Some(chosen) = self.chosen.as_ref().filter(|_| self.kind.is_picture()) else { return false };
        if self.picture.as_ref().is_some_and(|p| p.0 == *chosen) {
            return false;
        }
        let picture = texture_of(vfs, &self.kind.path(chosen)).and_then(|t| texture_picture(vfs, &t).ok());
        self.picture = Some((chosen.clone(), picture.map(|p| (Pixels::from_rgba(p.width(), p.height(), p.as_raw().clone()), [p.width(), p.height()]))));
        true
    }

    /// The first hits and how many there are.
    fn matches<'a>(&self, s: &'a EditorState) -> (Vec<&'a str>, usize) {
        let search = self.search.text.to_ascii_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let all = s.vfs.entries().filter_map(|e| self.kind.value(&e.path)).filter(|v| {
            let v = v.to_ascii_lowercase();
            words.iter().all(|w| v.contains(w))
        });
        let mut hits: Vec<&str> = all.collect();
        if self.kind == FileKind::Model {
            hits.sort_by_key(|v| rank(v)); // keeps the order of the names
        }
        let n = hits.len();
        hits.truncate(SHOWN);
        (hits, n)
    }
}

/// Furniture and the like comes before what is hardly ever placed: people and their parts.
fn rank(model: &str) -> u8 {
    let model = model.to_ascii_lowercase();
    match () {
        _ if model.starts_with("models/scenery/") => 0,
        _ if model.starts_with("models/character/") => 2,
        _ => 1,
    }
}

fn picking(s: &mut EditorState) -> Option<&mut PickFile> {
    match &mut s.dialog {
        Some(Dialog::Pick(p)) => Some(p),
        _ => None,
    }
}

impl EditorState {
    fn picked(&mut self, value: &str) {
        let Some(Dialog::Pick(pick)) = self.dialog.take() else { return };
        match pick.what_for {
            For::Objects(ids, target) => {
                self.scene.set_property(&ids, &target.key, value, target.index);
                self.refresh();
            }
            For::NewCharacter => self.add_character(value),
            For::Item(field) => crate::items::picked(self, field, value),
            For::Outfit(outfit) => self.wear_outfit(&outfit, value),
        }
    }
}

pub fn view(s: &EditorState, k: &'static Kit, pick: &PickFile, layer: &mut Vec<El>) {
    let (hits, n) = pick.matches(s);
    let first = hits.first().map(|h| (*h).to_owned());
    let search = theme::search(&pick.search, "Search by name or folder")
        .on_edit_opt(|s: &mut EditorState| picking(s).map(|p| &mut p.search))
        .on_submit(move |s: &mut EditorState, _| {
            if let Some(first) = &first {
                s.picked(first);
            }
        })
        .autofocus()
        .build(k)
        .key("pick-search");
    let mut list = col().w_full().padding(8.0);
    for value in &hits {
        let (folder, name) = value.rsplit_once('/').unwrap_or(("", value));
        let (one, two) = ((*value).to_owned(), (*value).to_owned());
        let chosen = pick.chosen.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(value));
        list = list.child(
            list_row(k, chosen)
                .key(format!("pick-{value}"))
                .on_press(move |s: &mut EditorState| {
                    let Some(p) = picking(s) else { return };
                    p.chosen = Some(one.clone());
                    if p.kind == FileKind::Sound {
                        s.play_sound(&FileKind::Sound.path(&one));
                    }
                })
                .on_double_press(move |s: &mut EditorState| s.picked(&two))
                .child(text(name.to_owned()).font(k.ty.ui_compact).color(k.c.text_base).truncate().min_w(120.0))
                .child(el().grow(1.0))
                .child(muted(k, folder.to_owned()).color(k.c.text_faint).truncate()),
        );
    }
    if hits.is_empty() {
        list = list.child(empty(k, "Nothing found", "No file has all these words in its path."));
    } else if n > hits.len() {
        list = list.child(muted(k, format!("{} more: type another word to narrow it down.", theme::count(n - hits.len()))).px(8.0).py(6.0));
    }
    let chosen = pick.chosen.clone();
    let own = matches!(pick.kind, FileKind::Decal | FileKind::Picture).then(|| {
        button(k, "Own picture…", ButtonVariant::Neutral, false, |_, tx| {
            choose_picture(tx, |s, file| {
                let Some(Dialog::Pick(pick)) = s.dialog.take() else { return };
                match (pick.kind, pick.what_for) {
                    (FileKind::Decal, For::Objects(ids, target)) => s.ask_poster(file, Some((ids, target))),
                    (FileKind::Picture, _) => {
                        if let Some(item) = s.front_doc().map(|d| d.path().to_owned()) {
                            s.bring_picture(file, To::Icon(item));
                        }
                    }
                    _ => {}
                }
            });
        })
    });
    let new = (pick.kind == FileKind::Dialogue).then(|| {
        button(k, "New conversation…", ButtonVariant::Neutral, false, |s, _| {
            if let Some(Dialog::Pick(PickFile { what_for: For::Objects(ids, target), .. })) = s.dialog.take() {
                s.dialog = Some(Dialog::new_dialogue(s, Some((ids, target))));
            }
        })
    });
    let body = col()
        .w_full()
        .h_full()
        .child(el().w_full().px(16.0).pb(8.0).child(search))
        .child(line(k))
        .child(theme::scrolling(k, "pick-list", list));
    let models = pick.kind.is_model() || pick.kind.is_picture();
    let body = match models {
        true => {
            let picture = col().w(330.0).h_full().px(16.0).gap(8.0);
            let picture = match pick.chosen.is_some() {
                _ if pick.kind.is_picture() => match &pick.picture {
                    Some((_, Some((pixels, size)))) => picture.child(crate::picture_dialog::shown(k, pixels, *size, 282.0)).child(theme::hint(k, format!("{} x {}", size[0], size[1]))),
                    Some(_) => picture.child(theme::hint(k, "This one cannot be shown.")),
                    None => picture.child(theme::blank(k, &rune_kit::glyphs::FILE_IMAGE, "No picture picked", "Click one to see it here.")),
                },
                true => picture.child(crate::preview::view(s, k)).child(theme::hint(k, "Drag to turn it.")),
                false => picture.child(theme::blank(k, if pick.kind == FileKind::Character { &theme::PERSON } else { &theme::BOX }, "No model picked", "Click one to see it here.")),
            };
            row().w_full().h_full().child(col().grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(body)).child(picture)
        }
        false => body,
    };
    rune_kit::Dialog::new("pick-file", pick.kind.title())
        .open(true)
        .on_close(close)
        .width(if models { 900.0 } else { 620.0 })
        .height(560.0)
        .body_padded(false)
        .body_scrollable(false)
        .child(body)
        .footer(footer([
            Some(muted(k, if pick.kind == FileKind::Sound { "Click a sound to hear it".into() } else { plural(n, "file") }).grow(1.0)),
            new.or(own),
            Some(button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s))),
            Some(button(k, "Use this one", ButtonVariant::Contrast, chosen.is_none(), move |s, _: &mut Tx| {
                if let Some(chosen) = &chosen {
                    s.picked(chosen);
                }
            })),
        ].into_iter().flatten()))
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_the_way_maps_have_them() {
        for (kind, path, value) in [
            (FileKind::Model, "models/a/b.mdl", "models/a/b.mdl"),
            (FileKind::Sound, "sound/Fire/x.wav", "Fire/x.wav"),
            (FileKind::Decal, "materials/decals/stains/a.vmt", "decals/stains/a"),
            (FileKind::Sprite, "materials/sprites/glowa.vmt", "materials/sprites/glowa.vmt"),
        ] {
            assert_eq!(kind.value(path), Some(value));
            assert_eq!(kind.path(value), path);
        }
        assert_eq!(FileKind::Model.value("models/a/b.phy"), None);
        let list = |v: &str| ValueKind::Choices(vec![(String::new(), "Default".into()), (v.into(), "A".into())]);
        assert_eq!(FileKind::of("dialogname", &list("")), Some(FileKind::Dialogue));
        assert_eq!(FileKind::of("model", &list("models/A.mdl")), Some(FileKind::Model));
        assert_eq!(FileKind::of("default_camera", &list("vdata/CameraShots/a.txt")), None);
    }
}
