//! The quests of the game: a quest's stages, the journal's texts, what each stage gives, and every
//! conversation, map and script that moves the quest there. It is a face of the quests' data files.

use std::borrow::Cow;

use bck_formats::keyvalues::Node;
use bck_formats::script::List;
use bck_project::quests::{
    AREAS, MOST_STAGES, Points, QuestUse, StageKind, add_quest, add_stage, area_of, money_of, new_title, points_of, quest_file, quest_problem, quests_in,
    reward_for, shown, stages_of, stored,
};
use bck_project::{DataFile, Found, GameText, TextSort};
use rune::{El, GrowthSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl, TextArea, TextInput};

use crate::EditorState;
use crate::data_doc::{DataDoc, Place};
use crate::dialogs::{Dialog, button, close, footer};
use crate::docs::Doc;
use crate::find_doc::Spot;
use crate::state::Tone;
use crate::steps::{self, Steps};
use crate::theme::{self, PAD, heading, hint, icon_button, line, list_row, muted, plural};

/// So many places a stage shows in the overview; the panel has all of them.
const PLACES: usize = 3;
/// The values of a stage that can be typed.
const TEXT: usize = 0;
const POINTS: usize = 1;
const MONEY: usize = 2;

/// What the quest window keeps for a file with quests.
pub struct QuestPane {
    /// The tab's name.
    pub title: String,
    area: &'static str,
    /// Show the file's entries instead, as for any other data file.
    pub as_entries: bool,
    name: TextEdit,
    fields: [TextEdit; 3],
    does: Steps,
    /// What the rewards of the game give, and which catalog said so.
    known: Points,
    known_from: u64,
    /// Whether the catalog has these quests as they are now.
    pub told: bool,
}

impl QuestPane {
    /// The fields in it.
    pub fn texts(&self) -> impl Iterator<Item = &TextEdit> {
        std::iter::once(&self.name).chain(&self.fields).chain(self.does.texts())
    }

    pub fn new(path: &str) -> Option<Self> {
        let (area, shown) = area_of(path)?;
        Some(Self {
            title: format!("Quests: {shown}"),
            area,
            as_entries: false,
            name: TextEdit::default(),
            fields: Default::default(),
            does: Steps::read(List::QuestActions, ""),
            known: Points::new(),
            known_from: 0,
            told: false,
        })
    }
}

/// The value of a digits-only field.
fn number(edit: &TextEdit, most: usize) -> u32 {
    let digits: String = edit.text.chars().filter(char::is_ascii_digit).take(most).collect();
    digits.parse().unwrap_or(0)
}

/// The script of a stage as it is in the file: a `"` cannot stand there alone.
pub fn event_code(code: &str) -> String {
    stored(&if code.contains('\'') { code.to_owned() } else { code.replace('"', "'") })
}

impl DataDoc {
    /// The chosen quest, and which of its entries is the chosen stage.
    fn chosen(&self) -> Option<([usize; 2], Option<usize>)> {
        let [table, quest, more @ ..] = self.selected.as_slice() else { return None };
        let node = self.file.at(&[*table, *quest]).filter(|n| n.is_block() && n.named("Quest"))?;
        let stage = more.first().copied().filter(|i| stages_of(node).any(|(at, _)| at == *i));
        Some(([*table, *quest], stage))
    }

    fn quest(&self) -> Option<&Node> {
        self.file.at(&self.chosen()?.0)
    }

    /// The chosen stage: where it is, its number, and what the file has.
    fn stage(&self) -> Option<([usize; 3], usize, &Node)> {
        let (quest, Some(at)) = self.chosen()? else { return None };
        let number = stages_of(self.quest()?).position(|(i, _)| i == at)? + 1;
        let place = [quest[0], quest[1], at];
        Some((place, number, self.file.at(&place)?))
    }

    /// Fills the fields of the quest window from the file.
    pub(crate) fn fill_quest(&mut self) {
        let quest_name = self.quest().map(|q| shown(q.get("DisplayName").unwrap_or_default())).unwrap_or_default();
        let known = self.quests.as_ref().map(|p| &p.known);
        let stage = self.stage().map(|(_, _, s)| {
            let amount = |n: u32| if n == 0 { String::new() } else { n.to_string() };
            let points = points_of(s, known.unwrap_or(&Points::new()));
            let texts = [shown(s.get("Description").unwrap_or_default()), amount(points), amount(money_of(s))];
            (texts, shown(s.get("Event").unwrap_or_default()))
        });
        let Some(pane) = &mut self.quests else { return };
        pane.name = TextEdit::new(quest_name);
        let (texts, event) = stage.unwrap_or_default();
        pane.fields = texts.map(TextEdit::new);
        pane.does = Steps::read(List::QuestActions, &event);
    }

