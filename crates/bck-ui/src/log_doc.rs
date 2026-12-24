//! What BLSE wrote when the game last ran.

use std::borrow::Cow;
use std::path::PathBuf;

use rune::{El, GrowthSpec, TextEdit, col, el, row, text};
use rune_kit::Kit;

use crate::EditorState;
use crate::docs::Doc;
use crate::theme::{self, PAD, line, muted, plural};

pub struct LogDoc {
    pub path: String,
    lines: Vec<String>,
    pub search: TextEdit,
    show: Show,
    mod_folder: String,
    rows: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Problems,
    Mod,
}

/// Words by which BLSE's log tells of something that went wrong.
const TROUBLE: [&str; 11] = [
    "error", "traceback", "warning", "conflict: ", "ignored", "cannot", "could not", "not found", "refused", "needs the mod", "exception",
];

/// Whether a line in lower case tells of something that went wrong.
pub fn is_trouble(line: &str) -> bool {
    TROUBLE.iter().any(|t| line.contains(t))
}

impl LogDoc {
    pub fn open(path: PathBuf, mod_folder: &str) -> Result<Self, String> {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let lines = String::from_utf8_lossy(&bytes).lines().map(|l| l.replace('\t', "    ")).collect();
        let mut log = Self {
            path: path.to_string_lossy().replace('\\', "/"),
            lines,
            search: TextEdit::default(),
            show: Show::All,
            mod_folder: mod_folder.trim().to_owned(),
            rows: Vec::new(),
        };
        log.refresh();
        Ok(log)
    }

    fn refresh(&mut self) {
        let search = self.search.text.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let of_mod = self.mod_folder.to_lowercase();
        let hit = |l: &&String| {
            let l = l.to_lowercase();
            words.iter().all(|w| l.contains(w))
                && match self.show {
                    Show::All => true,
                    Show::Problems => is_trouble(&l),
                    Show::Mod => l.contains(&of_mod),
                }
        };
        self.rows = self.lines.iter().enumerate().filter(|(_, l)| hit(l)).map(|(i, _)| i).collect();
    }
}

fn front(s: &mut EditorState) -> Option<&mut LogDoc> {
    match s.front_doc_mut()? {
        Doc::Log(d) => Some(d),
        _ => None,
    }
}

pub fn view(doc: &LogDoc, k: &'static Kit) -> El {
    let search = theme::search(&doc.search, "Search the log")
        .on_edit_opt(|s: &mut EditorState| front(s).map(|d| &mut d.search))
        .on_change(|s: &mut EditorState, _| front(s).into_iter().for_each(LogDoc::refresh))
        .build(k)
        .key("log-search");
    let chip = |label: &str, show: Show| {
        theme::chip(k, label, doc.show == show, move |s, _| {
            if let Some(d) = front(s) {
                d.show = show;
                d.refresh();
            }
        })
    };
    let mut top = row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .gap(6.0)
        .center_y()
        .child(el().w(320.0).shrink().min_w(140.0).child(search))
        .child(el().w(4.0))
        .child(chip("Everything", Show::All))
        .child(chip("Possible problems", Show::Problems));
    if !doc.mod_folder.is_empty() {
        top = top.child(chip(&format!("About {}", doc.mod_folder), Show::Mod));
    }
    let top = top
        .child(el().grow(1.0))
        .child(muted(k, plural(doc.rows.len(), "line")))
        .child(theme::chip(k, "Read again", false, |s, _| s.open_log()));
    let body = if doc.rows.is_empty() {
        theme::empty(k, "Nothing found", "No line of the log is like that.")
    } else {
        let style = rune::TextStyle { size: 12.0, line_height: 20.0, ..k.ty.mono };
        let rows = col().key("log-rows").w_full().px(PAD).py(6.0).growth(GrowthSpec::default()).virtual_rows(
            doc.rows.len(),
            20.0,
            |_: &EditorState, i| Cow::Owned(format!("log-{i}")),
            move |s: &EditorState, i| {
                let Some(Doc::Log(doc)) = s.front_doc() else { return el() };
                let Some(l) = doc.rows.get(i).and_then(|at| doc.lines.get(*at)) else { return el() };
                let (time, what) = l.strip_prefix('[').and_then(|l| l.split_once("] ")).unwrap_or(("", l));
                row()
                    .w_full()
                    .h(20.0)
                    .gap(10.0)
                    .child(text(time.get(..8).unwrap_or(time).to_owned()).font(style).color(k.c.text_faint).w(64.0))
                    .child(text(what.to_owned()).font(style).color(k.c.text_base).truncate().grow(1.0).min_w(0.0).help(what.to_owned()))
            },
        );
        theme::scrolling(k, "log-scroll", rows)
    };
    col().key("log").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}
