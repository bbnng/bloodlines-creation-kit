//! Dialogue files: every line in a list, the chosen one in the right panel.

use std::borrow::Cow;
use std::collections::BTreeSet;

use bck_formats::dlg::{DlgFile, DlgRow};
use bck_formats::script::{self, List};
use rune::{El, GrowthSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ControlSize, Kit, SegmentedControl, TextArea, TextInput, glyphs};

use crate::EditorState;
use crate::docs::Doc;
use crate::voice_doc::line_voice;
use crate::state::Tone;
use crate::steps::{self, Steps};
use crate::talk_tree::{self, Camera};
use crate::theme::{self, PAD, heading, hint, icon_button, line, list_row, muted, plural};

/// The columns that can be edited, in the order they are shown.
const FIELDS: [(usize, &str, &str); 6] = [
    (1, "Text", "What is said, or the player's reply."),
    (2, "Text for a female player", "Follows the first text until you change it."),
    (12, "Text for a Malkavian", "Leave it empty if a Malkavian says the same."),
    (3, "Next line", "The number of the character's line that follows; 0 ends the conversation."),
    (4, "Condition", "Python: the line is only there if this is true."),
    (5, "Action", "Python: runs when the line is said."),
];

pub struct DialogueDoc {
    pub path: String,
    pub file: DlgFile,
    pub selected: Option<usize>,
    pub search: TextEdit,
    /// Show lines without anything in them. The game's files keep many as spare numbers.
    show_empty: bool,
    edits: Vec<TextEdit>,
    /// The selected line's condition and action, as phrases.
    only_if: Steps,
    does: Steps,
    /// Show conditions and actions as they are written.
    as_code: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Lines with something wrong.
    pub bad: BTreeSet<usize>,
    only_bad: bool,
    /// The field typed into last: more typing there belongs to the same undo step.
    typing: Option<(usize, usize)>,
    /// The row to scroll to.
    reveal: Option<String>,
    /// Where the picture of the conversation is looked at.
    pub camera: Camera,
}

/// What a change replaced: one line, or all of them if lines came in.
enum Step {
    Row(usize, DlgRow),
    All(Vec<DlgRow>, Option<usize>),
}

impl DialogueDoc {
    /// The field of the line that is being typed into.
    pub fn text_in_hand(&self) -> Option<&TextEdit> {
        self.edits.iter().chain(self.only_if.texts()).chain(self.does.texts()).find(|e| e.focused)
    }

    pub fn new(path: String, file: DlgFile) -> Self {
        let mut doc = Self {
            path,
            file,
            selected: None,
            search: TextEdit::default(),
            show_empty: false,
            edits: Vec::new(),
            only_if: Steps::read(List::Conditions, ""),
            does: Steps::read(List::Actions, ""),
            as_code: false,
            undo: Vec::new(),
            redo: Vec::new(),
            bad: BTreeSet::new(),
            only_bad: false,
            typing: None,
            reveal: None,
            camera: Camera::default(),
        };
        doc.look_for_problems();
        doc.select(doc.file.rows.iter().position(|r| !is_empty(r)).unwrap_or(0));
        doc
    }

    pub fn select(&mut self, i: usize) {
        self.selected = self.file.rows.get(i).map(|_| i);
        self.typing = None;
        self.fill();
    }

    fn look_for_problems(&mut self) {
        self.bad = (0..self.file.rows.len()).filter(|i| !self.file.problems(*i).is_empty()).collect();
        self.only_bad &= !self.bad.is_empty();
    }

    /// Selects a line and scrolls to it.
    pub fn go_to(&mut self, i: usize) {
        self.reveal = Some(format!("line-{i}"));
        self.select(i);
        self.show_in_tree(false);
    }

    /// Makes a change that brings in lines, as one undo step.
    fn add(&mut self, change: impl FnOnce(&mut DlgFile) -> Result<usize, String>) -> Result<(), String> {
        let before = (self.file.rows.clone(), self.selected);
        let new = change(&mut self.file)?;
        self.undo.push(Step::All(before.0, before.1));
        self.redo.clear();
        self.look_for_problems();
        self.go_to(new);
        if let Some(text) = self.edits.first_mut() {
            let end = text.text.len();
            text.set_selection(0, end);
            text.focused = true;
        }
        Ok(())
    }

