//! Mistakes in scripts, found before the game is started: a tab with all of them, and a line below a
//! script that is open, that follows every key.

use std::borrow::Cow;
use std::sync::Arc;

use bck_formats::text::decode;
use bck_project::catalog::Catalog;
use bck_project::{GameText, ScriptProblem, ScriptProblemKind, ScriptWorld, check_scripts};
use bck_vfs::mod_dir;
use rune::{El, GrowthSpec, Tx, col, el, row, text};
use rune_kit::Kit;

use crate::EditorState;
use crate::docs::Doc;
use crate::find_doc::Spot;
use crate::text_doc::TextDoc;
use crate::theme::{self, PAD, count, heading, line, list_row, muted, plural};

pub const TITLE: &str = "Script check";
const ROW: f32 = 42.0;

/// What a look through all scripts gave.
pub struct Scripts {
    pub problems: Vec<ScriptProblem>,
    pub world: ScriptWorld,
}

#[derive(Default)]
pub struct ScriptsDoc {
    only_mine: bool,
    rows: Vec<Row>,
    /// Which look the rows are from.
    of: u64,
}

enum Row {
    Kind(ScriptProblemKind, usize),
    Problem(usize),
}

impl ScriptsDoc {
    fn fill(&mut self, scripts: &Scripts) {
        self.rows.clear();
        let mut head = 0;
        for (i, p) in scripts.problems.iter().enumerate().filter(|(_, p)| p.own || !self.only_mine) {
            match self.rows.get_mut(head) {
                Some(Row::Kind(kind, n)) if *kind == p.kind => *n += 1,
                _ => {
                    head = self.rows.len();
                    self.rows.push(Row::Kind(p.kind, 1));
                }
            }
            self.rows.push(Row::Problem(i));
        }
    }
}

fn is_python(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".py")
}

impl EditorState {
    pub fn open_scripts(&mut self) {
        self.commit_property();
        self.dialog = None;
        let at = self.docs.iter().position(|d| matches!(d, Doc::Scripts(_))).unwrap_or_else(|| {
            let only_mine = !self.settings.mod_folder.trim().is_empty();
            self.docs.push(Doc::Scripts(ScriptsDoc { only_mine, ..ScriptsDoc::default() }));
            self.docs.len() - 1
        });
        self.front = Some(at);
    }

    /// What was found in the scripts is no longer true.
    pub fn forget_scripts(&mut self) {
        self.scripts = None;
        self.scripts_number += 1;
    }

    /// Looks through the scripts if anybody wants to see it, and checks the script in front.
    pub fn refresh_scripts(&mut self) -> bool {
        let folder = self.settings.mod_folder.trim().to_owned();
        if self.scripts_of != folder {
            self.scripts_of.clone_from(&folder);
            self.forget_scripts();
        }
        let wanted = self.docs.iter().any(|d| matches!(d, Doc::Scripts(_)) || is_python(d.path()));
        if wanted && self.scripts.is_none() && self.scripts_asked != self.scripts_number && !self.vfs.is_empty() && self.busy.is_none() {
            self.scripts_asked = self.scripts_number;
            let number = self.scripts_number;
            let (vfs, defs, texts, catalog) = (self.vfs.clone(), self.defs.clone(), self.texts.clone(), self.catalog.clone());
            self.quietly(move || {
                let new = texts.is_none();
                let texts = texts.unwrap_or_else(|| Arc::new(GameText::read(&vfs, &folder)));
                let catalog = catalog.unwrap_or_else(|| Arc::new(Catalog::read(&vfs)));
                let (problems, world) = check_scripts(&vfs, &folder, &texts, &defs, &catalog);
                Box::new(move |s: &mut Self| {
                    if s.scripts_number != number {
                        return;
                    }
                    s.scripts = Some(Arc::new(Scripts { problems, world }));
                    if new && s.texts.is_none() {
                        s.take_texts(texts);
                    }
                })
            });
        }
        let mut changed = false;
        let scripts = self.scripts.clone();
        let number = scripts.as_ref().map_or(0, |_| self.scripts_number + 1);
        if let Some(scripts) = &scripts {
            for doc in &mut self.docs {
                if let Doc::Scripts(d) = doc
                    && d.of != number
                {
                    d.of = number;
                    d.fill(scripts);
                    changed = true;
                }
            }
        }
        let (vfs, mod_dir) = (self.vfs.clone(), self.vfs.mounted_root.as_deref().map(|r| mod_dir(r, &self.scripts_of)));
        if let Some(Doc::Text(d)) = self.front_doc_mut()
            && is_python(&d.path)
            && !d.is_checked(number)
        {
            // what the game's own file had wrong before is not what somebody just typed
            let before = mod_dir.filter(|m| vfs.has_below(&d.path, m)).and_then(|m| vfs.read_below(&d.path, &m).ok()).map(|b| decode(&b));
            let nothing = ScriptWorld::default();
            let mut problems = scripts.as_ref().map_or(&nothing, |s| &s.world).check_own(&d.path, &d.edit.text, before.as_deref());
            problems.retain(|p| p.own);
            d.checked(number, problems);
            changed = true;
        }
        changed
    }
}