    /// Selects a quest by its title, or the first one by name.
    pub fn select_quest(&mut self, title: Option<&str>, stage: Option<usize>) -> bool {
        let quests: Vec<_> = quests_in(self.file.nodes()).collect();
        let named = |q: &Node| title.is_none_or(|t| q.get("Title").is_some_and(|own| own.eq_ignore_ascii_case(t)));
        let name = |q: &Node| q.get("DisplayName").unwrap_or_default().to_lowercase();
        let Some((place, quest)) = quests.into_iter().filter(|(_, q)| named(q)).min_by_key(|(_, q)| name(q)) else { return false };
        let mut place = place.to_vec();
        place.extend(stage.and_then(|n| stages_of(quest).nth(n.checked_sub(1)?)).map(|s| s.0));
        self.select(place);
        true
    }

    pub fn quest_steps_of(&self) -> Option<&Steps> {
        self.quests.as_ref().map(|p| &p.does)
    }

    pub fn quest_steps(&mut self) -> Option<&mut Steps> {
        self.quests.as_mut().map(|p| &mut p.does)
    }

    /// Takes over the phrases of the chosen stage; `typing` names the field typed into.
    pub fn quest_steps_changed(&mut self, typing: Option<usize>) {
        let (Some(pane), Some((place, ..))) = (&self.quests, self.stage()) else { return };
        let code = event_code(&pane.does.code());
        self.set_value(place.to_vec(), "Event", (!code.is_empty()).then_some(code), typing.map(|t| 100 + t));
    }

    /// Writes a value of the quest or stage at a place. Without `typing` it is an undo step of its own.
    fn set_value(&mut self, block: Place, key: &str, value: Option<String>, typing: Option<usize>) {
        let typing = typing.map(|t| [&block[..], &[usize::MAX, t]].concat());
        self.edit(typing, |file| file.set(&block, key, value.as_deref()));
    }

    fn quest_named(&mut self) {
        let (Some(pane), Some((quest, _))) = (&self.quests, self.chosen()) else { return };
        let name = stored(&pane.name.text);
        self.set_value(quest.to_vec(), "DisplayName", Some(name), Some(0));
    }

    fn stage_typed(&mut self, field: usize) {
        let (Some(pane), Some((place, n, node))) = (&self.quests, self.stage()) else { return };
        let edit = &pane.fields[field];
        let (key, value) = match field {
            TEXT => ("Description", Some(stored(&edit.text))),
            POINTS => {
                let points = number(edit, 3);
                if points == points_of(node, &pane.known) {
                    return;
                }
                let title = self.quest().and_then(|q| q.get("Title")).unwrap_or_default();
                ("AwardXP", (points > 0).then(|| reward_for(title, n, points)))
            }
            _ => ("AwardMoney", Some(number(edit, 6)).filter(|m| *m > 0).map(|m| m.to_string())),
        };
        self.set_value(place.to_vec(), key, value, Some(field));
    }

    fn set_kind(&mut self, kind: StageKind) {
        if let Some((place, ..)) = self.stage() {
            self.set_value(place.to_vec(), "Type", Some(kind.word().to_owned()), None);
        }
    }

    fn new_stage(&mut self) {
        let Some((quest, _)) = self.chosen() else { return };
        if self.edit(None, |file| add_stage(file, &quest).map(drop)) {
            let last = self.quest().and_then(|q| stages_of(q).last()).map(|(i, _)| [quest[0], quest[1], i].to_vec());
            self.select(last.unwrap_or(quest.to_vec()));
            self.ask_for_text();
        }
    }

    fn ask_for_text(&mut self) {
        if let Some(pane) = &mut self.quests {
            pane.fields[TEXT].focused = true;
        }
    }

    /// Does several changes as one step, for the assistant.
    pub fn rewrite<T>(&mut self, f: impl FnOnce(&mut DataFile) -> Result<T, String>) -> Result<T, String> {
        let mut new = self.file.clone();
        let out = f(&mut new)?;
        let text = new.text().to_owned();
        self.edit(None, |file| file.set_text(text));
        self.fill();
        Ok(out)
    }

    pub fn file(&self) -> &DataFile {
        &self.file
    }
}

fn front(s: &mut EditorState) -> Option<&mut DataDoc> {
    match s.front_doc_mut()? {
        Doc::Data(d) if d.quests.is_some() => Some(d),
        _ => None,
    }
}

fn pane(s: &mut EditorState) -> Option<&mut QuestPane> {
    front(s)?.quests.as_mut()
}

