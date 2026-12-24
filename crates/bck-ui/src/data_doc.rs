//! Data files: items, quests, merchants, stats. The blocks as a tree, the chosen one as a form.

use std::borrow::Cow;
use std::collections::HashSet;

use bck_formats::keyvalues::{Node, changed_places, comment, with_entries, with_value, without};
use bck_project::effects::save_effects;
use bck_project::quests::save_rewards;
use bck_project::shops::{goods_entry, shop_entry};
use bck_project::{DataFile, ExportReport, block_title, save_data, value_problem};
use bck_vfs::VirtualFs;
use rune::{El, GrowthSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ControlSize, Kit, TextArea, TextInput, glyphs};

use crate::EditorState;
use crate::dialogs::Dialog;
use crate::docs::Doc;
use crate::items::ItemPane;
use crate::outfit_window::OutfitPane;
use crate::quests::QuestPane;
use crate::shop_window::ShopPane;
use crate::stat_window::StatPane;
use crate::state::Tone;
use crate::theme::{self, PAD, heading, hint, icon_button, line, list_row, muted, plural};

/// The way to an entry: its place among its neighbours, level by level.
pub type Place = Vec<usize>;

/// More values than this in one form are picked one by one in the tree.
const FORM: usize = 60;
const UNDO_STEPS: usize = 200;

struct Step {
    text: String,
    selected: Place,
    open: HashSet<Place>,
}

pub struct DataDoc {
    pub path: String,
    pub(crate) file: DataFile,
    pub(crate) selected: Place,
    open: HashSet<Place>,
    pub search: TextEdit,
    /// The visible entries, and whether a search is what shows them.
    rows: Vec<Place>,
    pub(crate) changed: HashSet<Place>,
    /// The values in the right panel, each with its entry.
    fields: Vec<(Place, TextEdit)>,
    new_name: TextEdit,
    pub(crate) problem: Option<String>,
    /// The row to scroll to.
    reveal: Option<String>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The value typed into last: more typing there belongs to the same undo step.
    typing: Option<Place>,
    /// Undo steps at the last save, to count changes.
    saved_at: usize,
    /// The quest window, for a file with quests.
    pub(crate) quests: Option<QuestPane>,
    /// The item window, for an item's file.
    pub(crate) item: Option<Box<ItemPane>>,
    /// The window for characters' stats, for a file with them.
    pub(crate) stats: Option<StatPane>,
    /// The window for merchants, for the file with them.
    pub(crate) shops: Option<ShopPane>,
    /// The window for the player's outfits, for the file with the clans.
    pub(crate) outfits: Option<OutfitPane>,
    /// Counts the changes, also those taken back.
    pub(crate) edits: u64,
}

impl DataDoc {
    /// The field for a value that is being typed into.
    pub fn text_in_hand(&self) -> Option<&TextEdit> {
        let item = self.item.iter().flat_map(|p| p.texts());
        let quest = self.quests.iter().flat_map(|p| p.texts());
        let stats = self.stats.iter().flat_map(|p| p.texts());
        self.fields.iter().map(|f| &f.1).chain(item).chain(quest).chain(stats).find(|e| e.focused)
    }

    pub fn new(path: String, file: DataFile) -> Self {
        let mut doc = Self {
            quests: QuestPane::new(&path),
            item: ItemPane::new(&path, &file).map(Box::new),
            stats: StatPane::new(&path),
            shops: ShopPane::new(&path),
            outfits: OutfitPane::new(&path),
            edits: 0,
            path,
            file,
            selected: Vec::new(),
            open: HashSet::new(),
            search: TextEdit::default(),
            rows: Vec::new(),
            changed: HashSet::new(),
            fields: Vec::new(),
            new_name: TextEdit::default(),
            problem: None,
            reveal: None,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
            saved_at: 0,
        };
        // Open the outer block; a file with little in it opens completely.
        let first = doc.file.nodes().iter().position(Node::is_block).unwrap_or(0);
        doc.open.insert(vec![first]);
        let mut all = Vec::new();
        blocks(doc.file.nodes(), &mut Vec::new(), &mut all);
        let entries: usize = all.iter().filter_map(|p| doc.file.at(p)).map(|n| n.children().len()).sum();
        if entries <= 80 {
            doc.open.extend(all);
        }
        let shown = match (&doc.quests, &doc.stats) {
            (Some(_), _) => doc.select_quest(None, None),
            (_, Some(_)) => doc.select_sheet(None),
            _ if doc.outfits.is_some() => doc.select_clan(None),
            _ => doc.shops.is_some() && doc.select_shop(None),
        };
        if !shown {
            doc.select(vec![first]);
        }
        doc.refresh();
        doc
    }

