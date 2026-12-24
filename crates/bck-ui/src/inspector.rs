//! The right panel: what is selected, and its properties.

use bck_formats::connection::Connection;
use bck_formats::fgd::{Property, ValueKind};
use bck_project::{SceneEntity, SceneEntityId, format_vec3, parse_vec3};
use rune::{Color, El, Key, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, Kit, Select, SelectAppearance, SelectOption, TextInput, glyphs,
};

use crate::EditorState;
use crate::commands::Command;
use crate::connection_dialog::ConnectionEdit;
use crate::dialogs::Dialog;
use crate::pick_dialog::{FileKind, For, PickFile};
use crate::state::LeftTab;
use crate::theme::{self, PAD, TRASH, heading, hint, icon_button, kind_dot, line, muted, plural};

const LABEL_WIDTH: f32 = 112.0;
const AXES: [(&str, &str); 3] = [("X", ""), ("Y", ""), ("Z", "")];
const TURNS: [(&str, &str); 3] = [("P", "Pitch: up and down"), ("Y", "Yaw: left and right"), ("R", "Roll: tilting sideways")];

/// Which value is being typed into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropTarget {
    pub key: String,
    /// The pair's place in the entity, when one entity is selected.
    pub index: Option<usize>,
    /// One number of a position or rotation.
    pub part: Option<usize>,
}

#[derive(Clone)]
pub struct PropEdit {
    ids: Vec<SceneEntityId>,
    pub target: PropTarget,
    pub text: TextEdit,
    before: String,
}

impl PropEdit {
    pub fn is_changed(&self) -> bool {
        self.text.text.trim() != self.before
    }
}

/// The new property being added.
const NEW_KEY: &str = "\0new";

impl EditorState {
    pub fn edit_property(&mut self, target: PropTarget, value: &str) {
        self.commit_property();
        let mut text = EditorState::edit_new(value);
        text.focused = true;
        self.prop = Some(PropEdit {
            ids: self.scene.selection().to_vec(),
            target,
            text,
            before: value.to_owned(),
        });
    }

    /// Writes the typed value into the selected entities.
    pub fn commit_property(&mut self) {
        let Some(edit) = self.prop.take() else { return };
        let value = edit.text.text.trim().to_owned();
        if value == edit.before {
            return;
        }
        let target = edit.target;
        if target.key == NEW_KEY {
            // `key value` or only a key
            let (key, value) = value.split_once([' ', '=']).unwrap_or((&value, ""));
            for id in edit.ids {
                self.scene.add_property(id, key, value.trim());
            }
            return;
        }
        let Some(part) = target.part else {
            self.scene.set_property(&edit.ids, &target.key, &value, target.index);
            return;
        };
        let Ok(number) = value.replace(',', ".").parse::<f32>() else { return };
        let key = target.key.clone();
        self.scene.edit(format!("Set {key}"), &edit.ids, |ent| {
            let mut v = ent.get(&key).and_then(parse_vec3).unwrap_or_default();
            v[part] = number;
            ent.set(&key, format_vec3(v, 4));
        });
    }
}

fn field_key(t: &PropTarget) -> String {
    format!("prop-{}-{:?}-{:?}", t.key, t.index, t.part)
}

pub fn view(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let content = if let Some(doc) = s.front_doc() {
        doc.side_view(s, k, layer)
    } else if s.left_tab == LeftTab::Files && s.files.selected.is_some() {
        crate::files_panel::details(s, k)
    } else {
        entity_view(s, k, layer)
    };
    theme::scrolling(k, "inspector-scroll", content.w_full().padding(PAD).gap(10.0))
}

/// Shown above the other properties, in their own way.
const BASICS: [&str; 4] = ["classname", "targetname", "origin", "angles"];

