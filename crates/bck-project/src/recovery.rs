//! Unsaved changes of a map as text, to bring them back after a crash.

use bck_formats::blse_patch::KeyValues;

use crate::export::EntitySource;
use crate::scene::{ProjectScene, SceneEntityId};

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                other => other.unwrap_or('\\'),
            },
            c => c,
        });
    }
    out
}

/// How an object is found again in the freshly loaded map; `None` for new ones.
fn mark(source: Option<&EntitySource>) -> Option<String> {
    match source? {
        EntitySource::Map(i) => Some(format!("map {i}")),
        EntitySource::Mod { folder, by_editor, index } => Some(format!("mod {by_editor} {index} {folder}")),
        EntitySource::New(_) => None,
    }
}

impl ProjectScene {
    /// Every object that differs from what is saved.
    pub fn unsaved_text(&self) -> String {
        let mut out = String::new();
        for ent in self.entities.values() {
            let gone = ent.deleted && ent.original_properties.is_some();
            if !ent.is_modified() && !gone {
                continue;
            }
            let mark = mark(ent.source.as_ref()).unwrap_or_else(|| "new".into());
            out.push_str(&format!("{}{}\n", if gone { "gone " } else { "object " }, escape(&mark)));
            for (key, value) in ent.properties.iter().filter(|_| !gone) {
                out.push_str(&format!("\t{}\t{}\n", escape(key), escape(value)));
            }
        }
        out
    }

    /// Makes the changes in `text` again. Returns how many objects it reached.
    pub fn restore_unsaved(&mut self, text: &str) -> usize {
        let mut changes: Vec<(bool, String, KeyValues)> = Vec::new();
        for line in text.lines() {
            if let Some((key, value)) = line.strip_prefix('\t').and_then(|l| l.split_once('\t')) {
                if let Some(last) = changes.last_mut() {
                    last.2.push((unescape(key), unescape(value)));
                }
            } else if let Some((what, mark)) = line.split_once(' ') {
                changes.push((what == "gone", unescape(mark), Vec::new()));
            }
        }
        let find = |mark: &str| -> Option<SceneEntityId> {
            self.entities.iter().find(|(_, e)| self::mark(e.source.as_ref()).as_deref() == Some(mark)).map(|(id, _)| id)
        };
        let mut old: Vec<(SceneEntityId, bool, KeyValues)> = Vec::new();
        let mut new: Vec<KeyValues> = Vec::new();
        for (gone, mark, properties) in changes {
            match find(&mark) {
                Some(id) => old.push((id, gone, properties)),
                None if !gone && !properties.is_empty() => new.push(properties), // new, or its base is no longer there
                None => {}
            }
        }
        let reached = old.len() + new.len();
        let ids: Vec<SceneEntityId> = old.iter().map(|o| o.0).collect();
        let mut states = old.into_iter();
        self.edit("Bring back unsaved work", &ids, |ent| {
            if let Some((_, gone, properties)) = states.next() {
                ent.deleted = gone;
                if !gone {
                    ent.properties = properties;
                }
            }
        });
        if !new.is_empty() {
            self.insert("Bring back new objects", new);
        }
        reached
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_changes_come_back_in_a_fresh_map() {
        let fresh = || {
            let mut scene = ProjectScene::default();
            let ent = |name: &str| vec![("classname".to_owned(), "x".to_owned()), ("targetname".to_owned(), name.to_owned())];
            let ids = scene.insert("load", vec![ent("a"), ent("b"), ent("c")]);
            for (i, id) in ids.iter().enumerate() {
                let e = &mut scene.entities[*id];
                e.source = Some(if i == 2 { EntitySource::Mod { folder: "my mod".into(), by_editor: true, index: 0 } } else { EntitySource::Map(i) });
                e.original_properties = Some(e.properties.clone());
            }
            (scene, ids)
        };
        let (mut scene, ids) = fresh();
        assert_eq!(scene.unsaved_text(), "");
        scene.set_property(&[ids[0]], "message", "one\\two\tthree\nfour", None);
        scene.set_property(&[ids[2]], "targetname", "changed", None);
        scene.select([ids[1]]);
        scene.delete_selected();
        scene.spawn("light", glam::Vec3::X, &[]);
        let text = scene.unsaved_text();

        let (mut again, new_ids) = fresh();
        assert_eq!(again.restore_unsaved(&text), 4);
        assert_eq!(again.pending_edit_counts(), scene.pending_edit_counts());
        assert_eq!(again.unsaved_text(), text);
        assert_eq!(again.get(new_ids[0]).unwrap().get("message"), Some("one\\two\tthree\nfour"));
        assert!(again.undo() && again.undo() && !again.has_unsaved_edits());
        assert_eq!(again.restore_unsaved("nonsense\n\tx"), 0);
    }
}
