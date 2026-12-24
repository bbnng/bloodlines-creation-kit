//! The items of the game: weapons, armor, books and everything else, each as a form in plain
//! words, with its model, who sells it and where it is. It is a face of the items' data files.

use std::borrow::Cow;
use std::collections::HashSet;

use bck_formats::keyvalues::Node;
use bck_project::catalog::Entry;
use bck_project::effects::{CARRIED, Effect, Effects, PROTECTION, TRAITS, WORN, effects_of, name_for, worn_models};
use bck_project::item_form::{Input, ItemKind, Part, Slot, attack_name, is_nothing, slots};
use bck_project::{DataFile, Found, TextSort, item_class_of};
use rune::{El, GrowthSpec, Pixels, SurfaceFit, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl, TextArea, TextInput, glyphs};

use crate::EditorState;
use crate::data_doc::{DataDoc, VENDORS, merchants};
use crate::dialogs::Dialog;
use crate::docs::Doc;
use crate::pick_dialog::{FileKind, For, PickFile};
use crate::steps::dropdown;
use crate::theme::{self, PAD, heading, hint, icon_button, line, list_row, muted};

/// So many places are listed; the search has all of them.
const PLACES: usize = 40;
/// The two sorts of effects of an item.
const LISTS: [&str; 2] = [WORN, CARRIED];

/// What the item window keeps for an item's file.
pub struct ItemPane {
    /// The tab's name.
    pub title: String,
    class: String,
    kind: ItemKind,
    /// Show the file's entries instead, as for any other data file.
    pub as_entries: bool,
    fields: Vec<(Slot, TextEdit)>,
    /// The field with something the game cannot use, and why.
    wrong: Option<(usize, String)>,
    /// What it does while it is worn, and while it is carried.
    effects: [Vec<(Effect, TextEdit)>; 2],
    known: Effects,
    /// The model beside the form, by its label.
    shown: Option<String>,
    /// The player in this armor, a man and a woman, and for which protection that is.
    worn: Option<(i32, [String; 2])>,
    /// The small picture, its name and how much of the texture it is.
    picture: (String, Option<[u32; 2]>, Option<Pixels>),
    sold_by: Vec<String>,
    places: Vec<Found>,
    /// The catalog, texts and merchants all this is from.
    from: Option<(u64, u64, u64)>,
}

fn item_node(file: &DataFile) -> Option<(usize, &Node)> {
    file.nodes().iter().enumerate().find(|(_, n)| n.is_block())
}

impl ItemPane {
    /// The fields in it.
    pub fn texts(&self) -> impl Iterator<Item = &TextEdit> {
        self.fields.iter().map(|f| &f.1).chain(self.effects.iter().flatten().map(|e| &e.1))
    }

    pub fn has_picture(&self) -> bool {
        self.fields.iter().any(|f| f.0.field.id == "picture")
    }

    pub fn new(path: &str, file: &DataFile) -> Option<Self> {
        let class = item_class_of(path)?;
        item_node(file)?;
        Some(Self {
            title: class.clone(),
            kind: ItemKind::of(&class, file.nodes()),
            class,
            as_entries: false,
            fields: Vec::new(),
            wrong: None,
            effects: Default::default(),
            known: Effects::new(),
            shown: None,
            worn: None,
            picture: Default::default(),
            sold_by: Vec::new(),
            places: Vec::new(),
            from: None,
        })
    }

    fn field(&self, id: &str) -> Option<&TextEdit> {
        self.fields.iter().find(|f| f.0.field.id == id).map(|f| &f.1)
    }

    /// The models of the item, by what they are for.
    fn models(&self) -> Vec<(String, String)> {
        let fields = self.fields.iter().filter(|(s, _)| s.field.input == Input::Model);
        let (ammo, own): (Vec<_>, Vec<_>) = fields.partition(|(s, _)| s.part == Part::Ammo);
        let ammo = ammo.iter().map(|(_, e)| ("The magazine".to_owned(), e.text.clone()));
        let mut out: Vec<(String, String)> = own.iter().map(|(s, e)| (s.field.label.to_owned(), e.text.clone())).chain(ammo).collect();
        if let Some((_, [man, woman])) = &self.worn {
            out.extend([("On a man".into(), man.clone()), ("On a woman".into(), woman.clone())]);
        }
        out.retain(|(_, path)| !path.is_empty() && !is_nothing(path));
        out
    }

    fn shown(&self) -> Option<(String, String)> {
        let models = self.models();
        let chosen = models.iter().find(|m| Some(&m.0) == self.shown.as_ref());
        chosen.or(models.first()).cloned()
    }

    fn protection(&self) -> Option<i32> {
        (self.kind == ItemKind::Armor).then(|| self.effects[0].iter().filter(|e| e.0.what.eq_ignore_ascii_case(PROTECTION)).filter_map(|e| e.0.points()).sum())
    }
}

impl DataDoc {
    /// Fills the form of the item window from the file.
    pub(crate) fn fill_item(&mut self) {
        if let Some(pane) = &mut self.item {
            pane.fields.clear();
            pane.effects = Default::default();
            pane.wrong = None;
        }
        self.item_again(None);
    }