fn entity_view(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let picked: Vec<&SceneEntity> = s.scene.selection().iter().filter_map(|id| s.scene.get(*id)).collect();
    let Some(active) = picked.last().copied() else {
        let body = if s.scene.loaded_map.is_some() {
            "Click something in the 3D view or in the list on the left. Shift+click adds more, dragging a box takes everything in it."
        } else {
            "Its properties will be here."
        };
        let act = |command: Command, icon, words: &str| {
            row()
                .key(format!("side-{command:?}"))
                .role("button")
                .label(words)
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.md)
                .hover(k.c.hover)
                .on_press(move |s: &mut EditorState, tx: &mut Tx| command.run(s, tx))
                .child(theme::glyph(icon, 14.0, theme::accent()))
                .child(text(words.to_owned()).font(k.ty.ui_compact).color(k.c.text_base))
                .child(el().grow(1.0))
                .child(muted(k, command.keys()).color(k.c.text_faint))
        };
        let mut out = col().child(heading(k, "Nothing selected")).child(hint(k, body));
        if Command::Add.enabled(s) {
            let ways = col()
                .w_full()
                .child(act(Command::Add, &theme::BOX, "Add an object"))
                .child(act(Command::AddCharacter, &theme::PERSON, "Add a character"))
                .child(act(Command::ImportModel, &glyphs::FILE, "Import a model"))
                .child(act(Command::CheckMap, &glyphs::CIRCLE_CHECK, "Check the map for mistakes"));
            out = out.child(line(k)).child(ways);
        }
        return out;
    };
    let one = picked.len() == 1;
    let class = s.defs.get(&active.classname).filter(|_| picked.iter().all(|e| e.classname == active.classname));
    let title = if one && active.name.is_empty() { s.plain_name(&active.classname) } else if one { active.label().to_owned() } else { plural(picked.len(), "object") };
    let about = if one && active.name.is_empty() { active.classname.clone() } else if one { s.plain_name(&active.classname) } else { classes(&picked) };
    let button = |command: Command, glyph, help: &str| {
        icon_button(k, &format!("do-{command:?}"), glyph, help, move |s, tx| command.run(s, tx))
    };
    let head = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(kind_dot(active.kind()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).truncate())
                .child(muted(k, about).truncate()),
        )
        .child(button(Command::Frame, &glyphs::FIT, "Go to it (F)"))
        .child(button(Command::Duplicate, &glyphs::COPY, "Duplicate (Shift+D)"))
        .child(button(Command::Delete, &TRASH, "Delete (X)"));

    let mut body = col().child(head).child(line(k));
    if let Some(id) = s.scene.selected().filter(|_| one && crate::character::is_character(active)) {
        body = body.child(crate::character::faces(s));
        if !s.show_all_properties {
            return body.child(crate::character::view(s, k, id, active, layer)).child(line(k)).child(connections(s, k, id, active));
        }
    }
    let mut basics = col().w_full().gap(3.0);
    if one {
        let class_help = class.map(|c| c.help.clone()).unwrap_or_default();
        let name_help = "What scripts and other objects call it".to_owned();
        basics = basics
            .child(value_row(s, k, "Name", &name_help, active, "targetname", None))
            .child(value_row(s, k, "Class", &class_help, active, "classname", None));
    }
    if active.get("origin").is_some() {
        basics = basics.child(vector_row(s, k, "Position", active, "origin"));
    }
    if active.get("angles").is_some() {
        basics = basics.child(vector_row(s, k, "Rotation", active, "angles"));
    }
    body = body.child(basics.key("basics"));

    let baked = ["light", "light_spot", "light_environment"];
    if picked.iter().any(|e| baked.iter().any(|b| b.eq_ignore_ascii_case(&e.classname)) && e.is_modified()) {
        body = body.child(hint(k, "This light is baked into the map: changing or adding one makes no difference in the game. A light_dynamic shines right away."));
    }

    // What this object says, apart from outputs. `None` as place: every selected one has the key.
    let mut entries: Vec<(&str, Option<usize>, &str)> = Vec::new();
    let is_output = |i: usize, key: &str| {
        active.connections().any(|c| c.0 == i) || class.is_some_and(|c| c.output(key).is_some())
    };
    for (i, (key, value)) in active.properties.iter().enumerate() {
        let repeated = entries.iter().any(|e| e.0.eq_ignore_ascii_case(key));
        let basic = BASICS.iter().any(|b| b.eq_ignore_ascii_case(key));
        let shared = one || (!repeated && picked.iter().all(|e| e.get(key).is_some()));
        if shared && !is_output(i, key) && (!basic || repeated) {
            entries.push((key, one.then_some(i), value));
        }
    }
    let definition = |key: &str| class.and_then(|c| c.property(key));
    let usual = |e: &(&str, Option<usize>, &str)| {
        definition(e.0).is_some_and(|p| is_usual(p, e.2)) && !picked.iter().any(|ent| changed(ent, e.0))
    };
    let (usual, special): (Vec<_>, Vec<_>) = entries.into_iter().partition(usual);
    if !special.is_empty() {
        let mut list = col().w_full().gap(3.0);
        for (key, index, _) in special {
            list = list.child(property_row(s, k, active, key, index, definition(key), layer).key(format!("row-{key}-{index:?}")));
        }
        body = body.child(line(k).key("line-special")).child(list.key("special"));
    }
    let absent: Vec<&Property> = class
        .map(|c| c.properties.iter().filter(|p| active.get(&p.key).is_none()).collect())
        .unwrap_or_default();
    let absent: Vec<&Property> =
        absent.into_iter().filter(|p| !BASICS.iter().any(|b| b.eq_ignore_ascii_case(&p.key))).collect();
    let rest = usual.len() + absent.len();
    body = body.child(line(k).key("line-rest"));
    if rest > 0 {
        body = body.child(fold(s, k, rest));
        if s.show_usual {
            let mut list = col().w_full().gap(3.0);
            for (key, index, _) in usual {
                list = list.child(property_row(s, k, active, key, index, definition(key), layer).key(format!("row-{key}-{index:?}")));
            }
            for p in absent {
                list = list.child(property_row(s, k, active, &p.key, None, Some(p), layer).key(format!("row-{}", p.key)));
            }
            body = body.child(list.key("usual"));
        }
    }
    if s.show_usual || rest == 0 {
        body = body.child(add_row(s, k));
    }
    match s.scene.selected().filter(|_| one) {
        Some(id) => body.child(line(k).key("line-connections")).child(connections(s, k, id, active).key("connections")),
        None => body,
    }
}

