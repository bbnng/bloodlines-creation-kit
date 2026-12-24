//! Conditions and actions as lists of plain phrases, for people who do not write code.

use bck_formats::connection::Connection;
use bck_formats::script::{CLANS, COMPARE, FEATS, List, Piece, REACH, SKILLS, Slot, can_add, read_list, write_list};
use bck_project::catalog::{Catalog, Entry, names_in};
use bck_project::item_form::ItemKind;
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize, Kit, Select, SelectAppearance, SelectOption, TextArea, TextInput, glyphs};

use crate::EditorState;
use crate::dialogs::{Dialog, button, footer};
use crate::docs::Doc;
use crate::theme::{self, empty, hint, icon_button, line, list_row, muted, plural};

/// The moods the game's conversations use, and how strong each can be.
const MOODS: [(&str, usize); 9] =
    [("Neutral", 1), ("Joy", 3), ("Sad", 3), ("Anger", 3), ("Fear", 2), ("Disgust", 1), ("Confused", 1), ("Flirt", 1), ("Apathy", 1)];
const CODE: &str = "\0code";
/// More rows than this need another word in the search.
const SHOWN: usize = 300;

/// The list of a conversation's selected line.
pub struct Steps {
    list: List,
    pieces: Vec<Piece>,
    /// What is typed, for each gap of each piece, and for code behind them.
    edits: Vec<Vec<TextEdit>>,
}

impl Steps {
    /// The fields in it.
    pub fn texts(&self) -> impl Iterator<Item = &TextEdit> {
        self.edits.iter().flatten()
    }

    pub fn read(list: List, code: &str) -> Self {
        let mut new = Self { list, pieces: read_list(list, code), edits: Vec::new() };
        new.fill();
        new
    }

    fn fill(&mut self) {
        let one = |p: &Piece| match p.phrase() {
            Some(_) => p.values().iter().map(|v| TextEdit::new(v.as_str())).collect(),
            None => vec![TextEdit::new(p.code())],
        };
        self.edits = self.pieces.iter().map(one).collect();
    }

    pub fn code(&self) -> String {
        write_list(self.list, &self.pieces)
    }

    /// Whether something is not filled in yet.
    pub fn is_open(&self) -> bool {
        self.pieces.iter().any(Piece::is_open)
    }

    pub fn has(&self, id: &str) -> bool {
        self.pieces.iter().any(|p| p.is(id))
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn add(&mut self, id: &str) {
        self.pieces.push(Piece::new(self.list, id));
        self.fill();
        // on to typing, if there is something to type
        let gaps = self.pieces.last().and_then(Piece::phrase).map_or(&[][..], |p| p.slots);
        let first = gaps.iter().position(|s| matches!(s.0, Slot::Memory | Slot::Object | Slot::Number));
        let first = first.filter(|_| gaps.iter().all(|s| !matches!(s.0, Slot::Item | Slot::Quest | Slot::Reward))).or(gaps.is_empty().then_some(0));
        if let Some(edit) = first.and_then(|i| self.edits.last_mut()?.get_mut(i)) {
            edit.focused = true;
        }
    }

    fn set(&mut self, piece: usize, slot: usize, value: &str) {
        let Some(p) = self.pieces.get_mut(piece) else { return };
        if p.phrase().is_some() { p.set(slot, value) } else { p.set_code(value) }
    }
}

/// The condition or action of the selected line, of the connection in the open window, or of a quest's stage.
fn steps(s: &mut EditorState, list: List) -> Option<&mut Steps> {
    if matches!(list, List::EventActions | List::EventConditions) {
        return crate::connection_dialog::editing(s).map(|c| c.steps(list));
    }
    match s.front_doc_mut()? {
        Doc::Dialogue(d) => Some(d.steps(list)),
        Doc::Data(d) => d.quest_steps(),
        _ => None,
    }
}

/// Makes a change that is a step of its own.
fn change(s: &mut EditorState, list: List, f: impl FnOnce(&mut Steps)) {
    if let Some(steps) = steps(s, list) {
        f(steps);
        steps.fill_kept();
    }
    changed(s, list, None);
}

fn changed(s: &mut EditorState, list: List, typing: Option<usize>) {
    match s.front_doc_mut() {
        Some(Doc::Dialogue(d)) if !list.is_event() => d.steps_changed(list, typing),
        Some(Doc::Data(d)) if list == List::QuestActions => d.quest_steps_changed(typing),
        _ => {}
    }
}

impl Steps {
    /// Fills in the fields again, but keeps the one that waits for typing.
    fn fill_kept(&mut self) {
        let focus = self.edits.iter().enumerate().find_map(|(i, e)| Some((i, e.iter().position(|e| e.focused)?)));
        self.fill();
        if let Some(edit) = focus.and_then(|(i, n)| self.edits.get_mut(i)?.get_mut(n)) {
            edit.focused = true;
        }
    }
}

fn typed(s: &mut EditorState, list: List, piece: usize, slot: usize) {
    if let Some(steps) = steps(s, list)
        && let Some(value) = steps.edits.get(piece).and_then(|e| e.get(slot)).map(|e| e.text.replace(['\r', '\n'], " "))
    {
        steps.set(piece, slot, &value);
    }
    changed(s, list, Some(piece * 8 + slot));
}

// ------------------------------------------------------------------------------------ in words

fn word<'a>(list: &[(&'a str, &'a str)], value: &'a str) -> &'a str {
    list.iter().find(|w| w.0 == value).map_or(value, |w| w.1)
}

