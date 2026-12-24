//! Windows on top of the editor: choosing a map or mod, new items, questions.

use bck_project::{SceneEntityId, class_problem, create_item, new_dialogue_problem, template_problem};
use bck_vfs::BlseModInfo;
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::EditorState;
use crate::add_dialog::AddObject;
use crate::connection_dialog::ConnectionEdit;
use crate::commands::{KEYS_ONLY, MENUS};
use crate::mods_dialog::ModList;
use crate::data_doc::{Place, merchant_problem};
use crate::docs::Doc;
use crate::import_dialog::ImportModel;
use crate::inspector::PropTarget;
use crate::pick_dialog::PickFile;
use crate::recovery::Part;
use crate::state::Tone;
use crate::steps::PickStep;
use crate::theme::{self, heading, hint, line, list_row, muted, plural};
use crate::viewport_panel::map_row;

/// What to do after a question was answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    OpenMap(String),
    Save,
    Play,
    Reload,
    Quit,
}

pub enum Dialog {
    OpenMap { search: TextEdit },
    ChooseMod { name: TextEdit, mods: Vec<BlseModInfo>, next: Option<Next> },
    /// `class` follows the name until it is typed itself.
    NewItem { template: String, class: TextEdit, shown_name: TextEdit, follows: bool },
    Unsaved(Next),
    /// A changed file whose tab is being closed.
    CloseFile(String),
    Add(AddObject),
    Connection(ConnectionEdit),
    Mods(ModList),
    Pick(PickFile),
    ImportModel(Box<ImportModel>),
    NewPoster(Box<crate::picture_dialog::NewPoster>),
    /// What a merchant sells, with a search.
    Goods(TextEdit),
    NewShop(TextEdit),
    NewLook(Box<crate::look_dialog::NewLook>),
    NewBody(Box<crate::body_dialog::NewBody>),
    Step(PickStep),
    Recover(Vec<Part>),
    Sell { item: String, merchants: Vec<(Place, String, bool)>, new: TextEdit },
    /// The name, and which of the hubs.
    NewQuest { name: TextEdit, area: usize },
    /// New stats of characters, as a copy, for those who get them.
    NewStats { from: String, name: TextEdit, for_objects: Vec<SceneEntityId> },
    NewDialogue { path: TextEdit, for_objects: Option<(Vec<SceneEntityId>, PropTarget)> },
    Organizer,
    Assistants,
    Shortcuts,
    About,
}

impl Dialog {
    pub fn open_map(_: &EditorState) -> Self {
        Self::OpenMap { search: TextEdit::default() }
    }

    pub fn choose_mod(s: &EditorState, next: Option<Next>) -> Self {
        Self::ChooseMod { name: EditorState::edit_new(&s.settings.mod_folder), mods: s.vfs.current_blse_mods(), next }
    }

    /// A new conversation, for the character it is chosen for.
    pub fn new_dialogue(s: &EditorState, for_objects: Option<(Vec<SceneEntityId>, PropTarget)>) -> Self {
        let plain = |t: &str| t.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect::<String>();
        let or = |t: String, other: &str| if t.is_empty() { other.to_owned() } else { t };
        let character = for_objects.as_ref().and_then(|(ids, _)| s.scene.get(*ids.first()?)).map(|e| plain(&e.name));
        let folder = or(plain(&s.settings.mod_folder), "my_mod");
        let name = or(character.unwrap_or_default(), "new");
        Self::NewDialogue { path: EditorState::edit_new(&format!("dlg/{folder}/{name}.dlg")), for_objects }
    }

    pub fn new_item(s: &EditorState, template: &str) -> Self {
        let class = TextEdit::new(s.class_for(template, ""));
        Self::NewItem { template: template.to_owned(), class, shown_name: TextEdit::default(), follows: true }
    }
}