/// Whether a value is the one the object would have anyway.
pub fn is_usual(p: &Property, value: &str) -> bool {
    let default = match &p.kind {
        ValueKind::Flags(flags) => &flags.iter().filter(|f| f.2).map(|f| f.0).sum::<u32>().to_string(),
        _ => &p.default,
    };
    let same_number = || Some(value.trim().parse::<f64>().ok()? == default.trim().parse::<f64>().ok()?);
    value.trim().eq_ignore_ascii_case(default.trim())
        || same_number() == Some(true)
        || (default.is_empty() && matches!(value.trim(), "" | "0" | "None" | "0 0 0" | "0 0 0 0"))
}

fn fold(s: &EditorState, k: &Kit, n: usize) -> El {
    let arrow = if s.show_usual { &glyphs::TRIANGLE_DOWN } else { &glyphs::TRIANGLE_RIGHT };
    row()
        .key("fold-usual")
        .w_full()
        .h(24.0)
        .gap(6.0)
        .center_y()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .on_press(|s: &mut EditorState| s.show_usual = !s.show_usual)
        .child(theme::glyph(arrow, 10.0, k.c.icon_muted))
        .child(muted(k, format!("{} more with the usual value", n)))
}

fn classes(picked: &[&SceneEntity]) -> String {
    let mut names: Vec<&str> = picked.iter().map(|e| e.classname.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    names.join(", ")
}

/// The text field in place of a value while it is edited.
fn field(s: &EditorState, k: &Kit, target: &PropTarget) -> Option<El> {
    let edit = s.prop.as_ref().filter(|e| e.target == *target)?;
    let mine = target.clone();
    let key = field_key(target);
    Some(
        TextInput::new(&edit.text)
            .width(None)
            .height(24.0)
            .label("Value")
            .text_style(k.ty.small)
            .on_edit_opt(|s: &mut EditorState| s.prop.as_mut().map(|e| &mut e.text))
            .on_submit(|s: &mut EditorState, _| s.commit_property())
            .on_key(|s: &mut EditorState, ev, _| {
                if ev.key == Key::Escape {
                    s.prop = None;
                    return true;
                }
                false
            })
            .on_focus_change(move |s: &mut EditorState, focused, _: &mut Tx| {
                if !focused && s.prop.as_ref().is_some_and(|e| e.target == mine) {
                    s.commit_property();
                }
            })
            .build(k)
            .key(key),
    )
}

/// A value that becomes a text field when clicked.
pub(crate) fn cell(s: &EditorState, k: &Kit, target: PropTarget, shown: String, value: String) -> El {
    if let Some(field) = field(s, k, &target) {
        return el().grow(1.0).flex_basis(0.0).min_w(0.0).child(field);
    }
    let faint = shown.is_empty() || value.is_empty() || shown.starts_with("(different");
    let label = if shown.is_empty() { "-".to_owned() } else { shown };
    let long = label.len() > 20 || label != value;
    let cell = el().key(format!("cell-{}", field_key(&target)));
    let cell = if long { cell.help(value.clone()) } else { cell };
    theme::well(k, cell)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h(24.0)
        .px(6.0)
        .center_y()
        .on_press(move |s: &mut EditorState| s.edit_property(target.clone(), &value))
        .child(text(label).font(k.ty.small).color(if faint { k.c.text_faint } else { k.c.text_base }).truncate())
}

/// The value all selected entities have, or a note that they differ.
fn common(s: &EditorState, key: &str, index: Option<usize>, active: &SceneEntity) -> (String, String) {
    let own = match index {
        Some(i) => active.properties.get(i).map_or("", |p| &p.1),
        None => active.get(key).unwrap_or(""),
    };
    let same = s.scene.selection().iter().filter_map(|id| s.scene.get(*id)).all(|e| index.is_some() || e.get(key).unwrap_or("") == own);
    (if same { own.to_owned() } else { "(different)".into() }, own.to_owned())
}

pub(crate) fn property_label(k: &Kit, label: &str, help: &str, changed: bool) -> El {
    let color = if changed { k.c.warning.fg } else { k.c.text_muted };
    let l = text(label.to_owned()).font(k.ty.small).color(color).truncate();
    let out = el().w(LABEL_WIDTH).shrink().min_w(60.0).child(l);
    if help.is_empty() { out } else { out.help(help.to_owned()) }
}

/// The label of a property from the definitions, with everything there is to say about it.
fn described(k: &Kit, key: &str, p: Option<&Property>, changed: bool) -> El {
    let Some(p) = p else { return property_label(k, key, key, changed) };
    if key.eq_ignore_ascii_case("spawnflags") {
        return property_label(k, "Options", "Switches of this kind of object (spawnflags)", changed);
    }
    let help = p.help.trim_start_matches("[VTMB]").trim();
    let help = if help.is_empty() { format!("{} ({key})", p.label) } else { format!("{} ({key})\n{help}", p.label) };
    property_label(k, &p.label, &help, changed)
}

/// Whether the pair differs from what was loaded or saved last.
fn changed(ent: &SceneEntity, key: &str) -> bool {
    let all = |list: &[(String, String)]| -> Vec<String> {
        list.iter().filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.clone()).collect()
    };
    ent.original_properties.as_ref().is_some_and(|o| all(o) != all(&ent.properties))
}