fn with_front(f: impl Fn(&mut DataDoc) + 'static) -> impl Fn(&mut EditorState, &mut Tx) + 'static {
    move |s, _| {
        if let Some(d) = front(s) {
            f(d);
        }
    }
}

// ------------------------------------------------------------------------------ the editor

impl EditorState {
    /// The files with quests that are open.
    pub fn quest_docs(&mut self) -> impl Iterator<Item = &mut DataDoc> {
        self.docs.iter_mut().filter_map(|d| match d {
            Doc::Data(d) if d.quests.is_some() => Some(&mut **d),
            _ => None,
        })
    }

    /// Lists of quests everywhere have what is typed here, also before it is saved.
    pub fn refresh_quests(&mut self) -> bool {
        let Some(mut catalog) = self.catalog.take() else { return false };
        let from = self.catalog_number;
        let mut changed = false;
        for d in self.quest_docs() {
            let Some(pane) = &mut d.quests else { continue };
            if pane.known_from != from {
                pane.known.clone_from(&catalog.points);
                (pane.known_from, pane.told) = (from, false);
                d.fill_quest();
            }
            let Some(pane) = d.quests.as_mut().filter(|p| !p.told) else { continue };
            pane.told = true;
            let area = pane.area;
            std::sync::Arc::make_mut(&mut catalog).set_quests(area, d.file.nodes());
            changed = true;
        }
        self.catalog = Some(catalog);
        changed
    }

    /// Opens the quest window where it was, or with the first quest.
    pub fn open_quests(&mut self) {
        let open = self.docs.iter().position(|d| area_of(d.path()).is_some());
        match open {
            Some(at) => self.front = Some(at),
            None => self.open_quest(AREAS[0].0, None),
        }
    }

    pub fn open_quest(&mut self, area: &str, title: Option<&str>) {
        self.commit_property();
        let path = quest_file(area);
        let path = self.vfs.get(&path).map_or(path, |e| e.path.clone());
        // another area takes the place of one that was only looked at
        let left = self.front.filter(|f| {
            let d = &self.docs[*f];
            area_of(d.path()).is_some() && !d.path().eq_ignore_ascii_case(&path) && d.changes() == 0 && !d.can_undo()
        });
        self.open_doc(&path);
        let Some(d) = front(self).filter(|d| d.path.eq_ignore_ascii_case(&path)) else { return };
        if title.is_some() {
            d.select_quest(title, None);
        }
        if let Some(at) = left {
            self.close_doc(at);
        }
    }

    /// Makes the quest that the open window describes.
    fn make_quest(&mut self) {
        let Some(Dialog::NewQuest { name, area }) = &self.dialog else { return };
        let (name, area) = (name.text.trim().to_owned(), AREAS[*area].0);
        if name.is_empty() {
            return;
        }
        self.dialog = None;
        self.open_quest(area, None);
        let title = self.title_for(&name);
        let Some(d) = front(self) else { return };
        let mut place = None;
        let done = d.edit(None, |file| add_quest(file, &title, &name).map(|p| place = Some(p)));
        match place.filter(|_| done) {
            Some(_) => {
                d.select_quest(Some(&title), Some(1));
                d.ask_for_text();
                self.quest_search = TextEdit::default();
            }
            None => self.tell(Tone::Bad, "The quest was not made", "Its name has something the file cannot hold."),
        }
    }

    /// A title for scripts for a quest with this name.
    pub fn title_for(&self, name: &str) -> String {
        let quests = self.catalog.as_deref().map(|c| c.quests.as_slice()).unwrap_or_default();
        new_title(&self.settings.mod_folder, name, quests.iter().map(|q| q.title.as_str()))
    }

    /// All places that set the quest's stage or ask for it.
    pub fn uses_of(&self, title: &str) -> impl Iterator<Item = &QuestUse> {
        let title = title.to_owned();
        let known = |t: &str| self.catalog.as_deref().is_some_and(|c| c.quest(t).is_some());
        // the game takes a quest whose title only begins with the name
        let begins = move |t: &str| title.get(..t.len()).is_some_and(|b| b.eq_ignore_ascii_case(t)) && (title.len() == t.len() || !known(t));
        self.quest_uses.iter().filter(move |u| begins(&u.title))
    }
}

/// What sort of place it is, where, and what is there.
pub fn place_words(s: &EditorState, texts: &GameText, found: Found) -> (&'static str, String, String) {
    let file = &texts.files[found.file];
    let name = file.path.rsplit('/').next().unwrap_or(&file.path);
    match file.sort {
        TextSort::Dialogue => ("Conversation", format!("{}, line {}", name.trim_end_matches(".dlg"), texts.place(found)), texts.first_there(found).to_owned()),
        TextSort::Map => ("Map", s.shown_map_name(name.trim_end_matches(".bsp")), texts.owner(found).unwrap_or_default().to_owned()),
        TextSort::Data => ("Data", name.to_owned(), texts.line(found).to_owned()),
        TextSort::Script => ("Script", name.to_owned(), texts.function(found).map_or_else(|| texts.line(found).to_owned(), |f| format!("{f}()"))),
    }
}

// --------------------------------------------------------------------------------- the view

/// The middle of the window: all quests, and the chosen one with its stages.
pub fn view(doc: &DataDoc, pane: &QuestPane, s: &EditorState, k: &'static Kit) -> El {
    let top = row().w_full().px(PAD).py(8.0).gap(12.0).center_y();
    if pane.as_entries {
        let bar = top.child(hint(k, "The file as it is, for what the quest window does not show.").grow(1.0).min_w(0.0)).child(faces(true));
        return col().w_full().h_full().child(bar).child(line(k)).child(el().w_full().grow(1.0).min_h(0.0).child(crate::data_doc::entries_view(doc, k)));
    }
    let search = theme::search(&s.quest_search, "Search quests")
        .on_edit(|s: &mut EditorState| &mut s.quest_search)
        .build(k)
        .key("quest-search");
    let new = Button::new("New quest…").control_size(ControlSize::Small).on_press(|s: &mut EditorState, _: &mut Tx| {
        let area = front(s).and_then(|d| d.quests.as_ref()).and_then(|p| AREAS.iter().position(|a| a.0 == p.area)).unwrap_or(0);
        s.dialog = Some(Dialog::NewQuest { name: TextEdit::default(), area });
    });
    let top = top
        .child(el().w(236.0).child(search))
        .child(new.build(k).key("new-quest"))
        .child(el().grow(1.0))
        .child(faces(false));
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().w(260.0).h_full().child(quest_list(doc, s, k)))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(col().key("quest-side").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(theme::scrolling(k, "quest-stages", stages(doc, pane, s, k))));
    col().key("quests").w_full().h_full().fill(k.c.page).child(top).child(line(k)).child(body)
}