impl EditorState {
    /// A free class for a new item: `item_w_katana`, "Red Blade" -> `item_w_my_mod_red_blade`.
    pub fn class_for(&self, template: &str, name: &str) -> String {
        let plain = |t: &str| {
            let t: String = t.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
            t.split_whitespace().collect::<Vec<_>>().join("_")
        };
        let mut parts = template.splitn(3, '_');
        let (kind, base) = (parts.nth(1).unwrap_or("g"), parts.next().unwrap_or("new"));
        let own = plain(&self.settings.mod_folder);
        let own = if own.is_empty() { "my".to_owned() } else { own };
        let name = Some(plain(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| base.to_owned());
        let whole: String = format!("item_{kind}_{own}_{name}").chars().take(58).collect();
        let whole = whole.trim_end_matches('_');
        let tries = (1..100).map(|n| if n == 1 { whole.to_owned() } else { format!("{whole}_{n}") });
        tries.into_iter().find(|c| class_problem(&self.vfs, c).is_none()).unwrap_or_else(|| whole.to_owned())
    }

    fn go_on(&mut self, next: Next, tx: &mut Tx) {
        self.dialog = None;
        match next {
            Next::OpenMap(map) => self.load_map(&map),
            Next::Save => {
                self.save();
            }
            Next::Play => self.start_game(),
            Next::Reload => self.reload(),
            Next::Quit => {
                self.forget_unsaved();
                tx.quit();
            }
        }
    }

    /// From now on saves go into this mod.
    pub fn set_mod(&mut self, folder: &str) {
        self.settings.mod_folder = folder.to_owned();
        self.replaced = None;
        // its own scripts are searched too
        if self.texts.take().is_some() {
            self.read_texts();
        }
        if self.files.is_only_mine() {
            self.show_only_mine(true);
        }
        self.settings.save();
    }

    fn use_mod(&mut self, folder: &str, tx: &mut Tx) {
        let folder = folder.trim();
        if folder.is_empty() {
            return;
        }
        self.set_mod(folder);
        match self.dialog.take() {
            Some(Dialog::ChooseMod { next: Some(next), .. }) => self.go_on(next, tx),
            _ => self.dialog = None,
        }
    }

    fn make_dialogue(&mut self) {
        let Some(Dialog::NewDialogue { path, .. }) = &self.dialog else { return };
        let path = path.text.trim().to_owned();
        if new_dialogue_problem(&self.vfs, &path).is_some() {
            return;
        }
        let Some(Dialog::NewDialogue { for_objects, .. }) = self.dialog.take() else { return };
        if let Some((ids, target)) = for_objects {
            self.scene.set_property(&ids, &target.key, &path, target.index);
            self.refresh();
        }
        self.open_doc_as(&path, true);
        if let Some(Doc::Dialogue(d)) = self.front_doc_mut().filter(|d| d.changes() == 0) {
            d.begin();
        }
    }

    fn sell_at_typed(&mut self) {
        let Some(Dialog::Sell { item, merchants, new }) = &self.dialog else { return };
        let (name, item) = (new.text.trim().to_owned(), item.clone());
        if merchant_problem(merchants, &name).is_none() {
            self.sell_at_new(&name, &item);
        }
    }

    fn make_item(&mut self) {
        let Some(Dialog::NewItem { template, class, shown_name, .. }) = &self.dialog else { return };
        let class = class.text.trim().to_owned();
        match create_item(&self.vfs, template, &class, &shown_name.text, &self.settings.mod_folder) {
            Ok(report) => {
                self.dialog = None;
                self.tell(Tone::Good, format!("Created {class}"), report.notes.join("\n"));
                self.then_item = Some(class);
                self.remount();
            }
            Err(e) => self.tell(Tone::Bad, "The item was not created", e),
        }
    }
}

pub fn close(s: &mut EditorState) {
    s.dialog = None;
}

pub fn button(
    k: &Kit,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    press: impl Fn(&mut EditorState, &mut Tx) + 'static,
) -> El {
    Button::new(label).variant(variant).disabled(disabled).on_press(press).build(k).key(format!("dialog-{label}"))
}

pub fn footer(buttons: impl IntoIterator<Item = El>) -> El {
    row().w_full().gap(8.0).center_y().justify_end().children(buttons)
}

pub fn view(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) {
    let Some(dialog) = &s.dialog else { return };
    let window = |key: &str, title: &str| rune_kit::Dialog::new(key, title).open(true).on_close(close);
    match dialog {
        Dialog::OpenMap { search } => open_map(s, k, search, layer),
        Dialog::ChooseMod { name, mods, .. } => choose_mod(s, k, name, mods, layer),
        Dialog::NewItem { template, class, shown_name, .. } => new_item(s, k, template, class, shown_name, layer),
        Dialog::Unsaved(next) => {
            let question = format!("You made {} since you last saved.", plural(s.unsaved(), "change"));
            let without = if *next == Next::Play { "Play without them" } else { "Discard" };
            let (go, save) = (next.clone(), next.clone());
            window("unsaved", "Save your changes first?")
                .width(440.0)
                .fit()
                .body_padded(true)
                .child(hint(k, question))
                .footer(footer([
                    button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
                    button(k, without, ButtonVariant::Danger, false, move |s, tx| s.go_on(go.clone(), tx)),
                    button(k, "Save", ButtonVariant::Contrast, false, move |s, tx| {
                        if s.save() {
                            s.go_on(save.clone(), tx);
                        }
                    }),
                ]))
                .build(k, layer);
        }
        Dialog::CloseFile(path) => {
            let at = |s: &EditorState, path: &str| s.docs.iter().position(|d| d.path() == path);
            let name = at(s, path).map_or(path.as_str(), |i| s.docs[i].name()).to_owned();
            let changes = at(s, path).map_or(0, |i| s.docs[i].changes());
            let (lost, kept) = (path.clone(), path.clone());
            window("close-file", "Save this file first?")
                .width(440.0)
                .fit()
                .body_padded(true)
                .child(hint(k, format!("{name} has {} you have not saved. Saving writes everything you changed into the mod.", plural(changes, "change"))))
                .footer(footer([
                    button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
                    button(k, "Discard", ButtonVariant::Danger, false, move |s, _| {
                        s.dialog = None;
                        if let Some(i) = at(s, &lost) {
                            s.close_doc(i);
                        }
                    }),
                    button(k, "Save", ButtonVariant::Contrast, false, move |s, _| {
                        s.dialog = None;
                        if s.save()
                            && let Some(i) = at(s, &kept).filter(|i| s.docs[*i].changes() == 0) {
                            s.close_doc(i);
                        }
                    }),
                ]))
                .build(k, layer);
        }
        Dialog::Add(add) => crate::add_dialog::view(s, k, add, layer),
        Dialog::Connection(edit) => crate::connection_dialog::view(s, k, edit, layer),
        Dialog::Mods(mods) => crate::mods_dialog::view(s, k, mods, layer),
        Dialog::ImportModel(i) => crate::import_dialog::view(s, k, i, layer),
        Dialog::NewPoster(p) => crate::picture_dialog::view(s, k, p, layer),
        Dialog::Goods(search) => crate::shop_window::goods_dialog(s, k, search, layer),
        Dialog::NewShop(name) => crate::shop_window::new_view(s, k, name, layer),
        Dialog::NewLook(l) => crate::look_dialog::view(s, k, l, layer),
        Dialog::NewBody(b) => crate::body_dialog::view(s, k, b, layer),
        Dialog::Pick(pick) => crate::pick_dialog::view(s, k, pick, layer),
        Dialog::Step(pick) => crate::steps::pick_view(s, k, pick, layer),
        Dialog::Recover(parts) => {
            let names = parts.iter().map(|p| match p.is_map {
                true => s.shown_map_name(p.path.rsplit('/').next().unwrap_or(&p.path).trim_end_matches(".bsp")),
                false => p.path.clone(),
            });
            let list = names.map(|n| text(n).font(k.ty.ui_compact).color(k.c.text_base).truncate());
            let back = parts.clone();
            window("recover", "Bring back your unsaved work?")
                .width(440.0)
                .fit()
                .body_padded(true)
                .child(col().w_full().gap(6.0).child(hint(k, "The editor ended without saving changes in:")).children(list))
                .footer(footer([
                    button(k, "Discard", ButtonVariant::Ghost, false, |s, _| {
                        s.forget_unsaved();
                        close(s);
                    }),
                    button(k, "Bring back", ButtonVariant::Contrast, false, move |s, _| s.bring_back(back.clone())),
                ]))
                .build(k, layer);
        }
        Dialog::NewQuest { name, area } => crate::quests::new_quest(k, name, *area, layer),
        Dialog::NewStats { from, name, for_objects } => crate::stat_window::new_view(s, k, from, name, !for_objects.is_empty(), layer),
        Dialog::NewDialogue { path, for_objects } => new_dialogue(s, k, path, for_objects.is_some(), layer),
        Dialog::Sell { item, merchants, new } => {
            let mut list = col().w_full();
            for (place, name, sells) in merchants {
                let (place, sold) = (place.clone(), item.clone());
                let mut entry = list_row(k, false)
                    .key(format!("merchant-{name}"))
                    .child(text(name.clone()).font(k.ty.small).color(if *sells { k.c.text_faint } else { k.c.text_base }))
                    .child(el().grow(1.0));
                entry = match sells {
                    true => entry.child(muted(k, "sells it already")),
                    false => entry.on_press(move |s: &mut EditorState| s.sell_at(place.clone(), &sold)),
                };
                list = list.child(entry);
            }
            let name = new.text.trim();
            let problem = merchant_problem(merchants, name);
            let field = TextInput::new(new)
                .placeholder("Name of a character")
                .width(None)
                .invalid(!name.is_empty() && problem.is_some())
                .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
                    Some(Dialog::Sell { new, .. }) => Some(new),
                    _ => None,
                })
                .on_submit(|s: &mut EditorState, _| s.sell_at_typed())
                .build(k)
                .key("new-merchant");
            let add = button(k, "Add", ButtonVariant::Neutral, problem.is_some(), |s, _| s.sell_at_typed());
            let note = match problem.filter(|_| !name.is_empty()) {
                Some(p) => hint(k, p).color(k.c.danger.fg),
                None => hint(k, "The shop opens with a reply in the character's conversation: What happens > Open their shop."),
            };
            let other = row().w_full().gap(8.0).center_y().child(el().grow(1.0).min_w(0.0).child(field)).child(add);
            window("sell", "Who sells it?")
                .width(420.0)
                .fit()
                .body_padded(true)
                .child(
                    col()
                        .w_full()
                        .gap(10.0)
                        .child(hint(k, format!("{} is added to the goods of the one you pick.", s.plain_name(item))))
                        .child(list)
                        .child(line(k))
                        .child(labeled(k, "Or a new merchant", other, Some(note))),
                )
                .build(k, layer);
        }
        Dialog::Organizer => crate::organizer_dialog::view(s, k, layer),
        Dialog::Assistants => crate::assistant::view(s, k, layer),
        Dialog::Shortcuts => shortcuts(k, layer),
        Dialog::About => window("about", "Bloodlines Creation Kit")
            .width(440.0)
            .fit()
            .body_padded(true)
            .child(
                col()
                    .gap(8.0)
                    .child(hint(k, format!("Version {}", env!("CARGO_PKG_VERSION"))))
                    .child(hint(
                        k,
                        "An editor for Vampire: The Masquerade - Bloodlines. It never changes the game's own files: everything you make is saved into a mod folder of the Bloodlines Script Extender (BLSE).",
                    )),
            )
            .build(k, layer),
    }
}

