//! The editor's window.

mod add_dialog;
mod assistant;
mod body_dialog;
mod character;
mod commands;
mod conflicts_doc;
mod connection_dialog;
mod data_doc;
mod dialogs;
mod dialogue;
mod docs;
mod files_panel;
mod import_dialog;
mod find_doc;
mod home;
mod input;
mod inspector;
mod log_doc;
mod map_panel;
mod mods_dialog;
mod pick_dialog;
mod picture_dialog;
mod play;
mod problems_panel;
mod items;
mod look_dialog;
mod preview;
mod quests;
mod stat_window;
mod recovery;
mod scripts_doc;
mod settings;
mod shop_window;
mod organizer_dialog;
mod outfit_window;
mod watch;
mod words;
mod sound;
mod state;
mod steps;
mod talk_tree;
mod text_doc;
mod theme;
mod viewport_panel;
mod voice_doc;

use rune::{Color, Cursor, Cx, El, KeyEvent, Mods, Phase, QuitResponse, Tx, Waker, col, el, row, text};
use rune_kit::PaneState;
use rune_kit::{
    Button, ButtonVariant, ControlSize, Kit, Menu, MenuItem, Menubar, MenubarMenu, SegmentedControl, Toast,
    ToastRegion, context_menu, glyphs,
};

use commands::{Command, ENTITY_MENU, MENUS};
use dialogs::{Dialog, Next};
use docs::Doc;
use state::{LeftTab, Tone};
use theme::{PAD, icon_button, kit, line, muted, plural};

pub use assistant::serve;
pub use commands::{on_key, on_key_first};
pub use state::EditorState;

pub fn setup(s: &mut EditorState, waker: Waker) {
    s.setup(waker);
}

pub fn poll(s: &mut EditorState, now: f64, tx: &mut Tx) -> bool {
    s.poll(now, tx)
}

pub fn on_key_up(s: &mut EditorState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.fly_key(&ev.key, false) {
        tx.live_only();
    }
    false
}

pub fn on_modifiers(s: &mut EditorState, mods: Mods, tx: &mut Tx) {
    s.modifiers(mods);
    tx.live_only();
}

pub fn on_focus(s: &mut EditorState, focused: bool, _: &mut Tx) {
    if !focused {
        s.let_go();
    }
}

/// Closing the window asks first if work would be lost.
pub fn on_quit(s: &mut EditorState, _: &mut Tx) -> QuitResponse {
    if s.unsaved() == 0 {
        return QuitResponse::Quit;
    }
    s.dialog = Some(Dialog::Unsaved(Next::Quit));
    QuitResponse::Defer
}

pub fn view(s: &EditorState, cx: &mut Cx<EditorState>) -> El {
    let k = kit();
    cx.help_look(theme::help_look());
    let mut layer = Vec::new();
    let top = top_bar(s, k, &mut layer);
    let main = el().key("center-slot").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().motion(k.motion.disclosure);
    let left = pane(k, Side::Left, &s.left, s.left.is_open(), left_panel(s, k));
    let main = main.child(center(s, k, &mut layer));
    // The panel stays built while it is folded: it slides out with what it shows.
    let has_side = match s.front_doc() {
        Some(doc) => doc.has_side(),
        None => s.scene.loaded_map.is_some() || (s.left_tab == LeftTab::Files && s.files.selected.is_some()),
    };
    let open = has_side && s.right.is_open();
    let mut unseen = Vec::new();
    let side = if has_side { inspector::view(s, k, if open { &mut layer } else { &mut unseen }) } else { el() };
    let right = pane(k, Side::Right, &s.right, open, side);
    let split = row().key("split").w_full().h_full().motion(k.motion.disclosure).child(left).child(main).child(right);
    let page = col()
        .key("window")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .on_drop_files(|s: &mut EditorState, files, _| import_dialog::dropped(s, files))
        .child(top)
        .child(line(k))
        .child(el().w_full().grow(1.0).min_h(0.0).child(split))
        .child(line(k))
        .child(status_bar(s, k));
    entity_menu(s, k, &mut layer);
    dialogs::view(s, k, &mut layer);
    notices(s, k, &mut layer);
    rune_kit::root(page, layer)
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn state(self, s: &mut EditorState) -> &mut PaneState {
        match self {
            Self::Left => &mut s.left,
            Self::Right => &mut s.right,
        }
    }
}

/// The width of the strip between a panel and the middle.
const GRIP: f32 = 5.0;