/// A value as a person knows it.
fn shown(catalog: Option<&Catalog>, piece: &Piece, slot: usize) -> String {
    let value = piece.values()[slot].as_str();
    let kind = piece.phrase().map(|p| p.slots[slot].0);
    let name = match kind {
        Some(Slot::Item) => catalog.and_then(|c| c.item(value)).map(|i| i.name.clone()),
        Some(Slot::Quest) => catalog.and_then(|c| c.quest(value)).map(|q| q.name.clone()),
        Some(Slot::Stage) => {
            let quest = catalog.and_then(|c| c.quest(&piece.values()[0]));
            let stage = quest.and_then(|q| q.stages.iter().find(|s| s.value == value));
            stage.map(|s| format!("{value}: {}", s.name)).or_else(|| (value == "0").then(|| "0: not begun".into()))
        }
        Some(Slot::Reward) => catalog.and_then(|c| c.rewards.iter().find(|r| r.value == value)).map(|r| r.name.clone()),
        Some(Slot::Compare) => Some(word(&COMPARE, value).to_owned()),
        Some(Slot::Reach) => Some(word(&REACH, value).to_owned()),
        Some(Slot::Skill) => Some(skill_name(value)),
        Some(Slot::Feat) => Some(feat_name(value)),
        _ => None,
    };
    name.unwrap_or_else(|| value.to_owned())
}

/// `F_Seduction` is only for a female player character.
fn skill_name(value: &str) -> String {
    match value.split_once('_') {
        Some(("F", skill)) => format!("{skill} (woman)"),
        Some(("M", skill)) => format!("{skill} (man)"),
        _ => value.to_owned(),
    }
}

/// The files' name for picking locks is not the one players know.
fn feat_name(value: &str) -> String {
    if value.eq_ignore_ascii_case("Intrusion") { "Lockpicking" } else { value }.to_owned()
}

fn mood_name(name: &str, strength: &str) -> String {
    match strength {
        "1" => name.to_owned(),
        "2" => format!("{name}, stronger"),
        "3" => format!("{name}, strongest"),
        n => format!("{name} {n}"),
    }
}

/// `door_1: Open, only if: Has the item: Knife, after 2 s`
pub fn connection_in_words(catalog: Option<&Catalog>, c: &Connection) -> String {
    let words = |list: List, code: &str| in_words(catalog, list, code).replace('\n', ", ");
    let also = words(List::EventActions, &c.script);
    let told = Connection { script: String::new(), condition: String::new(), ..c.clone() }.sentence();
    let mut out = match (c.target.is_empty() && c.input.is_empty(), also.is_empty()) {
        (true, _) => [also, told].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", "),
        (false, true) => told,
        (false, false) => format!("{told}\n{also}"),
    };
    if !c.condition.is_empty() {
        out.push_str(&format!("\nOnly if: {}", words(List::EventConditions, &c.condition)));
    }
    out
}

