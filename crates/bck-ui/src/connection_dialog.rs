//! The window to make or change a connection: when this happens, tell that object to do something.

use bck_formats::connection::Connection;
use bck_formats::script::List;
use bck_project::{SPECIAL_TARGETS, SceneEntityId};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Checkbox, Kit, TextInput};

use crate::EditorState;
use crate::dialogs::{Dialog, button, close, footer};
use crate::steps::{self, Steps};
use crate::theme::{self, hint, list_row, muted};

const WHEN: usize = 0;
const TARGET: usize = 1;
const INPUT: usize = 2;
const PARAMETER: usize = 3;
const DELAY: usize = 4;

pub struct ConnectionEdit {
    entity: SceneEntityId,
    /// Its place among the properties; `None` for a new one.
    index: Option<usize>,
    fields: [TextEdit; 5],
    only_if: Steps,
    does: Steps,
    /// The field that shows suggestions.
    active: usize,
    once: bool,
    before: Connection,
}

impl ConnectionEdit {
    pub fn new(entity: SceneEntityId, index: Option<usize>, when: &str, c: Connection) -> Self {
        let mut when = TextEdit::new(when);
        when.focused = index.is_none();
        let fields = [
            when,
            TextEdit::new(&*c.target),
            TextEdit::new(&*c.input),
            TextEdit::new(&*c.parameter),
            TextEdit::new(&*c.delay),
        ];
        let (only_if, does) = (Steps::read(List::EventConditions, &c.condition), Steps::read(List::EventActions, &c.script));
        Self { entity, index, fields, only_if, does, active: if index.is_none() { WHEN } else { usize::MAX }, once: c.once(), before: c }
    }

    pub fn steps_of(&self, list: List) -> &Steps {
        if list == List::EventConditions { &self.only_if } else { &self.does }
    }

    pub fn steps(&mut self, list: List) -> &mut Steps {
        if list == List::EventConditions { &mut self.only_if } else { &mut self.does }
    }

    fn value(&self, field: usize) -> &str {
        self.fields[field].text.trim()
    }

    fn connection(&self) -> Connection {
        let times = match (self.once, self.before.once()) {
            (true, _) => "1".to_owned(),
            (false, true) => "-1".to_owned(),
            _ => self.before.times.clone(), // a number of times nobody touched
        };
        Connection {
            target: self.value(TARGET).to_owned(),
            input: self.value(INPUT).to_owned(),
            parameter: self.value(PARAMETER).to_owned(),
            delay: if self.value(DELAY).is_empty() { "0".into() } else { self.value(DELAY).replace(',', ".") },
            times,
            script: self.does.code(),
            condition: self.only_if.code(),
            ..self.before.clone()
        }
    }

    fn problem(&self) -> Option<&'static str> {
        match self {
            _ if self.value(WHEN).is_empty() => Some("Pick when it happens."),
            _ if self.only_if.is_open() || self.does.is_open() => Some("Something in the lists is not filled in yet."),
            _ => self.connection().problem(),
        }
    }
}

pub fn editing(s: &mut EditorState) -> Option<&mut ConnectionEdit> {
    match &mut s.dialog {
        Some(Dialog::Connection(c)) => Some(c),
        _ => None,
    }
}

impl EditorState {
    fn finish_connection(&mut self) {
        let Some(Dialog::Connection(edit)) = &self.dialog else { return };
        if edit.problem().is_some() {
            return;
        }
        let pair = (edit.value(WHEN).to_owned(), edit.connection().to_value());
        let (id, index) = (edit.entity, edit.index);
        self.scene.edit("Change a connection", &[id], |ent| match index.and_then(|i| ent.properties.get_mut(i)) {
            Some(old) => *old = pair.clone(),
            None => ent.properties.push(pair.clone()),
        });
        self.dialog = None;
    }

    /// What could stand in a field, with a word about each.
    fn suggestions(&self, edit: &ConnectionEdit) -> Vec<(String, String)> {
        let typed = edit.fields.get(edit.active).map(|f| f.text.trim().to_ascii_lowercase()).unwrap_or_default();
        let class_of = |id| self.scene.get(id).and_then(|e| self.defs.get(&e.classname));
        let mut all: Vec<(String, String)> = match edit.active {
            WHEN => class_of(edit.entity)
                .map(|c| c.outputs.iter().map(|o| (o.name.clone(), output_words(&o.name, &o.help))).collect())
                .unwrap_or_default(),
            TARGET => {
                let mut names: Vec<(String, String)> = self
                    .scene
                    .active_entities()
                    .filter(|(_, e)| !e.name.is_empty())
                    .map(|(_, e)| (e.name.clone(), e.classname.clone()))
                    .collect();
                names.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
                names.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
                names.extend(SPECIAL_TARGETS.map(|t| (t.to_owned(), "known when it happens".to_owned())));
                names
            }
            INPUT => {
                let mut out: Vec<(String, String)> = Vec::new();
                for id in self.scene.called(edit.value(TARGET), edit.entity) {
                    for input in class_of(id).map(|c| c.inputs.as_slice()).unwrap_or_default() {
                        if !out.iter().any(|o| o.0.eq_ignore_ascii_case(&input.name)) {
                            out.push((input.name.clone(), input.help.clone()));
                        }
                    }
                }
                out
            }
            _ => Vec::new(),
        };
        if all.iter().any(|a| a.0.eq_ignore_ascii_case(&typed)) {
            return Vec::new(); // picked already
        }
        all.retain(|a| a.0.to_ascii_lowercase().contains(&typed) || (typed.len() > 2 && a.1.to_ascii_lowercase().contains(&typed)));
        all
    }
}