/// The switch between the quests and the file's entries.
fn faces(as_entries: bool) -> El {
    SegmentedControl::new(&["Quests", "File"], Some(usize::from(as_entries)))
        .label("How the quests are shown")
        .segment_size(68.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(p) = pane(s) {
                p.as_entries = i == 1;
            }
        })
        .build(theme::switch_kit())
        .key("quest-faces")
}

fn quest_list(doc: &DataDoc, s: &EditorState, k: &'static Kit) -> El {
    let words = s.quest_search.text.to_lowercase();
    let quests = s.catalog.as_deref().map(|c| c.quests.as_slice()).unwrap_or_default();
    let fits = |q: &bck_project::catalog::Quest| {
        words.trim().is_empty() || {
            let stages: String = q.stages.iter().map(|s| format!(" {}", s.name)).collect();
            let all = format!("{} {}{stages}", q.name, q.title).to_lowercase();
            words.split_whitespace().all(|w| all.contains(w))
        }
    };
    let mut changed: Vec<&str> = Vec::new();
    for d in &s.docs {
        if let Doc::Data(d) = d {
            let places = d.changed.iter().filter_map(|p| p.get(..2)).filter_map(|p| d.file.at(p)?.get("Title"));
            changed.extend(places.filter(|_| d.quests.is_some()));
        }
    }
    let chosen = doc.quest().and_then(|q| q.get("Title")).unwrap_or_default();
    // `None` in the third place: a heading, with how many follow
    let mut rows: Vec<(String, String, Option<(&'static str, bool)>)> = Vec::new();
    for (area, name) in AREAS {
        let hits: Vec<_> = quests.iter().filter(|q| q.area == area && fits(q)).collect();
        if hits.is_empty() {
            continue;
        }
        rows.push((name.to_owned(), hits.len().to_string(), None));
        rows.extend(hits.iter().map(|q| (q.title.clone(), q.name.clone(), Some((area, changed.contains(&q.title.as_str()))))));
    }
    if rows.is_empty() {
        return match s.catalog.is_some() {
            true => theme::empty(k, "Nothing found", "No quest has all these words in its name or journal."),
            false => theme::empty(k, "Reading the quests…", ""),
        };
    }
    let keys: Vec<String> = rows.iter().map(|r| if r.2.is_some() { format!("quest-{}", r.0) } else { format!("area-{}", r.0) }).collect();
    let (selected, chosen) = (format!("quest-{chosen}"), chosen.to_owned());
    let list = col()
        .key("quest-rows")
        .w_full()
        .padding(8.0)
        .growth(GrowthSpec::default())
        .virtual_selected_row(Some(&selected))
        .reveal_selected(true)
        .virtual_rows(
            rows.len(),
            theme::ROW,
            move |_: &EditorState, i| Cow::Owned(keys.get(i).cloned().unwrap_or_default()),
            move |_: &EditorState, i| match rows.get(i) {
                Some((title, name, Some((area, changed)))) => {
                    let (area, own) = (*area, title.clone());
                    list_row(k, *title == chosen)
                        .on_press(move |s: &mut EditorState| s.open_quest(area, Some(&own)))
                        .child(text(name.clone()).font(k.ty.ui_compact).color(if *changed { k.c.warning.fg } else { k.c.text_base }).truncate().grow(1.0).min_w(0.0))
                }
                Some((area, count, None)) => {
                    let count = muted(k, count.clone()).color(k.c.text_faint);
                    row().w_full().h(theme::ROW).px(8.0).center_y().child(muted(k, area.clone())).child(el().grow(1.0)).child(count)
                }
                None => el(),
            },
        );
    theme::scrolling(k, "quest-list", list)
}

/// A line that leads to a place in the game.
fn place_row(s: &EditorState, k: &Kit, texts: &GameText, u: &QuestUse, key: String) -> El {
    let (sort, place, what) = place_words(s, texts, u.found);
    let spot = Spot { path: texts.files[u.found.file].path.clone(), place: texts.place(u.found) };
    let whole = format!("{}\n{what}", texts.files[u.found.file].path);
    row()
        .key(key)
        .w_full()
        .h(22.0)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .help(whole)
        .on_press(move |s: &mut EditorState| s.go_to(spot.clone()))
        .child(muted(k, sort).color(k.c.text_faint).w(76.0))
        .child(text(place).font(k.ty.ui_compact).color(k.c.text_base).truncate().max_w(200.0))
        .child(muted(k, what).truncate().grow(1.0).flex_basis(0.0).min_w(0.0))
}

fn tag(k: &Kit, words: impl Into<String>, color: rune::Color) -> El {
    el().px(6.0).h(18.0).center().radius(k.radius.xs).fill(k.c.layer_02).child(muted(k, words.into()).color(color))
}

fn kind_color(k: &Kit, kind: StageKind) -> rune::Color {
    match kind {
        StageKind::GoesOn => k.c.text_muted,
        StageKind::Success => k.c.success.fg,
        StageKind::Failure => k.c.danger.fg,
    }
}

fn stages(doc: &DataDoc, pane: &QuestPane, s: &EditorState, k: &'static Kit) -> El {
    let Some((place, chosen)) = doc.chosen() else { return theme::empty(k, "No quest chosen", "Pick one in the list, or make a new one.") };
    let Some(quest) = doc.quest() else { return el() };
    let title = quest.get("Title").unwrap_or_default();
    let name = Some(shown(quest.get("DisplayName").unwrap_or_default())).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| title.to_owned());
    let count = stages_of(quest).count();
    let area = AREAS.iter().find(|a| a.0 == pane.area).map_or("", |a| a.1);
    let whole = place.to_vec();
    let mut out = col().key(format!("stages-{title}")).w_full().padding(PAD).gap(8.0).child(
        col()
            .key("quest-head")
            .w_full()
            .px(10.0)
            .py(6.0)
            .radius(k.radius.md)
            .fill(if chosen.is_none() { theme::chosen() } else { rune::Color::TRANSPARENT })
            .hover(k.c.hover)
            .on_press(with_front(move |d| d.select(whole.clone())))
            .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).wrap_anywhere())
            .child(muted(k, format!("{area}, {}", plural(count, "stage")))),
    );
    if let Some(problem) = quest_problem(quest) {
        out = out.child(text(problem).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    }
    let uses: Vec<&QuestUse> = s.uses_of(title).collect();
    for (n, (at, stage)) in stages_of(quest).enumerate() {
        let n = n + 1;
        let mut card = stage_card(k, pane, doc, [place[0], place[1], at], n, stage, chosen == Some(at));
        if let Some(texts) = &s.texts {
            let set: Vec<_> = uses.iter().filter(|u| u.sets && u.stage == u32::try_from(n).ok()).collect();
            let shown = if set.len() == PLACES + 1 { PLACES + 1 } else { PLACES };
            let mut places = col().w_full().pl(28.0);
            for (i, u) in set.iter().take(shown).enumerate() {
                places = places.child(place_row(s, k, texts, u, format!("place-{n}-{i}")));
            }
            let note = |words: String| muted(k, words).color(k.c.text_faint).px(6.0);
            if set.len() > shown {
                places = places.child(note(format!("and {} more", set.len() - shown)));
            } else if set.is_empty() {
                places = places.child(note("Nothing in the game moves the quest here.".into()));
            }
            card = card.child(places);
        }
        out = out.child(card);
    }
    if s.texts.is_none() {
        out = out.child(muted(k, "Looking for the places that move it on…"));
    }
    let add = Button::new("Add a stage").control_size(ControlSize::Small).disabled(count >= MOST_STAGES).on_press(with_front(DataDoc::new_stage));
    out.child(row().w_full().child(add.build(k).key("add-stage")))
}

