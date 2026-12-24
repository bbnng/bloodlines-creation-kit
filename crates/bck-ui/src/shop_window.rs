//! Merchants and what they sell, as a list in plain words. It is a face of the game's file with
//! all merchants.

use bck_formats::keyvalues::Node;
use bck_project::item_form::ItemKind;
use bck_project::shops::{Goods, PLAIN_PICTURE, STORY, VENDORS, goods_entry, goods_of, sell_no_more, shop_entry, shops_in, story_words};
use bck_project::{Found, TextSort};
use rune::{El, Pixels, SurfaceFit, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl, TextInput};

use crate::EditorState;
use crate::data_doc::{DataDoc, merchant_problem};
use crate::dialogs::{self, Dialog, button, footer};
use crate::docs::Doc;
use crate::items::section;
use crate::state::Tone;
use crate::steps::dropdown;
use crate::theme::{self, PAD, heading, hint, icon_button, line, list_row, muted, plural};

/// So many places are listed; the search has all of them.
const PLACES: usize = 40;
/// What asks for goods in the picking window.
const SHOWN: usize = 200;

/// What the window keeps for the file with merchants.
pub struct ShopPane {
    /// The tab's name.
    pub title: String,
    /// Show the file's entries instead, as for any other data file.
    pub as_entries: bool,
    /// The goods of the chosen merchant, as they are shown.
    rows: Vec<Row>,
    /// The shop's picture and its name.
    picture: (String, Option<Pixels>),
    places: Vec<Found>,
    /// The merchant, and the numbers of the file, the catalog and the texts all this is from.
    from: Option<(String, u64, u64, u64)>,
}

struct Row {
    goods: Goods,
    name: String,
    price: String,
    kind: ItemKind,
}

impl ShopPane {
    pub fn new(path: &str) -> Option<Self> {
        path.eq_ignore_ascii_case(VENDORS).then(|| Self {
            title: "Merchants".into(),
            as_entries: false,
            rows: Vec::new(),
            picture: Default::default(),
            places: Vec::new(),
            from: None,
        })
    }
}

impl DataDoc {
    /// The chosen merchant: the place, the name and what the file has.
    pub fn shop(&self) -> Option<([usize; 2], &str, &Node)> {
        self.shops.as_ref()?;
        let at = self.selected.get(..2)?;
        shops_in(self.file.nodes()).find(|s| s.0 == at)
    }

    /// Shows a merchant in the window, or the first one.
    pub fn select_shop(&mut self, name: Option<&str>) -> bool {
        let place = shops_in(self.file.nodes()).find(|s| name.is_none_or(|n| s.1.eq_ignore_ascii_case(n))).map(|s| s.0.to_vec());
        if let Some(pane) = &mut self.shops {
            pane.as_entries = false;
        }
        place.map(|p| self.select(p)).is_some()
    }

    fn change_shop(&mut self, f: impl FnOnce(&mut bck_project::DataFile, &[usize; 2]) -> Result<(), String>) {
        let Some((place, ..)) = self.shop() else { return };
        self.edit(None, |file| f(file, &place));
        self.select(place.to_vec());
    }
}

fn front(s: &mut EditorState) -> Option<&mut DataDoc> {
    match s.front_doc_mut()? {
        Doc::Data(d) if d.shops.is_some() => Some(d),
        _ => None,
    }
}

// ------------------------------------------------------------------------------ the editor

impl EditorState {
    /// Opens the window with the merchants where it was.
    pub fn open_shops(&mut self) {
        self.commit_property();
        self.need_catalog();
        self.open_doc(VENDORS);
    }

    /// Opens a merchant's goods. Without one of this name it says so.
    pub fn open_shop(&mut self, name: &str) -> bool {
        self.open_shops();
        front(self).is_some_and(|d| d.select_shop(Some(name)))
    }

    /// Makes a merchant with nothing to sell and shows it.
    pub fn new_shop(&mut self, name: &str) -> Result<(), String> {
        self.open_shops();
        let d = front(self).ok_or("The file with the merchants cannot be read.")?;
        let all = crate::data_doc::merchants(d.file().nodes(), "");
        if let Some(problem) = merchant_problem(&all, name) {
            return Err(problem);
        }
        let list = d.file().nodes().iter().position(|n| n.named("VendorData")).ok_or("The file with the merchants has no list of them.")?;
        d.edit(None, |file| file.add(&[list], shop_entry(name)));
        d.select_shop(Some(name));
        Ok(())
    }

