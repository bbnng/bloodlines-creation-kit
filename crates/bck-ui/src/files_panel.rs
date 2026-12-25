//! The game's files: every layer (game, patch, mods) as the one tree the game sees.

use std::collections::HashSet;

use bck_formats::mdl::MdlModel;
use bck_formats::tth::inspect_tth;
use bck_formats::vdata::validate_stats_txt;
use bck_formats::vmt::VmtMaterial;
use bck_formats::text::decode;
use bck_project::{files_changed_by, item_class_of};
use bck_vfs::VirtualFs;
use glam::Vec3;
use bck_import::{texture_of, texture_picture};
use rune::{El, Pixels, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, FileNode, FileTree, Kit, Tree, TreeModel};

use crate::EditorState;
use crate::add_dialog::first_properties;
use crate::dialogs::Dialog;
use crate::picture_dialog::To;
use crate::sound::is_sound;
use crate::theme::{self, PAD, empty, heading, hint, line, muted, plural};

const PREVIEW: usize = 6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    Maps,
    #[default]
    All,
    Models,
    Dialogue,
    Data,
}

impl Category {
    pub const SHOWN: [(Self, &'static str); 5] = [
        (Self::All, "All"),
        (Self::Maps, "Maps"),
        (Self::Models, "Models"),
        (Self::Dialogue, "Dialogue"),
        (Self::Data, "Data"),
    ];

    fn has(self, path: &str) -> bool {
        let p = path.to_ascii_lowercase();
        match self {
            Self::All => true,
            Self::Maps => p.ends_with(".bsp"),
            Self::Models => p.ends_with(".mdl"),
            Self::Dialogue => p.ends_with(".dlg"),
            Self::Data => p.starts_with("vdata/"),
        }
    }
}

/// What the right panel says about a file.
pub struct FileInfo {
    pub path: String,
    source: String,
    size: u64,
    replaces: usize,
    facts: Vec<(&'static str, String)>,
    warning: Option<String>,
    preview: Option<String>,
    /// The texture it is or shows, below `materials/`.
    texture: Option<(String, Option<(Pixels, [u32; 2])>)>,
}

#[derive(Default)]
pub struct Files {
    pub search: TextEdit,
    category: Category,
    /// Only what this mod changes.
    mine: Option<HashSet<String>>,
    tree: TreeModel<FileNode<()>>,
    shown: usize,
    pub selected: Option<FileInfo>,
}

impl Files {
    pub fn is_only_mine(&self) -> bool {
        self.mine.is_some()
    }

    pub fn search(&mut self, vfs: &VirtualFs, words: &str) {
        self.search = TextEdit::new(words);
        self.rebuild(vfs);
    }

    pub fn rebuild(&mut self, vfs: &VirtualFs) {
        let search = self.search.text.trim().to_ascii_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let paths: Vec<(String, ())> = vfs
            .entries()
            .filter(|e| self.category.has(&e.path))
            .filter(|e| self.mine.as_ref().is_none_or(|m| m.contains(&e.path.to_ascii_lowercase())))
            .filter(|e| words.is_empty() || {
                let path = e.path.to_ascii_lowercase();
                words.iter().all(|w| path.contains(w))
            })
            .map(|e| (e.path.clone(), ()))
            .collect();
        self.shown = paths.len();
        let mut tree = FileTree::new().key("file-tree").compact_folders(true).build(paths);
        if self.shown <= 400 {
            tree.expand_all();
        }
        self.tree = tree;
    }
}

impl EditorState {
    /// Lists only the files the chosen mod changes, or all again.
    pub fn show_only_mine(&mut self, on: bool) {
        let changed = self.settings.game.as_ref().filter(|_| on).map(|root| files_changed_by(root, &self.settings.mod_folder));
        self.files.mine = changed.map(|c| c.into_iter().collect());
        let vfs = self.vfs.clone();
        self.files.rebuild(&vfs);
    }

