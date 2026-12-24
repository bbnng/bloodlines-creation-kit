//! The list of everything in the open map, grouped by what it is.

use std::borrow::Cow;
use std::collections::HashSet;

use bck_project::assets::Generation;
use bck_project::{Kind, ProjectScene, SceneEntityId};
use rune::{El, GrowthSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ControlSize, Kit, glyphs};

use crate::EditorState;
use crate::commands::Command;
use crate::theme::{self, PAD, ROW, count, empty, glyph, icon_button, kind_dot, list_row, muted};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ListRow {
    Group(Kind, usize),
    Entity(SceneEntityId),
}

#[derive(Default)]
pub struct MapList {
    pub search: TextEdit,
    pub rows: Vec<ListRow>,
    /// Groups that are unfolded while nothing is searched.
    open: HashSet<Kind>,
    /// What `rows` was made from.
    made_from: Option<(Generation, u64, String, HashSet<Kind>)>,
    /// The row to scroll to.
    reveal: Option<String>,
}

fn row_key(r: &ListRow) -> String {
    match r {
        ListRow::Group(kind, _) => format!("group-{kind:?}"),
        ListRow::Entity(id) => format!("entity-{id:?}"),
    }
}

impl MapList {
    /// Rebuilds the rows if the entities or the search changed.
    pub fn refresh(&mut self, scene: &ProjectScene) -> bool {
        let key = (
            scene.assets.generation,
            scene.list_generation,
            self.search.text.trim().to_ascii_lowercase(),
            self.open.clone(),
        );
        if self.made_from.as_ref() == Some(&key) {
            return false;
        }
        let words: Vec<&str> = key.2.split_whitespace().collect();
        let mut hits: Vec<(Kind, String, SceneEntityId)> = scene
            .active_entities()
            .filter(|(_, e)| {
                let has = |w: &str| {
                    let mut parts = [&e.name, &e.classname].into_iter().map(|p| p.to_ascii_lowercase());
                    parts.any(|p| p.contains(w)) || e.get("model").is_some_and(|m| m.to_ascii_lowercase().contains(w))
                };
                words.iter().all(|w| has(w))
            })
            .map(|(id, e)| (e.kind(), e.label().to_ascii_lowercase(), id))
            .collect();
        hits.sort_by(|a, b| a.1.cmp(&b.1));
        self.rows.clear();
        for kind in Kind::ALL {
            let group: Vec<SceneEntityId> = hits.iter().filter(|h| h.0 == kind).map(|h| h.2).collect();
            if group.is_empty() {
                continue;
            }
            self.rows.push(ListRow::Group(kind, group.len()));
            if !words.is_empty() || self.open.contains(&kind) {
                self.rows.extend(group.into_iter().map(ListRow::Entity));
            }
        }
        self.made_from = Some(key);
        true
    }

    fn toggle(&mut self, kind: Kind) {
        if !self.open.remove(&kind) {
            self.open.insert(kind);
        }
    }

    /// Unfolds the group of an entity, so that the list can show it.
    pub fn reveal(&mut self, scene: &ProjectScene, id: SceneEntityId) {
        if let Some(ent) = scene.get(id) {
            self.open.insert(ent.kind());
            self.reveal = Some(row_key(&ListRow::Entity(id)));
            self.refresh(scene);
        }
    }
}