fn stage_card(k: &'static Kit, pane: &QuestPane, doc: &DataDoc, place: [usize; 3], n: usize, stage: &Node, chosen: bool) -> El {
    let kind = StageKind::of(stage);
    let said = shown(stage.get("Description").unwrap_or_default());
    let (points, money) = (points_of(stage, &pane.known), money_of(stage));
    let changed = doc.changed.contains(&place.to_vec());
    let mut head = row()
        .w_full()
        .gap(8.0)
        .child(el().size(20.0, 20.0).center().radius(10.0).fill(k.c.layer_03).child(muted(k, n.to_string()).color(if changed { k.c.warning.fg } else { k.c.text_base })));
    head = head.child(match said.trim().is_empty() {
        true => muted(k, "No text for the journal yet").pt(1.0).grow(1.0).min_w(0.0),
        false => text(said).font(k.ty.ui_compact).color(k.c.text_base).wrap_anywhere().pt(1.0).grow(1.0).flex_basis(0.0).min_w(0.0),
    });
    let mut tags = row().gap(4.0);
    if points > 0 {
        tags = tags.child(tag(k, plural(points as usize, "point"), k.c.text_muted).help("Experience"));
    }
    if money > 0 {
        tags = tags.child(tag(k, format!("${money}"), k.c.text_muted));
    }
    if !stage.get("Event").unwrap_or_default().trim().is_empty() {
        tags = tags.child(tag(k, "does", k.c.text_muted));
    }
    if kind != StageKind::GoesOn {
        tags = tags.child(tag(k, kind.label(), kind_color(k, kind)));
    }
    let place = place.to_vec();
    col()
        .key(format!("stage-{n}"))
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(4.0)
        .radius(k.radius.md)
        .fill(if chosen { theme::chosen() } else { k.c.layer_01 })
        .hover(k.c.hover)
        .on_press(with_front(move |d| d.select(place.clone())))
        .child(head.child(tags))
}