fn front(s: &mut EditorState) -> Option<&mut ScriptsDoc> {
    match s.front_doc_mut()? {
        Doc::Scripts(d) => Some(d),
        _ => None,
    }
}

pub fn view(doc: &ScriptsDoc, s: &EditorState, k: &'static Kit) -> El {
    let chip = |label: String, only_mine: bool| {
        theme::chip(k, &label, doc.only_mine == only_mine, move |s, _| {
            let scripts = s.scripts.clone();
            if let (Some(d), Some(scripts)) = (front(s), scripts) {
                d.only_mine = only_mine;
                d.fill(&scripts);
            }
        })
    };
    let folder = s.settings.mod_folder.trim();
    let note = match s.unsaved() {
        0 => "Scripts, and the code in conversations, connections and quests.".to_owned(),
        n => format!("What is saved: {} not looked at.", if n == 1 { "1 change is".to_owned() } else { format!("{} are", plural(n, "change")) }),
    };
    let mut top = row().w_full().px(PAD).py(8.0).gap(2.0).center_y().child(muted(k, note).truncate()).child(el().grow(1.0));
    let Some(scripts) = &s.scripts else {
        let body = theme::blank(k, &rune_kit::glyphs::FILE_CODE, "Looking through the scripts…", "This takes a moment.");
        return col().key("scripts").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body);
    };
    if !folder.is_empty() {
        let own = scripts.problems.iter().filter(|p| p.own).count();
        top = top.child(chip(format!("From {folder} {}", count(own)), true)).child(chip(format!("All {}", count(scripts.problems.len())), false).help("Also the mistakes the game and other mods have"));
    }
    let body = if doc.rows.is_empty() {
        let what = if doc.only_mine { "Your mod's scripts have no mistake this check can see." } else { "The scripts have no mistake this check can see." };
        theme::blank(k, &rune_kit::glyphs::CIRCLE_CHECK, "Nothing wrong", what)
    } else {
        let rows = col().key("script-rows").w_full().px(8.0).pb(8.0).growth(GrowthSpec::default()).virtual_rows(
            doc.rows.len(),
            ROW,
            |_: &EditorState, i| Cow::Owned(format!("script-{i}")),
            move |s: &EditorState, i| {
                let (Some(Doc::Scripts(d)), Some(scripts)) = (s.front_doc(), &s.scripts) else { return el() };
                match d.rows.get(i) {
                    Some(Row::Kind(kind, n)) => row().w_full().h(ROW).px(8.0).pt(12.0).gap(8.0).center_y().child(heading(k, kind.label())).child(muted(k, count(*n))),
                    Some(Row::Problem(i)) => scripts.problems.get(*i).map_or_else(el, |p| problem_row(s, k, p)),
                    None => el(),
                }
            },
        );
        theme::scrolling(k, "scripts-scroll", rows)
    };
    col().key("scripts").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

/// Where a mistake is, in words.
pub fn place_of(s: &EditorState, p: &ScriptProblem) -> String {
    let name = p.path.rsplit('/').next().unwrap_or(&p.path);
    if let Some(line) = p.line {
        return format!("{name}, line {line}");
    }
    if let Some(map) = name.strip_suffix(".bsp") {
        let owner = s.texts.as_ref().and_then(|t| t.owner_at(&p.path, p.place)).unwrap_or_default();
        return format!("{}: {owner}", s.shown_map_name(map));
    }
    if name.ends_with(".dlg") { format!("{name}, line {}", p.place) } else { name.to_owned() }
}

fn problem_row(s: &EditorState, k: &Kit, p: &ScriptProblem) -> El {
    let spot = Spot { path: p.path.clone(), place: p.place };
    list_row(k, false)
        .h(ROW)
        .pl(24.0)
        .gap(16.0)
        .on_press(move |s: &mut EditorState, _: &mut Tx| s.go_to(spot.clone()))
        .help(p.what.clone())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(p.what.clone()).font(k.ty.ui_compact).color(k.c.text_base).truncate())
                .child(muted(k, p.code.clone()).color(k.c.text_faint).truncate()),
        )
        .child(muted(k, place_of(s, p)).truncate().max_w(320.0))
}

/// The line below an open script: its first mistake; a press goes there, another to the next.
pub fn bar(k: &'static Kit, d: &TextDoc) -> Option<El> {
    let problem = d.problem()?;
    let more = d.problems.len();
    let mut out = list_row(k, false)
        .key("script-problem")
        .h(32.0)
        .px(PAD)
        .gap(10.0)
        .help(problem.what.clone())
        .on_press(|s: &mut EditorState, _: &mut Tx| {
            if let Some(Doc::Text(d)) = s.front_doc_mut() {
                d.show_problem();
            }
        })
        .child(el().size(8.0, 8.0).radius(4.0).fill(k.c.warning.fg))
        .child(muted(k, format!("Line {}", problem.line.unwrap_or(1))))
        .child(text(problem.what.clone()).font(k.ty.ui_compact).color(k.c.text_base).truncate().grow(1.0).min_w(0.0));
    if more > 1 {
        out = out.child(muted(k, format!("{} of {more}", d.shown_problem() + 1)));
    }
    Some(out)
}
