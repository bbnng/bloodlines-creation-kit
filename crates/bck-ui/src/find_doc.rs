//! Searching the whole game: every map, dialogue, data file and script. And replacing what was found,
//! as changes of the chosen mod.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use bck_project::{Found, GameText, Replaced, Replacement, TextSort, lines_of_mod, replace};
use rune::{El, GrowthSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, TextInput};

use crate::EditorState;
use crate::docs::Doc;
use crate::state::Tone;
use crate::theme::{self, PAD, count, heading, hint, line, list_row, muted, plural};

const LIMIT: usize = 20_000;

/// Shown in this order as filters.
const SORTS: [(TextSort, &str); 4] =
    [(TextSort::Map, "Maps"), (TextSort::Dialogue, "Dialogue"), (TextSort::Data, "Data"), (TextSort::Script, "Scripts")];

#[derive(Default)]
pub struct FindDoc {
    pub path: String,
    pub query: TextEdit,
    whole: bool,
    only: Option<TextSort>,
    found: Vec<Found>,
    rows: Vec<Row>,
    /// Only what the chosen mod has or changes.
    mine: bool,
    /// Its lines, once somebody asked.
    own: Option<HashSet<Found>>,
    /// What to put in the place of the words, while that is wanted.
    with: Option<TextEdit>,
    /// Places that stay as they are.
    stay: HashSet<Found>,
    /// How many lines would be new.
    places: usize,
}

#[derive(Clone, Copy)]
enum Row {
    /// A file, with how many lines were found in it.
    File(usize, usize),
    /// A line, and whether something in it can be replaced.
    Found(Found, bool),
}

/// Somewhere in a game file, to jump to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub path: String,
    /// As [`GameText::place`] has it.
    pub place: usize,
}

impl FindDoc {
    pub fn refresh(&mut self, texts: Option<&GameText>) {
        let Some(texts) = texts else { return };
        self.found = texts.find(&self.query.text, self.whole, LIMIT);
        if let Some(own) = self.own.as_ref().filter(|_| self.mine) {
            self.found.retain(|f| own.contains(f));
        }
        self.stay.clear();
        self.fill(texts);
    }

    /// The game's texts are other ones, or another mod is chosen.
    pub fn forget(&mut self) {
        self.own = None;
        self.stay.clear();
    }

    fn what(&self) -> Replacement {
        let new = self.with.as_ref().map(|w| w.text.clone()).unwrap_or_default();
        Replacement { old: self.query.text.clone(), new, whole: self.whole }
    }

    /// The lines that are to be new.
    fn chosen(&self) -> Vec<Found> {
        self.rows.iter().filter_map(|r| if let Row::Found(f, true) = r { Some(*f) } else { None }).filter(|f| !self.stay.contains(f)).collect()
    }

    fn fill(&mut self, texts: &GameText) {
        self.rows.clear();
        // whether, not with what
        let what = Replacement { new: "\u{1}".into(), ..self.what() };
        let can = |f: &Found| self.with.is_some() && what.line(texts.files[f.file].sort, texts.line(*f)).is_some();
        let shown = self.found.iter().filter(|f| self.only.is_none_or(|o| texts.files[f.file].sort == o));
        let mut head = 0;
        for found in shown {
            match self.rows.get_mut(head) {
                Some(Row::File(file, n)) if *file == found.file => *n += 1,
                _ => {
                    head = self.rows.len();
                    self.rows.push(Row::File(found.file, 1));
                }
            }
            self.rows.push(Row::Found(*found, can(found)));
        }
        self.places = self.chosen().len();
    }
}

fn front(s: &mut EditorState) -> Option<(&mut FindDoc, Option<Arc<GameText>>)> {
    let texts = s.texts.clone();
    match s.front_doc_mut()? {
        Doc::Find(d) => Some((d, texts)),
        _ => None,
    }
}

impl EditorState {
    /// Opens the search, for something certain or for typing.
    pub fn find_in_game(&mut self, words: Option<&str>) {
        self.commit_property();
        let at = self.docs.iter().position(|d| matches!(d, Doc::Find(_))).unwrap_or_else(|| {
            self.docs.push(Doc::Find(FindDoc { path: "Search".into(), ..FindDoc::default() }));
            self.docs.len() - 1
        });
        self.front = Some(at);
        let texts = self.texts.clone();
        if let Some(Doc::Find(d)) = self.docs.get_mut(at) {
            if let Some(words) = words {
                (d.query, d.whole, d.only) = (TextEdit::new(words), true, None);
            }
            let end = d.query.text.len();
            d.query.set_selection(0, end);
            d.query.focused = true;
            d.refresh(texts.as_deref());
        }
        if texts.is_none() {
            self.read_texts();
        }
    }

