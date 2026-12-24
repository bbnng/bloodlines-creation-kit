//! The installed mods: their order, and which are on.

use bck_project::{Conflict, find_conflicts};
use bck_vfs::{BlseModInfo, mods_of, save_order};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, Kit, glyphs};

use crate::EditorState;
use crate::dialogs::{Dialog, button, close, footer};
use crate::state::Tone;
use crate::theme::{self, hint, icon_button, muted};

pub struct ModList {
    mods: Vec<BlseModInfo>,
    before: Vec<(String, bool)>,
    /// What they take from each other in the order shown.
    conflicts: Vec<Conflict>,
}

impl ModList {
    fn order(&self) -> Vec<(String, bool)> {
        self.mods.iter().map(|m| (m.folder_name.clone(), m.enabled)).collect()
    }
}

/// Changes the list, and looks what that means for conflicts.
fn change(s: &mut EditorState, f: impl FnOnce(&mut Vec<BlseModInfo>)) {
    let vfs = s.vfs.clone();
    if let Some(l) = list(s) {
        f(&mut l.mods);
        l.conflicts = find_conflicts(&vfs, &l.mods);
    }
}

fn list(s: &mut EditorState) -> Option<&mut ModList> {
    match &mut s.dialog {
        Some(Dialog::Mods(m)) => Some(m),
        _ => None,
    }
}

impl EditorState {
    pub fn open_mods(&mut self) {
        let Some(root) = &self.settings.game else { return };
        match mods_of(root, None) {
            Ok(mods) => {
                let mut list = ModList { conflicts: find_conflicts(&self.vfs, &mods), mods, before: Vec::new() };
                list.before = list.order();
                self.dialog = Some(Dialog::Mods(list));
            }
            Err(e) => self.tell(Tone::Bad, "Cannot read the mods", e.to_string()),
        }
    }

    fn save_mods(&mut self) {
        let Some(order) = list(self).map(|l| l.order()) else { return };
        let Some(root) = &self.settings.game else { return };
        if let Err(e) = save_order(root, &order) {
            self.tell(Tone::Bad, "The order was not saved", e.to_string());
            return;
        }
        self.dialog = None;
        let map = if self.map().is_some() { "Read everything again (Ctrl+R) to see the map with these mods." } else { "" };
        self.tell(Tone::Good, "Saved the order of your mods", map);
        self.remount();
    }
}

/// A sign on a mod that loses something to another one.
fn lost(k: &Kit, mods: &ModList, m: &BlseModInfo) -> Option<El> {
    let lost: Vec<&Conflict> = mods.conflicts.iter().filter(|c| c.loser == m.folder_name).collect();
    let mut about: Vec<String> = lost.iter().take(5).map(|c| c.sentence()).collect();
    if lost.len() > about.len() {
        about.push(format!("and {} more: Tools > Conflicts between mods", lost.len() - about.len()));
    }
    (!lost.is_empty()).then(|| {
        row()
            .gap(4.0)
            .center_y()
            .help(about.join("\n"))
            .child(theme::glyph(&glyphs::WARNING, 14.0, k.c.warning.fg))
            .child(muted(k, format!("loses {}", lost.len())).color(k.c.warning.fg))
    })
}

pub fn view(s: &EditorState, k: &'static Kit, mods: &ModList, layer: &mut Vec<El>) {
    let mut rows = col().w_full();
    let last = mods.mods.len().saturating_sub(1);
    for (i, m) in mods.mods.iter().enumerate() {
        let move_to = |to: usize| {
            move |s: &mut EditorState, _: &mut Tx| {
                change(s, |mods| {
                    if to < mods.len() {
                        mods.swap(i, to);
                    }
                });
            }
        };
        let color = if m.enabled { k.c.text_base } else { k.c.text_faint };
        let mut names = col().grow(1.0).min_w(0.0).child(text(m.display_name.clone()).font(k.ty.ui_compact).color(color).truncate());
        let mine = m.folder_name.eq_ignore_ascii_case(s.settings.mod_folder.trim());
        let about = [m.folder_name.as_str(), m.version.as_deref().unwrap_or(""), if mine { "you are working on this" } else { "" }];
        let about: Vec<&str> = about.into_iter().filter(|a| !a.is_empty()).collect();
        names = names.child(muted(k, about.join("  ·  ")).color(k.c.text_faint).truncate());
        let arrows = row()
            .child(if i > 0 { icon_button(k, &format!("up-{i}"), &glyphs::CHEVRON_UP, "Load earlier", move_to(i - 1)) } else { el().w(20.0) })
            .child(if i < last { icon_button(k, &format!("down-{i}"), &glyphs::CHEVRON_DOWN, "Load later: wins over the ones above", move_to(i + 1)) } else { el().w(20.0) });
        rows = rows.child(
            row()
                .key(format!("mod-row-{}", m.folder_name))
                .w_full()
                .h(42.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(k.radius.sm)
                .hover(k.c.hover)
                .child(
                    Checkbox::new(m.enabled)
                        .on_toggle(move |s: &mut EditorState| {
                            change(s, |mods| {
                                if let Some(m) = mods.get_mut(i) {
                                    m.enabled = !m.enabled;
                                }
                            });
                        })
                        .build(k)
                        .label(format!("Use {}", m.display_name))
                        .key(format!("mod-on-{i}")),
                )
                .child(names)
                .children(lost(k, mods, m))
                .child(arrows),
        );
    }
    let body = if mods.mods.is_empty() {
        theme::blank(k, &glyphs::FOLDER, "No mods installed yet", "Your first one is made when you save something.")
    } else {
        rows
    };
    let mut about = col().w_full().gap(2.0).child(hint(k, "The game loads them from top to bottom. If two change the same thing, the lower one wins."));
    if let Some(o) = s.organizer() {
        about = about.child(hint(k, format!("Bloodlines Mod Organizer (profile {}) follows this order.", o.profile)));
    }
    rune_kit::Dialog::new("mods", "Mods")
        .open(true)
        .on_close(close)
        .width(520.0)
        .height((230.0 + 42.0 * mods.mods.len() as f32).clamp(360.0, 600.0))
        .body_padded(false)
        .body_scrollable(false)
        .child(
            col()
                .w_full()
                .h_full()
                .child(el().w_full().px(16.0).pb(8.0).child(about))
                .child(theme::line(k))
                .child(theme::scrolling(k, "mods-list", body.w_full().padding(8.0))),
        )
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Save order", ButtonVariant::Contrast, mods.order() == mods.before, |s, _| s.save_mods()),
        ]))
        .build(k, layer);
}