    /// Makes any number of changes as one undo step; if one fails, none of them stays.
    pub fn rewrite<T>(&mut self, change: impl FnOnce(&mut DlgFile) -> Result<T, String>) -> Result<T, String> {
        let before = self.file.rows.clone();
        let done = change(&mut self.file);
        if done.is_err() || self.file.rows == before {
            self.file.rows = before;
            return done;
        }
        self.undo.push(Step::All(before, self.selected));
        self.redo.clear();
        self.look_for_problems();
        // lines that came in may have moved the selected one
        let there = self.selected.filter(|i| *i < self.file.rows.len());
        self.select(there.unwrap_or(0));
        done
    }

    pub fn restore(&mut self, text: &str) -> bool {
        let new = DlgFile::parse(text).rows;
        self.add(|f| new.into_iter().map(|r| f.set_row(r)).last().ok_or_else(String::new)).is_ok()
    }

    /// Begins a conversation that has no lines yet.
    pub fn begin(&mut self) {
        let _ = self.add(|f| Ok(f.add_line())); // always works
    }

    /// Adds a reply to the selected line, or to the line the selected reply belongs to.
    fn add_reply(&mut self) -> Result<(), String> {
        let at = self.selected.ok_or("Select a line of the character first.")?;
        let line = if self.file.rows[at].is_npc() { Some(at) } else { self.file.said_before(at) };
        self.add(|f| f.add_reply(line.ok_or("Only lines of the character have replies.")?))
    }

    /// Adds a rule that starts the conversation with the selected line.
    fn add_start(&mut self) {
        let Some(at) = self.selected else { return };
        let _ = self.add(|f| Ok(f.add_start(at))); // always works
        for edit in &mut self.edits {
            edit.focused = false; // the text of a rule is not for typing
        }
    }

    /// Adds a line of the character that follows the selected reply.
    pub fn add_answer(&mut self) {
        let Some(at) = self.selected else { return };
        let _ = self.add(|f| {
            let new = f.add_line();
            let id = f.rows[new].id().to_string();
            f.rows[at].set_col(3, id); // new lines come behind it: its place is the same
            Ok(new)
        });
    }

    /// Empties the selected line; the game then skips it.
    fn remove(&mut self) {
        let Some(at) = self.selected.filter(|i| self.file.rows[*i].is_there()) else { return };
        self.undo.push(Step::Row(at, self.file.rows[at].clone()));
        self.redo.clear();
        self.file.rows[at].clear();
        self.look_for_problems();
        let near = (at..self.file.rows.len()).chain((0..at).rev()).find(|i| self.file.rows[*i].is_there());
        self.select(near.unwrap_or(at));
    }

    /// Shows the line with this number.
    pub fn reveal(&mut self, number: usize) {
        if let Some(i) = self.file.index_of(number as i32) {
            self.search = TextEdit::default();
            self.go_to(i);
        }
    }

    fn fill(&mut self) {
        let row = self.selected.and_then(|i| self.file.rows.get(i));
        let col = |c: usize| row.and_then(|r| r.cols.get(c)).cloned().unwrap_or_default();
        self.edits = FIELDS.iter().map(|f| TextEdit::new(col(f.0))).collect();
        self.only_if = Steps::read(List::Conditions, &if row.is_some_and(DlgRow::is_npc) { String::new() } else { col(4) });
        self.does = Steps::read(List::Actions, &col(5));
    }

    pub fn steps_of(&self, list: List) -> &Steps {
        if list == List::Conditions { &self.only_if } else { &self.does }
    }

    pub fn steps(&mut self, list: List) -> &mut Steps {
        if list == List::Conditions { &mut self.only_if } else { &mut self.does }
    }

    /// Takes over the phrases of the selected line; `typing` names the field typed into.
    pub fn steps_changed(&mut self, list: List, typing: Option<usize>) {
        let column = if list == List::Conditions { 4 } else { 5 };
        let code = self.steps_of(list).code();
        self.put(column, &code, typing.map(|t| (column + 1) * 1000 + t));
    }

    /// Sets the mood of the selected line of the character.
    pub fn set_mood(&mut self, mood: Option<(&str, &str)>) {
        let Some(row) = self.selected.map(|i| &self.file.rows[i]).filter(|r| r.is_npc()) else { return };
        let script = script::with_mood(row.condition(), mood);
        self.put(4, &script, None);
    }