/// A side panel with its grip. Folding it narrows a window onto it: the panel keeps its own width
/// and slides out over the edge it stands at.
fn pane(k: &Kit, side: Side, state: &PaneState, open: bool, content: El) -> El {
    let width = state.width() + GRIP;
    let spring = k.motion.disclosure;
    let body = row().key("pane-body").w(width).h_full().motion(spring);
    let panel = el().key("pane-panel").w(state.width()).h_full().child(content);
    let (key, body) = match side {
        Side::Left => ("left-slot", body.pin(None, Some(0.0), Some(0.0), Some(0.0)).child(panel).child(grip(k, side))),
        Side::Right => ("right-slot", body.pin(Some(0.0), Some(0.0), None, Some(0.0)).child(grip(k, side)).child(panel)),
    };
    let slot = el().key(key).w(if open { width } else { 0.0 }).h_full().motion(spring).clip_soft(0.0).child(body);
    if open { slot } else { slot.a11y_hidden().inert() }
}

/// The line between a panel and the middle; dragging it changes the panel's width.
fn grip(k: &Kit, side: Side) -> El {
    let (key, sign) = match side {
        Side::Left => ("left-grip", 1.0),
        Side::Right => ("right-grip", -1.0),
    };
    el().key(key)
        .w(GRIP)
        .h_full()
        .center()
        .cursor(Cursor::ResizeColumn)
        .hover(k.c.hover)
        .on_drag(move |s: &mut EditorState, d, tx| {
            if d.phase == Phase::Down {
                d.data = side.state(s).width();
            }
            let width = d.data + d.dx * sign;
            side.state(s).set_width(width);
            // The edge stays under the pointer.
            tx.instant();
        })
        .on_double_press(move |s: &mut EditorState| side.state(s).reset_width())
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
}

fn menu_item(s: &EditorState, command: Command) -> MenuItem {
    let mut item = MenuItem::new(command.label())
        .key(format!("{command:?}"))
        .shortcut(command.keys())
        .disabled(!command.enabled(s))
        .on_select_tx(move |s: &mut EditorState, tx| {
            s.menu = None;
            s.context = None;
            command.run(s, tx);
        });
    if let Some(on) = command.checked(s) {
        item = item.checked(on);
    }
    item
}

fn fill_menu(s: &EditorState, mut menu: Menu, commands: &[Option<Command>]) -> Menu {
    for command in commands {
        menu = match command {
            Some(c) => menu.item(menu_item(s, *c)),
            None => menu.separator(),
        };
    }
    menu
}

fn top_bar(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let mut bar = Menubar::new("menubar")
        .control_size(ControlSize::Small)
        .open(s.menu.as_deref())
        .on_open_change(|s: &mut EditorState, key| s.menu = key.map(str::to_owned));
    for (title, commands) in MENUS {
        let key = format!("menu-{}", title.to_ascii_lowercase());
        bar = bar.menu(MenubarMenu::new(title, fill_menu(s, Menu::new(key), commands)));
    }
    let folder = &s.settings.mod_folder;
    let into = if folder.is_empty() { "Choose a mod…".to_owned() } else { folder.clone() };
    let unsaved = s.unsaved();
    let save = if unsaved == 0 { "Saved".to_owned() } else { format!("Save {}", plural(unsaved, "change")) };
    row()
        .key("top-bar")
        .w_full()
        .h(40.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .child(bar.build(k, layer))
        .child(el().grow(1.0))
        .child(
            Button::new("Play")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&theme::PLAY)
                .help(if s.map().is_some() { "Start the game in this map (F5)" } else { "Open a map first, then play it from here" })
                .disabled(!Command::Play.enabled(s))
                .on_press(|s: &mut EditorState, tx: &mut Tx| Command::Play.run(s, tx))
                .build(k)
                .key("play"),
        )
        .child(el().w(1.0).h(16.0).fill(k.c.border_weak))
        .child(muted(k, "Mod").pl(4.0))
        .child(
            Button::new(into)
                .control_size(ControlSize::Small)
                .help("The mod folder your changes are saved into")
                .disabled(!Command::ChooseMod.enabled(s))
                .on_press(|s: &mut EditorState, tx: &mut Tx| Command::ChooseMod.run(s, tx))
                .build(k)
                .key("choose-mod"),
        )
        .child(
            Button::new(save)
                .control_size(ControlSize::Small)
                .variant(if unsaved == 0 { ButtonVariant::Ghost } else { ButtonVariant::Contrast })
                .disabled(unsaved == 0)
                .help("Save to the mod (Ctrl+S)")
                .on_press(|s: &mut EditorState, tx: &mut Tx| Command::Save.run(s, tx))
                .build(k)
                .key("save"),
        )
}