fn open_map(s: &EditorState, k: &'static Kit, search: &TextEdit, layer: &mut Vec<El>) {
    let words = search.text.trim().to_lowercase();
    let mut maps: Vec<(String, String)> = s
        .vfs
        .entries()
        .filter(|e| e.path.to_ascii_lowercase().ends_with(".bsp"))
        .map(|e| {
            let stem = e.path.rsplit('/').next().unwrap_or(&e.path);
            (s.shown_map_name(stem.get(..stem.len() - 4).unwrap_or(stem)), e.path.clone())
        })
        .filter(|(name, path)| {
            let all = format!("{name} {path}").to_lowercase();
            words.split_whitespace().all(|w| all.contains(w))
        })
        .collect();
    maps.sort();
    let first = maps.first().map(|m| m.1.clone());
    let field = theme::search(search, "Search by name or file")
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::OpenMap { search }) => Some(search),
            _ => None,
        })
        .on_submit(move |s: &mut EditorState, _| {
            if let Some(map) = &first {
                s.open_map(map);
            }
        })
        .autofocus()
        .build(k)
        .key("open-map-search");
    let mut list = col().w_full().padding(8.0);
    // Enter opens the first one of a search
    for (i, (_, path)) in maps.iter().enumerate() {
        list = list.child(map_row(s, k, path, i == 0 && !words.is_empty()));
    }
    if maps.is_empty() {
        list = list.child(theme::empty(k, "Nothing found", "No map has all these words in its name."));
    }
    rune_kit::Dialog::new("open-map", "Open map")
        .open(true)
        .on_close(close)
        .width(560.0)
        .height(560.0)
        .body_padded(false)
        .body_scrollable(false)
        .child(
            col()
                .w_full()
                .h_full()
                .child(el().w_full().px(16.0).pb(8.0).child(field))
                .child(line(k))
                .child(theme::scrolling(k, "open-map-list", list)),
        )
        .build(k, layer);
}