    /// Looks up what the window says about the goods and the merchant.
    pub fn refresh_shops(&mut self) -> bool {
        let numbers = (self.catalog_number, self.texts_number);
        let (catalog, texts, vfs) = (self.catalog.clone(), self.texts.clone(), self.vfs.clone());
        let Some(d) = front(self) else { return false };
        let Some((_, name, node)) = d.shop() else { return false };
        let from = Some((name.to_owned(), d.edits, numbers.0, numbers.1));
        if d.shops.as_ref().is_some_and(|p| p.from == from) {
            return false;
        }
        let price = |g: &Goods| {
            let file = bck_project::load_data(&vfs, &format!("vdata/items/{}.txt", g.item)).ok()?;
            let item = file.nodes().iter().find(|n| n.is_block())?;
            let magazine = || item.children().iter().find(|n| n.is_block() && n.named("Magazine"))?.get("ammo_worth");
            let worth = if g.ammo { item.get("ammo_worth").or_else(magazine) } else { item.get("item_worth") };
            worth.map(|w| format!("${}", w.trim()))
        };
        let row = |goods: Goods| {
            let entry = catalog.as_deref().and_then(|c| c.items.iter().find(|i| i.value.eq_ignore_ascii_case(&goods.item)));
            Row {
                name: entry.map_or_else(|| goods.item.clone(), |e| e.name.clone()),
                price: price(&goods).unwrap_or_default(),
                kind: catalog.as_deref().and_then(|c| c.item_kinds.get(&goods.item).copied()).unwrap_or(ItemKind::Other),
                goods,
            }
        };
        let mut rows: Vec<Row> = goods_of(node).into_iter().map(row).collect();
        rows.sort_by(|a, b| (a.goods.ammo, a.kind, a.name.to_lowercase()).cmp(&(b.goods.ammo, b.kind, b.name.to_lowercase())));
        let own = format!("targetname: {name}");
        let mut places = texts.as_deref().map(|t| t.find(name, true, usize::MAX)).unwrap_or_default();
        places.retain(|f| texts.as_deref().is_some_and(|t| t.files[f.file].sort == TextSort::Map && t.line(*f).eq_ignore_ascii_case(&own)));
        let picture = node.get("VendorImage").unwrap_or(PLAIN_PICTURE).to_owned();
        let title = format!("Merchant: {name}");
        let Some(pane) = &mut d.shops else { return false };
        if pane.picture.0 != picture {
            pane.picture = (picture.clone(), crate::preview::texture(&vfs, &picture, None));
        }
        (pane.title, pane.rows, pane.places, pane.from) = (title, rows, places, from);
        true
    }

    fn make_shop(&mut self) {
        let Some(Dialog::NewShop(name)) = &self.dialog else { return };
        let name = name.text.trim().to_owned();
        match self.new_shop(&name) {
            Ok(()) => self.dialog = None,
            Err(e) => self.tell(Tone::Bad, "The merchant was not made", e),
        }
    }
}

// --------------------------------------------------------------------------------- the view

/// The middle of the window: all merchants, and the goods of the chosen one.
pub fn view(doc: &DataDoc, pane: &ShopPane, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let faces = SegmentedControl::new(&["Goods", "File"], Some(usize::from(pane.as_entries)))
        .label("How merchants are shown")
        .segment_size(68.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(p) = front(s).and_then(|d| d.shops.as_mut()) {
                p.as_entries = i == 1;
            }
        })
        .build(theme::switch_kit())
        .key("shop-faces");
    let top = row().w_full().px(PAD).py(8.0).gap(12.0).center_y();
    if pane.as_entries {
        let bar = top.child(hint(k, "The file as it is, for what this window does not show.").grow(1.0).min_w(0.0)).child(faces);
        return col().w_full().h_full().child(bar).child(line(k)).child(el().w_full().grow(1.0).min_h(0.0).child(crate::data_doc::entries_view(doc, k)));
    }
    let new = Button::new("New merchant…")
        .control_size(ControlSize::Small)
        .help("Any character of a map can be one, by their name")
        .on_press(|s: &mut EditorState, _: &mut Tx| s.dialog = Some(Dialog::NewShop(TextEdit::default())));
    let top = top.child(new.build(k).key("new-shop")).child(el().grow(1.0)).child(faces);
    let chosen = doc.shop().map(|c| c.1.to_owned()).unwrap_or_default();
    let goods = match doc.shop() {
        Some((_, name, node)) => goods_view(name, node, pane, s, k, layer),
        None => hint(k, "Pick a merchant in the list.").padding(16.0),
    };
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().w(220.0).h_full().child(shop_list(doc, &chosen, k)))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(col().key("shop-side").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(theme::scrolling(k, &format!("goods-{chosen}"), goods)));
    col().key("shops").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