/// What a condition or action says, a line for each part.
pub fn in_words(catalog: Option<&Catalog>, list: List, code: &str) -> String {
    // a stage's text is long
    let short = |p: &Piece, i: usize| match p.phrase().map(|f| f.slots[i].0) {
        Some(Slot::Stage) => format!("stage {}", p.values()[i]),
        _ => shown(catalog, p, i),
    };
    let one = |p: &Piece| match p.phrase() {
        None => p.code().to_owned(),
        Some(f) if f.id == "mood" => format!("{}: {}", f.label, mood_name(&p.values()[0], &p.values()[1])),
        Some(f) if f.slots.is_empty() => f.label.to_owned(),
        Some(f) => format!("{}: {}", f.label, (0..f.slots.len()).map(|i| short(p, i)).collect::<Vec<_>>().join(" ")),
    };
    read_list(list, code).iter().map(one).collect::<Vec<_>>().join("\n")
}

// ----------------------------------------------------------------------------------- the lists

/// A closed list that opens on a press; `options` are values and how they are shown, under headings.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dropdown(
    s: &EditorState,
    k: &'static Kit,
    key: String,
    label: &str,
    now: String,
    current: Option<&str>,
    options: impl FnOnce() -> Vec<(String, String, String)>,
    choose: impl Fn(&mut EditorState, &str) + Clone + 'static,
    layer: &mut Vec<El>,
) -> El {
    if s.open_choice.as_deref() != Some(&key) {
        let open = key.clone();
        return field(k, now)
            .key(key)
            .help(label.to_owned())
            .on_press(move |s: &mut EditorState| s.open_choice = Some(open.clone()))
            .child(theme::glyph(&glyphs::CHEVRON_DOWN, 12.0, k.c.icon_faint));
    }
    let options = options().into_iter().map(|(value, name, group)| {
        let option = SelectOption::new(value, name);
        if group.is_empty() { option } else { option.group(group) }
    });
    let select = Select::options(key, options)
        .label(label.to_owned())
        .current(current)
        .current_label(Some(now))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Small)
        .fill()
        .max_height(360.0)
        .open(true)
        .on_toggle(|s: &mut EditorState| s.open_choice = None)
        .on_close(|s: &mut EditorState| s.open_choice = None)
        .on_choose(move |s: &mut EditorState, picked, _| {
            s.open_choice = None;
            choose(s, picked);
        })
        .build(k, layer);
    el().grow(1.0).flex_basis(0.0).min_w(0.0).child(select)
}

/// What a value looks like that is chosen, not typed.
fn field(k: &Kit, shown: String) -> El {
    let color = if shown.is_empty() { k.c.text_faint } else { k.c.text_base };
    let shown = if shown.is_empty() { "Choose…".to_owned() } else { shown };
    theme::well(k, row())
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h(24.0)
        .px(6.0)
        .gap(4.0)
        .center_y()
        .child(text(shown).font(k.ty.small).color(color).truncate().grow(1.0).min_w(0.0))
}

fn group(list: List, id: &str) -> &'static str {
    match (list, id) {
        (_, "shop" | "give" | "take" | "ammo" | "pay" | "charge" | "has" | "lacks" | "money") => "Items and money",
        (_, "quest" | "reward" | "remember" | "count" | "countdown" | "trigger" | "remembered" | "dead" | "alive") => "Story",
        (_, "mood" | "attack" | "flee") => "This character",
        (_, "first" | "again" | "turn") => "This talk",
        _ => "The player",
    }
}

