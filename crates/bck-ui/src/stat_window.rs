//! The stats of characters as a form: health, strength, skills. It is a face of the game's files
//! with them. A character in a map uses one of these by its name.

use std::borrow::Cow;
use std::sync::Arc;

use bck_formats::keyvalues::Node;
use bck_project::stat_sheets::{Amount, FIELDS, Field, Part, Sheet, SheetKind, Sheets, add_sheet, is_sheet_file, sheet_file, sheet_problem, sheets_in};
use bck_project::{Found, SceneEntity, SceneEntityId, TextSort};
use rune::{El, GrowthSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl, TextInput};

use crate::EditorState;
use crate::data_doc::DataDoc;
use crate::dialogs::{self, Dialog, button, footer};
use crate::docs::Doc;
use crate::items::{half, section};
use crate::state::Tone;
use crate::theme::{self, PAD, heading, hint, line, list_row, muted};

/// So many places are listed; the search has all of them.
const PLACES: usize = 40;
/// The first sheet to show.
const FIRST: &str = "NPCGeneric";

/// What the window keeps for a file with stats.
pub struct StatPane {
    /// The tab's name.
    pub title: String,
    /// Show the file's entries instead, as for any other data file.
    pub as_entries: bool,
    fields: Vec<TextEdit>,
    /// The field with something the game cannot use, and why.
    wrong: Option<(usize, String)>,
    /// Whether the lists elsewhere know the file as it is now.
    pub told: bool,
    places: Vec<Found>,
    /// The sheet and the number of the texts that the places are of.
    from: Option<(String, u64)>,
}

impl StatPane {
    /// The fields in it.
    pub fn texts(&self) -> &[TextEdit] {
        &self.fields
    }

    pub fn new(path: &str) -> Option<Self> {
        is_sheet_file(path).then(|| Self {
            title: "Stats".into(),
            as_entries: false,
            fields: Vec::new(),
            wrong: None,
            told: false,
            places: Vec::new(),
            from: None,
        })
    }
}

impl DataDoc {
    /// The chosen sheet: its place, its name and what the file has.
    pub fn sheet(&self) -> Option<([usize; 2], &str, &Node)> {
        let at = self.selected.get(..2)?;
        sheets_in(self.file.nodes()).find(|s| s.0 == at)
    }

    pub fn select_sheet(&mut self, name: Option<&str>) -> bool {
        let wanted = |s: &&str| name.is_none_or(|n| s.eq_ignore_ascii_case(n));
        let place = sheets_in(self.file.nodes()).find(|s| wanted(&s.1)).map(|s| s.0.to_vec());
        place.map(|p| self.select(p)).is_some()
    }

    /// Fills the form from the file.
    pub(crate) fn fill_sheet(&mut self) {
        let Some((_, name, node)) = self.sheet() else { return };
        let title = format!("Stats: {name}");
        let fields = FIELDS.iter().map(|f| TextEdit::new(f.value(node))).collect();
        if let Some(pane) = &mut self.stats {
            (pane.title, pane.fields, pane.wrong) = (title, fields, None);
        }
    }

    fn stat_typed(&mut self, i: usize) {
        let (Some((place, ..)), Some(value)) = (self.sheet(), self.stats.as_ref().and_then(|p| Some(p.fields.get(i)?.text.clone()))) else { return };
        let wrong = FIELDS[i].problem(&value).or_else(|| {
            let typing = vec![usize::MAX, 400 + i, place[0], place[1]];
            (!self.edit(Some(typing), |file| FIELDS[i].set(file, &place, &value))).then(|| self.problem.take().unwrap_or_default())
        });
        if let Some(pane) = &mut self.stats {
            pane.wrong = wrong.map(|w| (i, w));
        }
    }

    fn stat_set(&mut self, i: usize, value: &str) {
        let Some((place, ..)) = self.sheet() else { return };
        self.edit(None, |file| FIELDS[i].set(file, &place, value));
        self.fill_sheet();
    }
}

