//! The window with everything that can be put into a map.

use bck_formats::fgd::{Class, ClassKind, ValueKind};
use bck_project::Kind;
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Kit};

use crate::EditorState;
use crate::commands::Command;
use crate::dialogs::{Dialog, button, close, footer};
use crate::inspector::PropTarget;
use crate::pick_dialog::{FileKind, For, PickFile};
use crate::words::{COMMON, class_name};
use crate::theme::{self, empty, heading, hint, kind_dot, line, list_row, muted};

/// Which objects are listed. A search looks through all of them.
#[derive(Default, Clone, Copy, PartialEq)]
enum Show {
    #[default]
    Common,
    All,
    Kind(Kind),
}

#[derive(Default)]
pub struct AddObject {
    search: TextEdit,
    show: Show,
    class: Option<String>,
}

impl AddObject {
    fn matches<'a>(&self, s: &'a EditorState) -> Vec<&'a Class> {
        let search = self.search.text.to_ascii_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let show = if words.is_empty() || self.show != Show::Common { self.show } else { Show::All };
        if show == Show::Common {
            return COMMON.iter().filter_map(|c| s.defs.get(c.0)).collect();
        }
        let mut out: Vec<(usize, &Class)> = s
            .defs
            .classes
            .values()
            .filter(|c| !matches!(c.kind, ClassKind::Base | ClassKind::Solid))
            .filter(|c| !matches!(show, Show::Kind(k) if k != Kind::of(&c.name)))
            .filter_map(|c| {
                let name = format!("{} {}", c.name, class_name(&c.name)).to_ascii_lowercase();
                let help = c.help.to_ascii_lowercase();
                // a hit in the name comes before one in the description
                let ranks = words.iter().map(|w| if name.contains(w) { Some(0) } else { help.contains(w).then_some(1) });
                Some((ranks.sum::<Option<usize>>()?, c))
            })
            .collect();
        // of equal hits, those people use come first
        let place = |c: &Class| COMMON.iter().position(|o| o.0 == c.name).unwrap_or(usize::MAX);
        out.sort_by_cached_key(|(rank, c)| (*rank, if words.is_empty() { 0 } else { place(c) }, class_name(&c.name), c.name.clone()));
        out.into_iter().map(|c| c.1).collect()
    }
}

fn adding(s: &mut EditorState) -> Option<&mut AddObject> {
    match &mut s.dialog {
        Some(Dialog::Add(a)) => Some(a),
        _ => None,
    }
}

/// The properties Hammer would write for a new object: the game does not know their defaults.
pub fn first_properties(class: &Class) -> Vec<(String, String)> {
    let skip = ["targetname", "origin", "angles", "classname"];
    class
        .properties
        .iter()
        .filter(|p| !skip.contains(&p.key.to_ascii_lowercase().as_str()))
        .filter_map(|p| {
            let value = match &p.kind {
                ValueKind::Flags(flags) => flags.iter().filter(|f| f.2).map(|f| f.0).sum::<u32>().to_string(),
                _ => p.default.clone(),
            };
            (!value.is_empty()).then(|| (p.key.clone(), value))
        })
        .collect()
}

impl EditorState {
    /// Puts a new object where the camera looks and lets the mouse place it.
    pub fn add_object(&mut self, classname: &str) {
        self.dialog = None;
        self.commit_property();
        let class = self.defs.get(classname).cloned();
        let properties = class.as_ref().map(first_properties).unwrap_or_default();
        let pairs: Vec<(&str, &str)> = properties.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let at = self.point_in_front();
        self.scene.spawn(class.as_ref().map_or(classname, |c| &c.name), at, &pairs);
        self.refresh();
        self.selection_changed();
        // without its file nobody would see or hear it: that is the next thing to choose
        let Some(ent) = self.scene.selected().and_then(|id| self.scene.get(id)) else { return };
        let needs = class.iter().flat_map(|c| &c.properties).find_map(|p| {
            let wanted = ["model", "texture", "message"].iter().any(|k| p.key.eq_ignore_ascii_case(k));
            let empty = ent.get(&p.key).is_none_or(|v| v.trim().is_empty());
            (wanted && empty).then(|| Some((p.key.clone(), FileKind::of(&p.key, &p.kind)?)))?
        });
        if let Some((key, kind)) = needs {
            let target = PropTarget { key, index: None, part: None };
            self.dialog = Some(Dialog::Pick(PickFile::new(kind, For::Objects(self.scene.selection().to_vec(), target), "")));
        }
    }
}