/// The parts of a condition or an action, and a way to add more.
pub fn view(s: &EditorState, k: &'static Kit, steps: &Steps, layer: &mut Vec<El>) -> El {
    let list = steps.list;
    let (title, about) = match list {
        List::Actions => ("What happens", "What the game does when this is said"),
        List::Conditions => ("Only if", "All of these have to be true, or the line is not there"),
        List::EventActions => ("What else happens", "To the player and the story, at the same time"),
        List::EventConditions => ("Only if", "All of these have to be true at that moment, or nothing happens"),
        List::QuestActions => ("What happens", "When the quest gets to this stage"),
    };
    let mut out = col().w_full().gap(4.0).child(muted(k, title).help(about));
    for (i, piece) in steps.pieces.iter().enumerate() {
        out = out.child(piece_view(s, k, steps, i, piece, layer));
    }
    let options = || {
        let known = bck_formats::script::phrases(list).filter(|p| can_add(list, &steps.pieces, p.id));
        let known = known.map(|p| (p.id.to_owned(), p.label.to_owned(), group(list, p.id).to_owned()));
        let mut all: Vec<_> = known.collect();
        // the headings in the order of their first entry
        let order: Vec<String> = all.iter().map(|a| a.2.clone()).collect();
        all.sort_by_key(|a| order.iter().position(|g| *g == a.2));
        all.push((CODE.into(), "Something else, as code".into(), "Other".into()));
        all
    };
    if list == List::Conditions && !can_add(list, &steps.pieces, "has") {
        return out;
    }
    let more = if steps.is_empty() { "Add…" } else { "Add another…" };
    let add = dropdown(s, k, format!("add-{list:?}"), title, more.into(), None, options, move |s, id| {
        let id = id.to_owned();
        change(s, list, |steps| steps.add(&id));
    }, layer);
    out.child(row().w_full().child(add.fill(rune::Color::TRANSPARENT)))
}