    /// Finds out which lines the mod has, if the search in front wants to know.
    pub fn need_own_lines(&mut self) {
        let Some(texts) = self.texts.clone() else { return };
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        for doc in &mut self.docs {
            if let Doc::Find(d) = doc
                && d.mine
                && d.own.is_none()
            {
                d.own = Some(lines_of_mod(&vfs, &folder, &texts));
                d.refresh(Some(&texts));
            }
        }
    }

    /// Shows or hides the second row, that replaces.
    fn show_replace(&mut self) {
        let Some((d, texts)) = front(self) else { return };
        match d.with.take() {
            Some(_) => {}
            None => {
                let mut with = TextEdit::default();
                with.focused = true;
                d.with = Some(with);
                d.query.focused = false;
                (d.mine, d.whole) = (true, true);
            }
        }
        d.refresh(texts.as_deref());
        self.need_own_lines();
    }

    fn replace_shown(&mut self) {
        let Some((d, Some(texts))) = front(self) else { return };
        let (found, what) = (d.chosen(), d.what());
        if let Err(e) = self.replace_in_mod(texts, found, what) {
            self.tell(Tone::Info, "Not yet", e);
        }
    }

    /// Replaces in the mod's files, and reads everything again. What is not saved could be lost, so
    /// there may be nothing.
    pub fn replace_in_mod(&mut self, texts: Arc<GameText>, found: Vec<Found>, what: Replacement) -> Result<(), String> {
        if let Some(problem) = what.problem() {
            return Err(problem.into());
        }
        if self.settings.mod_folder.trim().is_empty() {
            return Err("Choose a mod first (File > Choose mod).".into());
        }
        self.commit_property();
        if self.unsaved() > 0 {
            return Err("Save your changes first: the files are written anew.".into());
        }
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        self.call_in_background(format!("Replacing in {}", plural(found.len(), "place")), move || {
            let done = replace(&vfs, &folder, &texts, &found, &what);
            Box::new(move |s: &mut Self| s.replaced_now(done, false))
        });
        Ok(())
    }

    /// Puts back what the last replacement changed.
    pub fn undo_replace(&mut self) -> Result<(), String> {
        if self.unsaved() > 0 {
            return Err("Save your changes first: the files are written anew.".into());
        }
        let last = self.replaced.take().ok_or("Nothing was replaced.")?;
        let done = last.undo().map(|()| last);
        self.replaced_now(done.clone(), true);
        done.map(drop)
    }

    fn replaced_now(&mut self, done: Result<Replaced, String>, back: bool) {
        self.replace_said = Some(done.clone());
        match done {
            Ok(done) => {
                let what = format!("{} of {}", plural(done.places, "place"), plural(done.files.len(), "file"));
                let title = if back { format!("{what} are as before") } else { format!("Replaced in {what}") };
                let notes = if back { String::new() } else { done.notes.join("\n") };
                self.tell(if notes.is_empty() { Tone::Good } else { Tone::Info }, title, notes);
                let map = self.map().map(|m| m.name.clone()).filter(|m| done.files.iter().any(|f| f.eq_ignore_ascii_case(m)));
                self.replaced = (!back).then_some(done);
                self.read_after_replace(map);
            }
            Err(e) => self.tell(Tone::Bad, "Nothing was replaced", e),
        }
    }

    /// Shows a place in a game file.
    pub fn go_to(&mut self, spot: Spot) {
        if spot.path.to_ascii_lowercase().ends_with(".bsp") {
            let here = self.map().is_some_and(|m| m.name.eq_ignore_ascii_case(&spot.path));
            if here {
                self.close_model();
                self.front = None;
                self.select_nth(spot.place);
            } else {
                let path = spot.path.clone();
                self.then_show = Some(spot);
                self.open_map(&path);
            }
            return;
        }
        self.select_file(&spot.path);
        self.open_doc(&spot.path);
        if let Some(doc) = self.front_doc_mut().filter(|d| d.path().eq_ignore_ascii_case(&spot.path)) {
            doc.reveal(spot.place);
        }
    }

    /// Selects the n-th object of the map file.
    pub fn select_nth(&mut self, n: usize) {
        let Some(id) = self.scene.entities.iter().nth(n).filter(|(_, e)| !e.deleted).map(|(id, _)| id) else { return };
        self.select([id]);
        self.frame_selection();
    }
}