// -------------------------------------------------------------------------- the right panel

/// The right panel: the chosen stage, or the quest itself.
pub fn side_view(doc: &DataDoc, pane: &QuestPane, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let Some(quest) = doc.quest() else { return col().child(heading(k, "No quest chosen")) };
    let title = quest.get("Title").unwrap_or_default();
    let uses: Vec<&QuestUse> = s.uses_of(title).collect();
    let trash = |help: &str| icon_button(k, "remove-quest", &theme::TRASH, help, |s, _| remove(s));
    let labeled = |label: &str, help: &str, field: El| col().w_full().gap(4.0).child(muted(k, label).help(help.to_owned())).child(field);
    let head = |title: String, about: String, more: Option<El>| {
        let words = col().grow(1.0).min_w(0.0).child(heading(k, title)).child(muted(k, about).truncate());
        col().w_full().gap(10.0).child(row().w_full().center_y().child(words).children(more)).child(line(k))
    };
    let problem = doc.problem.as_ref().map(|p| text(p.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere());
    let Some((_, n, stage)) = doc.stage() else {
        let name = TextInput::new(&pane.name)
            .label("Name")
            .width(None)
            .on_edit_opt(|s: &mut EditorState| self::pane(s).map(|p| &mut p.name))
            .on_change(with_front(DataDoc::quest_named))
            .build(k)
            .key("quest-name");
        let out = col()
            .child(head("Quest".into(), plural(stages_of(quest).count(), "stage"), Some(trash("Remove this quest"))))
            .child(labeled("Name", "The heading in the journal", name))
            .children(problem)
            .child(labeled("Title in scripts", "Saved games know the quest by it, so it stays as it is", text(title.to_owned()).font(k.ty.ui_compact).color(k.c.text_base).selectable(true).wrap_anywhere()))
            .child(hint(k, "Pick a stage to change its text and what it gives."));
        let loose: Vec<_> = uses.into_iter().filter(|u| u.stage.is_none()).collect();
        return if loose.is_empty() { out } else { out.child(line(k)).child(places(s, k, "Scripts that look at its stage", "", &loose)) };
    };
    let last = n == stages_of(quest).count();
    let area = TextArea::new(&pane.fields[TEXT])
        .label("In the journal")
        .placeholder("What the player reads")
        .width(None)
        .auto_grow(3, 12)
        .on_edit_opt(|s: &mut EditorState| self::pane(s).map(|p| &mut p.fields[TEXT]))
        .on_change(with_front(|d| d.stage_typed(TEXT)))
        .build(k)
        .key("stage-text");
    let kind = StageKind::of(stage);
    let kinds = SegmentedControl::new(&StageKind::ALL.map(StageKind::label), StageKind::ALL.iter().position(|o| *o == kind))
        .label("The quest")
        .width(None)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(d) = front(s) {
                d.set_kind(StageKind::ALL[i]);
            }
        })
        .build(theme::switch_kit())
        .key("stage-kind");
    let amount = |field: usize, key: &str, label: &str| {
        TextInput::new(&pane.fields[field])
            .label(label)
            .placeholder("0")
            .width(None)
            .on_edit_opt(move |s: &mut EditorState| self::pane(s).map(|p| &mut p.fields[field]))
            .on_change(with_front(move |d| d.stage_typed(field)))
            .build(k)
            .key(key.to_owned())
    };
    let half = |e: El| e.grow(1.0).flex_basis(0.0).min_w(0.0);
    let gives = row()
        .w_full()
        .gap(8.0)
        .child(half(labeled("Experience points", "The player gets them once", amount(POINTS, "stage-points", "Experience points"))))
        .child(half(labeled("Money", "In dollars", amount(MONEY, "stage-money", "Money"))));
    let number = u32::try_from(n).ok();
    let (set, asked): (Vec<_>, Vec<_>) = uses.into_iter().filter(|u| u.stage == number).partition(|u| u.sets);
    let mut out = col()
        .child(head(format!("Stage {n}"), shown(quest.get("DisplayName").unwrap_or(title)), last.then(|| trash("Remove this stage"))))
        .child(labeled("In the journal", "The player reads it once the quest is here", area))
        .children(problem)
        .child(labeled("The quest", "Where it stands in the journal from now on", kinds))
        .child(gives)
        .child(steps::view(s, k, &pane.does, layer));
    if s.texts.is_some() {
        let nothing = "Nothing yet. Pick \"Move a quest on\" in a reply of a conversation, or in a connection of a map. It shows here once it is saved.";
        out = out.child(line(k)).child(places(s, k, "Moved here by", nothing, &set));
        if !asked.is_empty() {
            out = out.child(places(s, k, "Asked for by", "", &asked));
        }
    }
    out
}