fn piece_view(s: &EditorState, k: &'static Kit, steps: &Steps, i: usize, piece: &Piece, layer: &mut Vec<El>) -> El {
    let list = steps.list;
    let key = |what: &str, slot: usize| format!("{what}-{list:?}-{i}-{slot}");
    let phrase = piece.phrase();
    let remove = icon_button(k, &key("remove", 0), &glyphs::MINUS, "Remove", move |s, _| {
        s.open_choice = None;
        change(s, list, |steps| {
            steps.pieces.remove(i);
            steps.edits.clear();
        });
    });
    let mut label = text(phrase.map_or("Code", |p| p.label)).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).min_w(0.0);
    if let Some(help) = phrase.map(|p| p.help).filter(|h| !h.is_empty()) {
        label = label.help(help);
    }
    let mut out = col()
        .key(format!("step-{list:?}-{i}"))
        .w_full()
        .px(8.0)
        .py(4.0)
        .gap(4.0)
        .radius(k.radius.sm)
        .fill(k.c.layer_01)
        .child(row().w_full().h(20.0).center_y().child(label).child(remove));
    let input = |slot: usize| {
        let edit = &steps.edits[i][slot];
        TextInput::new(edit)
            .label(phrase.map_or("Code", |p| p.label))
            .height(24.0)
            .on_edit_opt(move |s: &mut EditorState| crate::steps::steps(s, list)?.edits.get_mut(i)?.get_mut(slot))
            .on_change(move |s: &mut EditorState, _: &mut Tx| typed(s, list, i, slot))
    };
    let Some(phrase) = phrase else {
        let area = TextArea::new(&steps.edits[i][0])
            .label("Code")
            .width(None)
            .auto_grow(1, 10)
            .on_edit_opt(move |s: &mut EditorState| crate::steps::steps(s, list)?.edits.get_mut(i)?.get_mut(0))
            .on_change(move |s: &mut EditorState, _: &mut Tx| typed(s, list, i, 0))
            .build(k)
            .key(key("code", 0));
        return out.child(area);
    };
    if phrase.id == "mood" {
        let (name, strength) = (&piece.values()[0], &piece.values()[1]);
        let picked = move |s: &mut EditorState, mood: &str| {
            let (name, strength) = mood.split_once('|').unwrap_or((mood, "1"));
            change(s, list, |steps| {
                steps.set(i, 0, name);
                steps.set(i, 1, strength);
            });
        };
        let now = format!("{name}|{strength}");
        let drop = dropdown(s, k, key("mood", 0), phrase.label, mood_name(name, strength), Some(&now), || moods(None), picked, layer);
        return out.child(row().w_full().child(drop));
    }
    let catalog = s.catalog.as_deref();
    let mut fields = row().w_full().gap(4.0).center_y();
    let mut waiting = 0;
    for (slot, (kind, _)) in phrase.slots.iter().enumerate() {
        let value = &piece.values()[slot];
        let now = shown(catalog, piece, slot);
        let choice = |options: Vec<(String, String)>, layer: &mut Vec<El>| {
            let options = move || options.into_iter().map(|(v, n)| (v, n, String::new())).collect();
            let set = move |s: &mut EditorState, v: &str| {
                let v = v.to_owned();
                change(s, list, |steps| steps.set(i, slot, &v));
            };
            dropdown(s, k, key("slot", slot), phrase.label, now.clone(), Some(value), options, set, layer)
        };
        let pairs = |list: &[(&str, &str)]| list.iter().map(|(v, n)| ((*v).to_owned(), (*n).to_owned())).collect::<Vec<_>>();
        let with_now = |known: &[&str], name: fn(&str) -> String| {
            let mut all: Vec<(String, String)> = known.iter().map(|v| ((*v).to_owned(), name(v))).collect();
            if !value.is_empty() && !known.contains(&value.as_str()) {
                all.push((value.clone(), name(value)));
            }
            all
        };
        let pick = |glyph: bool| {
            let open = move |s: &mut EditorState, _: &mut Tx| {
                let back = s.dialog.take().map(Box::new);
                s.dialog = Some(Dialog::Step(PickStep { list, piece: i, slot, search: TextEdit::default(), back }));
            };
            match glyph {
                true => icon_button(k, &key("pick", slot), &glyphs::FOLDER, "Choose from a list", open),
                false => field(k, now.clone()).key(key("pick", slot)).on_press(open).child(theme::glyph(&glyphs::CHEVRON_RIGHT, 12.0, k.c.icon_faint)),
            }
        };
        let (new, whole) = match kind {
            Slot::Item | Slot::Quest | Slot::Reward => (pick(false), true),
            Slot::Stage => (pick(false), false),
            Slot::Memory | Slot::Object => {
                let field = input(slot).width(None).placeholder(if *kind == Slot::Memory { "A name of your own" } else { "Its name in the map" });
                let field = el().grow(1.0).flex_basis(0.0).min_w(0.0).child(field.build(k).key(key("slot", slot)));
                // its number fits beside the name
                let alone = phrase.slots.get(1).is_none_or(|s| s.0 != Slot::Number);
                (row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).center_y().child(field).child(pick(true)), alone)
            }
            Slot::Clan => (choice(with_now(&CLANS, str::to_owned), layer), true),
            Slot::Skill => (choice(with_now(&SKILLS, skill_name), layer), false),
            Slot::Feat => (choice(with_now(&FEATS, feat_name), layer), false),
            Slot::Compare => (choice(pairs(&COMPARE), layer), false),
            Slot::Reach => (choice(pairs(&REACH), layer), false),
            Slot::Number | Slot::Mood | Slot::Strength => {
                let several = phrase.slots.len() > 1;
                let field = input(slot).width(Some(if several { 52.0 } else { 84.0 })).build(k).key(key("slot", slot));
                (field, false)
            }
        };
        if whole {
            out = out.child(row().w_full().child(new));
        } else {
            if phrase.id == "turn" && slot == 1 {
                fields = fields.child(muted(k, "of"));
            }
            fields = fields.child(new);
            waiting += 1;
        }
    }
    if waiting > 0 {
        out = out.child(fields);
    }
    if piece.is_open() {
        let what = phrase.slots.iter().zip(piece.values()).find(|(_, v)| v.is_empty()).map(|(s, _)| s.0);
        let note = match what {
            Some(Slot::Item) => "Choose the item.",
            Some(Slot::Quest) => "Choose the quest.",
            Some(Slot::Reward) => "Choose how much.",
            Some(Slot::Memory) => "Give it a name.",
            Some(Slot::Object) => "Which one?",
            _ => "Fill in the number.",
        };
        out = out.child(text(note).font(k.ty.small).color(k.c.warning.fg));
    }
    out
}

fn moods(none: Option<&str>) -> Vec<(String, String, String)> {
    let known = MOODS.iter().flat_map(|(name, strongest)| (1..=*strongest).map(move |n| (*name, n.to_string())));
    let none = none.map(|n| (String::new(), n.to_owned(), String::new()));
    none.into_iter().chain(known.map(|(name, n)| (format!("{name}|{n}"), mood_name(name, &n), String::new()))).collect()
}