fn value_row(s: &EditorState, k: &Kit, label: &str, help: &str, ent: &SceneEntity, key: &str, index: Option<usize>) -> El {
    let (shown, value) = common(s, key, index, ent);
    let target = PropTarget { key: key.to_owned(), index, part: None };
    row()
        .w_full()
        .center_y()
        .gap(4.0)
        .child(property_label(k, label, help, changed(ent, key)))
        .child(cell(s, k, target, shown, value))
}

/// One property, edited the way its definition asks for.
fn property_row(
    s: &EditorState,
    k: &'static Kit,
    ent: &SceneEntity,
    key: &str,
    index: Option<usize>,
    p: Option<&Property>,
    layer: &mut Vec<El>,
) -> El {
    let (mut shown, mut value) = common(s, key, index, ent);
    let absent = ent.get(key).is_none();
    if let Some(p) = p.filter(|p| absent && matches!(p.kind, ValueKind::Choices(_))) {
        shown = p.default.clone();
        value = p.default.clone();
    }
    let target = PropTarget { key: key.to_owned(), index, part: None };
    let mut label = described(k, key, p, changed(ent, key));
    if let (Some(index), Some(id)) = (index, s.scene.selected()) {
        // over the label's end, so that every value is as wide as the next
        let button = el().pin(None, Some(-2.0), Some(0.0), None).radius(k.radius.sm).child(remove_button(k, id, index));
        label = label.child(button);
    }
    let typing = s.prop.as_ref().is_some_and(|e| e.target == target);
    let plain = |shown: String| cell(s, k, target.clone(), shown, value.clone());
    let file = p.and_then(|p| FileKind::of(key, &p.kind)).filter(|_| !typing);
    if file.is_some() && shown == value {
        shown = value.rsplit(['/', '\\']).next().unwrap_or_default().to_owned(); // the whole path is in the tooltip
    }
    let editor = match p.map(|p| &p.kind) {
        Some(ValueKind::Choices(list)) if !typing && file.is_none() && shown == value => choice(s, k, &target, list, &value, layer),
        Some(ValueKind::Flags(flags)) if !typing && shown == value => return flag_rows(s, k, label, &target, flags, &value),
        Some(ValueKind::Color) if !typing => {
            let mut parts = value.split_whitespace().map(|n| n.parse::<f32>().unwrap_or(0.0) / 255.0);
            let mut next = || parts.next().unwrap_or(0.0).clamp(0.0, 1.0);
            let color = Color { r: next(), g: next(), b: next(), a: 1.0 };
            let swatch = el().size(16.0, 16.0).radius(3.0).fill(color).border(1.0, k.c.border_base);
            row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(6.0).center_y().child(swatch).child(plain(shown))
        }
        Some(ValueKind::Target) if !typing && !value.is_empty() => {
            let from = s.scene.selected();
            let found = from.map(|id| s.scene.called(&value, id)).unwrap_or_default();
            let mut out = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).center_y().child(plain(shown));
            if !found.is_empty() {
                out = out.child(go_to(k, &format!("target-{key}"), &value, found));
            }
            out
        }
        _ if absent && !typing => {
            let default = p.map(|p| p.default.clone()).filter(|d| !d.is_empty()).unwrap_or_else(|| "not set".into());
            plain(default)
        }
        _ => plain(shown),
    };
    let mut line = row().w_full().center_y().gap(4.0).hover_group().child(label).child(editor);
    if let Some(kind) = file {
        let path = kind.path(&value);
        if EditorState::can_open(&path) && s.vfs.get(&path).is_some() {
            let (glyph, help) = match kind {
                FileKind::Sound => (&theme::PLAY, format!("Play {path}")),
                _ => (&glyphs::ARROW_RIGHT, format!("Open {path}")),
            };
            line = line.child(icon_button(k, &format!("open-{key}"), glyph, &help, move |s, _| s.open(&path)));
        }
        let (target, value) = (target.clone(), value.clone());
        line = line.child(icon_button(k, &format!("pick-{key}"), &glyphs::FOLDER, "Choose from the game's files", move |s, _| {
            s.commit_property();
            s.dialog = Some(Dialog::Pick(PickFile::new(kind, For::Objects(s.scene.selection().to_vec(), target.clone()), &value)));
        }));
    }
    line
}