    /// The tab's name, if it is not the file's.
    pub fn title(&self) -> Option<&str> {
        let quests = self.quests.as_ref().map(|p| &p.title);
        let title = quests.or(self.item.as_ref().map(|p| &p.title)).or(self.stats.as_ref().map(|p| &p.title)).or(self.shops.as_ref().map(|p| &p.title)).or(self.outfits.as_ref().map(|p| &p.title));
        title.map(String::as_str)
    }

    /// What its tab shows before the name.
    pub fn icon(&self) -> &'static rune::Icon {
        match self {
            _ if self.quests.is_some() => &theme::FLAG,
            _ if self.item.is_some() => &theme::BOX,
            _ if self.stats.is_some() => &theme::PERSON,
            _ if self.shops.is_some() => &theme::COINS,
            _ if self.outfits.is_some() => &theme::SHIRT,
            _ => &rune_kit::glyphs::FILE_TEXT,
        }
    }

    /// Whether it is an item with a small picture.
    pub fn has_picture(&self) -> bool {
        self.item.as_ref().is_some_and(|i| i.has_picture())
    }

    fn node(&self, place: &[usize]) -> Option<&Node> {
        self.file.at(place)
    }

    pub fn text(&self) -> &str {
        self.file.text()
    }

    pub fn restore(&mut self, text: &str) -> bool {
        let done = self.change(text.to_owned());
        self.select(self.selected.clone());
        self.refresh();
        done
    }

    pub fn changes(&self) -> usize {
        if self.file.is_changed() { self.undo.len().abs_diff(self.saved_at).max(1) } else { 0 }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn save(&mut self, vfs: &VirtualFs, folder: &str) -> Result<ExportReport, String> {
        let saved = self.changes();
        if self.item.is_some() {
            save_effects(vfs, self.file.nodes(), folder)?; // an item must not name one that nobody has
        }
        let mut report = save_data(vfs, &self.path, &mut self.file, folder)?;
        if self.quests.is_some() {
            save_rewards(vfs, self.file.nodes(), folder)?;
            report.notes.push("The game reads quests when it starts: if it is running, start it again.".into());
        }
        if self.outfits.is_some() {
            report.notes.push("The game reads the clans when it starts: if it is running, start it again.".into());
        }
        if self.stats.is_some() {
            report.notes.push("The game reads stats when it starts: if it is running, start it again.".into());
        }

        self.saved_at = self.undo.len();
        self.typing = None;
        self.changed.clear();
        Ok(ExportReport { saved, ..report })
    }

    pub(crate) fn select(&mut self, place: Place) {
        (0..place.len()).for_each(|n| {
            self.open.insert(place[..n].to_vec());
        });
        self.selected = place;
        self.typing = None;
        self.fill();
    }

    /// Selects the entry that stands at this place of the file.
    pub fn reveal(&mut self, at: usize) {
        let mut place = Vec::new();
        let mut list = self.file.nodes();
        while let Some(i) = list.iter().position(|n| n.outer.end > at) {
            place.push(i);
            if list[i].outer.start >= at || !list[i].is_block() {
                break;
            }
            list = list[i].children();
        }
        if let Some(pane) = &mut self.item {
            pane.as_entries = true;
        }
        if let Some(pane) = &mut self.stats {
            pane.as_entries = true;
        }
        if let Some(pane) = &mut self.shops {
            pane.as_entries = true;
        }
        if let Some(pane) = &mut self.outfits {
            pane.as_entries = true;
        }
        self.search = TextEdit::default();
        self.reveal = Some(format!("{place:?}"));
        self.select(place);
        self.refresh();
    }

    /// Fills the form with the selected value, or the selected block's own values.
    pub(crate) fn fill(&mut self) {
        self.problem = None;
        self.fields.clear();
        self.fill_quest();
        self.fill_item();
        self.fill_sheet();
        let Some(node) = self.file.at(&self.selected) else { return };
        if let Some(value) = node.as_text() {
            self.fields.push((self.selected.clone(), TextEdit::new(value)));
        } else {
            let values = node.children().iter().enumerate().filter_map(|(i, n)| Some((i, n.as_text()?)));
            self.fields = values.take(FORM).map(|(i, v)| ([&self.selected[..], &[i]].concat(), TextEdit::new(v))).collect();
        }
    }

    /// Lists the visible rows again.
    fn refresh(&mut self) {
        let search = self.search.text.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let mut rows = Vec::new();
        if words.is_empty() {
            open_rows(self.file.nodes(), &self.open, &mut Vec::new(), &mut rows);
        } else {
            found_rows(self.file.nodes(), &words, &mut Vec::new(), &mut rows);
        }
        self.rows = rows;
    }

    /// Puts in a new text for the file as one undo step.
    fn change(&mut self, text: String) -> bool {
        let step = Step { text: self.file.text().to_owned(), selected: self.selected.clone(), open: self.open.clone() };
        if let Err(e) = self.file.set_text(text) {
            self.problem = Some(e);
            return false;
        }
        self.undo.push(step);
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
            self.saved_at = self.saved_at.saturating_sub(1);
        }
        self.redo.clear();
        self.came_new();
        true
    }

    /// Brings up to date what depends on the text.
    fn came_new(&mut self) {
        self.edits += 1;
        self.changed = changed_places(self.file.saved_nodes(), self.file.nodes());
        if let Some(pane) = &mut self.quests {
            pane.told = false;
        }
        if let Some(pane) = &mut self.stats {
            pane.told = false;
        }
        self.refresh();
    }

    /// Changes the file. Typing on at the same place belongs to the same step.
    pub(crate) fn edit(&mut self, typing: Option<Place>, f: impl FnOnce(&mut DataFile) -> Result<(), String>) -> bool {
        let mut new = self.file.clone();
        self.problem = f(&mut new).err();
        if self.problem.is_some() || new.text() == self.file.text() {
            return self.problem.is_none();
        }
        let more = typing.is_some() && self.typing == typing;
        if !self.change(new.text().to_owned()) {
            return false;
        }
        if more {
            self.undo.pop(); // the step before the first letter stays
        }
        self.typing = typing;
        true
    }

    fn typed(&mut self, field: usize) {
        let Some((place, edit)) = self.fields.get(field) else { return };
        let (place, value) = (place.clone(), edit.text.clone());
        self.problem = value_problem(&value).map(str::to_owned);
        let Some(node) = self.node(&place) else { return };
        if self.problem.is_some() || node.as_text() == Some(&value) {
            return;
        }
        let text = with_value(self.file.text(), node, &value);
        let more = self.typing.as_ref() == Some(&place);
        if self.change(text) {
            if more {
                self.undo.pop(); // the step before the first letter stays
            }
            self.typing = Some(place);
        }
    }

    /// The block new entries go into: the selected one, or the one around the selected value.
    fn target(&self) -> Place {
        let mut place = self.selected.clone();
        if !self.node(&place).is_some_and(Node::is_block) {
            place.pop();
        }
        place
    }

    fn insert(&mut self, into: Place, new: Node) {
        let block = self.node(&into);
        let end = block.map_or(self.file.nodes().len(), |b| b.children().len());
        let text = with_entries(self.file.text(), block, into.len(), &[new]);
        if self.change(text) {
            self.select([into, vec![end]].concat());
            self.refresh();
        }
    }

    fn add(&mut self, block: bool) {
        let name = self.new_name.text.trim().to_owned();
        if name.is_empty() || name.contains(['"', '{', '}']) || name.starts_with(['+', '-', '@']) {
            self.problem = Some("Type a name for the new entry first; it cannot start with + - or @.".into());
            return;
        }
        let new = if block { Node::block(name, Vec::new()) } else { Node::text(name, "") };
        self.new_name = TextEdit::default();
        self.insert(self.target(), new);
        if let Some((_, edit)) = self.fields.first_mut().filter(|_| !block) {
            edit.focused = true;
        }
    }

    fn duplicate(&mut self) {
        if let Some(node) = self.node(&self.selected).cloned() {
            self.insert(self.selected[..self.selected.len() - 1].to_vec(), node);
        }
    }

    pub(crate) fn remove(&mut self) {
        let Some(node) = self.node(&self.selected) else { return };
        let text = without(self.file.text(), node);
        let gone = self.selected.clone();
        if !self.change(text) {
            return;
        }
        // What comes after it moves up by one.
        let level = gone.len() - 1;
        let moved = |mut p: Place| {
            if p.len() > level && p[..level] == gone[..level] {
                if p[level] == gone[level] {
                    return None;
                }
                p[level] -= usize::from(p[level] > gone[level]);
            }
            Some(p)
        };
        self.open = std::mem::take(&mut self.open).into_iter().filter_map(moved).collect();
        let next = if self.node(&gone).is_some() { gone } else { gone[..level].to_vec() };
        self.select(next);
        self.refresh();
    }

    pub fn undo_or_redo(&mut self, undo: bool) {
        let Some(step) = (if undo { self.undo.pop() } else { self.redo.pop() }) else { return };
        let now = Step { text: self.file.text().to_owned(), selected: self.selected.clone(), open: self.open.clone() };
        if undo { self.redo.push(now) } else { self.undo.push(now) };
        if self.file.set_text(step.text).is_ok() {
            self.open = step.open;
            self.select(step.selected);
            self.came_new();
        }
    }
}

