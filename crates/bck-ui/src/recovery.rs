//! Unsaved work is kept in a file every few seconds and offered again if the editor ended without
//! saving it.

use std::path::PathBuf;

use rune::Tx;

use crate::EditorState;
use crate::dialogs::Dialog;
use crate::settings;
use crate::state::Tone;
use crate::theme::plural;

const EVERY: f64 = 15.0;

/// One map or file with its changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub path: String,
    pub is_map: bool,
    text: String,
}

#[derive(Default)]
pub struct Recovery {
    /// What the file holds.
    written: String,
    next: f64,
    /// The changes of a map that is being opened.
    waiting: Option<Part>,
}

fn file() -> Option<PathBuf> {
    settings::folder().map(|f| f.join("unsaved.txt"))
}

fn to_text(parts: &[Part]) -> String {
    let part = |p: &Part| format!("{} {} {}\n{}\n", if p.is_map { "map" } else { "file" }, p.text.len(), p.path, p.text);
    parts.iter().map(part).collect()
}

fn from_text(mut all: &str) -> Vec<Part> {
    let mut out = Vec::new();
    while let Some((head, rest)) = all.split_once('\n') {
        let mut words = head.splitn(3, ' ');
        let (Some(what), Some(length), Some(path)) = (words.next(), words.next().and_then(|n| n.parse().ok()), words.next()) else { break };
        let Some(text) = rest.get(..length) else { break }; // cut off: the rest is lost
        out.push(Part { path: path.to_owned(), is_map: what == "map", text: text.to_owned() });
        all = rest.get(length + 1..).unwrap_or("");
    }
    out
}

impl EditorState {
    fn unsaved_parts(&self) -> Vec<Part> {
        let mut parts = Vec::new();
        if let Some(map) = self.map().filter(|_| self.map_scene().has_unsaved_edits()) {
            parts.push(Part { path: map.name.clone(), is_map: true, text: self.map_scene().unsaved_text() });
        }
        for doc in self.docs.iter().filter(|d| d.changes() > 0) {
            parts.extend(doc.unsaved_text().map(|text| Part { path: doc.path().to_owned(), is_map: false, text }));
        }
        parts
    }

    /// Runs with every frame; writes only now and then.
    pub fn keep_unsaved(&mut self, now: f64, tx: &mut Tx) {
        if !self.settings.keep {
            return;
        }
        if self.unsaved() == 0 {
            if !self.recovery.written.is_empty() {
                self.forget_unsaved();
            }
            return;
        }
        if now < self.recovery.next {
            return;
        }
        self.recovery.next = now + EVERY;
        tx.wake_after(std::time::Duration::from_secs_f64(EVERY + 0.1));
        let text = to_text(&self.unsaved_parts());
        if text != self.recovery.written
            && let Some(file) = file()
        {
            // A full disk must not stop the work: the next try comes soon.
            let temp = file.with_extension("tmp");
            let done = std::fs::write(&temp, &text).and_then(|()| std::fs::rename(&temp, &file));
            if done.is_ok() {
                self.recovery.written = text;
            }
        }
    }

    pub fn forget_unsaved(&mut self) {
        self.recovery.written.clear();
        if let Some(file) = file().filter(|_| self.settings.keep) {
            let _ = std::fs::remove_file(file); // not there is fine
        }
    }

    /// Notes work that would be lost with an assistant that leaves, for the next start of the editor.
    pub fn leave_unsaved(&self) {
        let Some(file) = file().filter(|f| !f.exists()) else { return };
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let _ = folder.and_then(|()| std::fs::write(file, to_text(&self.unsaved_parts()))); // nobody is left to tell
    }

    /// Asks about work the last session left behind.
    pub fn offer_unsaved(&mut self) {
        let text = file().filter(|_| self.settings.keep).and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let parts = from_text(&text);
        if !parts.is_empty() {
            self.dialog = Some(Dialog::Recover(parts));
        }
    }

    pub fn bring_back(&mut self, parts: Vec<Part>) {
        self.dialog = None;
        for part in parts {
            if part.is_map {
                let path = part.path.clone();
                self.recovery.waiting = Some(part);
                self.load_map(&path);
                continue;
            }
            self.open_doc_as(&part.path, true);
            let done = self.front_doc_mut().filter(|d| d.path().eq_ignore_ascii_case(&part.path)).map(|d| d.restore(&part.text));
            if done != Some(true) {
                self.tell(Tone::Bad, format!("Could not restore {}", part.path), "The file has changed too much since the recovery snapshot.");
            }
        }
    }

    /// After a map was opened: puts its lost changes back.
    pub fn bring_back_map(&mut self) {
        let Some(part) = self.recovery.waiting.take() else { return };
        if self.scene.loaded_map.as_ref().is_some_and(|m| m.name.eq_ignore_ascii_case(&part.path)) {
            let n = self.scene.restore_unsaved(&part.text);
            self.tell(Tone::Good, "Unsaved changes restored", format!("Restored {}. Save when ready.", plural(n, "entity")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_survive_the_file() {
        let part = |path: &str, is_map, text: &str| Part { path: path.into(), is_map, text: text.into() };
        let parts = [part("maps/a b.bsp", true, "object map 1\n\tä\tb\n"), part("vdata/x.txt", false, ""), part("python/a.py", false, "file 3 x\n")];
        let text = to_text(&parts);
        assert_eq!(from_text(&text), parts);
        assert_eq!(from_text(&text[..text.len() - 6]), parts[..2]);
        assert!(from_text("nonsense").is_empty());
    }
}