/// The mood of a character's line.
pub fn mood_view(s: &EditorState, k: &'static Kit, mood: Option<(String, String)>, layer: &mut Vec<El>) -> El {
    const AS_BEFORE: &str = "As before";
    let now = mood.as_ref().map(|(name, n)| format!("{name}|{n}")).unwrap_or_default();
    let shown = mood.map_or(AS_BEFORE.into(), |(name, n)| mood_name(&name, &n));
    let picked = |s: &mut EditorState, mood: &str| {
        if let Some(Doc::Dialogue(d)) = s.front_doc_mut() {
            d.set_mood(mood.split_once('|'));
        }
    };
    let drop = dropdown(s, k, "line-mood".into(), "Mood", shown, Some(&now), || moods(Some(AS_BEFORE)), picked, layer);
    col().w_full().gap(4.0).child(muted(k, "Mood").help("Face and gestures from this line on, until something changes it")).child(row().w_full().child(drop.fill(k.c.layer_01)))
}

// -------------------------------------------------------------------------------- the pick list

/// Choosing an item, a quest, a stage, a reward or a name.
pub struct PickStep {
    list: List,
    piece: usize,
    slot: usize,
    search: TextEdit,
    /// The window it was opened from.
    back: Option<Box<Dialog>>,
}

/// Goes back to where it was opened from, without a choice.
fn put_away(s: &mut EditorState) {
    s.dialog = match s.dialog.take() {
        Some(Dialog::Step(pick)) => pick.back.map(|d| *d),
        other => other,
    };
}

fn picking(s: &mut EditorState) -> Option<&mut PickStep> {
    match &mut s.dialog {
        Some(Dialog::Step(p)) => Some(p),
        _ => None,
    }
}

impl EditorState {
    fn step_picked(&mut self, value: &str) {
        let Some(Dialog::Step(pick)) = self.dialog.take() else { return };
        self.dialog = pick.back.map(|d| *d);
        let catalog = self.catalog.clone();
        change(self, pick.list, |steps| {
            steps.set(pick.piece, pick.slot, value);
            let kinds = steps.pieces.get(pick.piece).and_then(Piece::phrase).map_or(&[][..], |p| p.slots);
            // another quest has other stages
            if let (Some(Slot::Quest), Some(stage)) = (kinds.get(pick.slot).map(|s| s.0), kinds.iter().position(|s| s.0 == Slot::Stage)) {
                let first = catalog.as_deref().and_then(|c| c.quest(value)).and_then(|q| q.stages.first()).map_or("1", |s| s.value.as_str());
                steps.set(pick.piece, stage, first);
            }
        });
    }
}

