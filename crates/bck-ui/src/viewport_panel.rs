//! The 3D view with its few controls on top.

use bck_viewport::{GizmoMode, VIEWPORT_KEY, VIEWPORT_SLOT};
use rune::{Color, Cursor, El, PointerButton, Tx, WheelEvent, effect, el, row, text};
use rune_kit::{Button, ControlSize, Kit, SegmentedControl};

use crate::EditorState;
use crate::commands::Command;
use crate::theme::{self, MOVE, ROTATE, SNAP, glyph, muted};

/// A small panel that floats over the 3D view.
fn floating(k: &Kit) -> El {
    let c = k.c.bg_base;
    row().padding(4.0).gap(4.0).center_y().radius(k.radius.md).fill(Color { a: 0.88, ..c }).border(1.0, k.c.border_weak)
}

pub fn view(s: &EditorState, k: &'static Kit) -> El {
    let mut pane = el()
        .key("viewport-pane")
        .w_full()
        .h_full()
        .clip_soft(0.0)
        .focusable(true)
        .cursor(if s.mouse.transform.is_some() { Cursor::Move } else { Cursor::Default })
        .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
        .on_pointer_move_local(|s: &mut EditorState, p, tx| s.mouse_moved(p, tx))
        .on_drag(|s: &mut EditorState, d, tx| s.mouse_dragged(d, tx))
        .on_wheel(|s: &mut EditorState, ev: WheelEvent, _| {
            s.viewport.camera.zoom(ev.dy);
            true
        })
        .child(effect(VIEWPORT_SLOT).key(VIEWPORT_KEY).w_full().h_full());
    if s.scene.loaded_map.is_none() {
        return pane.child(crate::home::view(s, k).key("start-page"));
    }
    if let Some((a, b)) = s.mouse.select_box {
        let (lo, size) = (a.min(b), (a - b).abs());
        let c = k.c.text_base;
        pane = pane.child(
            el().key("select-box").absolute(lo.x, lo.y).size(size.x, size.y).fill(Color { a: 0.07, ..c }).border(1.0, Color { a: 0.6, ..c }),
        );
    }
    if let Some(model) = s.model_shown() {
        let back = if s.map().is_some() { "Back to the map" } else { "Close" };
        let bar = floating(k)
            .pl(10.0)
            .child(muted(k, model.to_owned()))
            .child(
                Button::new(back)
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut EditorState| s.close_model())
                    .build(k)
                    .key("close-model"),
            );
        return pane.child(bar.absolute(10.0, 10.0).key("model-bar"));
    }
    pane = pane.child(tools(s, k).absolute(10.0, 10.0).key("tools"));
    if let Some(doing) = s.transform_text() {
        let keys = "X, Y, Z: axis    0-9: exact amount    Ctrl: snap    Enter: done    Esc: cancel";
        let bar = floating(k)
            .px(12.0)
            .h(32.0)
            .gap(16.0)
            .child(text(doing).font(k.ty.small_medium).color(k.c.text_base))
            .child(muted(k, keys));
        pane = pane.child(row().key("transform-bar").pin(Some(0.0), None, Some(0.0), Some(12.0)).justify_center().child(bar));
    }
    pane
}

fn tools(s: &EditorState, k: &'static Kit) -> El {
    let mode = usize::from(s.viewport.gizmo == GizmoMode::Rotate);
    let modes = SegmentedControl::icons_only(&[("Move (G)", &MOVE), ("Rotate (R)", &ROTATE)], Some(mode))
        .label("What dragging a handle does")
        .segment_size(30.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            s.viewport.gizmo = if i == 0 { GizmoMode::Move } else { GizmoMode::Rotate };
        })
        .build(theme::switch_kit())
        .key("gizmo-mode");
    let on = s.viewport.snap;
    let snap = row()
        .key("snap")
        .h(24.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(k.radius.sm)
        .fill(if on { theme::chosen() } else { Color::TRANSPARENT })
        .hover(k.c.hover)
        .help("Snap to the grid (Shift+Tab). [ and ] change its size, Ctrl switches it while moving.")
        .on_press(|s: &mut EditorState, tx: &mut Tx| Command::Snap.run(s, tx))
        .child(glyph(&SNAP, 14.0, if on { k.c.icon_base } else { k.c.icon_muted }))
        .child(text(format!("{}", s.viewport.grid)).font(k.ty.small).color(if on { k.c.text_base } else { k.c.text_muted }));
    floating(k).child(modes).child(snap)
}

/// A map with its name in the game.
pub fn map_row(s: &EditorState, k: &Kit, path: &str, selected: bool) -> El {
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".bsp").to_owned();
    let shown = s.shown_map_name(&stem);
    let path = path.to_owned();
    crate::theme::list_row(k, selected)
        .key(format!("map-{stem}"))
        .on_press(move |s: &mut EditorState| s.open_map(&path))
        .child(text(shown).font(k.ty.ui_compact).color(k.c.text_base).truncate())
        .child(el().grow(1.0))
        .child(muted(k, stem))
}