/// A place in the game on two lines; a press leads there.
pub fn place_card(s: &EditorState, k: &Kit, texts: &GameText, found: Found, key: String) -> El {
    let (_, place, what) = place_words(s, texts, found);
    let spot = Spot { path: texts.files[found.file].path.clone(), place: texts.place(found) };
    col()
        .key(key)
        .w_full()
        .px(6.0)
        .py(3.0)
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .help(texts.files[found.file].path.clone())
        .on_press(move |s: &mut EditorState| s.go_to(spot.clone()))
        .child(text(place).font(k.ty.ui_compact).color(k.c.text_base).truncate())
        .child(muted(k, what).truncate())
}

fn places(s: &EditorState, k: &'static Kit, title: &str, nothing: &str, uses: &[&QuestUse]) -> El {
    let mut out = col().w_full().gap(2.0).child(muted(k, title));
    let Some(texts) = &s.texts else { return out };
    for (i, u) in uses.iter().enumerate() {
        out = out.child(place_card(s, k, texts, u.found, format!("{title}-{i}")));
    }
    if uses.is_empty() { out.child(hint(k, nothing.to_owned())) } else { out }
}

/// Takes out the chosen stage or quest, and tells what it leaves behind.
fn remove(s: &mut EditorState) {
    let Some(d) = front(s) else { return };
    let stage = d.stage().and_then(|(_, n, _)| u32::try_from(n).ok());
    let Some(title) = d.quest().and_then(|q| q.get("Title")).map(str::to_owned) else { return };
    d.remove();
    let left = s.uses_of(&title).filter(|u| stage.is_none() || (u.sets && u.stage == stage)).count();
    if left > 0 {
        let what = if stage.is_some() { "stage" } else { "quest" };
        s.tell(Tone::Info, format!("{} still know this {what}", plural(left, "place")), "They will do nothing now. Undo brings it back (Ctrl+Z).");
    }
}