pub fn view(s: &EditorState, k: &'static Kit) -> El {
    if s.scene.loaded_map.is_none() {
        let open = Button::new("Open a map…")
            .control_size(ControlSize::Small)
            .disabled(!Command::OpenMap.enabled(s))
            .on_press(|s: &mut EditorState, tx: &mut Tx| Command::OpenMap.run(s, tx))
            .build(k)
            .key("panel-open-map");
        return empty(k, "No map open", "Everything in a map is listed here.").child(row().pt(6.0).child(open));
    }
    let search = theme::search(&s.map_list.search, "Search names, classes, models")
        .on_edit(|s: &mut EditorState| &mut s.map_list.search)
        .build(k)
        .key("map-search");
    let body = if s.map_list.rows.is_empty() {
        empty(k, "Nothing found", "No entity has all these words in its name, class or model.")
    } else {
        let rows = col()
            .key("map-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_selected_row(s.map_list.reveal.as_deref())
            .reveal_selected(true)
            .virtual_rows(
                s.map_list.rows.len(),
                ROW,
                |s: &EditorState, i| Cow::Owned(s.map_list.rows.get(i).map(row_key).unwrap_or_default()),
                move |s: &EditorState, i| match s.map_list.rows.get(i) {
                    Some(ListRow::Group(kind, n)) => group_row(s, k, *kind, *n),
                    Some(ListRow::Entity(id)) => entity_row(s, k, *id),
                    None => el(),
                },
            );
        theme::scrolling(k, "map-scroll", rows.px(6.0).pb(8.0))
    };
    col()
        .key("map-panel")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .child(el().w_full().px(PAD).child(search))
        .child(body)
}

fn group_row(s: &EditorState, k: &Kit, kind: Kind, n: usize) -> El {
    let open = s.map_list.open.contains(&kind) || !s.map_list.search.text.trim().is_empty();
    let hidden = s.viewport.show.hidden_kinds.contains(&kind);
    let arrow = if open { &glyphs::TRIANGLE_DOWN } else { &glyphs::TRIANGLE_RIGHT };
    let (eye, help) = if hidden {
        (&glyphs::EYE_OFF, format!("Show all: {}", kind.label()))
    } else {
        (&glyphs::EYE, format!("Hide all: {}", kind.label()))
    };
    let toggle_shown = move |s: &mut EditorState, _: &mut Tx| {
        let kinds = &mut s.viewport.show.hidden_kinds;
        if !kinds.remove(&kind) {
            kinds.insert(kind);
        }
    };
    list_row(k, false)
        .on_press(move |s: &mut EditorState| s.map_list.toggle(kind))
        .child(glyph(arrow, 12.0, k.c.icon_muted))
        .child(kind_dot(kind))
        .child(text(kind.label()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(muted(k, count(n)))
        .child(el().grow(1.0))
        .child(icon_button(k, &format!("eye-{kind:?}"), eye, &help, toggle_shown))
}

fn entity_row(s: &EditorState, k: &Kit, id: SceneEntityId) -> El {
    let Some(ent) = s.scene.get(id) else { return el().h(ROW) };
    let selected = s.scene.is_selected(id);
    let mut line = list_row(k, selected)
        .pl(26.0)
        .on_press(move |s: &mut EditorState, tx: &mut Tx| {
            if tx.mods().ctrl || tx.mods().shift {
                s.commit_property();
                s.scene.toggle_selected(id);
                s.prop = None;
            } else {
                s.select([id]);
            }
        })
        .on_double_press(|s: &mut EditorState| s.go_to_selection())
        .on_secondary_press(move |s: &mut EditorState, at, _| {
            if !s.scene.is_selected(id) {
                s.select([id]);
            }
            s.context = Some(at);
        });
    let shown = if ent.name.is_empty() { s.plain_name(&ent.classname) } else { ent.label().to_owned() };
    let name = text(shown).font(k.ty.ui_compact).truncate();
    line = line.child(name.color(if ent.hidden { k.c.text_faint } else { k.c.text_base }).min_w(0.0));
    if ent.is_modified() {
        line = line.child(el().size(6.0, 6.0).radius(3.0).fill(k.c.warning.fg).help("Not saved yet"));
    }
    line = line.child(el().grow(1.0));
    let file = |key: &str| ent.get(key).filter(|v| v.contains('/')).and_then(|v| v.rsplit('/').next()).map(|v| v.trim_end_matches(".mdl").trim_end_matches(".vmt").to_owned());
    let about = if let Some(file) = file("texture").or_else(|| file("model")).filter(|_| ent.name.is_empty()) {
        file
    } else if ent.name.is_empty() {
        let p = s.scene.pivot(ent);
        format!("{:.0}, {:.0}, {:.0}", p.x, p.y, p.z) // tells unnamed ones apart
    } else {
        ent.classname.clone()
    };
    line = line.child(muted(k, about).color(k.c.text_faint).truncate().min_w(0.0));
    if ent.hidden {
        let show = move |s: &mut EditorState, _: &mut Tx| s.scene.set_hidden(&[id], false);
        line = line.child(icon_button(k, &format!("show-{id:?}"), &glyphs::EYE_OFF, "Show", show));
    }
    row().w_full().child(line)
}