fn shop_list(doc: &DataDoc, chosen: &str, k: &'static Kit) -> El {
    // a few "merchants" are pedestals and boxes that the player puts things on
    let (people, other): (Vec<_>, Vec<_>) = shops_in(doc.file().nodes()).partition(|s| !s.2.get("VendorImage").is_some_and(|i| i.to_ascii_lowercase().contains("generalinven")));
    let mut list = col().w_full().padding(8.0);
    for (title, all) in [("Merchants", people), ("Pedestals and boxes", other)] {
        if all.is_empty() {
            continue;
        }
        let count = muted(k, all.len().to_string()).color(k.c.text_faint);
        list = list.child(row().w_full().h(theme::ROW).px(8.0).center_y().child(muted(k, title)).child(el().grow(1.0)).child(count));
        for (place, name, _) in all {
            let own = name.to_owned();
            let changed = doc.changed.iter().any(|c| c.starts_with(&place));
            list = list.child(
                list_row(k, name == chosen)
                    .key(format!("shop-{name}"))
                    .on_press(move |s: &mut EditorState| {
                        if let Some(d) = front(s) {
                            d.select_shop(Some(&own));
                        }
                    })
                    .child(text(name.to_owned()).font(k.ty.ui_compact).color(if changed { k.c.warning.fg } else { k.c.text_base }).truncate().grow(1.0).min_w(0.0)),
            );
        }
    }
    theme::scrolling(k, "shop-list", list)
}

fn goods_view(name: &str, node: &Node, pane: &ShopPane, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let mut out = col().key(format!("goods-of-{name}")).w_full().max_w(760.0).padding(16.0).gap(20.0);
    let add = Button::new("Add goods…").variant(ButtonVariant::Neutral).control_size(ControlSize::Small).on_press(|s: &mut EditorState, _: &mut Tx| {
        s.dialog = Some(Dialog::Goods(TextEdit::default()));
    });
    let help = "Prices are set on the items. A player who cannot haggle pays 1.8 times as much.";
    out = out.child(row().w_full().gap(12.0).center_y().child(hint(k, help).grow(1.0).min_w(0.0)).child(add.build(k).key("add-goods")));
    for (title, ammo) in [("Goods", false), ("Ammunition, for who has the weapon", true)] {
        let mut part = section(k, title).gap(4.0);
        let mut any = false;
        for (n, r) in pane.rows.iter().enumerate().filter(|(_, r)| r.goods.ammo == ammo) {
            any = true;
            part = part.child(goods_row(n, r, s, k, layer));
        }
        if any {
            out = out.child(part);
        } else if !ammo {
            out = out.child(part.child(hint(k, "Nothing yet.")));
        }
    }
    let mut pictures: Vec<String> = Vec::new();
    if let Some(d) = s.front_doc().and_then(|d| if let Doc::Data(d) = d { Some(d) } else { None }) {
        for image in shops_in(d.file().nodes()).filter_map(|s| s.2.get("VendorImage")) {
            if !pictures.iter().any(|p| p.eq_ignore_ascii_case(image)) {
                pictures.push(image.to_owned());
            }
        }
    }
    let now = node.get("VendorImage").unwrap_or(PLAIN_PICTURE).to_owned();
    let pick = dropdown(
        s,
        k,
        "shop-picture".into(),
        "Picture of the shop",
        picture_words(&now),
        Some(&now),
        move || pictures.iter().map(|p| (p.clone(), picture_words(p), String::new())).collect(),
        |s, v| {
            if let Some(d) = front(s) {
                d.change_shop(|file, place| file.set(place, "VendorImage", Some(v)));
            }
        },
        layer,
    );
    let picture = row().w_full().gap(12.0).center_y().child(muted(k, "Picture of the shop").w(170.0)).child(row().w(260.0).child(pick));
    out.child(line(k)).child(picture)
}