fn choose_mod(s: &EditorState, k: &'static Kit, name: &TextEdit, mods: &[BlseModInfo], layer: &mut Vec<El>) {
    let typed = name.text.trim().to_owned();
    let exists = mods.iter().any(|m| m.folder_name.eq_ignore_ascii_case(&typed));
    let field = TextInput::new(name)
        .placeholder("my_mod")
        .width(None)
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::ChooseMod { name, .. }) => Some(name),
            _ => None,
        })
        .on_submit(|s: &mut EditorState, tx| {
            if let Some(Dialog::ChooseMod { name, .. }) = &s.dialog {
                let name = name.text.clone();
                s.use_mod(&name, tx);
            }
        })
        .autofocus()
        .build(k)
        .key("mod-name");
    let mut list = col().w_full();
    for m in mods {
        let folder = m.folder_name.clone();
        let about = if m.enabled { m.display_name.clone() } else { "switched off".into() };
        list = list.child(
            list_row(k, m.folder_name.eq_ignore_ascii_case(&s.settings.mod_folder))
                .key(format!("mod-{folder}"))
                .on_press(move |s: &mut EditorState, tx: &mut Tx| s.use_mod(&folder, tx))
                .child(text(m.folder_name.clone()).font(k.ty.ui_compact).color(k.c.text_base))
                .child(el().grow(1.0))
                .child(muted(k, about)),
        );
    }
    let label = if exists || typed.is_empty() { "Use this mod" } else { "Make this mod" };
    let body = col()
        .w_full()
        .gap(10.0)
        .child(hint(k, "Everything you save goes into one mod folder. The game itself stays untouched, and switching the mod off undoes it all."))
        .child(field)
        .child(muted(k, if mods.is_empty() { "No mods installed yet" } else { "Or continue one of these" }))
        .child(list);
    let use_it = {
        let typed = typed.clone();
        move |s: &mut EditorState, tx: &mut Tx| s.use_mod(&typed, tx)
    };
    rune_kit::Dialog::new("choose-mod", "Which mod are you working on?")
        .open(true)
        .on_close(close)
        .width(480.0)
        .fit()
        .body_padded(true)
        .child(body)
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, label, ButtonVariant::Contrast, typed.is_empty(), use_it),
        ]))
        .build(k, layer);
}