fn entries(s: &EditorState, pick: &PickStep) -> (&'static str, Vec<Entry>) {
    let steps = match (pick.back.as_deref(), s.front_doc()) {
        (Some(Dialog::Connection(c)), _) => c.steps_of(pick.list),
        (_, Some(Doc::Dialogue(doc))) => doc.steps_of(pick.list),
        (_, Some(Doc::Data(doc))) if doc.quest_steps_of().is_some() => doc.quest_steps_of().expect("just checked"),
        _ => return ("", Vec::new()),
    };
    let Some(piece) = steps.pieces.get(pick.piece) else { return ("", Vec::new()) };
    let Some(kind) = piece.phrase().and_then(|p| p.slots.get(pick.slot)).map(|s| s.0) else { return ("", Vec::new()) };
    let entry = |value: &str, name: &str, about: &str| Entry { value: value.into(), name: name.into(), about: about.into() };
    let empty = Catalog::default();
    let catalog = s.catalog.as_deref().unwrap_or(&empty);
    match kind {
        Slot::Quest => ("Which quest?", catalog.quests.iter().map(|q| entry(&q.title, &q.name, &q.area)).collect()),
        Slot::Stage => {
            let stages = catalog.quest(&piece.values()[0]).map(|q| q.stages.as_slice()).unwrap_or_default();
            let zero = (!pick.list.is_actions()).then(|| entry("0", "Not begun", ""));
            let named = stages.iter().map(|s| Entry { name: format!("{}  {}", s.value, s.name), ..s.clone() });
            ("Which stage?", zero.into_iter().chain(named).collect())
        }
        Slot::Reward => ("How much experience?", catalog.rewards.clone()),
        Slot::Memory => {
            // this conversation's or map's own first
            let (own, place): (Vec<String>, &str) = match s.front_doc() {
                Some(Doc::Dialogue(doc)) if !pick.list.is_event() => {
                    (doc.file.rows.iter().flat_map(|r| [r.condition(), r.action()]).map(str::to_owned).collect(), "in this conversation")
                }
                _ => {
                    let all = s.map_scene().active_entities().flat_map(|(_, e)| e.connections()).flat_map(|c| [c.2.condition, c.2.script]);
                    (all.filter(|code| code.contains("G.")).collect(), "in this map")
                }
            };
            let mut all: Vec<Entry> = Vec::new();
            for name in own.iter().flat_map(|code| names_in(code)) {
                if !all.iter().any(|e| e.value == name) {
                    all.push(entry(name, name, place));
                }
            }
            let others = catalog.names.iter().filter(|(n, _)| !all.iter().any(|e| e.value == **n));
            let others: Vec<Entry> = others.map(|(n, count)| entry(n, n, &format!("used {}", plural(*count, "time")))).collect();
            all.extend(others);
            ("Which name?", all)
        }
        Slot::Object => {
            let named = s.map_scene().active_entities().filter(|(_, e)| !e.name.is_empty());
            let wanted = |class: &str| if piece.is("trigger") { class == "logic_relay" } else { class.starts_with("npc_") };
            let mut all: Vec<Entry> = named.filter(|(_, e)| wanted(&e.classname)).map(|(_, e)| entry(&e.name, &e.name, &e.classname)).collect();
            all.sort_by(|a, b| a.value.cmp(&b.value));
            all.dedup_by(|a, b| a.value == b.value);
            ("Which object of the open map?", all)
        }
        _ if piece.is("ammo") => {
            let gun = |e: &&Entry| catalog.item_kinds.get(&e.value) == Some(&ItemKind::Gun);
            ("For which weapon?", catalog.items.iter().filter(gun).cloned().collect())
        }
        _ => ("Which item?", catalog.items.clone()),
    }
}

pub fn pick_view(s: &EditorState, k: &'static Kit, pick: &PickStep, layer: &mut Vec<El>) {
    let (title, mut all) = entries(s, pick);
    let nothing_at_all = all.is_empty();
    let search = pick.search.text.to_lowercase();
    all.retain(|e| {
        let text = format!("{} {} {}", e.name, e.about, e.value).to_lowercase();
        search.split_whitespace().all(|w| text.contains(w))
    });
    let first = all.first().map(|e| e.value.clone());
    let field = theme::search(&pick.search, "Search")
        .on_edit_opt(|s: &mut EditorState| picking(s).map(|p| &mut p.search))
        .on_submit(move |s: &mut EditorState, _| {
            if let Some(first) = &first {
                s.step_picked(first);
            }
        })
        .autofocus()
        .build(k)
        .key("step-search");
    let mut list = col().w_full().padding(8.0);
    for (n, e) in all.iter().take(SHOWN).enumerate() {
        let value = e.value.clone();
        list = list.child(
            list_row(k, false)
                .key(format!("entry-{n}"))
                .on_press(move |s: &mut EditorState| s.step_picked(&value))
                .child(text(e.name.clone()).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
                .child(muted(k, e.about.clone()).color(k.c.text_faint)),
        );
    }
    if nothing_at_all && title.contains("open map") {
        list = list.child(empty(k, "Nothing to choose from", "Open the map it is in, or type its name."));
    } else if all.is_empty() {
        list = list.child(empty(k, "Nothing found", "Nothing has all these words."));
    } else if all.len() > SHOWN {
        list = list.child(muted(k, format!("{} more: type another word to narrow it down.", theme::count(all.len() - SHOWN))).px(8.0).py(6.0));
    }
    rune_kit::Dialog::new("pick-step", title)
        .open(true)
        .on_close(put_away)
        .width(620.0)
        .height(560.0)
        .body_padded(false)
        .body_scrollable(false)
        .child(col().w_full().h_full().child(el().w_full().px(16.0).pb(8.0).child(field)).child(line(k)).child(theme::scrolling(k, "step-list", list)))
        .footer(footer([
            hint(k, String::new()).grow(1.0),
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| put_away(s)),
        ]))
        .build(k, layer);
}