    /// Brings the form up to date; what is being typed into field `typed` stays as it is.
    fn item_again(&mut self, typed: Option<usize>) {
        let Self { file, item: Some(pane), .. } = self else { return };
        let mut old = std::mem::take(&mut pane.fields);
        let typed = typed.and_then(|i| old.get(i)).map(|f| (f.0.part, f.0.field.id));
        let one = |slot: Slot| {
            let value = slot.value(file);
            let own = (slot.part, slot.field.id);
            let before = old.iter().position(|(s, e)| (s.part, s.field.id) == own && (typed == Some(own) || e.text == value));
            let edit = before.map_or_else(|| TextEdit::new(value), |i| old.swap_remove(i).1);
            (slot, edit)
        };
        pane.fields = slots(pane.kind, file).into_iter().map(one).collect();
        for (list, key) in pane.effects.iter_mut().zip(LISTS) {
            let now = effects_of(item_node(file).and_then(|(_, n)| n.get(key)).unwrap_or_default(), &pane.known);
            if list.iter().map(|e| &e.0).ne(&now) {
                *list = now.into_iter().map(|e| (e.points().map(|n| n.to_string()).unwrap_or_default(), e)).map(|(n, e)| (e, TextEdit::new(n))).collect();
            }
        }
        pane.title = pane.field("name").map(|n| n.text.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| pane.class.clone());
    }

    fn item_typed(&mut self, i: usize) {
        let Some((slot, edit)) = self.item.as_ref().and_then(|p| p.fields.get(i)) else { return };
        let (slot, value) = (slot.clone(), edit.text.clone());
        let wrong = slot.problem(&value).or_else(|| {
            let typing = vec![usize::MAX, 200 + i];
            (!self.edit(Some(typing), |file| slot.set(file, &value))).then(|| self.problem.take().unwrap_or_default())
        });
        if let Some(pane) = &mut self.item {
            pane.wrong = wrong.map(|w| (i, w));
        }
        self.item_again(Some(i));
    }

    /// Sets a value that is chosen, not typed, as one step.
    fn item_set(&mut self, i: usize, value: &str) {
        let Some(slot) = self.item.as_ref().and_then(|p| p.fields.get(i)).map(|f| f.0.clone()) else { return };
        self.edit(None, |file| slot.set(file, value));
        self.item_again(None);
    }

    /// Writes the effects of a list; `typing` is the row whose number is typed.
    fn effects_changed(&mut self, list: usize, effects: Vec<Effect>, typing: Option<usize>) {
        let Some(pane) = &self.item else { return };
        let name = name_for(&effects, &pane.known);
        let Some(block) = item_node(&self.file).map(|n| n.0) else { return };
        let done = self.edit(typing.map(|i| vec![usize::MAX, 300 + list, i]), |file| file.set(&[block], LISTS[list], name?.as_deref()));
        if done && let Some(pane) = &mut self.item {
            // the rows keep what is typed
            for (row, new) in pane.effects[list].iter_mut().zip(&effects).filter(|_| typing.is_some()) {
                row.0 = new.clone();
            }
        }
        self.item_again(None);
    }

    /// Takes over new models as one step.
    pub fn new_look(&mut self, models: &[(bck_import::Role, String)], picture: Option<&str>) {
        let Some(block) = item_node(&self.file).map(|n| n.0) else { return };
        let mut new: Vec<(Vec<usize>, &str, String)> = models.iter().map(|(role, path)| (vec![block], role.key(), path.clone())).collect();
        for (sprite, ending) in [("weapon", "_sel"), ("weapon_s", "")] {
            let place = ["SpriteData", sprite, "640"].iter().try_fold(vec![block], |at, key| {
                let i = self.file.at(&at)?.children().iter().position(|n| n.is_block() && n.named(key))?;
                Some([at, vec![i]].concat())
            });
            if let (Some(at), Some(name)) = (place, picture) {
                new.extend([("file", format!("{name}{ending}")), ("x", "0".into()), ("y", "0".into()), ("width", "100".into()), ("height", "64".into())].map(|(k, v)| (at.clone(), k, v)));
            }
        }
        new.retain(|(at, key, value)| self.file.at(at).and_then(|n| n.get(key)) != Some(value));
        if !new.is_empty() {
            self.edit(None, |file| new.iter().try_for_each(|(at, key, value)| file.set(at, key, Some(value))));
            self.item_again(None);
        }
        if let Some(pane) = &mut self.item {
            pane.picture = Default::default(); // the same name may have another picture now
        }
    }

    fn effects_now(&self, list: usize) -> Vec<Effect> {
        self.item.as_ref().map(|p| p.effects[list].iter().map(|e| e.0.clone()).collect()).unwrap_or_default()
    }

    fn effect_typed(&mut self, list: usize, at: usize) {
        let Some(edit) = self.item.as_ref().and_then(|p| p.effects[list].get(at)).map(|e| e.1.text.trim().to_owned()) else { return };
        let Ok(amount) = edit.strip_prefix('+').unwrap_or(&edit).parse::<i32>() else { return };
        let mut effects = self.effects_now(list);
        effects[at] = Effect::new(&effects[at].what.clone(), amount.clamp(-99, 99));
        self.effects_changed(list, effects, Some(at));
    }