fn labeled(k: &Kit, label: &str, input: El, note: Option<El>) -> El {
    col().w_full().gap(4.0).child(muted(k, label)).child(input).children(note)
}

fn new_dialogue(s: &EditorState, k: &'static Kit, path: &TextEdit, for_character: bool, layer: &mut Vec<El>) {
    let problem = new_dialogue_problem(&s.vfs, path.text.trim());
    let field = TextInput::new(path)
        .label("File")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::NewDialogue { path, .. }) => Some(path),
            _ => None,
        })
        .on_submit(|s: &mut EditorState, _| s.make_dialogue())
        .autofocus()
        .build(k)
        .key("dialogue-path");
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None if for_character => hint(k, "The character gets it as their conversation."),
        None => hint(k, "Then choose it as the conversation of a character in a map."),
    };
    rune_kit::Dialog::new("new-dialogue", "New conversation")
        .open(true)
        .on_close(close)
        .width(480.0)
        .fit()
        .body_padded(true)
        .child(labeled(k, "File", field, Some(note)))
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Start writing", ButtonVariant::Contrast, problem.is_some(), |s, _| s.make_dialogue()),
        ]))
        .build(k, layer);
}

fn new_item(
    s: &EditorState,
    k: &'static Kit,
    template: &str,
    class: &TextEdit,
    shown_name: &TextEdit,
    layer: &mut Vec<El>,
) {
    let problem = template_problem(template).or_else(|| class_problem(&s.vfs, class.text.trim()));
    let class_field = TextInput::new(class)
        .label("Name for scripts")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::NewItem { class, .. }) => Some(class),
            _ => None,
        })
        .on_change(|s: &mut EditorState, _: &mut Tx| {
            if let Some(Dialog::NewItem { follows, .. }) = &mut s.dialog {
                *follows = false;
            }
        })
        .build(k)
        .key("item-class");
    let name_field = TextInput::new(shown_name)
        .label("Name in the game")
        .placeholder("As in the original")
        .width(None)
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::NewItem { shown_name, .. }) => Some(shown_name),
            _ => None,
        })
        .on_change(|s: &mut EditorState, _: &mut Tx| {
            let Some(Dialog::NewItem { template, shown_name, follows: true, .. }) = &s.dialog else { return };
            let new = s.class_for(template, &shown_name.text);
            if let Some(Dialog::NewItem { class, .. }) = &mut s.dialog {
                *class = TextEdit::new(new);
            }
        })
        .on_submit(|s: &mut EditorState, _: &mut Tx| {
            if !s.settings.mod_folder.trim().is_empty() {
                s.make_item();
            }
        })
        .autofocus()
        .build(k)
        .key("item-name");
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None => hint(k, "For conversations, scripts and the console. It stays as it is once the item is made."),
    };
    let no_mod = s.settings.mod_folder.trim().is_empty();
    let goes = if no_mod { "Choose a mod first (File > Choose mod).".into() } else { format!("Goes into the mod {}.", s.settings.mod_folder) };
    let body = col()
        .w_full()
        .gap(12.0)
        .child(hint(k, format!("The new item starts as a copy of {} and behaves like it. {goes}", s.plain_name(template))))
        .child(labeled(k, "Name in the game", name_field, None))
        .child(labeled(k, "Name for scripts", class_field, Some(note)));
    rune_kit::Dialog::new("new-item", "New item")
        .open(true)
        .on_close(close)
        .width(480.0)
        .fit()
        .body_padded(true)
        .child(body)
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Create item", ButtonVariant::Contrast, problem.is_some() || no_mod, |s, _| s.make_item()),
        ]))
        .build(k, layer);
}