/// When an output happens in plain words, else what the definitions say.
fn output_words(name: &str, help: &str) -> String {
    let plain = crate::words::event(name);
    if plain.starts_with("On") && !help.is_empty() { help.to_owned() } else { plain }
}

pub fn view(s: &EditorState, k: &'static Kit, edit: &ConnectionEdit, layer: &mut Vec<El>) {
    let suggestions = s.suggestions(edit);
    let field = |i: usize, label: &str, placeholder: &str| {
        let input = TextInput::new(&edit.fields[i])
            .label(label)
            .placeholder(placeholder)
            .width(None)
            .on_edit_opt(move |s: &mut EditorState| editing(s).map(|e| &mut e.fields[i]))
            .on_focus_change(move |s: &mut EditorState, on, _: &mut Tx| {
                if let Some(e) = editing(s).filter(|_| on) {
                    e.active = i;
                }
            })
            .on_submit(|s: &mut EditorState, _| s.finish_connection())
            .build(k)
            .key(format!("connection-{i}"));
        let mut out = col().w_full().gap(4.0).child(muted(k, label)).child(input);
        if edit.active == i && !suggestions.is_empty() && s.open_choice.is_none() {
            let mut list = col().w_full().padding(4.0);
            for (n, (value, about)) in suggestions.iter().take(60).enumerate() {
                let picked = value.clone();
                list = list.child(
                    list_row(k, false)
                        .key(format!("suggestion-{n}"))
                        .on_press(move |s: &mut EditorState| {
                            if let Some(e) = editing(s) {
                                e.fields[i] = TextEdit::new(&*picked);
                                // on to the next thing to fill in
                                e.active = if i < INPUT { i + 1 } else { usize::MAX };
                                if let Some(next) = e.fields.get_mut(e.active) {
                                    next.focused = true;
                                }
                            }
                        })
                        .children(match i == WHEN && about.starts_with(['W', 'I', 'E', 'A']) && about.len() < 48 {
                            // plain words lead, the name the game has for it follows
                            true => [
                                text(about.clone()).font(k.ty.ui_compact).color(k.c.text_base),
                                muted(k, value.clone()).color(k.c.text_faint).truncate().grow(1.0).min_w(0.0),
                            ],
                            false => [
                                text(value.clone()).font(k.ty.ui_compact).color(k.c.text_base),
                                muted(k, about.replace('\n', " ")).color(k.c.text_faint).truncate().grow(1.0).min_w(0.0),
                            ],
                        }),
                );
            }
            let list = theme::scrolling(k, "suggestions", list);
            let height = (suggestions.len().min(5) as f32) * theme::ROW + 8.0;
            out = out.child(
                el().w_full().h(height).radius(k.radius.sm).border(1.0, k.c.border_weak).fill(k.c.layer_02).child(col().w_full().h_full().child(list)),
            );
        }
        out
    };
    let help = {
        let class = s.scene.get(edit.entity).and_then(|e| s.defs.get(&e.classname));
        class.and_then(|c| c.output(edit.value(WHEN))).map(|o| output_words(&o.name, &o.help)).filter(|h| !h.is_empty())
    };
    let once = Checkbox::new(edit.once)
        .label("Only the first time")
        .on_toggle(|s: &mut EditorState| {
            if let Some(e) = editing(s) {
                e.once = !e.once;
            }
        })
        .build(k)
        .key("connection-once");
    let problem = edit.problem();
    let half = |e: El| e.flex_basis(0.0).grow(1.0).min_w(0.0);
    // open lists of choices belong over the window
    let mut above = Vec::new();
    let mut body = col().w_full().gap(12.0).child(field(WHEN, "When", "Pick below, or type"));
    if let Some(help) = help.filter(|_| edit.active != WHEN) {
        body = body.child(hint(k, help));
    }
    body = body
        .child(steps::view(s, k, &edit.only_if, &mut above))
        .child(field(TARGET, "Tell this object", "Its name"))
        .child(field(INPUT, "To do this", "Open, Kill, Enable…"))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(half(field(PARAMETER, "With this value", "Usually empty")))
                .child(half(field(DELAY, "After seconds", "0"))),
        )
        .child(steps::view(s, k, &edit.does, &mut above))
        .child(once);
    if edit.once && !edit.only_if.is_empty() {
        body = body.child(hint(k, "It counts as the first time even if the condition is not true then."));
    }
    if let Some(problem) = problem {
        body = body.child(hint(k, problem));
    }
    let title = if edit.index.is_some() { "Change connection" } else { "New connection" };
    rune_kit::Dialog::new("connection", title)
        .open(true)
        .on_close(close)
        .width(500.0)
        .fit()
        .body_scrollable(true)
        .body_padded(true)
        .child(body)
        .footer(footer([
            button(k, "Cancel", ButtonVariant::Ghost, false, |s, _| close(s)),
            button(k, "Done", ButtonVariant::Contrast, problem.is_some(), |s, _| s.finish_connection()),
        ]))
        .build(k, layer);
    layer.append(&mut above);
}