/// A value from a list. "Other…" at its end leads to the text field.
fn choice(s: &EditorState, k: &'static Kit, target: &PropTarget, list: &[(String, String)], value: &str, layer: &mut Vec<El>) -> El {
    const OTHER: &str = "\0other";
    let at = list.iter().find(|c| c.0.eq_ignore_ascii_case(value));
    let is_file = |v: &str| v.contains('/');
    let label = |v: &str, l: &str| if is_file(v) { v.rsplit('/').next().unwrap_or(v).to_owned() } else { l.to_owned() };
    let shown = at.map_or_else(|| label(value, value), |c| label(&c.0, &c.1));
    let shown = if shown.is_empty() { "not set".to_owned() } else { shown };
    let key = field_key(target);
    let open = s.open_choice.as_deref() == Some(&key);
    if !open {
        let key = key.clone();
        return theme::well(k, row())
            .key(format!("choice-{key}"))
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .h(24.0)
            .px(6.0)
            .gap(4.0)
            .center_y()
            .on_press(move |s: &mut EditorState| {
                s.commit_property();
                s.open_choice = Some(key.clone());
            })
            .child(text(shown).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
            .child(theme::glyph(&glyphs::CHEVRON_DOWN, 12.0, k.c.icon_faint));
    }
    let options = list
        .iter()
        .map(|(v, l)| SelectOption::new(v.clone(), label(v, l)))
        .chain([SelectOption::new(OTHER, "Other…")]);
    let (target, value) = (target.clone(), value.to_owned());
    let select = Select::options(format!("choice-{key}"), options)
        .label("Value")
        .current(at.map(|c| c.0.as_str()))
        .current_label(Some(shown))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Small)
        .fill()
        .max_height(320.0)
        .open(true)
        .on_toggle(|s: &mut EditorState| s.open_choice = None)
        .on_close(|s: &mut EditorState| s.open_choice = None)
        .on_choose(move |s: &mut EditorState, picked, _| {
            s.open_choice = None;
            if picked == OTHER {
                s.edit_property(target.clone(), &value);
            } else {
                let ids = s.scene.selection().to_vec();
                s.scene.set_property(&ids, &target.key, picked, target.index);
            }
        })
        .build(k, layer);
    el().grow(1.0).flex_basis(0.0).min_w(0.0).child(select)
}