/// `hud/Barter_Loot/Bart_Icon_Trip` -> `Trip`
fn picture_words(path: &str) -> String {
    let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match last.to_ascii_lowercase().as_str() {
        "cashregister" => "Cash register".into(),
        "generalinven" => "Bag".into(),
        _ => last.trim_start_matches("Bart_Icon_").replace('_', " "),
    }
}

fn goods_row(n: usize, r: &Row, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let (item, at) = (r.goods.item.clone(), r.goods.at);
    let name = row()
        .key(format!("goods-{n}"))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(k.c.layer_01)
        .hover(k.c.hover)
        .help(format!("{item}\nClick to open it"))
        .on_press(move |s: &mut EditorState| s.open_item(&item))
        .child(text(r.name.clone()).font(k.ty.ui_compact).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
        .child(muted(k, if r.goods.state > 0 { "special offer" } else { "" }).help("Only there when a script opens the shop with a special state"))
        .child(muted(k, r.price.clone()).color(k.c.text_faint));
    let from = r.goods.from;
    let options = move || {
        let known = STORY.iter().map(|(n, words)| (n.to_string(), (*words).to_owned(), String::new()));
        let own = (!STORY.iter().any(|s| s.0 == from)).then(|| (from.to_string(), story_words(from), String::new()));
        own.into_iter().chain(known).collect()
    };
    let set = move |s: &mut EditorState, v: &str| {
        if let Some(d) = front(s) {
            d.change_shop(|file, shop| file.set(&[shop[0], shop[1], at], "MinStage", Some(v)));
        }
    };
    let when = dropdown(s, k, format!("goods-from-{n}"), "From when on it is there", story_words(from), Some(&from.to_string()), options, set, layer);
    let out = row().w_full().gap(8.0).center_y().child(name).child(row().grow(0.7).flex_basis(0.0).min_w(0.0).max_w(270.0).child(when));
    out.child(icon_button(k, &format!("goods-remove-{n}"), &theme::TRASH, "Sell it no more", move |s, _| {
        if let Some(d) = front(s) {
            d.change_shop(|file, shop| file.remove(&[shop[0], shop[1], at]));
        }
    }))
}

/// The right panel: who the merchant is.
pub fn side_view(doc: &DataDoc, pane: &ShopPane, s: &EditorState, k: &'static Kit) -> El {
    let Some((_, name, node)) = doc.shop() else { return hint(k, "Pick a merchant in the list.") };
    let mut head = row().w_full().gap(10.0).center_y();
    if let Some(pixels) = &pane.picture.1 {
        head = head.child(el().size(40.0, 40.0).radius(k.radius.sm).pixels_fit(pixels, SurfaceFit::Fit));
    }
    let count = goods_of(node).len();
    head = head.child(col().grow(1.0).min_w(0.0).child(heading(k, name.to_owned())).child(muted(k, format!("Sells {}", plural(count, "thing")))));
    let mut places = col().w_full().gap(2.0).child(muted(k, "Where they are"));
    match s.texts.as_deref() {
        None => places = places.child(hint(k, "Looking through the game…")),
        Some(_) if pane.places.is_empty() => {
            places = places.child(hint(k, format!("Nowhere yet. A character in a map gets these goods when their name is {name}.")));
        }
        Some(texts) => {
            for (i, found) in pane.places.iter().take(PLACES).enumerate() {
                places = places.child(crate::quests::place_card(s, k, texts, *found, format!("shop-place-{i}")));
            }
        }
    }
    col()
        .child(head)
        .child(line(k))
        .child(places)
        .child(line(k))
        .child(hint(k, "The shop opens from a conversation: a reply with What happens > Open their shop."))
}

/// The window that puts items among the goods.
pub fn goods_dialog(s: &EditorState, k: &'static Kit, search: &TextEdit, layer: &mut Vec<El>) {
    let Some(Doc::Data(d)) = s.front_doc() else { return };
    let Some((_, name, node)) = d.shop() else { return };
    let sold = goods_of(node);
    let words = search.text.to_lowercase();
    let field = theme::search(search, "Search items")
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::Goods(search)) => Some(search),
            _ => None,
        })
        .autofocus()
        .build(k)
        .key("goods-search");
    let mut items: Vec<(ItemKind, &str, &str)> = Vec::new();
    if let Some(catalog) = s.catalog.as_deref() {
        for i in &catalog.items {
            let kind = catalog.item_kinds.get(&i.value).copied().unwrap_or(ItemKind::Other);
            let all = format!("{} {}", i.name.to_lowercase(), i.value);
            if kind != ItemKind::Hidden && words.split_whitespace().all(|w| all.contains(w)) {
                items.push((kind, &i.name, &i.value));
            }
        }
    }
    items.sort_by_key(|i| (i.0, i.1.to_lowercase()));
    let toggle = |item: &str, ammo: bool| {
        let on = sold.iter().any(|g| g.item.eq_ignore_ascii_case(item) && g.ammo == ammo);
        let own = item.to_owned();
        let press = move |s: &mut EditorState| {
            if let Some(d) = front(s) {
                d.change_shop(|file, shop| if on { sell_no_more(file, shop, &own, ammo) } else { file.add(shop, goods_entry(&own, ammo, 0)) });
            }
        };
        (on, press)
    };
    let mut list = col().w_full().padding(8.0);
    for group in items.chunk_by(|a, b| a.0 == b.0).take_while({
        let mut n = 0;
        move |g| {
            n += g.len();
            n - g.len() < SHOWN
        }
    }) {
        list = list.child(row().w_full().h(theme::ROW).px(8.0).center_y().child(muted(k, group[0].0.label())));
        for (kind, name, class) in group {
            let (on, press) = toggle(class, false);
            let tick = Checkbox::new(on).label(name.replace(['\r', '\n'], " ")).on_toggle(press).build(k).key(format!("sell-{class}"));
            let mut line = row().w_full().h(theme::ROW + 2.0).px(8.0).gap(8.0).center_y().help((*class).to_owned()).child(tick.grow(1.0).min_w(0.0));
            if *kind == ItemKind::Gun {
                let (on, press) = toggle(class, true);
                line = line.child(Checkbox::new(on).label("Ammunition").on_toggle(press).build(k).key(format!("sell-ammo-{class}")));
            }
            list = list.child(line);
        }
    }
    if items.is_empty() {
        list = list.child(theme::empty(k, "Nothing found", "No item has all these words in its name."));
    }
    rune_kit::Dialog::new("goods", format!("What {name} sells"))
        .open(true)
        .on_close(dialogs::close)
        .width(560.0)
        .height(600.0)
        .body_padded(false)
        .body_scrollable(false)
        .child(col().w_full().h_full().child(el().w_full().px(16.0).pb(8.0).child(field)).child(line(k)).child(theme::scrolling(k, "goods-all", list)))
        .footer(footer([
            hint(k, plural(sold.len(), "thing")).grow(1.0),
            button(k, "Done", ButtonVariant::Contrast, false, |s, _| dialogs::close(s)),
        ]))
        .build(k, layer);
}

