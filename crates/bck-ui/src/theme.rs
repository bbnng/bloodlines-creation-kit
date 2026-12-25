//! Colors and the small building blocks every panel uses, so they all look alike.

use std::sync::OnceLock;

use bck_project::Kind;
use rune::{Color, El, HelpLook, Icon, TextEdit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{
    CheckboxColors, ControlSize, DialogMetrics, IconButton, IconButtonVariant, Kit, MenuMetrics, PaletteSeed, PopupRowMetrics, ScrollBar,
    Spinner, TextInput, glyphs,
};

use crate::EditorState;

pub const ROW: f32 = 26.0;
pub const PAD: f32 = 12.0;

pub fn kit() -> &'static Kit {
    static KIT: OnceLock<Kit> = OnceLock::new();
    KIT.get_or_init(|| {
        let hex = |c: &str| rune::color::hex(c).expect("valid hex color");
        let mut kit = Kit::from_palette(PaletteSeed { bg: hex("#0c0b0f"), fg: hex("#ece8e4"), accent: hex("#ad2440") });
        // One size for what a line says, a little less for what is said about it. On the pixels of
        // an ordinary screen letters of 13 come out as tall as those of 14, and look squeezed.
        let ui = TextStyle { size: 12.5, ..kit.ty.ui }.lh(18.0);
        kit.ty.ui = ui;
        kit.ty.ui_medium = TextStyle { size: 12.5, ..kit.ty.ui_medium }.lh(18.0);
        kit.ty.text_small.size = 12.5;
        kit.ty.text_small_medium.size = 12.5;
        kit.ty.ui_compact = ui.lh(16.0);
        kit.ty.small = TextStyle { size: 12.0, ..kit.ty.small }.lh(16.0);
        kit.ty.small_medium = TextStyle { size: 12.0, ..kit.ty.small_medium }.lh(16.0);
        // Steps of light: a field is sunk into its panel, a card stands on it, a menu above both.
        let c = &mut kit.c;
        c.page = hex("#141318");
        c.layer_01 = hex("#1b1a20");
        c.layer_02 = hex("#24232a");
        c.layer_03 = hex("#302e37");
        c.layer_04 = hex("#3a3842");
        c.bg_button_neutral = c.layer_02;
        c.border_weak = hex("#29272f");
        c.bg_contrast = hex("#ad2440");
        c.text_contrast = hex("#fff4f2");
        c.icon_contrast = c.text_contrast;
        c.contrast_hover = Color::WHITE.alpha(0.10);
        c.contrast_pressed = Color::BLACK.alpha(0.15);
        // The toolkit's blue belongs to no other color here.
        c.border_focus = hex("#a59d97");
        c.scrim = Color::BLACK.alpha(0.55);
        let edge = Some(hex("#36343e"));
        kit.metrics.menu =
            Some(MenuMetrics { padding: 4.0, border_width: 1.0, border_color: edge, fill: Some(c.layer_01), ..MenuMetrics::kit(&kit) });
        kit.metrics.dialog = Some(DialogMetrics {
            radius: kit.radius.xl,
            border_width: 1.0,
            border_color: edge,
            title: Some(TextStyle { size: 15.0, ..kit.ty.ui_medium }.lh(20.0)),
            ..DialogMetrics::kit(&kit)
        });
        kit.metrics.checkbox = Some(CheckboxColors {
            fill: hex("#ad2440"),
            border: hex("#ad2440"),
            mark: hex("#fff4f2"),
            unchecked_fill: Some(kit.c.bg_base),
            unchecked_border: Some(hex("#45424d")),
            ..CheckboxColors::kit(&kit)
        });
        kit.metrics.popup_row = Some(PopupRowMetrics { height: 26.0, ..PopupRowMetrics::kit(&kit) });
        kit
    })
}

/// The one color of its own the editor has, light enough for icons and lines. The deeper tone
/// (`bg_accent`) fills buttons, and `chosen` is what is left of it behind a selected line.
pub fn accent() -> Color {
    rune::color::hex("#dc4a62").expect("valid hex color")
}

pub fn chosen() -> Color {
    rune::color::hex("#3f1d28").expect("valid hex color")
}

/// A turning wheel for work that takes a while.
pub fn wheel(k: &Kit, size: f32) -> El {
    Spinner::new().size(size).color(accent()).build(k)
}