pub fn view(doc: &FindDoc, s: &EditorState, k: &'static Kit) -> El {
    let again = |s: &mut EditorState| {
        if let Some((d, texts)) = front(s) {
            d.refresh(texts.as_deref());
        }
    };
    let search = theme::search(&doc.query, "Search all maps, dialogues, data and scripts")
        .on_edit_opt(|s: &mut EditorState| front(s).map(|(d, _)| &mut d.query))
        .on_change(move |s: &mut EditorState, _| again(s))
        .build(k)
        .key("find-words");
    let texts = s.texts.as_deref();
    let of = |sort: Option<TextSort>| {
        let hit = |f: &&Found| sort.is_none() || texts.is_some_and(|t| Some(t.files[f.file].sort) == sort);
        doc.found.iter().filter(hit).count()
    };
    let chip = |label: &str, only: Option<TextSort>| {
        let label = if doc.found.is_empty() { label.to_owned() } else { format!("{label} {}", count(of(only))) };
        theme::chip(k, &label, doc.only == only, move |s, _| {
            if let Some((d, Some(texts))) = front(s) {
                d.only = only;
                d.fill(&texts);
            }
        })
    };
    let mine = (!s.settings.mod_folder.trim().is_empty()).then(|| {
        theme::chip(k, &format!("Only {}", s.settings.mod_folder.trim()), doc.mine, move |s, _| {
            if let Some((d, texts)) = front(s) {
                d.mine = !d.mine;
                d.refresh(texts.as_deref());
            }
            s.need_own_lines();
        })
        .help("Only what your mod has or changes")
    });
    let whole = theme::chip(k, "Whole names", doc.whole, move |s, _| {
        if let Some((d, _)) = front(s) {
            d.whole = !d.whole;
        }
        again(s);
    });
    let top = row()
        .w_full()
        .px(PAD)
        .py(8.0)
        .gap(2.0)
        .center_y()
        .child(el().w(320.0).shrink().min_w(140.0).child(search))
        .child(whole.help("Leaves out door_10 when you search door_1"))
        .children(mine)
        .child(theme::chip(k, "Replace…", doc.with.is_some(), |s, _| s.show_replace()).help("Puts other words in the place of these, in many files at once"))
        .child(el().grow(1.0))
        .child(chip("All", None))
        .children(SORTS.map(|(sort, label)| chip(label, Some(sort))));
    let body = match texts {
        None => theme::blank(k, &rune_kit::glyphs::SEARCH, "Reading the game's texts…", "This takes a moment."),
        Some(_) if doc.query.text.trim().is_empty() => theme::blank(
            k,
            &rune_kit::glyphs::SEARCH,
            "What are you looking for?",
            "The name of an object, an item, a line someone says, a variable like G.Story_State, a model or sound file.",
        ),
        Some(_) if doc.rows.is_empty() && doc.mine => theme::blank(k, &rune_kit::glyphs::SEARCH, "Nothing found", "Your mod neither has nor changes such a line."),
        Some(_) if doc.rows.is_empty() => theme::blank(k, &rune_kit::glyphs::SEARCH, "Nothing found", "Nothing in the game's maps, dialogues, data files and scripts has it."),
        Some(_) => {
            let rows = col().key("find-rows").w_full().px(8.0).pb(8.0).growth(GrowthSpec::default()).virtual_rows(
                doc.rows.len(),
                theme::ROW,
                |_: &EditorState, i| Cow::Owned(format!("found-{i}")),
                move |s: &EditorState, i| {
                    let (Some(Doc::Find(d)), Some(texts)) = (s.front_doc(), &s.texts) else { return el() };
                    d.rows.get(i).map_or_else(el, |r| found_row(s, k, texts, *r))
                },
            );
            theme::scrolling(k, "find-scroll", rows)
        }
    };
    let second = doc.with.as_ref().map(|with| replace_row(doc, with, s, k));
    col().key("find").w_full().h_full().fill(k.c.page).child(top).children(second).child(line(k)).child(body)
}

/// A map's line as the editor says it elsewhere: `OnDeath: ,,,0,-1,gone(),` -> `When it dies: gone()`.
/// While something is being replaced the lines stay as they are written.
fn in_words(sort: TextSort, line: &str) -> String {
    let Some((key, value)) = line.split_once(": ").filter(|_| sort == TextSort::Map) else { return line.to_owned() };
    match key {
        "targetname" => format!("Name: {value}"),
        "classname" => format!("Class: {value}"),
        "parentname" => format!("Moves with: {value}"),
        _ => match bck_formats::connection::Connection::parse(value).filter(|_| key.starts_with("On")) {
            Some(c) => format!("{}: {}", crate::words::event(key), crate::steps::connection_in_words(None, &c).replace('\n', ", ")),
            None => line.to_owned(),
        },
    }
}