/// The window that asks who a new merchant is.
pub fn new_view(s: &EditorState, k: &'static Kit, name: &TextEdit, layer: &mut Vec<El>) {
    let all = match s.front_doc() {
        Some(Doc::Data(d)) => crate::data_doc::merchants(d.file().nodes(), ""),
        _ => Vec::new(),
    };
    let problem = merchant_problem(&all, name.text.trim());
    let typed = !name.text.trim().is_empty();
    let field = TextInput::new(name)
        .label("Name")
        .width(None)
        .invalid(typed && problem.is_some())
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::NewShop(name)) => Some(name),
            _ => None,
        })
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.make_shop())
        .autofocus()
        .build(k)
        .key("shop-name");
    let note = match problem.as_ref().filter(|_| typed) {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None => hint(k, "The name of a character in a map. The game finds the goods by it."),
    };
    rune_kit::Dialog::new("new-shop", "New merchant")
        .open(true)
        .on_close(dialogs::close)
        .width(440.0)
        .fit()
        .body_padded(true)
        .child(col().w_full().gap(4.0).child(muted(k, "Name")).child(field).child(note))
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| dialogs::close(s)),
            button(k, "Create merchant", ButtonVariant::Contrast, problem.is_some(), |s, _| s.make_shop()),
        ]))
        .build(k, layer);
}