/// A place for a value: sunk into the panel, with a thin edge.
pub fn well(k: &Kit, e: El) -> El {
    e.radius(k.radius.sm).fill(k.c.bg_base).border(1.0, k.c.border_weak).hover(k.c.hover)
}

/// The toolkit draws the chosen part of a switch darker than the rest. Here it stands out.
pub fn switch_kit() -> &'static Kit {
    static KIT: OnceLock<Kit> = OnceLock::new();
    KIT.get_or_init(|| {
        let mut kit = kit().clone();
        kit.c.layer_01 = kit.c.bg_base;
        kit.c.bg_base = kit.c.layer_03;
        kit.c.border_strong = Color::TRANSPARENT;
        kit
    })
}

/// For the text editor: its line numbers stand on the same ground as the text, to the very bottom.
pub fn flat_kit() -> &'static Kit {
    static KIT: OnceLock<Kit> = OnceLock::new();
    KIT.get_or_init(|| {
        let mut kit = kit().clone();
        kit.c.layer_01 = kit.c.bg_base;
        kit
    })
}

/// How the explanation looks that appears under the mouse.
pub fn help_look() -> HelpLook {
    let k = kit();
    HelpLook::system(true)
        .fill(k.c.layer_02)
        .ink(k.c.text_base)
        .ring(1.0, k.c.layer_04)
        .radius(k.radius.md)
        .padding(9.0, 6.0)
        .font(k.ty.small)
        .max_width(Some(320.0))
        .delay(0.45)
}

macro_rules! icons {
    ($($name:ident = $body:literal;)*) => {
        $(pub static $name: Icon = Icon { name: concat!("bck-", stringify!($name)), view: 16.0, body: $body };)*
    };
}

icons! {
    MOVE = r#"<path d="M8 1.5V14.5M1.5 8H14.5M6 3.5L8 1.5L10 3.5M6 12.5L8 14.5L10 12.5M3.5 6L1.5 8L3.5 10M12.5 6L14.5 8L12.5 10" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
    ROTATE = r#"<path d="M13 8A5 5 0 1 1 11.3 4.2" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" fill="none"/><path d="M11.6 1.6V4.5H8.7" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
    SNAP = r#"<path d="M4 2.5V8A4 4 0 0 0 12 8V2.5M4 5H6.5M12 5H9.5M6.5 2.5V8A1.5 1.5 0 0 0 9.5 8V2.5M4 2.5H6.5M9.5 2.5H12" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/>"#;
    PLAY = r#"<path d="M5 3.2V12.8L12.6 8Z" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/>"#;
    STOP = r#"<path d="M4.5 4.5H11.5V11.5H4.5Z" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/>"#;
    MAP = r#"<path d="M2 4L6 2.5L10 4L14 2.5V12L10 13.5L6 12L2 13.5ZM6 2.5V12M10 4V13.5" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/>"#;
    TALK = r#"<path d="M2.5 3.5H13.5V11H8L5 13.5V11H2.5ZM5 6.2H11M5 8.4H9" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
    FLAG = r#"<path d="M4 14V2.5M4 3H12.5L10.5 6L12.5 9H4" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
    BOX = r#"<path d="M8 2L13.5 4.8V11.2L8 14L2.5 11.2V4.8ZM2.5 4.8L8 7.6L13.5 4.8M8 7.6V14" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/>"#;
    PERSON = r#"<path d="M8 7.5A2.6 2.6 0 1 0 8 2.3A2.6 2.6 0 0 0 8 7.5ZM3 13.7C3 11 5 9.6 8 9.6S13 11 13 13.7" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
    SHIRT = r#"<path d="M5.5 2.5L2 4.8L3.4 7.4L4.7 6.8V13.5H11.3V6.8L12.6 7.4L14 4.8L10.5 2.5C10 4 6 4 5.5 2.5Z" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" fill="none"/>"#;
    COINS = r#"<path d="M2.5 5.5H13.5L12.6 13.5H3.4ZM5.5 7.5V4.8A2.5 2.5 0 0 1 10.5 4.8V7.5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
    TRASH = r#"<path d="M3 4.5H13M6.5 4.5V3H9.5V4.5M4.5 4.5L5 13H11L11.5 4.5M6.8 7V10.5M9.2 7V10.5" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
}