/// What to put there, and doing it.
fn replace_row(doc: &FindDoc, with: &TextEdit, s: &EditorState, k: &'static Kit) -> El {
    let problem = doc.what().problem();
    let input = TextInput::new(with)
        .label("Replace with")
        .placeholder("Replace with")
        .width(None)
        .height(28.0)
        .on_edit_opt(|s: &mut EditorState| front(s).and_then(|(d, _)| d.with.as_mut()))
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.replace_shown())
        .build(k)
        .key("replace-with");
    let go = Button::new(format!("Replace in {}", plural(doc.places, "place")))
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Small)
        .disabled(doc.places == 0 || problem.is_some() || s.busy.is_some())
        .on_press(|s: &mut EditorState, _: &mut Tx| s.replace_shown())
        .build(k)
        .key("replace-go");
    let words = match problem.filter(|_| !with.text.trim().is_empty()) {
        Some(p) => p,
        None if !doc.mine => "Lines of the game become changes of your mod. Its own files stay as they are.",
        None => "",
    };
    let mut out = row().w_full().px(PAD).pb(8.0).gap(8.0).center_y().child(el().w(320.0).shrink().min_w(140.0).child(input)).child(go);
    if s.replaced.is_some() {
        let back = |s: &mut EditorState, _: &mut Tx| {
            if let Err(e) = s.undo_replace() {
                s.tell(Tone::Info, "Not yet", e);
            }
        };
        out = out.child(Button::new("Undo the last one").variant(ButtonVariant::Neutral).control_size(ControlSize::Small).on_press(back).build(k).key("replace-undo"));
    }
    out.child(hint(k, words).grow(1.0).min_w(0.0))
}

fn found_row(s: &EditorState, k: &Kit, texts: &GameText, r: Row) -> El {
    let (found, can) = match r {
        Row::File(file, n) => {
            let f = &texts.files[file];
            let name = f.path.rsplit('/').next().unwrap_or(&f.path);
            let title = match f.sort {
                TextSort::Map => s.shown_map_name(name.trim_end_matches(".bsp")),
                _ => name.to_owned(),
            };
            return row()
                .w_full()
                .h(theme::ROW)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .child(heading(k, title))
                .child(muted(k, f.path.clone()).color(k.c.text_faint).truncate())
                .child(el().grow(1.0))
                .child(muted(k, count(n)));
        }
        Row::Found(found, can) => (found, can),
    };
    let f = &texts.files[found.file];
    let spot = Spot { path: f.path.clone(), place: texts.place(found) };
    let mut out = list_row(k, false).pl(24.0).on_press(move |s: &mut EditorState, _: &mut Tx| s.go_to(spot.clone()));
    let doc = match s.front_doc() {
        Some(Doc::Find(d)) => Some(d),
        _ => None,
    };
    if can {
        let on = doc.is_some_and(|d| !d.stay.contains(&found));
        let toggle = Checkbox::new(on).label("Replace here").hide_label().on_toggle(move |s: &mut EditorState| {
            if let Some((d, _)) = front(s) {
                if !d.stay.remove(&found) {
                    d.stay.insert(found);
                }
                d.places = d.chosen().len();
            }
        });
        out = out.child(toggle.build(k).key("replace-here"));
    }
    let who = match f.sort {
        TextSort::Map => texts.owner(found).unwrap_or_default().to_owned(),
        TextSort::Dialogue => format!("Line {}", texts.place(found)),
        _ => String::new(),
    };
    if !who.is_empty() {
        let width = if f.sort == TextSort::Map { 250.0 } else { 70.0 };
        out = out.child(muted(k, who).truncate().w(width));
    }
    // as it will be
    let new = doc.filter(|d| can && !d.stay.contains(&found)).map(|d| d.what()).filter(|w| !w.new.trim().is_empty()).and_then(|w| w.line(f.sort, texts.line(found)));
    let color = if doc.is_some_and(|d| d.with.is_some()) && new.is_none() { k.c.text_muted } else { k.c.text_base };
    let shown = || match doc.is_some_and(|d| d.with.is_some()) {
        true => texts.line(found).to_owned(),
        false => in_words(f.sort, texts.line(found)),
    };
    let raw = texts.line(found).to_owned();
    out.help(raw).child(text(new.unwrap_or_else(shown)).font(k.ty.small).color(color).truncate().grow(1.0).min_w(0.0))
}