    /// Writes a column of the selected line. Without `typing` it is an undo step of its own.
    fn put(&mut self, column: usize, value: &str, typing: Option<usize>) {
        let Some(i) = self.selected.filter(|i| self.file.rows[*i].cols.get(column).is_none_or(|c| c != value)) else { return };
        let old = self.file.rows[i].clone();
        self.file.rows[i].set_col(column, value.to_owned());
        let typing = typing.map(|t| (i, t));
        if typing.is_none() || self.typing != typing {
            self.undo.push(Step::Row(i, old));
        }
        self.typing = typing;
        self.redo.clear();
        if let Some(edit) = FIELDS.iter().position(|f| f.0 == column).and_then(|f| self.edits.get_mut(f)) {
            *edit = TextEdit::new(value);
        }
        self.look_for_problems();
    }

    /// Lets the selected reply lead to the line with this number.
    pub fn lead_to(&mut self, id: i32) {
        self.put(3, &id.to_string(), None);
    }

    /// Whether a search or a filter is on.
    pub fn narrowed(&self) -> bool {
        self.only_bad || !self.search.text.trim().is_empty()
    }

    /// Whether the character keeps a mood when this reply ends the talk.
    fn mood_left(&self, at: usize) -> Option<String> {
        let row = &self.file.rows[at];
        let ends = row.link_id() == "0" && !row.is_npc() && !row.is_start();
        let before = self.file.said_before(at).filter(|_| ends && !self.does.has("mood"))?;
        script::mood(self.file.rows[before].condition()).map(|m| m.0).filter(|m| !m.eq_ignore_ascii_case("neutral"))
    }