/// The color dot that marks what sort of thing an entity is, here and in the 3D view.
pub fn kind_dot(kind: Kind) -> El {
    let [r, g, b] = kind.color();
    el().size(8.0, 8.0).radius(4.0).fill(Color { r: r * r, g: g * g, b: b * b, a: 1.0 }) // as in the 3D view
}

pub fn heading(k: &Kit, title: impl Into<String>) -> El {
    text(title.into()).font(k.ty.ui_medium).color(k.c.text_base).truncate()
}

pub fn muted(k: &Kit, s: impl Into<String>) -> El {
    text(s.into()).font(k.ty.small).color(k.c.text_muted)
}

pub fn hint(k: &Kit, s: impl Into<String>) -> El {
    muted(k, s).wrap_anywhere()
}

pub fn line(k: &Kit) -> El {
    el().w_full().h(1.0).fill(k.c.border_weak)
}

/// A scrolling column that takes the space that is left.
pub fn scrolling(k: &Kit, key: &str, content: El) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(content)
        .scroll_bar(k)
}

/// A search field; the caller connects it to its text.
pub fn search(edit: &TextEdit, placeholder: &str) -> TextInput {
    let field = TextInput::new(edit).placeholder(placeholder).leading_icon(&glyphs::SEARCH).width(None).height(28.0);
    if edit.text.is_empty() { field } else { field.clear_button() }
}

/// One selectable line of a list.
pub fn list_row(k: &Kit, selected: bool) -> El {
    row()
        .w_full()
        .h(ROW)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(if selected { chosen() } else { Color::TRANSPARENT })
        .hover(k.c.hover)
}

/// A small button that is only an icon; `help` says what it does.
pub fn icon_button(
    k: &Kit,
    key: &str,
    glyph: &'static Icon,
    help: &str,
    press: impl Fn(&mut EditorState, &mut Tx) + 'static,
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(help)
        .help(help)
        .on_press(press)
        .build(k)
        .key(key)
}

/// One of a few choices beside each other.
pub fn chip(k: &Kit, label: &str, on: bool, press: impl Fn(&mut EditorState, &mut Tx) + 'static) -> El {
    el().key(format!("chip-{label}"))
        .h(24.0)
        .px(8.0)
        .center()
        .radius(k.radius.sm)
        .fill(if on { chosen() } else { Color::TRANSPARENT })
        .hover(k.c.hover)
        .on_press(press)
        .child(text(label.to_owned()).font(k.ty.small_medium).color(if on { k.c.text_base } else { k.c.text_muted }))
}

/// What a panel shows while it has nothing to list.
pub fn empty(k: &Kit, title: &str, body: &str) -> El {
    col()
        .w_full()
        .padding(PAD)
        .gap(4.0)
        .child(heading(k, title))
        .child(hint(k, body))
}

/// What a whole window shows while it has nothing to list.
pub fn blank(k: &Kit, i: &'static Icon, title: &str, body: &str) -> El {
    let badge = el().size(44.0, 44.0).center().radius(22.0).fill(k.c.layer_01).child(glyph(i, 20.0, k.c.icon_muted));
    el().w_full().grow(1.0).min_h(0.0).center().padding(PAD).child(
        col()
            .max_w(560.0)
            .gap(6.0)
            .items_center()
            .pb(60.0)
            .child(badge)
            .child(heading(k, title).pt(8.0))
            .child(hint(k, body)),
    )
}

pub fn glyph(i: &'static Icon, size: f32, color: Color) -> El {
    icon(i, size).color(color)
}

/// `1234567` -> `1,234,567`
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `1 change`, `3 changes`
pub fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        return format!("1 {one}");
    }
    let many = match one.strip_suffix('y') {
        Some(stem) if !stem.ends_with(['a', 'e', 'i', 'o', 'u']) => format!("{stem}ies"),
        _ if one.ends_with("ch") || one.ends_with("sh") || one.ends_with(['s', 'x']) => format!("{one}es"),
        _ => format!("{one}s"),
    };
    format!("{} {many}", count(n))
}

#[cfg(test)]
mod tests {
    use super::plural;

    #[test]
    fn more_than_one() {
        let all = [(1, "match"), (2, "match"), (3, "entity"), (2, "entry"), (2, "key"), (0, "file")].map(|(n, one)| plural(n, one));
        assert_eq!(all, ["1 match", "2 matches", "3 entities", "2 entries", "2 keys", "0 files"]);
    }
}