fn front(s: &mut EditorState) -> Option<&mut DataDoc> {
    match s.front_doc_mut()? {
        Doc::Data(d) if d.stats.is_some() => Some(d),
        _ => None,
    }
}

// ------------------------------------------------------------------------------ the editor

impl EditorState {
    fn stat_docs(&mut self) -> impl Iterator<Item = &mut DataDoc> {
        self.docs.iter_mut().filter_map(|d| match d {
            Doc::Data(d) if d.stats.is_some() => Some(&mut **d),
            _ => None,
        })
    }

    /// Lists of stats everywhere have what is typed here, and the window knows who uses them.
    pub fn refresh_stats(&mut self) -> bool {
        let mut changed = false;
        if let Some(mut catalog) = self.catalog.take() {
            for d in self.stat_docs().filter(|d| d.stats.as_ref().is_some_and(|p| !p.told)) {
                Arc::make_mut(&mut catalog).sheets.set_file(&d.path, d.file().nodes());
                if let Some(pane) = &mut d.stats {
                    pane.told = true;
                }
                changed = true;
            }
            self.catalog = Some(catalog);
        }
        let (texts, number) = (self.texts.clone(), self.texts_number);
        let Some(d) = front(self) else { return changed };
        let Some(name) = d.sheet().map(|s| s.1.to_owned()) else { return changed };
        let Some(pane) = &mut d.stats else { return changed };
        let from = Some((name, number));
        if pane.from == from {
            return changed;
        }
        let name = &from.as_ref().map(|f| f.0.clone()).unwrap_or_default();
        pane.places = texts.as_deref().map(|t| users(t, name)).unwrap_or_default();
        pane.from = from;
        true
    }

    /// Opens the stats where they were, or with the most usual ones.
    pub fn open_stats(&mut self) {
        match self.docs.iter().position(|d| is_sheet_file(d.path())) {
            Some(at) => self.front = Some(at),
            None => self.open_sheet(FIRST),
        }
    }

    pub fn open_sheet(&mut self, name: &str) {
        self.commit_property();
        self.need_catalog();
        let sheets = self.catalog.as_deref().map(|c| &c.sheets);
        let found = sheets.and_then(|s| s.get(name).or(s.iter().next())).map(|s| (s.path.clone(), s.name.clone()));
        let Some((path, name)) = found else {
            return self.tell(Tone::Bad, "No stats found", "The game's vdata/system/npctemplate files are missing or have a mistake.");
        };
        // it takes the place of a file that was only looked at
        let left = self.front.filter(|f| {
            let d = &self.docs[*f];
            is_sheet_file(d.path()) && !d.path().eq_ignore_ascii_case(&path) && d.changes() == 0 && !d.can_undo()
        });
        self.open_doc(&path);
        let Some(d) = front(self).filter(|d| d.path.eq_ignore_ascii_case(&path)) else { return };
        d.select_sheet(Some(&name));
        if let Some(pane) = &mut d.stats {
            pane.as_entries = false;
        }
        if let Some(at) = left {
            self.close_doc(at);
        }
    }

    /// Asks for the name of new stats, that start as a copy.
    pub fn new_sheet(&mut self, from: &str, for_objects: Vec<SceneEntityId>) {
        self.commit_property();
        self.need_catalog();
        let who = for_objects.first().and_then(|id| self.scene.get(*id)).map(|e| e.name.clone()).filter(|n| !n.is_empty());
        let plain = |t: &str| t.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>();
        let base = format!("{}_{}", plain(self.settings.mod_folder.trim()), plain(who.as_deref().unwrap_or(from)));
        let base: String = base.trim_start_matches('_').chars().take(44).collect();
        let free = |n: &String| self.catalog.as_deref().is_none_or(|c| sheet_problem(&c.sheets, n).is_none());
        let name = (1..100).map(|n| if n == 1 { base.clone() } else { format!("{base}_{n}") }).find(free).unwrap_or(base);
        self.dialog = Some(Dialog::NewStats { from: from.to_owned(), name: Self::edit_new(&name), for_objects });
    }

