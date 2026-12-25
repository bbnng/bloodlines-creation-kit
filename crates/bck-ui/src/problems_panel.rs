//! What cannot work in the open map. The list follows every edit while it is open.

use std::borrow::Cow;

use bck_project::{KnownProblems, Problem, ProblemKind, check_map, known_problems};
use rune::{El, GrowthSpec, Tx, col, el, row, text};
use rune_kit::{Kit, glyphs};

use crate::EditorState;
use crate::state::LeftTab;
use crate::theme::{self, PAD, count, empty, heading, icon_button, list_row, muted};

pub struct Check {
    known: KnownProblems,
    problems: Vec<Problem>,
    made_at: Option<u64>,
    only_new: bool,
    rows: Vec<Row>,
}

enum Row {
    Kind(ProblemKind, usize),
    Problem(usize),
}

impl EditorState {
    pub fn start_check(&mut self) {
        self.close_model();
        self.front = None;

        let known = known_problems(&self.scene, &self.defs, &self.vfs);
        self.check = Some(Check { known, problems: Vec::new(), made_at: None, only_new: false, rows: Vec::new() });
        self.left.set_open(true);
        self.left_tab = LeftTab::Problems;
        self.refresh_check();
        if let Some(check) = &mut self.check
            && check.problems.iter().any(|p| p.new)
        {
            check.only_new = true;
            check.fill();
        }
    }

    pub fn end_check(&mut self) {
        self.check = None;
        if self.left_tab == LeftTab::Problems {
            self.left_tab = LeftTab::Map;
        }
    }

    /// Checks again after an edit.
    pub fn refresh_check(&mut self) -> bool {
        let Some(check) = &mut self.check else { return false };
        if self.scene.loaded_map.as_ref().is_none_or(|m| m.is_model_preview) || check.made_at == Some(self.scene.entity_generation) {
            return false;
        }

        check.made_at = Some(self.scene.entity_generation);
        check.problems = check_map(&self.scene, &self.defs, &self.vfs, &check.known);
        check.fill();
        true
    }
}

impl Check {
    fn fill(&mut self) {
        self.rows.clear();
        let mut last = None;
        for (i, p) in self.problems.iter().enumerate().filter(|(_, p)| p.new || !self.only_new) {
            if last != Some(p.kind) {
                last = Some(p.kind);
                let n = self.problems.iter().filter(|q| q.kind == p.kind && (q.new || !self.only_new)).count();
                self.rows.push(Row::Kind(p.kind, n));
            }
            self.rows.push(Row::Problem(i));
        }
    }
}

pub fn view(s: &EditorState, k: &'static Kit) -> El {
    let Some(check) = &s.check else { return el() };
    let new = check.problems.iter().filter(|p| p.new).count();
    let chip = |label: String, only_new: bool| {
        theme::chip(k, &label, check.only_new == only_new, move |s, _| {
            if let Some(c) = &mut s.check {
                c.only_new = only_new;
                c.fill();
            }
        })
    };
    let top = row()
        .w_full()
        .center_y()
        .gap(2.0)
        .child(chip(format!("All {}", count(check.problems.len())), false))
        .child(chip(format!("From mods {}", count(new)), true).help("Issues introduced by mods (excluding vanilla map issues)"))
        .child(el().grow(1.0))
        .child(icon_button(k, "end-check", &glyphs::CLOSE, "Close check", |s, _| s.end_check()));
    let body = if check.rows.is_empty() {
        let what = if check.only_new { "No issues found in your mod edits." } else { "No issues found in this map." };
        empty(k, "No issues", what)
    } else {
        let rows = col().key("problem-rows").w_full().growth(GrowthSpec::default()).virtual_rows(
            check.rows.len(),
            44.0,
            |_: &EditorState, i| Cow::Owned(format!("problem-{i}")),
            move |s: &EditorState, i| match s.check.as_ref().and_then(|c| Some((c, c.rows.get(i)?))) {
                Some((_, Row::Kind(kind, n))) => row()
                    .w_full()
                    .h(44.0)
                    .px(8.0)
                    .pt(12.0)
                    .gap(8.0)
                    .center_y()
                    .child(heading(k, kind.label()))
                    .child(muted(k, count(*n))),
                Some((c, Row::Problem(p))) => problem_row(s, k, &c.problems[*p]),
                None => el(),
            },
        );
        theme::scrolling(k, "problem-scroll", rows.px(6.0).pb(8.0))
    };
    col()
        .key("problems-panel")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .child(el().w_full().px(PAD).child(top))
        .child(body)
}

fn problem_row(s: &EditorState, k: &Kit, p: &Problem) -> El {
    let Some(ent) = s.scene.get(p.entity) else { return el() };
    let id = p.entity;
    let go = move |s: &mut EditorState, _: &mut Tx| {
        s.select([id]);
        s.left_tab = LeftTab::Problems;
        s.go_to_selection();
    };
    // the heading says already that nothing has this name
    let missing = p.what.split_once(": ").filter(|_| p.kind == ProblemKind::NobodyCalled).and_then(|(key, what)| {
        let when = if key.starts_with("On") { crate::words::event(key) } else { key.to_owned() };
        Some((what.split('`').nth(1)?.to_owned(), format!("{}: {when}", ent.label())))
    });
    let (what, whose) = missing.unwrap_or_else(|| (p.what.clone(), ent.label().to_owned()));
    list_row(k, s.scene.is_selected(id)).h(42.0).on_press(go).help(p.what.replace('`', "\"")).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .child(text(what).font(k.ty.ui_compact).color(k.c.text_base).truncate())
            .child(muted(k, whose).color(k.c.text_faint).truncate()),
    )
}