fn left_panel(s: &EditorState, k: &'static Kit) -> El {
    const TABS: [LeftTab; 3] = [LeftTab::Map, LeftTab::Files, LeftTab::Problems];
    // The third one is only there while a map is being checked.
    let names: &[&str] = if s.check.is_some() { &["Map", "Files", "Problems"] } else { &["Map", "Files"] };
    let tabs = SegmentedControl::new(names, TABS.iter().position(|t| *t == s.left_tab))
        .label("Left panel")
        .width(None)
        .as_tabs()
        .on_pick(|s: &mut EditorState, i, _| s.left_tab = TABS[i])
        .build(theme::switch_kit())
        .key("left-tabs");
    let body = match s.left_tab {
        LeftTab::Map => map_panel::view(s, k),
        LeftTab::Files => files_panel::view(s, k),
        LeftTab::Problems => problems_panel::view(s, k),
    };
    col()
        .key("left-panel")
        .w_full()
        .h_full()
        .pt(10.0)
        .gap(8.0)
        .child(el().w_full().px(PAD).child(tabs))
        .child(body)
}

/// The 3D view and the open files, with tabs once there is something to switch between.
fn center(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let body = match s.front_doc() {
        Some(doc) => doc.view(s, k, layer),
        None => viewport_panel::view(s, k),
    };
    let mut out = col().key("center").w_full().h_full().clip_soft(0.0);
    if !s.docs.is_empty() {
        let map = s.map().map_or("Start".to_owned(), |m| s.shown_map_name(m.stem()));
        let changed = s.map_scene().has_unsaved_edits();
        let mut tabs = row().w_full().h(38.0).px(6.0).gap(2.0).center_y().clip_soft(0.0);
        tabs = tabs.child(tab(k, "3d", &theme::MAP, map, changed, None, s.front.is_none()));
        for (i, doc) in s.docs.iter().enumerate() {
            tabs = tabs.child(tab(k, doc.path(), tab_icon(doc), doc.name().to_owned(), doc.changes() > 0, Some(i), s.front == Some(i)));
        }
        out = out.child(tabs.key("tabs")).child(line(k).key("tabs-line"));
    }
    out.child(el().key("page").w_full().grow(1.0).min_h(0.0).child(body))
}

/// What a file is, at a glance.
fn tab_icon(doc: &Doc) -> &'static rune::Icon {
    match doc {
        Doc::Dialogue(_) => &theme::TALK,
        Doc::Data(d) => d.icon(),
        Doc::Text(_) => &glyphs::FILE_CODE,
        Doc::Log(_) => &glyphs::FILE_TEXT,
        Doc::Find(_) => &glyphs::SEARCH,
        Doc::Conflicts(_) => &glyphs::WARNING,
        Doc::Scripts(_) => &glyphs::CIRCLE_CHECK,
        Doc::Voices(_) => &glyphs::MIC,
    }
}

/// One of the tabs. They get narrower together when there are many, down to their icons.
fn tab(k: &Kit, key: &str, icon: &'static rune::Icon, title: String, changed: bool, doc: Option<usize>, active: bool) -> El {
    let help = if doc.is_some() { key.to_owned() } else { title.clone() };
    let mut out = row()
        .key(format!("tab-{key}"))
        .help(if changed { format!("{help}\nNot saved yet") } else { help })
        .role("tab")
        .label(if changed { format!("{title}*") } else { title.clone() })
        .a11y_selected(active)
        .h(28.0)
        .min_w(34.0)
        .max_w(220.0)
        .px(10.0)
        .gap(7.0)
        .center_y()
        .clip_soft(0.0)
        .radius(k.radius.md)
        .fill(if active { k.c.layer_02 } else { Color::TRANSPARENT })
        .hover(k.c.hover)
        .on_press(move |s: &mut EditorState| {
            s.commit_property();
            s.front = doc;
        })
        .child(theme::glyph(icon, 14.0, if active { theme::accent() } else { k.c.icon_muted }))
        .child(
            text(title).font(k.ty.small_medium).color(if active { k.c.text_base } else { k.c.text_muted }).truncate().shrink().min_w(0.0),
        );
    // the open one keeps its whole name
    out = if active { out } else { out.shrink() };
    if changed {
        out = out.child(el().size(6.0, 6.0).radius(3.0).fill(k.c.warning.fg));
    }
    if let Some(i) = doc {
        out = out
            .pr(4.0)
            .on_middle_press(move |s: &mut EditorState| s.ask_to_close(i))
            .child(icon_button(k, &format!("close-{key}"), &glyphs::CLOSE, "Close (Ctrl+W)", move |s, _| s.ask_to_close(i)));
    }
    out
}