    /// Makes new stats: in the mod's own file, which is there from the first ones on.
    pub fn add_stats(&mut self, from: &str, name: &str) -> Result<(), String> {
        let folder = self.settings.mod_folder.trim().to_owned();
        if folder.is_empty() {
            return Err("Choose a mod first (File > Choose mod).".into());
        }
        self.need_catalog();
        let sheets = self.catalog.as_deref().map(|c| c.sheets.clone()).unwrap_or_default();
        if let Some(problem) = sheet_problem(&sheets, name) {
            return Err(problem);
        }
        let path = sheet_file(&folder);
        self.open_doc_as(&path, true);
        let d = front(self).filter(|d| d.path.eq_ignore_ascii_case(&path)).ok_or("The mod's file with stats cannot be opened.")?;
        d.rewrite(|file| add_sheet(&sheets, file, from, name))?;
        d.select_sheet(Some(name));
        if let Some(pane) = &mut d.stats {
            pane.as_entries = false;
        }
        self.refresh_stats();
        Ok(())
    }

    fn make_sheet(&mut self) {
        let Some(Dialog::NewStats { from, name, for_objects }) = &self.dialog else { return };
        let (from, name, ids) = (from.clone(), name.text.trim().to_owned(), for_objects.clone());
        match self.add_stats(&from, &name) {
            Ok(()) => {
                self.dialog = None;
                self.stat_search = TextEdit::default();
                if !ids.is_empty() {
                    self.map_scene_mut().set_property(&ids, "stattemplate", &name, None);
                    self.refresh();
                }
            }
            Err(e) => self.tell(Tone::Bad, "The stats were not made", e),
        }
    }
}

/// The characters in maps, and what else names a sheet of stats.
pub fn users(texts: &bck_project::GameText, name: &str) -> Vec<Found> {
    let mut out = texts.find(name, true, usize::MAX);
    // many names are common words, so in a map only this property counts
    let own = format!("stattemplate: {name}");
    out.retain(|f| match texts.files[f.file].sort {
        TextSort::Map => texts.line(*f).eq_ignore_ascii_case(&own),
        TextSort::Script => texts.line(*f).to_ascii_lowercase().contains("template"),
        _ => false,
    });
    out
}

// --------------------------------------------------------------------------------- the view

/// The middle of the window: all stats, and the chosen ones as a form.
pub fn view(doc: &DataDoc, pane: &StatPane, s: &EditorState, k: &'static Kit) -> El {
    let faces = SegmentedControl::new(&["Stats", "File"], Some(usize::from(pane.as_entries)))
        .label("How the stats are shown")
        .segment_size(68.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(p) = front(s).and_then(|d| d.stats.as_mut()) {
                p.as_entries = i == 1;
            }
        })
        .build(theme::switch_kit())
        .key("stat-faces");
    let top = row().w_full().px(PAD).py(8.0).gap(12.0).center_y();
    if pane.as_entries {
        let bar = top.child(hint(k, "The file as it is, for what this window does not show.").grow(1.0).min_w(0.0)).child(faces);
        return col().w_full().h_full().child(bar).child(line(k)).child(el().w_full().grow(1.0).min_h(0.0).child(crate::data_doc::entries_view(doc, k)));
    }
    let search = theme::search(&s.stat_search, "Search stats").on_edit(|s: &mut EditorState| &mut s.stat_search).build(k).key("stat-search");
    let chosen = doc.sheet().map(|c| c.1.to_owned()).unwrap_or_default();
    let from = chosen.clone();
    let new = Button::new("New stats like these…")
        .control_size(ControlSize::Small)
        .help("Makes stats of your own that start as a copy of these")
        .on_press(move |s: &mut EditorState, _: &mut Tx| s.new_sheet(&from, Vec::new()));
    let top = top.child(el().w(236.0).child(search)).child(new.build(k).key("new-stats")).child(el().grow(1.0)).child(faces);
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().w(260.0).h_full().child(stat_list(&chosen, s, k)))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(col().key("stat-side").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(theme::scrolling(k, &format!("stats-{chosen}"), form(doc, pane, s, k))));
    col().key("stats").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

