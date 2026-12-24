//! What the installed mods take from each other.

use std::borrow::Cow;

use bck_project::{Clash, Conflict, find_conflicts};
use rune::{El, GrowthSpec, Tx, col, el, row, text};
use rune_kit::Kit;

use crate::EditorState;
use crate::docs::Doc;
use crate::find_doc::Spot;
use crate::theme::{self, PAD, count, heading, line, list_row, muted};

pub const TITLE: &str = "Conflicts";

pub struct ConflictsDoc {
    all: Vec<Conflict>,
    /// Only those the chosen mod has part in.
    only_mine: bool,
    rows: Vec<Row>,
}

enum Row {
    /// A file, with how many conflicts are in it.
    File(String, usize),
    Conflict(usize),
}

fn is_of(c: &Conflict, folder: &str) -> bool {
    [&c.loser, &c.winner].iter().any(|m| m.eq_ignore_ascii_case(folder.trim()))
}

impl ConflictsDoc {
    fn fill(&mut self, folder: &str) {
        self.rows.clear();
        let mut head = 0;
        for (i, c) in self.all.iter().enumerate().filter(|(_, c)| !self.only_mine || is_of(c, folder)) {
            match self.rows.get_mut(head) {
                Some(Row::File(path, n)) if *path == c.path => *n += 1,
                _ => {
                    head = self.rows.len();
                    self.rows.push(Row::File(c.path.clone(), 1));
                }
            }
            self.rows.push(Row::Conflict(i));
        }
    }
}

fn front(s: &mut EditorState) -> Option<&mut ConflictsDoc> {
    match s.front_doc_mut()? {
        Doc::Conflicts(d) => Some(d),
        _ => None,
    }
}

impl EditorState {
    pub fn open_conflicts(&mut self) {
        self.commit_property();
        self.dialog = None;
        let all = find_conflicts(&self.vfs, &self.vfs.current_blse_mods());
        let mut doc = ConflictsDoc { all, only_mine: false, rows: Vec::new() };
        doc.fill(&self.settings.mod_folder);
        self.docs.retain(|d| !matches!(d, Doc::Conflicts(_)));
        self.docs.push(Doc::Conflicts(doc));
        self.front = Some(self.docs.len() - 1);
    }

    /// Shows what a conflict is about.
    fn go_to_conflict(&mut self, i: usize) {
        let Some(c) = front(self).and_then(|d| d.all.get(i).cloned()) else { return };
        match (c.place, &c.clash) {
            (Some(place), _) => self.go_to(Spot { path: c.path, place }),
            (None, Clash::WholeFile | Clash::SameItem) => self.open(&c.path),
            _ => {}
        }
    }
}

pub fn view(doc: &ConflictsDoc, s: &EditorState, k: &'static Kit) -> El {
    let folder = s.settings.mod_folder.trim().to_owned();
    let chip = |label: String, only_mine: bool| {
        theme::chip(k, &label, doc.only_mine == only_mine, move |s, _| {
            let folder = s.settings.mod_folder.clone();
            if let Some(d) = front(s) {
                d.only_mine = only_mine;
                d.fill(&folder);
            }
        })
    };
    let mut top = row().w_full().px(PAD).py(8.0).gap(2.0).center_y();
    top = top.child(muted(k, "Of two mods that change the same thing, the lower one in Tools > Mods wins.").truncate()).child(el().grow(1.0));
    if !folder.is_empty() {
        let mine = doc.all.iter().filter(|c| is_of(c, &folder)).count();
        top = top.child(chip(format!("All {}", count(doc.all.len())), false)).child(chip(format!("With {folder} {}", count(mine)), true));
    }
    let top = top.child(theme::chip(k, "Look again", false, |s, _| s.open_conflicts()));
    let body = if doc.rows.is_empty() {
        theme::blank(k, &rune_kit::glyphs::CIRCLE_CHECK, "No conflicts", "No mod takes something from another one. Changes you have not saved yet do not count.")
    } else {
        let rows = col().key("conflict-rows").w_full().px(8.0).pb(8.0).growth(GrowthSpec::default()).virtual_rows(
            doc.rows.len(),
            ROW,
            |_: &EditorState, i| Cow::Owned(format!("conflict-{i}")),
            move |s: &EditorState, i| {
                let Some(Doc::Conflicts(d)) = s.front_doc() else { return el() };
                match d.rows.get(i) {
                    Some(Row::File(path, n)) => file_row(s, k, path, *n),
                    Some(Row::Conflict(i)) => conflict_row(k, *i, &d.all[*i]),
                    None => el(),
                }
            },
        );
        theme::scrolling(k, "conflict-scroll", rows)
    };
    col().key("conflicts").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

const ROW: f32 = 42.0;

fn file_row(s: &EditorState, k: &Kit, path: &str, n: usize) -> El {
    let name = path.rsplit('/').next().unwrap_or(path);
    let title = match name.strip_suffix(".bsp") {
        Some(map) => s.shown_map_name(map),
        None => name.to_owned(),
    };
    row()
        .w_full()
        .h(ROW)
        .px(8.0)
        .pt(12.0)
        .gap(8.0)
        .center_y()
        .child(heading(k, title))
        .child(muted(k, path.to_owned()).color(k.c.text_faint).truncate())
        .child(el().grow(1.0))
        .child(muted(k, count(n)))
}

fn conflict_row(k: &Kit, i: usize, c: &Conflict) -> El {
    let what = if c.what.is_empty() { "The whole file" } else { &c.what };
    let sides = row()
        .gap(6.0)
        .center_y()
        .child(muted(k, c.winner.clone()).color(k.c.text_base))
        .child(muted(k, "wins over").color(k.c.text_faint))
        .child(muted(k, c.loser.clone()).color(k.c.warning.fg));
    list_row(k, false)
        .h(ROW)
        .pl(24.0)
        .on_press(move |s: &mut EditorState, _: &mut Tx| s.go_to_conflict(i))
        .help(c.sentence())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(what.to_owned()).font(k.ty.ui_compact).color(k.c.text_base).truncate())
                .child(muted(k, c.sentence()).truncate()),
        )
        .child(sides)
}