/// A key and what it does, for the line at the bottom.
fn key_hint(k: &Kit, keys: &str, what: &str) -> El {
    row()
        .gap(6.0)
        .center_y()
        .child(
            el().h(16.0).px(5.0).center().radius(k.radius.xs).fill(k.c.layer_02).child(
                text(keys.to_owned()).font(rune::TextStyle { size: 11.0, ..k.ty.small_medium }.lh(14.0)).color(k.c.text_muted),
            ),
        )
        .child(muted(k, what).color(k.c.text_faint))
}

/// The keys that help right now.
fn key_hints(s: &EditorState) -> &'static [(&'static str, &'static str)] {
    if s.is_flying() {
        &[("W A S D", "fly"), ("E Q", "up, down"), ("Shift", "faster")]
    } else if s.tree_shown() {
        &[("Drag", "slide"), ("Wheel", "closer"), ("Drag a dot", "lead a reply somewhere"), ("F", "go to the line")]
    } else if !s.editing_map() || s.mouse.transform.is_some() {
        &[]
    } else if s.scene.selection().is_empty() {
        &[("Click", "select"), ("Middle button", "look around"), ("Wheel", "closer"), ("Right button + W A S D", "fly")]
    } else {
        &[("G", "move"), ("R", "rotate"), ("End", "to the floor"), ("Shift+D", "duplicate"), ("X", "delete"), ("F", "go to it")]
    }
}

fn status_bar(s: &EditorState, k: &'static Kit) -> El {
    let mut bar = row().key("status").w_full().h(26.0).px(PAD).gap(14.0).clip_soft(0.0).center_y();
    let start_page = s.scene.loaded_map.is_none() && s.front_doc().is_none(); // says it in the middle
    if let Some(busy) = s.busy.as_ref().filter(|_| !start_page) {
        bar = bar.child(row().gap(6.0).center_y().child(theme::wheel(k, 12.0)).child(muted(k, format!("{busy}…"))));
    } else if let Some(map) = s.map() {
        let name = s.shown_map_name(map.stem());
        bar = bar.child(muted(k, name).shrink().truncate()).child(muted(k, map.stem().to_owned()).color(k.c.text_faint));
        if map.blse_patches_applied > 0 {
            bar = bar.child(muted(k, "with your mods' changes"));
        }
    }
    bar = bar.child(el().grow(1.0));
    if s.busy.is_none() {
        bar = bar.children(key_hints(s).iter().map(|(keys, what)| key_hint(k, keys, what)));
        bar = bar.child(el().grow(1.0));
    }
    if let Some(status) = s.assistant_status() {
        bar = bar.child(muted(k, status));
    }
    if s.editing_map() {
        match s.scene.selection() {
            [] => {}
            [one] => {
                if let Some(e) = s.scene.get(*one) {
                    let p = s.scene.pivot(e);
                    bar = bar.child(muted(k, format!("x {:.0}  y {:.0}  z {:.0}", p.x, p.y, p.z)).help("Where it is in the map"));
                }
            }
            many => bar = bar.child(muted(k, format!("{} selected", many.len()))),
        }
        if s.viewport.snap {
            bar = bar.child(muted(k, format!("Snapping to {}", s.viewport.grid)));
        }
    }
    bar
}

fn entity_menu(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) {
    if s.context.is_some() {
        let menu = context_menu("entity-menu", el(), s.context).on_close(|s: &mut EditorState| s.context = None);
        fill_menu(s, menu, &ENTITY_MENU).build_overlay(k, layer);
    }
}

fn notices(s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) {
    if s.notices.is_empty() {
        return;
    }
    let mut region = ToastRegion::new();
    for n in &s.notices {
        let id = n.id;
        let (glyph, color) = match n.tone {
            Tone::Good => (&glyphs::CIRCLE_CHECK, k.c.success.fg),
            Tone::Info => (&glyphs::INFO, k.c.text_muted),
            Tone::Bad => (&glyphs::WARNING, k.c.warning.fg),
        };
        let mut toast = Toast::new(format!("notice-{id}"), n.title.clone())
            .wrap_title(true)
            .lead(theme::glyph(glyph, 16.0, color))
            .width(400.0)
            .on_close(move |s: &mut EditorState| s.notices.retain(|n| n.id != id));
        if !n.body.is_empty() {
            // not as its description, which lets the long path of a file run out of the box
            toast = toast.child(rune::text(n.body.clone()).font(k.ty.small).color(k.c.text_muted).wrap_anywhere().w_full().pl(28.0));
        }
        region = region.toast(toast.build(k));
    }
    layer.push(region.build(k));
}