/// All stats that have these words in their name, with their group: the mod's own come first.
pub fn grouped(s: &EditorState, words: &str) -> Vec<(&'static str, String, String)> {
    let Some(catalog) = s.catalog.as_deref() else { return Vec::new() };
    let (words, own) = (words.to_lowercase(), sheet_file(&s.settings.mod_folder));
    let fits = |s: &&Sheet| {
        let text = format!("{} {}", s.shown(), s.name).to_lowercase();
        words.split_whitespace().all(|w| text.contains(w))
    };
    let group = |s: &Sheet| (!s.path.eq_ignore_ascii_case(&own)).then(|| catalog.sheets.kind_of(s));
    let mut all: Vec<_> = catalog.sheets.iter().filter(fits).map(|s| (group(s), s.shown(), s.name.clone())).collect();
    all.sort_by_key(|a| (a.0, a.1.to_lowercase()));
    all.into_iter().map(|(kind, shown, name)| (kind.map_or("In your mod", SheetKind::label), shown, name)).collect()
}

fn stat_list(chosen: &str, s: &EditorState, k: &'static Kit) -> El {
    if s.catalog.is_none() {
        return theme::empty(k, "Reading the stats…", "");
    }
    let mut changed: Vec<&str> = Vec::new();
    for d in &s.docs {
        if let Doc::Data(d) = d
            && d.stats.is_some()
        {
            // in a file that is new as a whole, only the whole counts as changed
            let new = |at: &[usize; 2]| d.changed.contains(&at[..1]) && !d.changed.iter().any(|p| p.len() > 1);
            changed.extend(sheets_in(d.file().nodes()).filter(|s| d.changed.contains(&s.0[..]) || new(&s.0)).map(|s| s.1));
        }
    }
    let all = grouped(s, &s.stat_search.text);
    if all.is_empty() {
        return theme::empty(k, "Nothing found", "No stats have all these words in their name.");
    }
    // `None`: a heading, with how many follow
    let mut rows: Vec<(String, String, Option<bool>)> = Vec::new();
    for group in all.chunk_by(|a, b| a.0 == b.0) {
        rows.push((group[0].0.to_owned(), group.len().to_string(), None));
        rows.extend(group.iter().map(|i| (i.2.clone(), i.1.clone(), Some(changed.contains(&i.2.as_str())))));
    }
    let keys: Vec<String> = rows.iter().map(|r| format!("{}-{}", if r.2.is_some() { "stat" } else { "kind" }, r.0)).collect();
    let chosen = chosen.to_owned();
    let list = col()
        .key("stat-rows")
        .w_full()
        .padding(8.0)
        .growth(GrowthSpec::default())
        .virtual_selected_row(Some(&format!("stat-{chosen}")))
        .reveal_selected(true)
        .virtual_rows(
            rows.len(),
            theme::ROW,
            move |_: &EditorState, i| Cow::Owned(keys.get(i).cloned().unwrap_or_default()),
            move |_: &EditorState, i| match rows.get(i) {
                Some((name, shown, Some(changed))) => {
                    let own = name.clone();
                    list_row(k, *name == chosen)
                        .help(name.clone())
                        .on_press(move |s: &mut EditorState| s.open_sheet(&own))
                        .child(text(shown.clone()).font(k.ty.ui_compact).color(if *changed { k.c.warning.fg } else { k.c.text_base }).truncate().grow(1.0).min_w(0.0))
                }
                Some((kind, count, None)) => {
                    let count = muted(k, count.clone()).color(k.c.text_faint);
                    row().w_full().h(theme::ROW).px(8.0).center_y().child(muted(k, kind.clone())).child(el().grow(1.0)).child(count)
                }
                None => el(),
            },
        );
    theme::scrolling(k, "stat-list", list)
}