fn flag_rows(s: &EditorState, k: &'static Kit, label: El, target: &PropTarget, flags: &[(u32, String, bool)], value: &str) -> El {
    let now: u32 = value.trim().parse().unwrap_or(0);
    let mut list = col().w_full().gap(4.0).pt(2.0).pb(4.0);
    for (bit, name, _) in flags {
        let (bit, target) = (*bit, target.clone());
        list = list.child(
            Checkbox::new(now & bit != 0)
                // the description is the text that breaks into lines
                .label(name.clone())
                .hide_label()
                .description(name.clone())
                .on_toggle(move |s: &mut EditorState| {
                    let ids = s.scene.selection().to_vec();
                    let value = (now ^ bit).to_string();
                    s.scene.set_property(&ids, &target.key, &value, target.index);
                })
                .build(k)
                .w_full()
                .key(format!("flag-{bit}")),
        );
    }
    let _ = s;
    col().w_full().pt(4.0).child(label.w_full()).child(list)
}

fn go_to(k: &Kit, key: &str, name: &str, ids: Vec<SceneEntityId>) -> El {
    icon_button(k, &format!("goto-{key}"), &glyphs::ARROW_RIGHT, &format!("Go to {name}"), move |s, _| {
        s.select(ids.iter().copied());
        s.go_to_selection();
    })
}

fn remove_button(k: &Kit, id: SceneEntityId, index: usize) -> El {
    icon_button(k, &format!("remove-{index}"), &glyphs::MINUS, "Remove", move |s, _| {
        s.prop = None;
        s.scene.remove_property(id, index);
    })
    .group_opacity(0.0, 1.0)
}

fn vector_row(s: &EditorState, k: &Kit, label: &str, ent: &SceneEntity, key: &str) -> El {
    let own = ent.get(key).and_then(parse_vec3).unwrap_or_default();
    let others: Vec<_> = s
        .scene
        .selection()
        .iter()
        .filter_map(|id| s.scene.get(*id))
        .map(|e| e.get(key).and_then(parse_vec3).unwrap_or_default())
        .collect();
    let mut line = row().w_full().center_y().gap(4.0).child(property_label(k, label, "", changed(ent, key)).w(58.0));
    let turning = key == "angles";
    for (part, (axis, help)) in if turning { TURNS } else { AXES }.into_iter().enumerate() {
        let number = format!("{:.1}", own[part]);
        let number = number.trim_end_matches('0').trim_end_matches('.').to_owned();
        let same = others.iter().all(|o| (o[part] - own[part]).abs() < 0.005);
        let shown = if same { number.clone() } else { "…".into() };
        let target = PropTarget { key: key.to_owned(), index: None, part: Some(part) };
        let hue = if turning { k.c.text_faint } else { [k.c.danger.fg, k.c.success.fg, k.c.info.fg][part] };
        line = line
            .child(text(axis).font(k.ty.text_xsmall_medium).color(hue).help(help))
            .child(cell(s, k, target, shown, number));
    }
    line
}