    /// Takes over what was typed into a field.
    fn typed(&mut self, field: usize) {
        let (Some(i), Some(edit)) = (self.selected, self.edits.get(field)) else { return };
        let column = FIELDS[field].0;
        let mut row = self.file.rows[i].clone();
        let value = edit.text.replace(['\r', '\n'], " ");
        if column == 1 {
            row.say(&value);
        } else {
            row.set_col(column, value);
        }
        if row == self.file.rows[i] {
            return;
        }
        if column == 1 {
            let female = FIELDS.iter().position(|f| f.0 == 2);
            if let Some(edit) = female.and_then(|f| self.edits.get_mut(f)).filter(|e| e.text != row.female_text()) {
                *edit = TextEdit::new(row.female_text());
            }
        }
        let old = std::mem::replace(&mut self.file.rows[i], row);
        if self.typing != Some((i, field)) {
            self.typing = Some((i, field));
            self.undo.push(Step::Row(i, old));
        }
        self.redo.clear();
        self.look_for_problems();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_or_redo(&mut self, undo: bool) {
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        match from.pop() {
            Some(Step::Row(i, row)) => {
                let now = std::mem::replace(&mut self.file.rows[i], row);
                to.push(Step::Row(i, now));
                self.go_to(i);
            }
            Some(Step::All(mut rows, selected)) => {
                // A line that was saved in between cannot vanish from the file, only be empty.
                for saved in &self.file.original_rows {
                    if let Err(at) = rows.binary_search_by_key(&saved.id(), DlgRow::id) {
                        rows.insert(at, DlgRow::empty(saved.id()));
                    }
                }
                let now = std::mem::replace(&mut self.file.rows, rows);
                to.push(Step::All(now, self.selected));
                let there = selected.filter(|i| *i < self.file.rows.len());
                self.go_to(there.unwrap_or(0));
            }
            None => return,
        }
        self.look_for_problems();
    }

    /// Goes to the next line the search finds, and from the last to the first.
    fn next_match(&mut self) {
        let hits = self.matches();
        let next = hits.iter().find(|i| self.selected.is_none_or(|at| **i > at)).or(hits.first());
        if let Some(i) = next.copied() {
            self.go_to(i);
        }
    }

    pub fn matches(&self) -> Vec<usize> {
        let search = self.search.text.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let hit = |r: &DlgRow| {
            let all = r.cols.iter().take(6).map(|c| c.to_lowercase()).collect::<Vec<_>>().join("\n");
            words.iter().all(|w| all.contains(w))
        };
        let shown = |i: &usize| {
            let row = &self.file.rows[*i];
            if self.only_bad && !self.bad.contains(i) {
                return false;
            }
            (self.show_empty || self.selected == Some(*i) || !is_empty(row)) && (words.is_empty() || hit(row))
        };
        (0..self.file.rows.len()).filter(shown).collect()
    }
}

/// Neither text nor script: a spare number.
fn is_empty(row: &DlgRow) -> bool {
    [row.male_text(), row.female_text(), row.condition(), row.action()].iter().all(|c| c.is_empty())
}

pub fn front(s: &mut EditorState) -> Option<&mut DialogueDoc> {
    match s.front_doc_mut()? {
        Doc::Dialogue(d) => Some(d),
        _ => None,
    }
}

/// The middle of the window: the lines as a list or as a picture.
pub fn view(doc: &DialogueDoc, s: &EditorState, k: &'static Kit) -> El {
    let tree = s.settings.talk_tree;
    let hits = doc.matches();
    let search = theme::search(&doc.search, "Search lines, conditions, actions")
        .on_edit_opt(|s: &mut EditorState| front(s).map(|d| &mut d.search))
        .on_submit(|s: &mut EditorState, _| {
            if let Some(d) = front(s) {
                d.next_match();
            }
        })
        .build(k)
        .key("dialogue-search");
    let status = match doc.file.changed_row_count() {
        0 => plural(hits.len(), "line"),
        n => format!("{}, {} changed", plural(hits.len(), "line"), n),
    };
    let top = row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .child(el().w(320.0).shrink().min_w(90.0).child(search))
        .child(muted(k, status))
        .child(match tree {
            true => theme::chip(k, "Show all", false, |s, _| {
                if let Some(d) = front(s) {
                    d.whole_tree();
                }
            }),
            false => theme::chip(k, "Empty lines", doc.show_empty, |s, _| {
                if let Some(d) = front(s) {
                    d.show_empty = !d.show_empty;
                }
            }),
        })
        .children((!doc.bad.is_empty()).then(|| {
            theme::chip(k, &format!("Problems {}", doc.bad.len()), doc.only_bad, |s, _| {
                if let Some(d) = front(s) {
                    d.only_bad = !d.only_bad;
                }
            })
        }))
        .child(el().grow(1.0))
        .child(
            SegmentedControl::new(&["List", "Tree"], Some(usize::from(tree)))
                .label("How the conversation is shown")
                .segment_size(52.0, 24.0)
                .on_pick(|s: &mut EditorState, i, _| {
                    s.settings.talk_tree = i == 1;
                    s.settings.save();
                })
                .build(theme::switch_kit())
                .key("talk-view"),
        )
        .child(
            Button::new("New line")
                .control_size(ControlSize::Small)
                .help("Something else the character can say")
                .on_press(|s: &mut EditorState, _: &mut Tx| {
                    if let Some(d) = front(s) {
                        let _ = d.add(|f| Ok(f.add_line()));
                    }
                })
                .build(k)
                .key("new-line"),
        );
    if tree {
        return col().key("dialogue").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(talk_tree::view(doc, s, k));
    }
    let body = if hits.is_empty() {
        theme::empty(k, "Nothing found", "No line has all these words.")
    } else {
        let keys = hits.clone();
        let rows = col()
            .key("dialogue-rows")
            .w_full()
            .px(8.0)
            .pb(8.0)
            .growth(GrowthSpec::default())
            .virtual_selected_row(doc.reveal.as_deref())
            .reveal_selected(true)
            .virtual_rows(
                hits.len(),
                30.0,
                move |_: &EditorState, i| Cow::Owned(format!("line-{}", keys.get(i).copied().unwrap_or(0))),
                move |s: &EditorState, i| {
                    let Some(Doc::Dialogue(doc)) = s.front_doc() else { return el() };
                    hits.get(i).map_or_else(el, |at| line_row(s, doc, *at, k))
                },
            );
        theme::scrolling(k, "dialogue-scroll", rows)
    };
    col().key("dialogue").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}


fn line_row(s: &EditorState, doc: &DialogueDoc, at: usize, k: &Kit) -> El {
    let Some(r) = doc.file.rows.get(at) else { return el() };
    let changed = doc.file.is_changed(r);
    let npc = r.is_npc();
    let mut out = list_row(k, doc.selected == Some(at))
        .h(30.0)
        .on_press(move |s: &mut EditorState| {
            if let Some(d) = front(s) {
                d.select(at);
            }
        })
        .child(muted(k, r.id().to_string()).color(if changed { k.c.warning.fg } else { k.c.text_faint }).w(44.0));
    if !npc && !r.is_start() {
        out = out.pl(28.0); // replies sit under the line they answer
    }
    let shown = match r.male_text() {
        "" => "(empty)",
        _ if r.is_start() => "Start here if the condition is true",
        said => said,
    };
    let color = match (r.male_text().is_empty(), npc) {
        (true, _) => k.c.text_faint,
        (_, true) => k.c.text_base,
        _ => k.c.text_muted,
    };
    out = out.child(text(shown.to_owned()).font(k.ty.ui_compact).color(color).truncate().grow(1.0).min_w(0.0));
    let tag = |s: &str, help: &str| {
        el().px(6.0).h(18.0).center().radius(k.radius.xs).fill(k.c.layer_02).help(help.to_owned()).child(muted(k, s))
    };
    // A script in the condition's place of a character's line runs when the line comes.
    let words = |list: List, code: &str| steps::in_words(s.catalog.as_deref(), list, code);
    let (condition, at_start) = if npc { ("", r.condition()) } else { (r.condition(), "") };
    if !condition.is_empty() {
        out = out.child(tag("if", &words(List::Conditions, condition)));
    }
    let mut does = words(List::Actions, r.action());
    if let Some((mood, _)) = script::mood(at_start) {
        out = out.child(tag(&mood, &words(List::Actions, at_start)));
    } else if !at_start.is_empty() {
        does = format!("{}\n{does}", words(List::Actions, at_start));
    }
    if !does.trim().is_empty() {
        out = out.child(tag("does", does.trim()));
    }
    if doc.bad.contains(&at) {
        out = out.child(theme::glyph(&glyphs::WARNING, 14.0, k.c.warning.fg).help(doc.file.problems(at).join("\n")));
    }
    let next = match r.link_id() {
        _ if npc || !r.is_there() => String::new(),
        "0" => "ends".into(),
        n => format!("→ {n}"),
    };
    out.child(muted(k, next).w(48.0))
}

impl EditorState {
    /// The place of the voice for the chosen line of a character, and its words.
    pub fn line_to_speak(&self) -> Option<(String, String)> {
        let Some(Doc::Dialogue(d)) = self.front_doc() else { return None };
        let r = d.file.rows.get(d.selected?).filter(|r| r.is_npc() && r.is_there())?;
        Some((bck_project::voices::place_of(&d.path, r.id(), false)?, bck_voice::words::without_notes(r.male_text())))
    }
}

/// The right panel: the chosen line.
pub fn line_view(doc: &DialogueDoc, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let Some(r) = doc.selected.and_then(|i| doc.file.rows.get(i)) else {
        return col().child(heading(k, "No line selected"));
    };
    let at = doc.selected.unwrap_or(0);
    let npc = r.is_npc();
    let who = match r {
        _ if !r.is_there() => "empty: the game skips it",
        _ if npc => "said by the character",
        _ if r.is_start() => "a rule for how the conversation starts",
        _ if r.is_automatic() => "goes on by itself, without a choice",
        _ => "a reply of the player",
    };
    let remove = icon_button(k, "remove-line", &theme::TRASH, "Remove this line", |s, _| {
        if let Some(d) = front(s) {
            d.remove();
        }
    });
    let mut body = col()
        .child(
            row()
                .w_full()
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(heading(k, format!("Line {}", r.id()))).child(muted(k, who)))
                .children(r.is_there().then_some(remove)),
        )
        .child(line(k));
    for problem in doc.file.problems(at) {
        body = body.child(text(problem).font(k.ty.small).color(k.c.warning.fg).wrap_anywhere());
    }
    for (i, (column, label, help)) in FIELDS.iter().enumerate() {
        if (npc && matches!(column, 3 | 12)) || (r.is_start() && matches!(column, 1 | 2 | 5 | 12)) {
            continue; // the character's lines are linked by their replies
        }
        if matches!(column, 4 | 5) && !doc.as_code {
            // a camera or a function of its own beside the mood
            let special = npc && *column == 4 && !r.condition().is_empty() && script::mood(r.condition()).is_none();
            if !special {
                body = body.child(match column {
                    4 if npc => steps::mood_view(s, k, script::mood(r.condition()), layer),
                    4 => steps::view(s, k, &doc.only_if, layer),
                    _ => steps::view(s, k, &doc.does, layer),
                });
                continue;
            }
        }
        let (label, help) = if npc && *column == 4 { (&"Action at its start", &"Python: runs when the line comes.") } else { (label, help) };
        let edit = &doc.edits[i];
        let edited = move |s: &mut EditorState, _: &mut Tx| {
            if let Some(d) = front(s) {
                d.typed(i);
            }
        };
        let key = format!("line-field-{i}");
        let input = if *column == 3 {
            TextInput::new(edit)
                .label(*label)
                .width(None)
                .on_edit_opt(move |s: &mut EditorState| front(s).and_then(|d| d.edits.get_mut(i)))
                .on_change(edited)
                .build(k)
                .key(key)
        } else {
            TextArea::new(edit)
                .label(*label)
                .width(None)
                .auto_grow(if *column < 3 { 2 } else { 1 }, 10)
                .on_edit_opt(move |s: &mut EditorState| front(s).and_then(|d| d.edits.get_mut(i)))
                .on_change(edited)
                .build(k)
                .key(key)
        };
        body = body.child(col().w_full().gap(4.0).child(muted(k, *label).help(help.to_string())).child(input));
        // the voice stands below the words it says
        if npc && *column == 2 {
            let own_words = !r.female_text().is_empty() && !r.female_text().eq_ignore_ascii_case(r.male_text());
            body = body.children(line_voice(s, k, &doc.path, r.id(), false, r.male_text()));
            body = body.children(line_voice(s, k, &doc.path, r.id(), true, r.female_text()).filter(|_| own_words));
        }
    }
    if !npc && r.link_id() == "0" && doc.does.has("shop") {
        body = body.child(hint(k, "The talk ends with the shop. To come back to it, give this reply a next line."));
    }
    if let Some(mood) = doc.mood_left(at) {
        let calm = Button::new("Calm down").control_size(ControlSize::Small).on_press(|s: &mut EditorState, _: &mut Tx| {
            if let Some(d) = front(s) {
                d.does.add("mood");
                d.steps_changed(List::Actions, None);
            }
        });
        let note = hint(k, format!("The talk ends here, and their mood stays: {mood}.")).grow(1.0).min_w(0.0);
        body = body.child(row().w_full().gap(8.0).center_y().child(note).child(calm.build(k).key("calm-down")));
    }
    if r.has_bracket_note() {
        body = body.child(hint(k, "Text in [brackets] is a note: the game does not show it."));
    }
    // The lines around it, to walk through the conversation.
    let jump = |to: usize| {
        let there = &doc.file.rows[to];
        list_row(k, false)
            .key(format!("to-{to}"))
            .px(4.0)
            .on_press(move |s: &mut EditorState| {
                if let Some(d) = front(s) {
                    d.go_to(to);
                }
            })
            .child(muted(k, there.id().to_string()).color(k.c.text_faint).w(34.0))
            .child(text(there.male_text().to_owned()).font(k.ty.ui_compact).color(k.c.text_base).truncate().min_w(0.0))
    };
    let title = |label: &str, add: Option<El>| row().w_full().h(24.0).center_y().child(muted(k, label)).child(el().grow(1.0)).children(add);
    let code = theme::chip(k, "Show as code", doc.as_code, |s, _| {
        if let Some(d) = front(s) {
            d.as_code = !d.as_code;
            d.fill();
        }
    });
    body = body.child(row().w_full().child(code));
    if !r.is_there() {
        return body;
    }
    let mut around = col().w_full().gap(2.0);
    if npc {
        let replies = doc.file.replies(at);
        let add = icon_button(k, "add-reply", &glyphs::PLUS, "Add a reply", |s, _| {
            if let Some(Err(e)) = front(s).map(DialogueDoc::add_reply) {
                s.tell(Tone::Info, "No reply added", e);
            }
        });
        around = around.child(title("The player's replies", Some(add)));
        if replies.is_empty() {
            around = around.child(hint(k, "None: the conversation ends here."));
        }
        around = around.children(replies.into_iter().map(jump));
        let from = doc.file.leading_to(at);
        let rule = icon_button(k, "add-start", &glyphs::PLUS, "Let the conversation start here, under a condition", |s, _| {
            if let Some(d) = front(s) {
                d.add_start();
            }
        });
        around = around.child(title("Comes after", Some(rule)));
        if from.is_empty() {
            let first = doc.file.rows.iter().position(DlgRow::is_there) == Some(at);
            let note = if first { "The conversation begins here, unless a rule says otherwise." } else { "No reply leads here. A script may still start with it." };
            around = around.child(hint(k, note));
        }
        around = around.children(from.into_iter().take(12).map(jump));
    } else {
        if let Some(before) = doc.file.said_before(at) {
            around = around.child(title("Answers", None)).child(jump(before));
        }
        around = around.child(title("The character says next", None));
        around = match doc.file.next(at).filter(|n| doc.file.rows[*n].is_there()) {
            Some(next) => around.child(jump(next)),
            None => around.child(
                Button::new("Add a line for it")
                    .control_size(ControlSize::Small)
                    .on_press(|s: &mut EditorState, _: &mut Tx| {
                        if let Some(d) = front(s) {
                            d.add_answer();
                        }
                    })
                    .build(k)
                    .key("add-answer"),
            ),
        };
    }
    body.child(line(k)).child(around)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_one_undo_step_per_field() {
        let src = "{ 1 }{ Hi }{ Hi }{ # }{ }{ }\n{ 2 }{ Bye }{ Bye }{ 1 }{ }{ }\n";
        let mut doc = DialogueDoc::new("dlg/a.dlg".into(), DlgFile::parse(src));
        for t in ["Hi t", "Hi there"] {
            doc.edits[0] = TextEdit::new(t);
            doc.typed(0);
        }
        doc.select(1);
        doc.edits[4] = TextEdit::new("G.x == 1");
        doc.typed(4);
        assert_eq!(doc.file.changed_row_count(), 2);
        doc.undo_or_redo(true);
        assert_eq!(doc.file.rows[1].condition(), "");
        doc.undo_or_redo(true);
        assert_eq!((doc.file.rows[0].male_text(), doc.file.changed_row_count()), ("Hi", 0));
        doc.undo_or_redo(false);
        assert_eq!((doc.file.rows[0].male_text(), doc.edits[0].text.as_str()), ("Hi there", "Hi there"));
        assert!(!doc.can_undo() || doc.can_redo());

        // a reply, an answer to it, all taken back after saving
        doc.select(0);
        doc.add_reply().unwrap();
        assert_eq!((doc.selected, doc.file.rows[2].male_text()), (Some(2), "New reply"));
        doc.add_answer();
        assert_eq!((doc.file.rows[2].link_id(), doc.file.rows[3].id(), doc.selected), ("11", 11, Some(3)));
        doc.file.original_rows = doc.file.rows.clone();
        doc.undo_or_redo(true);
        assert_eq!((doc.file.rows.len(), doc.file.rows[3].is_there(), doc.file.changed_row_count()), (4, false, 2));
        doc.undo_or_redo(false);
        assert_eq!(doc.file.changed_row_count(), 0);
        doc.select(3);
        doc.remove();
        assert!(doc.bad.contains(&2) && !doc.file.rows[3].is_there());
    }