    /// The model that the item window wants to show.
    pub fn shown_model(&self) -> Option<String> {
        let of_item = self.item.as_ref().filter(|p| !p.as_entries).and_then(|p| p.shown()).map(|m| m.1);
        of_item.or_else(|| self.outfit().map(|o| o.1))
    }
}

fn front(s: &mut EditorState) -> Option<&mut DataDoc> {
    match s.front_doc_mut()? {
        Doc::Data(d) if d.item.is_some() => Some(d),
        _ => None,
    }
}

fn pane(s: &mut EditorState) -> Option<&mut ItemPane> {
    front(s)?.item.as_deref_mut()
}

fn with_front(f: impl Fn(&mut DataDoc) + 'static) -> impl Fn(&mut EditorState, &mut Tx) + 'static {
    move |s, _| {
        if let Some(d) = front(s) {
            f(d);
        }
    }
}

/// Takes over a file chosen for a field of the item in front.
pub fn picked(s: &mut EditorState, field: usize, value: &str) {
    if let Some(d) = front(s) {
        let label = d.item.as_ref().and_then(|p| p.fields.get(field)).map(|f| f.0.field.label.to_owned());
        d.item_set(field, value);
        if let Some(pane) = &mut d.item {
            pane.shown = label;
        }
    }
    s.refresh();
}

// ------------------------------------------------------------------------------ the editor

impl EditorState {
    /// Opens the item window where it was, or with the first item.
    pub fn open_items(&mut self) {
        let open = self.docs.iter().position(|d| item_class_of(d.path()).is_some());
        if let Some(at) = open {
            self.front = Some(at);
            return;
        }
        self.need_catalog();
        let first = self.catalog.as_deref().and_then(|c| {
            let of = |i: &&Entry| (c.item_kinds.get(&i.value).copied().unwrap_or(ItemKind::Other), i.name.to_lowercase());
            c.items.iter().min_by_key(of).map(|i| i.value.clone())
        });
        if let Some(class) = first {
            self.open_item(&class);
        }
    }

    pub fn open_item(&mut self, class: &str) {
        self.commit_property();
        let path = format!("vdata/items/{class}.txt");
        let path = self.vfs.get(&path).map_or(path, |e| e.path.clone());
        // it takes the place of one that was only looked at
        let left = self.front.filter(|f| {
            let d = &self.docs[*f];
            item_class_of(d.path()).is_some() && !d.path().eq_ignore_ascii_case(&path) && d.changes() == 0 && !d.can_undo()
        });
        let shown = pane(self).and_then(|p| p.shown.clone());
        self.open_doc(&path);
        if let Some(pane) = pane(self) {
            pane.as_entries = false;
            pane.shown = shown;
        }
        if let Some(at) = left.filter(|_| self.front_doc().is_some_and(|d| d.path().eq_ignore_ascii_case(&path))) {
            self.close_doc(at);
        }
    }

    /// Looks up what the item window says about other files.
    pub fn refresh_items(&mut self) -> bool {
        let goods = self.docs.iter().find_map(|d| match d {
            Doc::Data(d) if d.path.eq_ignore_ascii_case(VENDORS) => Some(d),
            _ => None,
        });
        let from = (self.catalog_number, self.texts_number, goods.map_or(0, |d| d.edits + 1));
        let Some(Doc::Data(d)) = self.front.and_then(|f| self.docs.get(f)) else { return false };
        let Some(pane) = &d.item else { return false };
        let mut changed = false;
        if pane.from != Some(from) {
            let class = pane.class.clone();
            let sells = |nodes: &[Node]| merchants(nodes, &class).into_iter().filter(|m| m.2).map(|m| m.1).collect::<Vec<_>>();
            let sold_by = match goods {
                Some(d) => sells(d.file().nodes()),
                None => bck_project::load_data(&self.vfs, VENDORS).map(|f| sells(f.nodes())).unwrap_or_default(),
            };
            let texts = self.texts.clone();
            // not its own file, nor lists of translations
            let elsewhere = |f: &Found| texts.as_deref().is_some_and(|t| {
                let path = t.files[f.file].path.to_ascii_lowercase();
                t.files[f.file].sort != TextSort::Data || (path.starts_with("vdata/system/") && path != VENDORS)
            });
            let mut places: Vec<Found> = texts.as_deref().map(|t| t.find(&class, true, 500)).unwrap_or_default();
            places.retain(elsewhere);
            // a list that names it often is one place
            let data = |f: &Found| texts.as_deref().is_some_and(|t| t.files[f.file].sort == TextSort::Data);
            places.dedup_by(|a, b| a.file == b.file && data(a));
            // and so is a line of a conversation, or a function
            let mut seen = HashSet::new();
            places.retain(|f| texts.as_deref().is_some_and(|t| match t.files[f.file].sort {
                TextSort::Dialogue => seen.insert((f.file, t.place(*f).to_string())),
                TextSort::Script => t.function(*f).is_none_or(|name| seen.insert((f.file, name.to_owned()))),
                _ => true,
            }));
            let effects = self.catalog.as_deref().map(|c| c.effects.clone()).unwrap_or_default();
            if let Some(d) = front(self) {
                if let Some(pane) = &mut d.item {
                    (pane.from, pane.sold_by, pane.places) = (Some(from), sold_by, places);
                    pane.known = effects;
                }
                d.item_again(None);
            }
            changed = true;
        }
        let vfs = self.vfs.clone();
        let Some(pane) = self::pane(self) else { return changed };
        let protection = pane.protection();
        if pane.worn.as_ref().map(|w| w.0) != protection {
            pane.worn = protection.and_then(|n| Some((n, worn_models(&vfs, n)?)));
            changed |= pane.worn.is_some();
        }
        let slot = pane.fields.iter().find(|f| f.0.field.id == "picture");
        let (name, slot) = slot.map(|f| (f.1.text.clone(), f.0.clone())).unzip();
        let (name, size) = (name.unwrap_or_default(), slot.and_then(|s| s.picture_size(front(self)?.file())));
        let Some(pane) = self::pane(self) else { return changed };
        if pane.picture.0 != name || pane.picture.1 != size {
            let pixels = crate::preview::texture(&vfs, &name, size);
            pane.picture = (name, size, pixels);
            changed = true;
        }
        changed
    }
}

// --------------------------------------------------------------------------------- the view

/// The middle of the window: all items, and the chosen one as a form.
pub fn view(doc: &DataDoc, pane: &ItemPane, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let faces = SegmentedControl::new(&["Item", "File"], Some(usize::from(pane.as_entries)))
        .label("How the item is shown")
        .segment_size(68.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(p) = self::pane(s) {
                p.as_entries = i == 1;
            }
        })
        .build(theme::switch_kit())
        .key("item-faces");
    let top = row().w_full().px(PAD).py(8.0).gap(12.0).center_y();
    if pane.as_entries {
        let bar = top.child(hint(k, "The file as it is, for what the item window does not show.").grow(1.0).min_w(0.0)).child(faces);
        return col().w_full().h_full().child(bar).child(line(k)).child(el().w_full().grow(1.0).min_h(0.0).child(crate::data_doc::entries_view(doc, k)));
    }
    let search = theme::search(&s.item_search, "Search items").on_edit(|s: &mut EditorState| &mut s.item_search).build(k).key("item-search");
    let class = pane.class.clone();
    let new = Button::new("New item like this…")
        .control_size(ControlSize::Small)
        .help("Makes an item of your own that starts as a copy of this one")
        .on_press(move |s: &mut EditorState, _: &mut Tx| s.dialog = Some(Dialog::new_item(s, &class)));
    let top = top
        .child(el().w(236.0).child(search))
        .child(new.build(k).key("new-item-like"))
        .child(el().grow(1.0))
        .child(faces);
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().w(260.0).h_full().child(item_list(pane, s, k)))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(col().key("item-side").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(theme::scrolling(k, &format!("form-{}", pane.class), form(doc, pane, s, k, layer))));
    col().key("items").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