pub use bck_project::shops::VENDORS;

/// The merchants in the file: their place, their name, and whether they sell the item.
pub fn merchants(nodes: &[Node], item: &str) -> Vec<(Place, String, bool)> {
    let mut out = Vec::new();
    for (i, data) in nodes.iter().enumerate().filter(|(_, n)| n.named("VendorData")) {
        for (j, vendor) in data.children().iter().enumerate().filter(|(_, n)| n.is_block() && n.named("Vendor")) {
            let sells = |n: &Node| n.get("InternalName").is_some_and(|i| i.eq_ignore_ascii_case(item)) && n.get("AmmoOnly") != Some("1");
            let name = vendor.get("Name").unwrap_or("(no name)").to_owned();
            out.push((vec![i, j], name, vendor.children().iter().any(sells)));
        }
    }
    out
}

/// Why a new merchant cannot have this name, if so.
pub fn merchant_problem(merchants: &[(Place, String, bool)], name: &str) -> Option<String> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)) {
        return Some("The name of a character in a map: a-z, 0-9, _ and -.".into());
    }
    merchants.iter().any(|m| m.1.eq_ignore_ascii_case(name)).then(|| format!("There is a merchant {name} already."))
}

fn goods(item: &str) -> Node {
    goods_entry(item, false, 0)
}