fn form(doc: &DataDoc, pane: &StatPane, s: &EditorState, k: &'static Kit) -> El {
    let (Some((_, name, node)), Some(catalog)) = (doc.sheet(), s.catalog.as_deref()) else {
        return hint(k, "Pick stats in the list.").padding(16.0);
    };
    let mut out = col().key(format!("stat-form-{name}")).w_full().max_w(760.0).padding(16.0).gap(20.0);
    for (n, part) in Part::ALL.into_iter().enumerate() {
        let mut fields: Vec<El> = Vec::new();
        for (i, (field, edit)) in FIELDS.iter().zip(&pane.fields).enumerate().filter(|(_, f)| f.0.part == part) {
            let otherwise = catalog.sheets.otherwise(node, field);
            // most have no Disciplines, and those of others do not come by a number alone
            if part == Part::Powers && edit.text.is_empty() && otherwise == "0" {
                continue;
            }
            fields.push(field_view(pane, i, field, edit, &otherwise, k));
        }
        if fields.is_empty() {
            continue;
        }
        let mut body = section(k, part.label());
        let mut fields = fields.into_iter();
        while let Some(first) = fields.next() {
            let mut line = row().w_full().gap(12.0).child(half(first));
            for _ in 0..2 {
                line = line.child(half(fields.next().unwrap_or_else(el)));
            }
            body = body.child(line);
        }
        if n > 0 {
            out = out.child(line(k));
        }
        out = out.child(body);
    }
    if let Some(problem) = &doc.problem {
        out = out.child(text(problem.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    }
    out
}

fn field_view(pane: &StatPane, i: usize, f: &'static Field, edit: &TextEdit, otherwise: &str, k: &'static Kit) -> El {
    let key = format!("stat-{}", f.id);
    if f.amount == Amount::Switch {
        let on = if edit.text.is_empty() { otherwise } else { edit.text.as_str() } != "0";
        // what would count anyway is not written down
        let new = if on { "0" } else { "1" };
        let new = if (otherwise != "0") == (new != "0") { "" } else { new };
        let toggle = Checkbox::new(on).label(f.label).on_toggle(move |s: &mut EditorState| {
            if let Some(d) = front(s) {
                d.stat_set(i, new);
            }
        });
        let toggle = row().w_full().h(26.0).center_y().child(toggle.build(k).key(key));
        return if f.help.is_empty() { toggle } else { toggle.help(f.help) };
    }
    let wrong = pane.wrong.as_ref().filter(|w| w.0 == i).map(|w| &w.1);
    let input = TextInput::new(edit)
        .label(f.label)
        .placeholder(otherwise.to_owned())
        .width(None)
        .invalid(wrong.is_some())
        .on_edit_opt(move |s: &mut EditorState| front(s)?.stats.as_mut()?.fields.get_mut(i))
        .on_change(move |s: &mut EditorState, _: &mut Tx| {
            if let Some(d) = front(s) {
                d.stat_typed(i);
            }
        })
        .build(k)
        .key(key);
    let label = muted(k, f.label).truncate();
    let label = if f.help.is_empty() { label } else { label.help(f.help) };
    let out = col().w_full().gap(4.0).child(label).child(input);
    match wrong {
        Some(wrong) => out.child(text(wrong.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere()),
        None => out,
    }
}

/// The most telling numbers in one line.
pub fn in_short(sheets: &Sheets, name: &str) -> String {
    let labels = [("health", "Health"), ("protection", "protection"), ("strength", "strength"), ("brawl", "brawl"), ("melee", "melee"), ("firearms", "firearms")];
    let one = |(id, label): (&str, &str)| sheets.value(name, id).filter(|v| v != "0").map(|v| format!("{label} {v}"));
    labels.into_iter().filter_map(one).collect::<Vec<_>>().join(", ")
}

/// The right panel: what these stats are, and who has them.
pub fn side_view(doc: &DataDoc, pane: &StatPane, s: &EditorState, k: &'static Kit) -> El {
    let Some((_, name, _)) = doc.sheet() else { return hint(k, "Pick stats in the list.") };
    let sheet = s.catalog.as_deref().and_then(|c| c.sheets.get(name));
    let title = sheet.map_or_else(|| name.to_owned(), |s| s.shown());
    let mut out = col()
        .child(heading(k, title))
        .child(text(name.to_owned()).font(k.ty.small).color(k.c.text_muted).selectable(true).truncate())
        .child(line(k));
    let mut places = col().w_full().gap(2.0).child(muted(k, "Who has them"));
    // the open map as it is now, other maps as they are saved
    let has = |e: &SceneEntity| e.get("stattemplate").is_some_and(|t| t.trim().eq_ignore_ascii_case(name));
    let here: Vec<_> = s.map_scene().active_entities().filter(|(_, e)| has(e)).collect();
    let map = s.map().map(|m| m.name.clone()).unwrap_or_default();
    for (id, e) in here.iter().take(PLACES) {
        let id = *id;
        places = places.child(
            list_row(k, false)
                .key(format!("stat-here-{id:?}"))
                .on_press(move |s: &mut EditorState| {
                    s.front = None;
                    s.select([id]);
                    s.go_to_selection();
                })
                .child(text(e.label().to_owned()).font(k.ty.ui_compact).color(k.c.text_base).truncate())
                .child(muted(k, "in the open map").truncate()),
        );
    }
    let elsewhere = |f: &&Found| s.texts.as_deref().is_some_and(|t| !t.files[f.file].path.eq_ignore_ascii_case(&map));
    let elsewhere: Vec<Found> = pane.places.iter().filter(elsewhere).copied().collect();
    match s.texts.as_deref() {
        None => places = places.child(hint(k, "Looking through the game…")),
        Some(_) if elsewhere.is_empty() && here.is_empty() => {
            places = places.child(hint(k, "Nobody yet. Select a character in a map and choose these stats in the right panel."));
        }
        Some(texts) => {
            for (i, found) in elsewhere.iter().take(PLACES).enumerate() {
                places = places.child(crate::quests::place_card(s, k, texts, *found, format!("stat-place-{i}")));
            }
            if elsewhere.len() > PLACES {
                places = places.child(hint(k, format!("and {} more.", elsewhere.len() - PLACES)));
            }
        }
    }
    out = out.child(places).child(line(k));
    out.child(hint(k, "A change here counts for everybody who has these stats. To change one character alone, give them stats of their own."))
}

/// The window that asks for the name of new stats.
pub fn new_view(s: &EditorState, k: &'static Kit, from: &str, name: &TextEdit, one: bool, layer: &mut Vec<El>) {
    let problem = s.catalog.as_deref().and_then(|c| sheet_problem(&c.sheets, &name.text));
    let no_mod = s.settings.mod_folder.trim().is_empty();
    let field = TextInput::new(name)
        .label("Name")
        .width(None)
        .invalid(problem.is_some())
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::NewStats { name, .. }) => Some(name),
            _ => None,
        })
        .on_submit(|s: &mut EditorState, _: &mut Tx| s.make_sheet())
        .autofocus()
        .build(k)
        .key("stats-name");
    let goes = if no_mod { "Choose a mod first (File > Choose mod).".to_owned() } else { format!("They go into the mod {}.", s.settings.mod_folder) };
    let who = if one { "This character gets them right away. " } else { "" };
    let note = match &problem {
        Some(p) => hint(k, p.clone()).color(k.c.danger.fg),
        None => hint(k, "Characters in maps name their stats by it."),
    };
    rune_kit::Dialog::new("new-stats", "New stats")
        .open(true)
        .on_close(dialogs::close)
        .width(440.0)
        .fit()
        .body_padded(true)
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(hint(k, format!("They start as a copy of {from}. {who}{goes}")))
                .child(col().w_full().gap(4.0).child(muted(k, "Name")).child(field).child(note)),
        )
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| dialogs::close(s)),
            button(k, "Create stats", ButtonVariant::Contrast, problem.is_some() || no_mod, |s, _| s.make_sheet()),
        ]))
        .build(k, layer);
}