/// What the object sets off, and what sets it off.
fn connections(s: &EditorState, k: &'static Kit, id: SceneEntityId, ent: &SceneEntity) -> El {
    let add = icon_button(k, "add-connection", &glyphs::PLUS, "Add a connection", move |s, _| {
        s.commit_property();
        s.dialog = Some(Dialog::Connection(ConnectionEdit::new(id, None, "", Connection::new())));
    });
    let mut body = col().w_full().gap(6.0).child(
        row().w_full().center_y().child(heading(k, "Connections")).child(el().grow(1.0)).child(add),
    );
    let mut any = false;
    for (index, when, c) in ent.connections() {
        any = true;
        let found = s.scene.called(&c.target, id);
        let lost = !c.target.is_empty() && !c.target.starts_with('!') && found.is_empty();
        let mut head = row().w_full().center_y().hover_group().child(muted(k, crate::words::event(when)).truncate().help(when.to_owned())).child(el().grow(1.0));
        if !found.is_empty() {
            head = head.child(go_to(k, &index.to_string(), &c.target, found));
        }
        head = head.child(remove_button(k, id, index));
        let (when, edit) = (when.to_owned(), c.clone());
        let mut card = col()
            .key(format!("connection-row-{index}"))
            .w_full()
            .padding(6.0)
            .gap(2.0)
            .radius(k.radius.sm)
            .fill(k.c.layer_01)
            .hover(k.c.hover)
            .on_press(move |s: &mut EditorState| {
                s.commit_property();
                s.dialog = Some(Dialog::Connection(ConnectionEdit::new(id, Some(index), &when, edit.clone())));
            })
            .child(text(crate::steps::connection_in_words(s.catalog.as_deref(), &c)).font(k.ty.small).color(k.c.text_base).wrap_anywhere());
        if lost {
            card = card.child(text(format!("Nothing here is called {}", c.target)).font(k.ty.small).color(k.c.warning.fg).wrap_anywhere());
        }
        body = body.child(col().key(format!("connection-{index}")).w_full().child(head).child(card));
    }
    if !any && s.set_off_by.is_empty() {
        body = body.child(hint(k, "Make other objects react to this one: + adds the first reaction."));
    }
    if !s.set_off_by.is_empty() {
        body = body.child(muted(k, "Set off by").pt(4.0));
        for (n, (other, when)) in s.set_off_by.iter().enumerate().take(40) {
            let Some(from) = s.scene.get(*other) else { continue };
            let other = *other;
            body = body.child(
                theme::list_row(k, false)
                    .key(format!("source-{n}"))
                    .on_press(move |s: &mut EditorState| {
                        s.select([other]);
                        s.go_to_selection();
                    })
                    .child(kind_dot(from.kind()))
                    .child(text(from.label().to_owned()).font(k.ty.small).color(k.c.text_base).truncate())
                    .child(muted(k, crate::words::event(when).to_lowercase()).truncate()),
            );
        }
    }
    body
}

fn add_row(s: &EditorState, k: &Kit) -> El {
    let target = PropTarget { key: NEW_KEY.into(), index: None, part: None };
    if let Some(field) = field(s, k, &target) {
        return col().w_full().gap(4.0).child(field).child(hint(k, "Type the name, a space, then the value. Enter adds it."));
    }
    row().child(
        Button::new("Add property")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut EditorState| s.edit_property(target.clone(), ""))
            .build(k)
            .key("add-property"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usual_values_are_recognized_in_other_spellings() {
        let p = |default: &str| Property {
            key: "x".into(),
            label: String::new(),
            kind: ValueKind::Text,
            default: default.into(),
            help: String::new(),
        };
        assert!(is_usual(&p("1.0"), "1") && is_usual(&p("Neutral"), "neutral") && is_usual(&p(""), "0"));
        assert!(!is_usual(&p("1.0"), "2") && !is_usual(&p(""), "a") && !is_usual(&p("5"), ""));
    }
}