impl EditorState {
    /// Asks which merchant should sell an item.
    pub fn choose_merchant(&mut self, item: &str) {
        let open = self.docs.iter().find_map(|d| match d {
            Doc::Data(d) if d.path.eq_ignore_ascii_case(VENDORS) => Some(merchants(d.file.nodes(), item)),
            _ => None,
        });
        let found = open.map_or_else(|| bck_project::load_data(&self.vfs, VENDORS).map(|f| merchants(f.nodes(), item)), Ok);
        match found {
            Ok(merchants) => self.dialog = Some(Dialog::Sell { item: item.to_owned(), merchants, new: TextEdit::default() }),
            Err(e) => self.tell(Tone::Bad, "Cannot read the merchants", e),
        }
    }

    /// Adds an item to a merchant's goods, in the open file of merchants.
    pub fn sell_at(&mut self, place: Place, item: &str) {
        self.add_goods(place, item, goods(item));
    }

    /// Makes a merchant with this one item. The game finds the goods by the character's name.
    pub fn sell_at_new(&mut self, merchant: &str, item: &str) {
        let shop = shop_entry(merchant);
        let entries = shop.children().iter().cloned().chain([goods(item)]).collect();
        self.add_goods(vec![0], item, Node::block("Vendor", entries));
    }

    fn add_goods(&mut self, into: Place, item: &str, new: Node) {
        self.dialog = None;
        self.open_doc(VENDORS);
        let Some(doc) = front(self) else { return };
        doc.search = TextEdit::default();
        doc.insert(into, new);
        doc.reveal = Some(format!("{:?}", doc.selected));
        if let Some(pane) = &mut doc.shops {
            pane.as_entries = false;
        }
        self.tell(Tone::Good, format!("{item} is among the goods now"), "Save to put it into your mod. The price is item_worth in the item's own file.");
    }
}

fn blocks(nodes: &[Node], at: &mut Place, out: &mut Vec<Place>) {
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.is_block()) {
        at.push(i);
        out.push(at.clone());
        blocks(n.children(), at, out);
        at.pop();
    }
}