fn item_list(pane: &ItemPane, s: &EditorState, k: &'static Kit) -> El {
    let Some(catalog) = s.catalog.as_deref() else { return theme::empty(k, "Reading the items…", "") };
    let words = s.item_search.text.to_lowercase();
    let changed: Vec<(&str, &str)> = s
        .docs
        .iter()
        .filter_map(|d| match d {
            Doc::Data(d) if d.changes() > 0 => d.item.as_ref().map(|p| (p.class.as_str(), p.title.as_str())),
            _ => None,
        })
        .collect();
    let mut items: Vec<(ItemKind, String, &str, bool)> = Vec::new();
    for i in &catalog.items {
        let now = changed.iter().find(|c| c.0 == i.value);
        let name = now.map_or(i.name.as_str(), |c| c.1).replace(['\r', '\n'], " ").replace("\\\"", "\"");
        let all = format!("{} {}", name.to_lowercase(), i.value);
        if words.split_whitespace().all(|w| all.contains(w)) {
            items.push((catalog.item_kinds.get(&i.value).copied().unwrap_or(ItemKind::Other), name, &i.value, now.is_some()));
        }
    }
    items.sort_by(|a, b| (a.0, a.1.to_lowercase(), a.2).cmp(&(b.0, b.1.to_lowercase(), b.2)));
    if items.is_empty() {
        return theme::empty(k, "Nothing found", "No item has all these words in its name.");
    }
    // no class: a heading, with how many follow
    let mut rows: Vec<(String, String, Option<bool>)> = Vec::new();
    for group in items.chunk_by(|a, b| a.0 == b.0) {
        rows.push((group[0].0.label().to_owned(), group.len().to_string(), None));
        rows.extend(group.iter().map(|i| (i.2.to_owned(), i.1.clone(), Some(i.3))));
    }
    let keys: Vec<String> = rows.iter().map(|r| format!("{}-{}", if r.2.is_some() { "item" } else { "kind" }, r.0)).collect();
    let chosen = pane.class.clone();
    let list = col()
        .key("item-rows")
        .w_full()
        .padding(8.0)
        .growth(GrowthSpec::default())
        .virtual_selected_row(Some(&format!("item-{chosen}")))
        .reveal_selected(true)
        .virtual_rows(
            rows.len(),
            theme::ROW,
            move |_: &EditorState, i| Cow::Owned(keys.get(i).cloned().unwrap_or_default()),
            move |_: &EditorState, i| match rows.get(i) {
                Some((class, name, Some(changed))) => {
                    let own = class.clone();
                    list_row(k, *class == chosen)
                        .help(class.clone())
                        .on_press(move |s: &mut EditorState| s.open_item(&own))
                        .child(text(name.clone()).font(k.ty.ui_compact).color(if *changed { k.c.warning.fg } else { k.c.text_base }).truncate().grow(1.0).min_w(0.0))
                }
                Some((kind, count, None)) => {
                    let count = muted(k, count.clone()).color(k.c.text_faint);
                    row().w_full().h(theme::ROW).px(8.0).center_y().child(muted(k, kind.clone())).child(el().grow(1.0)).child(count)
                }
                None => el(),
            },
        );
    theme::scrolling(k, "item-list", list)
}