pub fn view(s: &EditorState, k: &'static Kit, add: &AddObject, layer: &mut Vec<El>) {
    let hits = add.matches(s);
    let chosen = add.class.as_deref().and_then(|c| hits.iter().find(|h| h.name == c)).or(hits.first()).copied();
    let search = theme::search(&add.search, "Search by name or what it does")
        .on_edit_opt(|s: &mut EditorState| adding(s).map(|a| &mut a.search))
        .on_submit(|s: &mut EditorState, _| {
            let class = match &s.dialog {
                Some(Dialog::Add(a)) => a.matches(s).first().map(|c| c.name.clone()),
                _ => None,
            };
            if let Some(class) = class {
                s.add_object(&class);
            }
        })
        .autofocus()
        .build(k)
        .key("add-search");

    let mut kinds: Vec<Kind> = Vec::new();
    for class in s.defs.classes.values().filter(|c| !matches!(c.kind, ClassKind::Base | ClassKind::Solid)) {
        let kind = Kind::of(&class.name);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds.sort();
    let kind_row = |label: &str, show: Show| {
        let mut r = list_row(k, add.show == show).key(format!("add-kind-{label}")).on_press(move |s: &mut EditorState| {
            if let Some(a) = adding(s) {
                (a.show, a.class) = (show, None);
            }
        });
        if let Show::Kind(kind) = show {
            r = r.child(kind_dot(kind));
        }
        r.child(text(label.to_owned()).font(k.ty.ui_compact).color(k.c.text_base).truncate())
    };
    let groups = col()
        .w(150.0)
        .h_full()
        .padding(8.0)
        .child(kind_row("Most used", Show::Common))
        .child(kind_row("Everything", Show::All))
        .children(kinds.into_iter().map(|kind| kind_row(kind.label(), Show::Kind(kind))));

    let mut list = col().w_full().padding(8.0);
    if add.show == Show::Common && add.search.text.trim().is_empty() {
        // these have windows of their own
        for (command, icon, words) in [(Command::AddCharacter, &theme::PERSON, "Character…"), (Command::Items, &theme::BOX, "Item…")] {
            list = list.child(
                list_row(k, false)
                    .key(format!("add-{command:?}"))
                    .on_press(move |s: &mut EditorState, tx: &mut Tx| {
                        s.dialog = None;
                        command.run(s, tx);
                    })
                    .child(theme::glyph(icon, 12.0, theme::accent()))
                    .child(text(words).font(k.ty.ui_compact).color(k.c.text_base)),
            );
        }
    }
    for class in hits.iter().take(400) {
        let name = class.name.clone();
        let double = class.name.clone();
        list = list.child(
            list_row(k, chosen.is_some_and(|c| c.name == class.name))
                .key(format!("class-{name}"))
                .on_press(move |s: &mut EditorState| {
                    if let Some(a) = adding(s) {
                        a.class = Some(name.clone());
                    }
                })
                .on_double_press(move |s: &mut EditorState| s.add_object(&double))
                .child(kind_dot(Kind::of(&class.name)))
                .child(text(class_name(&class.name)).font(k.ty.ui_compact).color(k.c.text_base).truncate())
                .child(el().grow(1.0))
                .child(muted(k, class.name.clone()).color(k.c.text_faint).truncate().min_w(0.0)),
        );
    }
    if hits.is_empty() {
        let body = if s.defs.classes.is_empty() {
            "The list of objects comes with the Bloodlines SDK (SDKBinaries\\vampire.fgd), which is not in this game folder."
        } else {
            "No object has all these words in its name or description."
        };
        list = list.child(empty(k, "Nothing found", body));
    }

    let mut about = col().w(250.0).h_full().padding(16.0).gap(8.0);
    if let Some(class) = chosen {
        about = about
            .child(heading(k, class_name(&class.name)))
            .child(muted(k, class.name.clone()).color(k.c.text_faint).truncate());
        let plain = COMMON.iter().find(|c| c.0 == class.name).map(|c| c.2);
        let long = class.help.trim_start_matches("[VTMB]").trim();
        about = about.child(hint(k, plain.unwrap_or(long).to_owned()));
        if !class.inputs.is_empty() {
            let names: Vec<&str> = class.inputs.iter().map(|i| i.name.as_str()).take(12).collect();
            about = about.child(muted(k, "Can be told to").pt(6.0)).child(hint(k, names.join(", ")));
        }
    }
    let class = chosen.map(|c| c.name.clone());
    let body = col()
        .w_full()
        .h_full()
        .child(el().w_full().px(16.0).pb(8.0).child(search))
        .child(line(k))
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(groups)
                .child(el().w(1.0).h_full().fill(k.c.border_weak))
                .child(col().grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(theme::scrolling(k, "add-list", list)))
                .child(el().w(1.0).h_full().fill(k.c.border_weak))
                .child(about),
        );
    rune_kit::Dialog::new("add-object", "Add to the map")
        .open(true)
        .on_close(close)
        .width(800.0)
        .height(600.0)
        .body_padded(false)
        .body_scrollable(false)
        .child(body)
        .footer(footer([button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)), button(k, "Add", ButtonVariant::Contrast, class.is_none(), move |s, _: &mut Tx| {
            if let Some(class) = &class {
                s.add_object(class);
            }
        })]))
        .build(k, layer);
}