    pub fn select_file(&mut self, path: &str) {
        self.files.selected = self.vfs.get(path).map(|entry| {
            let mut info = FileInfo {
                path: entry.path.clone(),
                source: entry.source.label(),
                size: entry.source.size_bytes(),
                replaces: entry.overridden_count,
                facts: Vec::new(),
                warning: None,
                preview: None,
                texture: texture_of(&self.vfs, path).map(|t| {
                    let picture = texture_picture(&self.vfs, &t).ok().map(|p| (Pixels::from_rgba(p.width(), p.height(), p.as_raw().clone()), [p.width(), p.height()]));
                    (t, picture)
                }),
            };
            describe(&self.vfs, &mut info);
            info
        });
    }
}

pub fn is_text(path: &str) -> bool {
    [".txt", ".vmt", ".py", ".cfg", ".ini", ".res", ".vdf", ".scr", ".qc", ".lst", ".dlg"].iter().any(|e| path.ends_with(e))
}

fn describe(vfs: &VirtualFs, info: &mut FileInfo) {
    let path = info.path.to_ascii_lowercase();
    let read = || vfs.read(&info.path).ok();
    if path.ends_with(".tth") {
        if let Some(t) = read().and_then(|b| inspect_tth(&b).ok()) {
            info.facts.push(("Size", format!("{} x {}", t.width, t.height)));
            info.facts.push(("Format", t.format.name().to_owned()));
        }
    } else if path.ends_with(".mdl") {
        if let Some(m) = read().and_then(|b| MdlModel::inspect(&b).ok()) {
            let size = m.hull_max - m.hull_min;
            info.facts.push(("Bones", m.bone_count.to_string()));
            info.facts.push(("Skins", m.skin_family_count.max(1).to_string()));
            info.facts.push(("Materials", m.materials.len().to_string()));
            info.facts.push(("Extent", format!("{:.0} x {:.0} x {:.0}", size.x, size.y, size.z)));
        }
    } else if path.ends_with(".vmt") {
        if let Some(b) = read() {
            let m = VmtMaterial::parse(&decode(&b));
            info.facts.push(("Shader", m.shader));
            info.facts.extend(m.base_texture.map(|t| ("Texture", t)));
        }
    } else if path == "vdata/system/stats.txt"
        && let Some(b) = read()
    {
        let problems = validate_stats_txt(&decode(&b));
        info.warning = (!problems.is_empty()).then(|| problems.join("\n"));
    }
    if is_text(&path)
        && let Some(b) = read()
    {
        let all = decode(&b).replace('\r', "").replace('\t', "    ");
        let mut shown: String = all.chars().take(PREVIEW).collect();
        if shown.len() < all.len() {
            shown.push_str("\n…");
        }
        info.preview = Some(shown);
    }
}

pub fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

pub fn view(s: &EditorState, k: &'static Kit) -> El {
    if s.vfs.is_empty() {
        return empty(k, "No game folder set", "Select one via File > Choose game folder.");
    }
    let categories = row().w_full().gap(2.0).children(Category::SHOWN.map(|(category, label)| {
        theme::chip(k, label, s.files.category == category, move |s, _| {
            s.files.category = category;
            let vfs = s.vfs.clone();
            s.files.rebuild(&vfs);
        })
    }));
    let search = theme::search(&s.files.search, "Search file names")
        .on_edit(|s: &mut EditorState| &mut s.files.search)
        .on_change(|s: &mut EditorState, _| {
            let vfs = s.vfs.clone();
            s.files.rebuild(&vfs);
        })
        .build(k)
        .key("file-search");
    let tree = Tree::new(|s: &EditorState| &s.files.tree, |s: &mut EditorState| &mut s.files.tree, FileNode::label)
        .name("Files")
        .scroll_bar(true)
        .on_select(|s: &mut EditorState, path, _| s.select_file(path))
        .on_open(|s: &mut EditorState, path, _| {
            if s.vfs.get(path).is_some() {
                s.open(path);
            }
        })
        .build(s, k)
        .grow(1.0)
        .min_h(0.0)
        .w_full();
    let mut count_row = row().w_full().h(24.0).center_y().child(muted(k, plural(s.files.shown, "file"))).child(el().grow(1.0));
    if !s.settings.mod_folder.is_empty() {
        let label = format!("Only {}", s.settings.mod_folder);
        count_row = count_row.child(theme::chip(k, &label, s.files.mine.is_some(), |s, _| s.show_only_mine(s.files.mine.is_none())));
    }
    let nothing = if s.files.mine.is_some() { "Your mod does not modify any matching files yet." } else { "No files match your filter." };
    let body = if s.files.shown == 0 { empty(k, "No matches", nothing) } else { tree };
    col()
        .key("files-panel")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .child(col().w_full().px(PAD).gap(6.0).child(categories).child(search).child(count_row))
        .child(el().w_full().grow(1.0).min_h(0.0).px(6.0).child(body))
}

/// The right panel for a file.
pub fn details(s: &EditorState, k: &'static Kit) -> El {
    let Some(f) = &s.files.selected else { return el() };
    let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_owned();
    let fact = |label: &str, value: String| {
        row()
            .w_full()
            .gap(8.0)
            .child(muted(k, label).w(76.0))
            .child(text(value).font(k.ty.ui_compact).color(k.c.text_base).wrap_anywhere().grow(1.0).min_w(0.0))
    };
    let mut body = col()
        .child(col().w_full().child(heading(k, name)).child(hint(k, f.path.clone())))
        .child(actions(s, k, &f.path))
        .child(line(k));
    let mut facts = col().w_full().gap(4.0).child(fact("Source", f.source.clone())).child(fact("Size", size_text(f.size)));
    if f.replaces > 0 {
        facts = facts.child(fact("Overrides", format!("{} earlier version{}", f.replaces, if f.replaces == 1 { "" } else { "s" })));
    }
    for (label, value) in &f.facts {
        facts = facts.child(fact(label, value.clone()));
    }
    body = body.child(facts);
    if let Some(w) = &f.warning {
        body = body.child(text(w.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    }
    if let Some((texture, Some((pixels, size)))) = &f.texture {
        body = body.child(crate::picture_dialog::shown(k, pixels, *size, 250.0));
        if !f.path.to_ascii_lowercase().ends_with(".tth") {
            body = body.child(hint(k, format!("Texture: {texture}")));
        }
    }
    let is_open = s.front_doc().is_some_and(|d| d.path().eq_ignore_ascii_case(&f.path));
    if let Some(preview) = f.preview.as_ref().filter(|_| !is_open) {
        body = body.child(line(k)).child(
            text(preview.clone()).key("file-preview").font(rune::TextStyle { size: 11.0, line_height: 16.0, ..k.ty.mono }).color(k.c.text_muted).wrap_anywhere().selectable(true),
        );
    }
    body
}

/// How maps and scripts write the name of this file; empty if they never do.
fn search_words(path: &str) -> String {
    let p = path.to_ascii_lowercase();
    let without_end = |p: &str| p.rsplit_once('.').map_or(p, |x| x.0).to_owned();
    match p.split_once('/') {
        _ if item_class_of(path).is_some() => item_class_of(path).unwrap_or_default(),
        Some(("models", _)) if p.ends_with(".mdl") => p,
        Some(("sound", rest)) => rest.to_owned(),
        Some(("materials", rest)) if p.ends_with(".vmt") => without_end(rest),
        Some(("maps", rest)) if p.ends_with(".bsp") => without_end(rest),
        Some(("dlg", _)) => without_end(p.rsplit('/').next().unwrap_or_default()),
        Some(("python", _)) => without_end(p.rsplit('/').next().unwrap_or_default()),
        _ => String::new(),
    }
}

fn actions(s: &EditorState, k: &Kit, path: &str) -> El {
    let button = |label: &str, primary: bool, press: Box<dyn Fn(&mut EditorState, &mut Tx)>| {
        Button::new(label)
            .variant(if primary { ButtonVariant::Contrast } else { ButtonVariant::Neutral })
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut EditorState, tx: &mut Tx| press(s, tx))
            .build(k)
            .key(format!("file-{label}"))
    };
    let mut out = row().w_full().gap(6.0).flex_wrap();
    let p = path.to_owned();
    if EditorState::can_open(path) && s.front_doc().is_none_or(|d| !d.path().eq_ignore_ascii_case(path)) {
        out = out.child(button(if is_sound(path) { "Play" } else { "Open" }, true, Box::new(move |s, _| s.open(&p))));
    }
    if path.to_ascii_lowercase().ends_with(".mdl") && s.map().is_some() {
        let p = path.to_owned();
        out = out.child(button("Place in map", false, Box::new(move |s, _| s.place_model(&p))));
    }
    if path.to_ascii_lowercase().ends_with(".mdl") {
        let p = path.to_owned();
        let save = move |s: &mut EditorState, tx: &mut Tx| crate::look_dialog::choose_place(s, tx, crate::look_dialog::Export::Model(p.clone()));
        out = out.child(button("Export for Blender…", false, Box::new(save)));
        if bck_import::Body::is_one(&path.to_ascii_lowercase()) {
            let p = path.to_owned();
            out = out.child(button("Import model…", false, Box::new(move |s, tx| crate::body_dialog::choose_body(s, tx, p.clone(), crate::import_dialog::After::Character(None)))));
        }
    }
    if let Some((texture, Some(_))) = s.files.selected.as_ref().and_then(|f| f.texture.as_ref()) {
        let (one, two) = (texture.clone(), texture.clone());
        out = out.child(button("Export PNG…", false, Box::new(move |_, tx| crate::picture_dialog::choose_place(tx, one.clone()))));
        let own = move |_: &mut EditorState, tx: &mut Tx| {
            let texture = two.clone();
            crate::picture_dialog::choose_picture(tx, move |s, file| s.bring_picture(file, To::Texture(texture)));
        };
        out = out.child(button("Replace texture…", false, Box::new(own)));
        if s.has_own_picture(texture) {
            let texture = texture.clone();
            out = out.child(button("Revert to vanilla", false, Box::new(move |s, _| s.take_picture_away(&texture))));
        }
    }
    if let Some(class) = item_class_of(path) {
        let class_name = class.clone();
        let make = move |s: &mut EditorState, _: &mut Tx| s.dialog = Some(Dialog::new_item(s, &class));
        out = out.child(button("Clone item…", false, Box::new(make)));
        let item = class_name;
        out = out.child(button("Add to merchant…", false, Box::new(move |s, _| s.choose_merchant(&item))));
    }
    let p = path.to_owned();
    let words = search_words(path);
    if !words.is_empty() {
        out = out.child(button("Find references", false, Box::new(move |s, _| s.find_in_game(Some(&words)))));
    }
    out.child(button("Copy path", false, Box::new(move |_, tx| tx.copy(p.clone()))))
}

impl EditorState {
    /// Puts an item into the open map, where the camera looks, as it would lie there.
    pub fn place_item(&mut self, class: &str) {
        let pairs = self.defs.get(class).map(first_properties).unwrap_or_default();
        self.place(class, "Add item", pairs, true);
    }

    /// Puts a model into the open map, where the camera looks: on the floor, in front of what is
    /// behind it, with its front to the camera.
    pub fn place_model(&mut self, path: &str) {
        let mut pairs = self.defs.get("prop_dynamic").map(first_properties).unwrap_or_default();
        pairs.retain(|(k, _)| !k.eq_ignore_ascii_case("model") && !k.eq_ignore_ascii_case("solid"));
        pairs.extend([("model", path), ("solid", "6")].map(|(k, v)| (k.to_owned(), v.to_owned()))); // 6: its own shape
        self.place("prop_dynamic", "Add model", pairs, false);
    }

    fn place(&mut self, class: &str, step: &str, pairs: Vec<(String, String)>, lying: bool) {
        self.close_model();
        self.front = None;
        self.commit_property();
        let pairs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (at, vfs) = (self.point_in_front(), self.vfs.clone());
        let back = (self.viewport.camera.eye() - at).with_z(0.0).normalize_or_zero();
        let yaw = (back.y.atan2(back.x).to_degrees() / 90.0).round() * 90.0 + 0.0; // rooms are square
        self.scene.as_one(step, |scene| {
            let id = scene.spawn(class, at, &pairs);
            scene.set_property(&[id], "angles", &format!("0 {yaw:.0} 0"), None);
            scene.select([id]);
            scene.refresh_shapes(Some(&vfs));
            // a sword does not stand on its tip
            let size = scene.get(id).map(|e| scene.bounds(e)).map_or(Vec3::ZERO, |(lo, hi)| hi - lo);
            if lying && size.z > size.x.max(size.y) * 1.5 {
                scene.set_property(&[id], "angles", &format!("90 {yaw:.0} 0"), None);
            }
            let far = scene.get(id).map(|e| scene.bounds(e)).map_or(0.0, |(lo, hi)| (at - lo).max(hi - at).with_z(0.0).dot(back.abs()));
            let place = bck_project::format_vec3(at + back * far.min(200.0), 2);
            scene.set_property(&[id], "origin", &place, None);
            scene.drop_to_floor();
        });
        self.refresh();
        self.selection_changed();
    }
}