/// The window for a new quest.
pub fn new_quest(k: &'static Kit, name: &TextEdit, area: usize, layer: &mut Vec<El>) {
    let field = TextInput::new(name)
        .label("Name")
        .placeholder("As the journal shows it")
        .width(None)
        .on_edit_opt(|s: &mut EditorState| match &mut s.dialog {
            Some(Dialog::NewQuest { name, .. }) => Some(name),
            _ => None,
        })
        .on_submit(|s: &mut EditorState, _| s.make_quest())
        .autofocus()
        .build(k)
        .key("new-quest-name");
    let areas = SegmentedControl::new(&AREAS.map(|a| a.1), Some(area))
        .label("Part of the journal")
        .width(None)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(Dialog::NewQuest { area, .. }) = &mut s.dialog {
                *area = i;
            }
        })
        .build(theme::switch_kit())
        .key("new-quest-area");
    let labeled = |label: &str, field: El| col().w_full().gap(4.0).child(muted(k, label)).child(field);
    rune_kit::Dialog::new("new-quest", "New quest")
        .open(true)
        .on_close(close)
        .width(480.0)
        .fit()
        .body_padded(true)
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(labeled("Name", field))
                .child(labeled("Part of the journal", areas))
                .child(hint(k, "It starts with one stage. The quest begins when a conversation or a map moves it there.")),
        )
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Make it", ButtonVariant::Contrast, name.text.trim().is_empty(), |s, _| s.make_quest()),
        ]))
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_vfs::VirtualFs;

    fn doc() -> DataDoc {
        let root = std::env::temp_dir().join(format!("bck-ui-quests-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Vampire/vdata/system")).unwrap();
        let file = "QuestTable\n{\n\tQuest\n\t{\n\t\t\"Title\" \"Z\"\n\t\t\"DisplayName\" \"Zoo\"\n\t\tCompletionState\n\t\t{\n\t\t\t\"ID\" \"1\"\n\t\t\t\"AwardXP\" \"Z01\"\n\t\t}\n\t}\n\tQuest\n\t{\n\t\t\"Title\" \"B\"\n\t\t\"DisplayName\" \"Bar\"\n\t}\n}\n";
        let path = quest_file("downtown");
        std::fs::write(root.join("Vampire").join(&path), file).unwrap();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let file = bck_project::load_data(&vfs, &path).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        DataDoc::new(path, file)
    }

    fn typed(d: &mut DataDoc, field: usize, text: &str) {
        d.quests.as_mut().unwrap().fields[field] = TextEdit::new(text);
        d.stage_typed(field);
    }

    #[test]
    fn stages_are_filled_in_and_taken_back() {
        let mut d = doc();
        assert_eq!(d.quest().unwrap().get("Title"), Some("B")); // the first by name
        assert!(d.stage().is_none());
        d.select_quest(Some("z"), Some(1));
        d.quests.as_mut().unwrap().known.insert("z01".into(), 2);
        let before = d.file.text().to_owned();
        typed(&mut d, POINTS, "2"); // it gives as much already
        assert_eq!(d.file.text(), before);

        d.new_stage();
        assert_eq!(d.stage().map(|s| s.1), Some(2));
        for text in ["A", "A \"b\""] {
            typed(&mut d, TEXT, text);
        }
        typed(&mut d, POINTS, "x4");
        typed(&mut d, MONEY, "70");
        d.set_kind(StageKind::Failure);
        d.quests.as_mut().unwrap().does.add("trigger");
        d.quest_steps_changed(None);
        let stage = d.stage().unwrap().2;
        let now = ["Description", "AwardXP", "AwardMoney", "Type"].map(|key| stage.get(key).unwrap());
        assert_eq!(now, ["A \\\"b\\\"", "Z_2_4xp", "70", "failure"]);
        assert!(stage.get("Event").unwrap().contains("Trigger()"));
        assert_eq!(d.changes(), 6); // both letters of the text are one step

        d.remove();
        assert_eq!((stages_of(d.quest().unwrap()).count(), d.stage().is_none()), (1, true));
        d.undo_or_redo(true);
        assert_eq!(d.quests.as_ref().unwrap().fields.each_ref().map(|f| f.text.as_str()), ["A \"b\"", "4", "70"]);
        while d.can_undo() {
            d.undo_or_redo(true);
        }
        assert_eq!((d.file.text(), d.changes()), (before.as_str(), 0));
    }
}