fn open_rows(nodes: &[Node], open: &HashSet<Place>, at: &mut Place, out: &mut Vec<Place>) {
    for (i, n) in nodes.iter().enumerate() {
        at.push(i);
        out.push(at.clone());
        if open.contains(at) {
            open_rows(n.children(), open, at, out);
        }
        at.pop();
    }
}

/// Entries whose name or value has all words, with the blocks around them.
fn found_rows(nodes: &[Node], words: &[&str], at: &mut Place, out: &mut Vec<Place>) {
    for (i, n) in nodes.iter().enumerate() {
        at.push(i);
        let before = out.len();
        out.push(at.clone());
        found_rows(n.children(), words, at, out);
        let hit = || {
            let all = format!("{} {}", n.key, n.as_text().unwrap_or_default()).to_lowercase();
            words.iter().all(|w| all.contains(w))
        };
        if out.len() == before + 1 && !hit() {
            out.pop();
        }
        at.pop();
    }
}

fn front(s: &mut EditorState) -> Option<&mut DataDoc> {
    match s.front_doc_mut()? {
        Doc::Data(d) => Some(d),
        _ => None,
    }
}

fn with_front(f: impl Fn(&mut DataDoc) + 'static) -> impl Fn(&mut EditorState, &mut Tx) + 'static {
    move |s, _| {
        if let Some(d) = front(s) {
            f(d);
        }
    }
}

pub fn view(doc: &DataDoc, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    match (&doc.quests, &doc.item) {
        (Some(pane), _) => crate::quests::view(doc, pane, s, k),
        (_, Some(pane)) => crate::items::view(doc, pane, s, k, layer),
        _ => match (&doc.stats, &doc.shops) {
            (Some(pane), _) => crate::stat_window::view(doc, pane, s, k),
            (_, Some(pane)) => crate::shop_window::view(doc, pane, s, k, layer),
            _ => doc.outfits.as_ref().map_or_else(|| entries_view(doc, k), |pane| crate::outfit_window::view(doc, pane, k)),
        },
    }
}

pub fn side_view(doc: &DataDoc, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    match (&doc.quests, &doc.item) {
        (Some(pane), _) if !pane.as_entries => crate::quests::side_view(doc, pane, s, k, layer),
        (_, Some(pane)) if !pane.as_entries => crate::items::side_view(doc, pane, s, k),
        _ => match (&doc.stats, &doc.shops) {
            (Some(pane), _) if !pane.as_entries => crate::stat_window::side_view(doc, pane, s, k),
            (_, Some(pane)) if !pane.as_entries => crate::shop_window::side_view(doc, pane, s, k),
            _ if doc.outfits.as_ref().is_some_and(|p| !p.as_entries) => crate::outfit_window::side_view(doc, s, k, layer),
            _ => entry_view(doc, k),
        },
    }
}

/// The entries as a tree.
pub fn entries_view(doc: &DataDoc, k: &'static Kit) -> El {
    let search = theme::search(&doc.search, "Search names and values")
        .on_edit_opt(|s: &mut EditorState| front(s).map(|d| &mut d.search))
        .on_change(with_front(DataDoc::refresh))
        .build(k)
        .key("data-search");
    let top = row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(el().w(320.0).shrink().min_w(140.0).child(search))
        .child(theme::chip(k, "Open all", false, with_front(|d| {
            let mut all = Vec::new();
            blocks(d.file.nodes(), &mut Vec::new(), &mut all);
            d.open = all.into_iter().collect();
            d.refresh();
        })))
        .child(theme::chip(k, "Close all", false, with_front(|d| {
            d.open.retain(|p| p.is_empty());
            d.refresh();
        })));
    let body = if doc.rows.is_empty() {
        theme::empty(k, "Nothing found", "No name or value has all these words.")
    } else {
        let keys: Vec<String> = doc.rows.iter().map(|p| format!("{p:?}")).collect();
        let rows = col().key("data-rows").w_full().px(8.0).pb(8.0).growth(GrowthSpec::default()).virtual_selected_row(doc.reveal.as_deref()).reveal_selected(true).virtual_rows(
            doc.rows.len(),
            theme::ROW,
            move |_: &EditorState, i| Cow::Owned(keys.get(i).cloned().unwrap_or_default()),
            move |s: &EditorState, i| {
                let Some(Doc::Data(doc)) = s.front_doc() else { return el() };
                doc.rows.get(i).map_or_else(el, |place| entry_row(doc, place, k))
            },
        );
        theme::scrolling(k, "data-scroll", rows)
    };
    col().key("data-doc").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

fn entry_row(doc: &DataDoc, place: &Place, k: &'static Kit) -> El {
    let Some(node) = doc.node(place) else { return el() };
    let depth = place.len() - 1;
    let open = doc.open.contains(place) || !doc.search.text.trim().is_empty();
    let (at, toggle) = (place.clone(), place.clone());
    let flip = with_front(move |d| {
        if !d.open.remove(&toggle) {
            d.open.insert(toggle.clone());
        }
        d.refresh();
    });
    let fold = el().key("fold").size(16.0, 16.0).center();
    let fold = match node.is_block() {
        true => fold.radius(k.radius.xs).hover(k.c.hover).on_press(flip).child(theme::glyph(
            if open { &glyphs::CHEVRON_DOWN } else { &glyphs::CHEVRON_RIGHT },
            12.0,
            k.c.text_muted,
        )),
        false => fold,
    };
    let changed = doc.changed.contains(place);
    let name_color = if changed { k.c.warning.fg } else { k.c.text_base };
    let mut out = list_row(k, doc.selected == *place)
        .pl(4.0 + 18.0 * depth as f32)
        .on_press(with_front(move |d| d.select(at.clone())))
        .child(fold);
    let name = text(node.key.clone()).font(k.ty.ui_compact).truncate();
    if node.is_block() {
        let again = place.clone();
        out = out
            .on_double_press(with_front(move |d| {
                if !d.open.remove(&again) {
                    d.open.insert(again.clone());
                }
                d.refresh();
            }))
            .child(name.color(name_color))
            .child(muted(k, block_title(node).unwrap_or_default()).truncate().grow(1.0).min_w(0.0));
        if !open {
            out = out.child(muted(k, node.children().len().to_string()).color(k.c.text_faint));
        }
        return out;
    }
    let value = node.as_text().unwrap_or_default().replace(['\r', '\n', '\t'], " ");
    out = out.child(name.color(if changed { k.c.warning.fg } else { k.c.text_muted }).w(190.0))
        .child(text(value).font(k.ty.ui_compact).color(k.c.text_base).truncate().grow(2.0).flex_basis(0.0).min_w(0.0));
    if let Some(note) = comment(doc.file.text(), node) {
        out = out.child(muted(k, note.to_owned()).color(k.c.text_faint).truncate().grow(1.0).flex_basis(0.0).min_w(0.0));
    }
    out
}

/// The right panel: the chosen block's values as a form, or the chosen value.
fn entry_view(doc: &DataDoc, k: &'static Kit) -> El {
    let Some(node) = doc.node(&doc.selected) else {
        return col().child(heading(k, "Nothing selected")).child(hint(k, "Click an entry to change it."));
    };
    let above = (1..doc.selected.len()).filter_map(|n| doc.node(&doc.selected[..n]));
    let way: Vec<&str> = above.map(|n| block_title(n).unwrap_or(&n.key)).collect();
    let about = match (node.is_block(), way.is_empty()) {
        (true, true) => plural(node.children().len(), "entry").replace("entrys", "entries"),
        _ => way.join(" / "),
    };
    let title = if node.is_block() { block_title(node).unwrap_or(&node.key) } else { &node.key };
    let head = row()
        .w_full()
        .center_y()
        .gap(4.0)
        .child(col().grow(1.0).min_w(0.0).child(heading(k, title)).child(muted(k, about).truncate()))
        .child(icon_button(k, "data-copy", &glyphs::COPY, "Add a copy of this", with_front(DataDoc::duplicate)))
        .child(icon_button(k, "data-remove", &theme::TRASH, "Remove", with_front(DataDoc::remove)));
    let mut body = col().child(head).child(line(k));
    for (i, (place, edit)) in doc.fields.iter().enumerate() {
        let Some(entry) = doc.node(place) else { continue };
        let area = TextArea::new(edit)
            .label(entry.key.clone())
            .width(None)
            .auto_grow(1, 12)
            .on_edit_opt(move |s: &mut EditorState| front(s).and_then(|d| Some(&mut d.fields.get_mut(i)?.1)))
            .on_change(with_front(move |d| d.typed(i)))
            .build(k)
            .key(format!("data-field-{i}"));
        let mut field = col().w_full().gap(4.0);
        if node.is_block() {
            field = field.child(muted(k, entry.key.clone()));
        }
        field = field.child(area);
        if let Some(note) = comment(doc.file.text(), entry) {
            field = field.child(hint(k, note.to_owned()).color(k.c.text_faint));
        }
        body = body.child(field);
    }
    let values = node.children().iter().filter(|n| !n.is_block()).count();
    if values > FORM {
        body = body.child(hint(k, format!("{} more values: pick them in the list.", values - FORM)));
    }
    if let Some(problem) = &doc.problem {
        body = body.child(text(problem.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    }
    let button = |label: &str, block: bool| {
        Button::new(label)
            .control_size(ControlSize::Small)
            .disabled(doc.new_name.text.trim().is_empty())
            .on_press(with_front(move |d| d.add(block)))
            .build(k)
            .key(format!("data-{label}"))
    };
    let target = doc.target();
    let into = doc.node(&target).map_or("the file".to_owned(), |b| block_title(b).unwrap_or(&b.key).to_owned());
    let name = TextInput::new(&doc.new_name)
        .placeholder("Name")
        .width(None)
        .on_edit_opt(|s: &mut EditorState| front(s).map(|d| &mut d.new_name))
        .build(k)
        .key("data-new-name");
    if !doc.fields.is_empty() {
        body = body.child(line(k));
    }
    body.child(muted(k, format!("Add to {into}")).truncate())
        .child(name)
        .child(row().w_full().gap(6.0).child(button("Add value", false)).child(button("Add block", true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUESTS: &str = "QuestTable\n{\n\tQuest\n\t{\n\t\t\"Title\" \"A\" // first\n\t\t\"x\" \"1\"\n\t}\n\tQuest\n\t{\n\t\t\"Title\" \"B\"\n\t}\n}\n";

    fn doc() -> DataDoc {
        let root = std::env::temp_dir().join(format!("bck-ui-data-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(root.join("Vampire/vdata")).unwrap();
        std::fs::write(root.join("Vampire/vdata/q.txt"), QUESTS).unwrap();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let file = bck_project::load_data(&vfs, "vdata/q.txt").unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        DataDoc::new("vdata/q.txt".into(), file)
    }

    #[test]
    fn typing_adding_removing_and_taking_back() {
        let mut d = doc();
        assert_eq!((d.rows.len(), d.changes()), (6, 0)); // small files open completely
        d.select(vec![0, 0]);
        for value in ["2", "25"] {
            d.fields[1].1 = TextEdit::new(value);
            d.typed(1);
        }
        assert_eq!((d.file.text(), d.undo.len()), (QUESTS.replace("\"1\"", "\"25\"").as_str(), 1));
        assert!(d.changed.contains(&vec![0, 0, 1]) && !d.changed.contains(&vec![0, 1]));
        d.fields[1].1 = TextEdit::new("a \" b");
        d.typed(1);
        assert!(d.problem.is_some() && d.file.text().contains("\"25\""));

        d.duplicate();
        assert_eq!((d.selected.clone(), d.file.nodes()[0].children().len()), (vec![0, 2], 3));
        d.new_name = TextEdit::new("Reward");
        d.add(false);
        assert_eq!((d.selected.clone(), d.node(&d.selected).unwrap().key.as_str()), (vec![0, 2, 2], "Reward"));
        d.select(vec![0, 0]);
        d.remove();
        assert_eq!((d.selected.clone(), d.node(&[0, 0]).unwrap().get("Title")), (vec![0, 0], Some("B")));
        assert!(d.open.contains(&vec![0, 1]) && !d.open.contains(&vec![0, 2]));
        while d.can_undo() {
            d.undo_or_redo(true);
        }
        assert_eq!((d.file.text(), d.changes()), (QUESTS, 0));
        while d.can_redo() {
            d.undo_or_redo(false);
        }
        assert_eq!(d.file.nodes()[0].children().len(), 2);

        let goods = "VendorData { \"Name\" \"x\" Vendor { \"Name\" \"Trip\" VendorItem { \"InternalName\" \"item_a\" \"AmmoOnly\" \"1\" } VendorItem { \"InternalName\" \"item_b\" } } }";
        let nodes = bck_formats::keyvalues::parse(goods).unwrap();
        assert_eq!(merchants(&nodes, "item_a"), [(vec![0, 1], "Trip".to_owned(), false)]);
        assert!(merchants(&nodes, "item_b")[0].2);

        d.search = TextEdit::new("title b");
        d.refresh();
        assert_eq!(d.rows, [vec![0], vec![0, 0], vec![0, 0, 0]]);
    }
}
