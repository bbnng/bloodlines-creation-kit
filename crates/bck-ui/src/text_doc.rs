//! Scripts, materials and other plain text, edited as they are.

use bck_project::{ExportReport, ScriptProblem, save_text};
use bck_vfs::VirtualFs;
use rune::{El, TextEdit, col, row};
use rune_kit::{CodeEditor, Kit};

use crate::EditorState;
use crate::docs::Doc;
use crate::scripts_doc;
use crate::theme::{self, PAD, line, muted};
use crate::watch::Stamp;

pub const SCROLL: &str = "text-scroll";
pub const LINE_HEIGHT: f32 = 18.0;

pub struct TextDoc {
    pub path: String,
    pub edit: TextEdit,
    saved: String,
    /// The file ends its lines the Windows way.
    crlf: bool,
    /// The line to scroll to.
    pub scroll_to: Option<usize>,
    /// Mistakes in a script.
    pub problems: Vec<ScriptProblem>,
    /// The text they are from, and what was known of the game then.
    checked: Option<(String, u64)>,
    /// The one that was gone to last.
    problem: Option<usize>,
    /// How the file was when it was last looked at.
    pub disk: Option<Stamp>,
}

/// What became of a text that another program wrote.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// It is what is here already.
    None,
    /// It is shown now.
    Taken,
    /// There are changes here too, so it waits.
    Clash,
}

impl TextDoc {
    pub fn new(path: String, text: &str) -> Self {
        let crlf = text.contains("\r\n");
        let text = text.replace("\r\n", "\n");
        Self { path, edit: TextEdit::new(text.clone()), saved: text, crlf, scroll_to: None, problems: Vec::new(), checked: None, problem: None, disk: None }
    }

    pub fn is_checked(&self, world: u64) -> bool {
        self.checked.as_ref().is_some_and(|c| c.1 == world && c.0 == self.edit.text)
    }

    pub fn checked(&mut self, world: u64, problems: Vec<ScriptProblem>) {
        self.checked = Some((self.edit.text.clone(), world));
        self.problem = self.problem.filter(|n| *n < problems.len());
        self.problems = problems;
    }

    pub fn shown_problem(&self) -> usize {
        self.problem.unwrap_or(0)
    }

    pub fn problem(&self) -> Option<&ScriptProblem> {
        self.problems.get(self.shown_problem())
    }

    /// Goes to the mistake that is shown, or to the next if that has happened.
    pub fn show_problem(&mut self) {
        if self.problems.is_empty() {
            return;
        }
        let next = self.problem.map_or(0, |n| (n + 1) % self.problems.len());
        self.problem = Some(next);
        // the check saw the lines without the Windows line ends
        let line = self.problems[next].line.unwrap_or(1) - 1;
        let place: usize = self.edit.text.split_inclusive('\n').take(line).map(|l| l.len() + usize::from(self.crlf)).sum();
        self.reveal(place);
    }

    /// Puts the cursor on the line that starts at this place of the file.
    pub fn reveal(&mut self, place: usize) {
        // The place counts both characters of a Windows line end.
        let mut left = place;
        let mut at = 0;
        let mut number = 0;
        for line in self.edit.text.split_inclusive('\n') {
            let length = line.len() + usize::from(self.crlf);
            if left < length {
                break;
            }
            left -= length;
            at += line.len();
            number += 1;
        }
        let end = self.edit.text[at..].find('\n').map_or(self.edit.text.len(), |i| at + i);
        self.edit.set_selection(at, end);
        self.edit.focused = true;
        self.scroll_to = Some(number);
    }

    pub fn is_changed(&self) -> bool {
        self.edit.text != self.saved
    }

    /// Another program may have written the file.
    pub fn written_outside(&mut self, text: &str) -> News {
        let new = text.replace("\r\n", "\n");
        if new == self.saved {
            return News::None;
        }
        if new != self.edit.text && self.is_changed() {
            return News::Clash;
        }
        let (at, focused) = (self.edit.focus, self.edit.focused);
        *self = Self { scroll_to: None, disk: self.disk, ..Self::new(std::mem::take(&mut self.path), text) };
        let at = (0..=at.min(new.len())).rev().find(|i| new.is_char_boundary(*i)).unwrap_or(0);
        self.edit.set_selection(at, at);
        self.edit.focused = focused;
        News::Taken
    }

    pub fn save(&mut self, vfs: &VirtualFs, folder: &str) -> Result<ExportReport, String> {
        let text = &self.edit.text;
        let whole = if self.crlf { text.replace('\n', "\r\n") } else { text.clone() };
        let report = save_text(vfs, &self.path, &whole, folder)?;
        self.saved.clone_from(text);
        Ok(report)
    }
}

pub fn view(doc: &TextDoc, k: &'static Kit) -> El {
    let python = doc.path.to_ascii_lowercase().ends_with(".py");
    let editor = CodeEditor::new(&doc.edit)
        .label("File content")
        .language_opt(python.then(|| "python".to_owned()))
        .use_tabs(doc.edit.text.contains("\n\t"))
        .tab_width(4)
        .plain()
        .on_edit_opt(|s: &mut EditorState| match s.front_doc_mut()? {
            Doc::Text(d) => Some(&mut d.edit),
            _ => None,
        })
        .build(theme::flat_kit())
        .key(format!("text-{}", doc.path));
    let note = "Saving writes the full file into your mod, overriding the vanilla copy.";
    let top = row().w_full().px(PAD).py(8.0).gap(12.0).center_y().fill(k.c.page).child(muted(k, note));
    col()
        .key("text-doc")
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(top)
        .child(line(k))
        .child(theme::scrolling(k, SCROLL, editor.w_full()).on_press(|s: &mut EditorState| {
            // the empty space below the text
            if let Some(Doc::Text(d)) = s.front_doc_mut() {
                let end = d.edit.text.len();
                d.edit.set_selection(end, end);
                d.edit.focused = true;
            }
        }))
        .children(scripts_doc::bar(k, doc).map(|b| col().w_full().child(line(k)).child(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_another_program_wrote_never_costs_own_changes() {
        let mut d = TextDoc::new("python/a.py".into(), "x = 1\r\n");
        assert_eq!(d.written_outside("x = 1\r\n"), News::None);
        assert_eq!(d.written_outside("x = 2\r\ny = 3\r\n"), News::Taken);
        assert!(d.edit.text == "x = 2\ny = 3\n" && !d.is_changed() && d.path == "python/a.py");
        d.edit.set_selection(0, 0);
        d.edit.insert("# mine\n");
        assert_eq!(d.written_outside("z = 4\n"), News::Clash);
        assert!(d.edit.text.starts_with("# mine\nx = 2") && d.is_changed());
        // both wrote the same
        assert_eq!(d.written_outside(&d.edit.text.clone()), News::Taken);
        assert!(!d.is_changed());
    }
}