fn shortcuts(k: &'static Kit, layer: &mut Vec<El>) {
    let cap = |words: &str| {
        el().h(18.0).px(6.0).center().radius(k.radius.sm).fill(k.c.layer_03).child(text(words.to_owned()).font(k.ty.small).color(k.c.text_base))
    };
    let pair = |keys: &str, what: &str| {
        let parts: Vec<&str> = if keys.contains(' ') || keys == "+" { vec![keys] } else { keys.split('+').collect() };
        row()
            .w_full()
            .h(24.0)
            .center_y()
            .gap(12.0)
            .child(text(what.to_owned()).font(k.ty.ui_compact).color(k.c.text_base).truncate().grow(1.0))
            .child(row().gap(3.0).children(parts.into_iter().map(cap)))
    };
    let mouse = [
        ("Middle button", "Look around the target"),
        ("Shift + middle button", "Slide the view"),
        ("Wheel", "Closer, farther"),
        ("Right button + W A S D Q E", "Fly; Shift is faster"),
        ("Click", "Select; again: what is behind"),
        ("Shift + click", "Add to the selection"),
        ("Drag", "Select everything in a box"),
    ];
    let mut left = col().grow(1.0).flex_basis(0.0).min_w(0.0).child(heading(k, "Mouse"));
    for (keys, what) in mouse {
        left = left.child(pair(keys, what));
    }
    left = left.child(heading(k, "Conversation as a tree").pt(12.0));
    for (keys, what) in [("Drag, or middle button", "Slide the view"), ("Wheel", "Closer, farther"), ("Drag a reply's dot", "Lead it to a line, or to a new one")] {
        left = left.child(pair(keys, what));
    }
    let mut right = col().grow(1.0).flex_basis(0.0).min_w(0.0);
    let groups = MENUS.iter().map(|(title, list)| (*title, list.iter().flatten().copied().collect::<Vec<_>>()));
    for (title, list) in groups.chain([("Files, panels, grid", KEYS_ONLY.to_vec())]) {
        let with_keys: Vec<_> = list.into_iter().filter(|c| !c.keys().is_empty()).collect();
        let mut group = col().w_full().pb(12.0).child(heading(k, title));
        for c in &with_keys {
            group = group.child(pair(c.keys(), c.label().trim_end_matches('…')));
        }
        if matches!(title, "File" | "Help" | "Files, panels, grid") {
            left = left.child(group.pt(if title == "File" { 12.0 } else { 0.0 }));
        } else {
            right = right.child(group);
        }
    }
    rune_kit::Dialog::new("shortcuts", "Keyboard and mouse")
        .open(true)
        .on_close(close)
        .width(720.0)
        .height(600.0)
        .body_padded(true)
        .body_scrollable(true)
        .child(row().w_full().gap(32.0).child(left).child(right))
        .build(k, layer);
}
