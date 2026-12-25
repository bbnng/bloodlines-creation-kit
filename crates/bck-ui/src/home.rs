//! What is in the middle before a map is open: where to go from here.

use rune::{El, Icon, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, glyphs};

use crate::EditorState;
use crate::commands::{Command, choose_game};
use crate::theme::{self, glyph, heading, hint, muted, wheel};
use crate::viewport_panel::map_row;

/// The way in for each thing people come to change.
const WAYS: [(Command, &Icon, &str, &str); 6] = [
    (Command::OpenMap, &theme::MAP, "Open map", "Edit levels in 3D, place entities, and wire connections"),
    (Command::NewDialogue, &theme::TALK, "New conversation", "Write NPC dialogue lines and player replies"),
    (Command::Quests, &theme::FLAG, "Quests", "Quest stages, journal entries, and rewards"),
    (Command::Items, &theme::BOX, "Items", "Weapons, armor, and inventory items"),
    (Command::Stats, &theme::PERSON, "Character stats", "NPC health, attributes, and combat templates"),
    (Command::Voices, &glyphs::MIC, "Voices & lip sync", "Voice recordings and automatic lip sync"),
];

/// For those who have not opened one yet: the four hubs.
const FIRST_MAPS: [&str; 4] = ["maps/sm_hub_1.bsp", "maps/la_hub_1.bsp", "maps/hw_hub_1.bsp", "maps/ch_hub_1.bsp"];

pub fn view(s: &EditorState, k: &'static Kit) -> El {
    let page = el().absolute(0.0, 0.0).w_full().h_full().center().fill(k.c.bg_deep);
    let card = || col().w(400.0).padding(24.0).gap(14.0).radius(k.radius.xl).fill(k.c.layer_01).border(1.0, k.c.border_weak);
    if let Some(busy) = &s.busy {
        return page.child(col().gap(18.0).center().child(wheel(k, 40.0)).child(heading(k, format!("{busy}…"))));
    }
    if s.vfs.is_empty() {
        let choose = Button::new("Choose folder…")
            .variant(ButtonVariant::Contrast)
            .on_press(|_: &mut EditorState, tx: &mut Tx| choose_game(tx))
            .build(k)
            .key("start-folder");
        return page.child(
            card()
                .child(title(k, "Locate Bloodlines"))
                .child(hint(k, "Select your Vampire: The Masquerade - Bloodlines install folder (the one containing Vampire.exe)."))
                .child(row().child(choose)),
        );
    }

    let mut ways = col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(2.0);
    for (command, icon, name, about) in WAYS {
        let key = if command == Command::OpenMap { "start-open".to_owned() } else { format!("start-{command:?}") };
        ways = ways.child(
            row()
                .key(key)
                .role("button")
                .label(name)
                .w_full()
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(k.radius.lg)
                .hover(k.c.hover)
                .focusable(true)
                .on_press(move |s: &mut EditorState, tx: &mut Tx| command.run(s, tx))
                .child(el().size(32.0, 32.0).center().radius(k.radius.lg).fill(theme::chosen()).child(glyph(icon, 16.0, theme::accent())))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(name).font(k.ty.ui_medium).color(k.c.text_base))
                        .child(muted(k, about).truncate()),
                )
                .child(muted(k, command.keys()).color(k.c.text_faint)),
        );
    }

    let recent = &s.settings.recent_maps;
    let first: Vec<String> = FIRST_MAPS.iter().filter(|m| s.vfs.get(m).is_some()).map(|m| (*m).to_owned()).collect();
    let (caption, maps) = if recent.is_empty() { ("Hub maps", &first) } else { ("Recent maps", recent) };
    let list = col()
        .w(260.0)
        .child(el().px(8.0).pb(6.0).pt(10.0).child(muted(k, caption)))
        .children(maps.iter().map(|m| map_row(s, k, m, false)));

    let folder = s.settings.mod_folder.trim();
    let saved = if folder.is_empty() {
        "All changes save to a standalone mod folder. Base game files are never modified."
    } else {
        "Saving edits to this mod. Base game files are never modified."
    };
    let choose = Button::new(if folder.is_empty() { "New mod…" } else { "Switch mod…" })
        .control_size(ControlSize::Small)
        .on_press(|s: &mut EditorState, tx: &mut Tx| Command::ChooseMod.run(s, tx))
        .build(k)
        .key("start-mod");
    let mut about = col().grow(1.0).min_w(0.0).gap(2.0);
    if !folder.is_empty() {
        about = about.child(text(folder.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate());
    }
    let own = row()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(12.0)
        .center_y()
        .radius(k.radius.lg)
        .fill(k.c.page)
        .border(1.0, k.c.border_weak)
        .child(glyph(&glyphs::FOLDER, 16.0, theme::accent()))
        .child(about.child(muted(k, saved).truncate()))
        .child(choose);
    let guide = Button::new("Guide")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut EditorState, tx: &mut Tx| Command::Guide.run(s, tx))
        .build(k)
        .key("start-guide");
    let keys = Button::new("Shortcuts")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(|s: &mut EditorState, tx: &mut Tx| Command::Shortcuts.run(s, tx))
        .build(k)
        .key("start-keys");
    page.child(
        col()
            .w_full()
            .max_w(800.0)
            .px(24.0)
            .gap(20.0)
            .child(
                row().w_full().center_y().child(title(k, "Bloodlines Creation Kit")).child(el().grow(1.0)).child(guide).child(keys),
            )
            .child(own)
            .child(row().w_full().gap(24.0).items_start().child(ways).child(list)),
    )
}

fn title(k: &Kit, words: &str) -> El {
    text(words.to_owned()).font(rune::TextStyle { size: 20.0, ..k.ty.ui_medium }.lh(26.0)).color(k.c.text_base)
}