    #[test]
    fn phrases_write_the_code() {
        let src = "{ 1 }{ Hi }{ Hi }{ # }{ npc.SetDisposition(\"Fear\", 1) }{ }\n{ 2 }{ Bye }{ Bye }{ 0 }{ }{ }\n";
        let mut doc = DialogueDoc::new("dlg/a.dlg".into(), DlgFile::parse(src));
        doc.select(1);
        assert_eq!(doc.mood_left(1).as_deref(), Some("Fear"));
        doc.does.add("mood");
        doc.steps_changed(List::Actions, None);
        assert_eq!((doc.file.rows[1].action(), doc.mood_left(1)), ("npc.SetDisposition(\"Neutral\", 1)", None));
        assert!(doc.bad.is_empty());

        // waiting for an item is a problem of its own, and one step back takes all of it away
        doc.does.add("give");
        doc.steps_changed(List::Actions, None);
        assert!(doc.bad.contains(&1));
        doc.undo_or_redo(true);
        assert!(doc.bad.is_empty() && !doc.does.has("give") && doc.does.has("mood"));

        doc.select(0);
        doc.set_mood(Some(("Joy", "2")));
        assert_eq!(doc.file.rows[0].condition(), "npc.SetDisposition(\"Joy\", 2)");
        doc.set_mood(None);
        assert_eq!(doc.file.rows[0].condition(), "");
        doc.undo_or_redo(true);
        doc.undo_or_redo(true);
        doc.undo_or_redo(true);
        assert_eq!(doc.file.changed_row_count(), 0);
    }
}