pub(crate) fn half(e: El) -> El {
    e.grow(1.0).flex_basis(0.0).min_w(0.0)
}

/// A part of the form with its heading.
pub(crate) fn section(k: &Kit, title: &str) -> El {
    col().w_full().gap(10.0).child(heading(k, title))
}

/// The fields of a part: small ones share a line, the others have one of their own.
fn part(pane: &ItemPane, part: Part, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> Vec<El> {
    let mut out = Vec::new();
    // a switch has no name above it: beside a field that has one it stands as low as that field
    let mut waiting: Option<(El, bool)> = None;
    let low = |e: El, switch: bool, other: bool| if switch && !other { col().w_full().gap(4.0).child(muted(k, " ")).child(e) } else { e };
    let alone = |e: El| row().w_full().gap(12.0).child(half(e)).child(half(el()));
    for (i, (slot, edit)) in pane.fields.iter().enumerate().filter(|(_, f)| f.0.part == part) {
        let field = field_view(pane, i, slot, edit, s, k, layer);
        let small = matches!(slot.field.input, Input::Whole(_) | Input::Decimal | Input::Choice(_) | Input::Switch);
        let switch = matches!(slot.field.input, Input::Switch);
        match (small, waiting.take()) {
            (true, None) => waiting = Some((field, switch)),
            // their words stand beside them: two lines where there is no room for both
            (true, Some((first, true))) if switch => {
                let wide = |e: El| e.grow(1.0).flex_basis(200.0).min_w(0.0);
                out.push(row().w_full().gap(4.0).flex_wrap().child(wide(first)).child(wide(field)));
            }
            (true, Some((first, other))) => {
                let (first, field) = (low(first, other, switch), low(field, switch, other));
                out.push(row().w_full().gap(12.0).child(half(first)).child(half(field)));
            }
            (false, first) => {
                out.extend(first.map(|f| alone(f.0)));
                out.push(field);
            }
        }
    }
    out.extend(waiting.map(|f| alone(f.0)));
    out
}

fn field_view(pane: &ItemPane, i: usize, slot: &Slot, edit: &TextEdit, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let f = slot.field;
    let key = match slot.part {
        Part::Attack(n) => format!("item-{}-{n}", f.id),
        _ => format!("item-{}", f.id),
    };
    let wrong = pane.wrong.as_ref().filter(|w| w.0 == i).map(|w| &w.1);
    let label = muted(k, f.label).truncate().help(f.help);
    let input = match f.input {
        Input::Text => TextArea::new(edit)
            .label(f.label)
            .width(None)
            .auto_grow(2, 10)
            .on_edit_opt(move |s: &mut EditorState| Some(&mut self::pane(s)?.fields.get_mut(i)?.1))
            .on_change(with_front(move |d| d.item_typed(i)))
            .build(k)
            .key(key),
        Input::Line | Input::Whole(_) | Input::Decimal => TextInput::new(edit)
            .label(f.label)
            .placeholder(if f.id == "sells_for" { "As much as the price" } else { f.usual })
            .width(None)
            .invalid(wrong.is_some())
            .on_edit_opt(move |s: &mut EditorState| Some(&mut self::pane(s)?.fields.get_mut(i)?.1))
            .on_change(with_front(move |d| d.item_typed(i)))
            .build(k)
            .key(key),
        Input::Switch => {
            let on = if edit.text.is_empty() { f.usual == "1" } else { edit.text != "0" };
            let toggle = Checkbox::new(on)
                .label(f.label)
                .on_toggle(move |s: &mut EditorState| {
                    if let Some(d) = front(s) {
                        d.item_set(i, if on { "0" } else { "1" });
                    }
                })
                .build(k)
                .key(key);
            return row().h(30.0).center_y().help(f.help).child(toggle);
        }
        Input::Choice(list) if list.iter().map(|c| c.1.len()).sum::<usize>() <= 15 => {
            let names: Vec<&str> = list.iter().map(|c| c.1).collect();
            SegmentedControl::new(&names, list.iter().position(|c| c.0.eq_ignore_ascii_case(&edit.text)))
                .label(f.label)
                .width(None)
                .on_pick(move |s: &mut EditorState, n, _| {
                    if let Some(d) = front(s) {
                        d.item_set(i, list[n].0);
                    }
                })
                .build(theme::switch_kit())
                .key(key)
        }
        Input::Choice(list) => {
            let now = list.iter().find(|c| c.0.eq_ignore_ascii_case(&edit.text)).map_or(edit.text.as_str(), |c| c.1);
            let set = move |s: &mut EditorState, v: &str| {
                if let Some(d) = front(s) {
                    d.item_set(i, v);
                }
            };
            let options = || list.iter().map(|c| (c.0.to_owned(), c.1.to_owned(), String::new())).collect();
            row().w_full().child(dropdown(s, k, key, f.label, now.to_owned(), Some(&edit.text), options, set, layer).h(32.0))
        }
        Input::Model | Input::Picture => return file_row(pane, i, slot, edit, key, k),
    };
    let mut out = col().w_full().gap(4.0).child(label).child(input);
    if let Some(wrong) = wrong {
        out = out.child(text(wrong.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    }
    out
}

/// A model or picture: its name shows it, the folder chooses another.
fn file_row(pane: &ItemPane, i: usize, slot: &Slot, edit: &TextEdit, key: String, k: &'static Kit) -> El {
    let f = slot.field;
    let (kind, value) = (if f.input == Input::Model { FileKind::Model } else { FileKind::Picture }, edit.text.clone());
    let none = value.is_empty() || is_nothing(&value);
    let name = if none { "None".to_owned() } else { value.rsplit('/').next().unwrap_or(&value).to_owned() };
    let label = if slot.part == Part::Ammo { "The magazine" } else { f.label };
    let shown = kind == FileKind::Model && pane.shown().is_some_and(|m| m.0 == label);
    let mut button = row()
        .key(key.clone())
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h(28.0)
        .px(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(if shown { theme::chosen() } else { k.c.layer_01 })
        .child(text(name).font(k.ty.small).color(if none { k.c.text_faint } else { k.c.text_base }).truncate());
    if !none && kind == FileKind::Model {
        button = button.hover(k.c.hover).help(format!("{value}\nClick to see it")).on_press(move |s: &mut EditorState| {
            if let Some(p) = self::pane(s) {
                p.shown = Some(label.to_owned());
            }
        });
    } else if !none {
        button = button.help(value.clone());
    }
    let pick = icon_button(k, &format!("{key}-pick"), &glyphs::FOLDER, "Choose another", move |s, _| {
        s.dialog = Some(Dialog::Pick(PickFile::new(kind, For::Item(i), &value)));
    });
    row().w_full().gap(8.0).center_y().child(muted(k, label).help(f.help).w(170.0)).child(button).child(pick)
}

fn form(doc: &DataDoc, pane: &ItemPane, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let mut out = col().key(format!("item-form-{}", pane.class)).w_full().max_w(760.0).padding(16.0).gap(20.0);
    let own = part(pane, Part::Item, s, k, layer);
    out = out.child(col().w_full().gap(10.0).children(own));
    let mut n = 0;
    while let Some(slot) = pane.fields.iter().map(|f| &f.0).find(|s| s.part == Part::Attack(n)) {
        let mut attack = section(k, attack_name(doc.file(), slot)).children(part(pane, Part::Attack(n), s, k, layer));
        let number = |id: &str| pane.fields.iter().find(|f| f.0.part == Part::Attack(n) && f.0.field.id == id)?.1.text.trim().parse::<u32>().ok();
        if let (Some(power), Some(damage), skill) = (number("power"), number("damage"), number("skill").unwrap_or(1)) {
            let most = power.saturating_mul(damage);
            attack = attack.child(hint(k, format!("With a skill of {skill}: {power} x {damage} = {most} damage, less what the target soaks.")));
        }
        out = out.child(line(k)).child(attack);
        n += 1;
    }
    let ammo = part(pane, Part::Ammo, s, k, layer);
    if !ammo.is_empty() {
        out = out.child(line(k)).child(section(k, "Ammunition").children(ammo));
    }
    let worn = match pane.kind {
        ItemKind::Armor => Some("While it is worn"),
        kind if kind.is_weapon() => Some("While it is in hand"),
        _ => None,
    };
    if let Some(title) = worn {
        out = out.child(line(k)).child(effects(pane, 0, title, s, k, layer));
    }
    out = out.child(line(k)).child(effects(pane, 1, "While it is carried", s, k, layer));
    let looks = part(pane, Part::Looks, s, k, layer);
    if !looks.is_empty() {
        let mut look = section(k, "Looks").child(col().w_full().gap(4.0).children(looks));
        if pane.kind != ItemKind::Armor && !pane.models().is_empty() {
            look = look.child(own_look(&doc.path, k));
        }
        out = out.child(line(k)).child(look);
    }
    if let Some(problem) = &doc.problem {
        out = out.child(text(problem.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    }
    out
}

/// The way out to Blender and back.
fn own_look(path: &str, k: &'static Kit) -> El {
    let small = |label: &str, help: &str| Button::new(label).variant(ButtonVariant::Neutral).control_size(ControlSize::Small).help(help);
    let (item, saved) = (path.to_owned(), path.to_owned());
    let own = small("Own model…", "Puts a model from Blender in the place of all of these, held the same way").on_press(move |s: &mut EditorState, tx: &mut Tx| {
        crate::look_dialog::choose_look(s, tx, item.clone());
    });
    let save = small("Save for Blender…", "Saves the model this item has in the game, to change it or to measure a new one by it").on_press(move |s: &mut EditorState, tx: &mut Tx| {
        crate::look_dialog::choose_place(s, tx, crate::look_dialog::Export::Item(saved.clone()));
    });
    row().w_full().gap(6.0).child(own.build(k).key("own-look")).child(save.build(k).key("save-look"))
}

/// What the item does for whoever has it.
fn effects(pane: &ItemPane, list: usize, title: &str, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let mut out = section(k, title);
    let options = || TRAITS.iter().map(|t| (t.0.to_owned(), t.1.to_owned(), String::new())).collect();
    for (at, (effect, edit)) in pane.effects[list].iter().enumerate() {
        let set = move |s: &mut EditorState, what: &str| {
            if let Some(d) = front(s) {
                let mut effects = d.effects_now(list);
                effects[at].what = what.to_owned();
                d.effects_changed(list, effects, None);
            }
        };
        let drop = dropdown(s, k, format!("effect-{list}-{at}"), "What changes", effect.label(), Some(&effect.what), options, set, layer);
        let amount = match effect.points() {
            Some(_) => TextInput::new(edit)
                .label("By how much")
                .width(Some(64.0))
                .height(24.0)
                .on_edit_opt(move |s: &mut EditorState| self::pane(s).and_then(|p| Some(&mut p.effects[list].get_mut(at)?.1)))
                .on_change(with_front(move |d| d.effect_typed(list, at)))
                .build(k)
                .key(format!("effect-amount-{list}-{at}")),
            None => muted(k, effect.change.clone()),
        };
        let remove = icon_button(k, &format!("effect-remove-{list}-{at}"), &theme::TRASH, "Remove", with_front(move |d| {
            let mut effects = d.effects_now(list);
            effects.remove(at);
            d.effects_changed(list, effects, None);
        }));
        out = out.child(row().w_full().gap(8.0).center_y().child(drop).child(amount).child(remove));
    }
    let add = move |s: &mut EditorState, what: &str| {
        if let Some(d) = front(s) {
            let mut effects = d.effects_now(list);
            effects.push(Effect::new(what, 1));
            d.effects_changed(list, effects, None);
        }
    };
    let words = if pane.effects[list].is_empty() { "Add an effect…" } else { "Add another…" };
    let new = dropdown(s, k, format!("effect-new-{list}"), "What changes", words.into(), None, options, add, layer);
    out = out.child(row().w_full().gap(8.0).child(half(new)).child(half(el())));
    match pane.protection().filter(|_| list == 0) {
        Some(n) => out.child(hint(k, format!("Protection goes from 0 to 5 and also decides how the player looks: each clan has six outfits (Tools > Player's outfits), this is number {}.", n.clamp(0, 5)))),
        None => out,
    }
}

/// The right panel: the model, who sells the item, and where it is.
pub fn side_view(_: &DataDoc, pane: &ItemPane, s: &EditorState, k: &'static Kit) -> El {
    let class = pane.class.clone();
    let mut head = row().w_full().gap(10.0).center_y();
    if let Some(pixels) = &pane.picture.2 {
        head = head.child(el().size(56.0, 36.0).radius(k.radius.sm).pixels_fit(pixels, SurfaceFit::Fit));
    }
    let words = col().grow(1.0).min_w(0.0).child(heading(k, pane.title.clone())).child(text(class.clone()).font(k.ty.small).color(k.c.text_muted).selectable(true).truncate());
    let mut out = col().child(head.child(words)).child(line(k));
    if s.map().is_some() {
        let own = class.clone();
        let put = Button::new("Put into the map").variant(ButtonVariant::Neutral).control_size(ControlSize::Small).help("It lies where the camera looks").on_press(move |s: &mut EditorState, _: &mut Tx| s.place_item(&own));
        out = out.child(row().w_full().child(put.build(k).key("item-into-map")));
    }
    let models = pane.models();
    if let Some((label, _)) = pane.shown() {
        out = out.child(crate::preview::view(s, k));
        let mut chips = row().w_full().gap(2.0).flex_wrap();
        for (name, _) in models.iter().filter(|_| models.len() > 1) {
            let own = name.clone();
            chips = chips.child(theme::chip(k, name, *name == label, move |s, _| {
                if let Some(p) = self::pane(s) {
                    p.shown = Some(own.clone());
                }
            }));
        }
        out = out.child(chips);
    }
    let item = class.clone();
    let sell = Button::new("Sell it…").variant(ButtonVariant::Neutral).control_size(ControlSize::Small).on_press(move |s: &mut EditorState, _: &mut Tx| s.choose_merchant(&item));
    let mut sold = col().w_full().gap(2.0).child(row().w_full().center_y().child(muted(k, "Sold by")).child(el().grow(1.0)).child(sell.build(k).key("sell-item")));
    for merchant in &pane.sold_by {
        let name = merchant.clone();
        sold = sold.child(
            list_row(k, false)
                .key(format!("sold-by-{merchant}"))
                .on_press(move |s: &mut EditorState| { s.open_shop(&name); })
                .child(text(merchant.clone()).font(k.ty.ui_compact).color(k.c.text_base).truncate()),
        );
    }
    if pane.sold_by.is_empty() {
        sold = sold.child(hint(k, "Nobody."));
    }
    out = out.child(line(k)).child(sold).child(line(k));
    let mut places = col().w_full().gap(2.0).child(muted(k, "Where it is, and what asks for it"));
    match s.texts.as_deref() {
        None => places = places.child(hint(k, "Looking through the game…")),
        Some(_) if pane.places.is_empty() => places = places.child(hint(k, "Nowhere yet. Put it into a map, sell it, or let a conversation give it.")),
        Some(texts) => {
            for (i, found) in pane.places.iter().take(PLACES).enumerate() {
                places = places.child(crate::quests::place_card(s, k, texts, *found, format!("item-place-{i}")));
            }
            if pane.places.len() > PLACES {
                let item = class.clone();
                places = places.child(theme::chip(k, &format!("All {}…", pane.places.len()), false, move |s, _| s.find_in_game(Some(&item))));
            }
        }
    }
    out.child(places).child(line(k)).child(hint(k, format!("To try it, type in the game's console: give {class}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_vfs::VirtualFs;

    fn doc() -> DataDoc {
        let root = std::env::temp_dir().join(format!("bck-ui-items-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Vampire/vdata/items")).unwrap();
        let file = "WeaponData\n{\n\t\"printname\" \"Knife\"\n\t\"item_type\" \"weapon_melee\"\n\t\"item_worth\" \"15\"\n\tActivation\n\t{\n\t\t\"BaseLethality\" \"7\"\n\t\t\"Dmg\" \"2 Lethal x\"\n\t}\n}\n";
        let path = "vdata/items/item_w_knife.txt";
        std::fs::write(root.join("Vampire").join(path), file).unwrap();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let file = bck_project::load_data(&vfs, path).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        DataDoc::new(path.into(), file)
    }

    fn at(d: &DataDoc, id: &str) -> usize {
        d.item.as_ref().unwrap().fields.iter().position(|f| f.0.field.id == id).unwrap()
    }

    fn typed(d: &mut DataDoc, id: &str, value: &str) {
        let i = at(d, id);
        d.item.as_mut().unwrap().fields[i].1 = TextEdit::new(value);
        d.item_typed(i);
    }

    #[test]
    fn the_form_is_filled_in_and_taken_back() {
        let mut d = doc();
        let before = d.text().to_owned();
        assert_eq!(d.title(), Some("Knife"));
        for name in ["K", "Kn", "Knives \"X\""] {
            typed(&mut d, "name", name);
        }
        assert_eq!((d.title(), d.changes()), (Some("Knives \"X\""), 1));
        // an empty price takes its line out, and the attack below moves up
        typed(&mut d, "price", "");
        typed(&mut d, "power", "12");
        typed(&mut d, "damage", "4");
        assert!(d.text().contains("\"12\"") && d.text().contains("4 Lethal x") && !d.text().contains("item_worth"));
        let good = d.text().to_owned();
        typed(&mut d, "power", "1x");
        assert!(d.text() == good && d.item.as_ref().unwrap().wrong.is_some());
        typed(&mut d, "price", "30");

        d.effects_changed(1, vec![Effect::new("Wits", 1)], None);
        d.item.as_mut().unwrap().effects[1][0].1 = TextEdit::new("-");
        d.effect_typed(1, 0); // half a number changes nothing
        d.item.as_mut().unwrap().effects[1][0].1 = TextEdit::new("-2");
        d.effect_typed(1, 0);
        assert!(d.text().contains("\"equip_effect\"\t\"Item (Wits -2)\""), "{}", d.text());
        d.effects_changed(1, Vec::new(), None);
        assert!(!d.text().contains("equip_effect"));
        d.undo_or_redo(true);
        assert_eq!(d.effects_now(1), [Effect::new("Wits", -2)]);
        while d.can_undo() {
            d.undo_or_redo(true);
        }
        assert_eq!((d.text(), d.title()), (before.as_str(), Some("Knife")));
        assert_eq!(d.item.as_ref().unwrap().fields[at(&d, "price")].1.text, "15");
    }
}
