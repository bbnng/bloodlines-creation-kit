//! What conversations can name: items, quests with their stages, experience, remembered things.

use std::collections::BTreeMap;

use bck_formats::keyvalues::Node;
use bck_formats::text::decode;
use bck_vfs::VirtualFs;

use crate::data_files::load_data;
use crate::effects::{Effects, known_effects};
use crate::item_form::ItemKind;
use crate::items::item_class_of;
use crate::stat_sheets::Sheets;
use crate::quests::{Points, known_points, quests_in, reward_table, rewards_in, shown, stages_of};

/// Something to pick: what is written, what it is called, and more about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub value: String,
    pub name: String,
    pub about: String,
}

#[derive(Debug, Clone)]
pub struct Quest {
    pub title: String,
    pub name: String,
    /// Where it belongs, like `santamonica`.
    pub area: String,
    pub stages: Vec<Entry>,
}

#[derive(Debug, Default, Clone)]
pub struct Catalog {
    pub items: Vec<Entry>,
    /// What sort of thing each item is, by its class.
    pub item_kinds: BTreeMap<String, ItemKind>,
    /// What items can do for whoever has them.
    pub effects: Effects,
    /// The stats characters can have.
    pub sheets: Sheets,
    pub quests: Vec<Quest>,
    pub rewards: Vec<Entry>,
    pub points: Points,
    /// The names behind `G.` in conversations, and in how many places each stands.
    pub names: BTreeMap<String, usize>,
}

fn entry(value: &str, name: &str, about: &str) -> Entry {
    Entry { value: value.to_owned(), name: name.to_owned(), about: about.to_owned() }
}

impl Catalog {
    /// Reads them as the game does, with all mods' changes.
    pub fn read(vfs: &VirtualFs) -> Self {
        let mut out = Self::default();
        for path in vfs.entries().map(|e| e.path.as_str()) {
            if let Some(class) = item_class_of(path) {
                let file = load_data(vfs, path).ok();
                let name = file.as_ref().and_then(|f| f.nodes().iter().find_map(|n| n.get("printname"))).unwrap_or_default();
                out.item_kinds.insert(class.clone(), ItemKind::of(&class, file.as_ref().map(|f| f.nodes()).unwrap_or_default()));
                out.items.push(entry(&class, if name.is_empty() { &class } else { name }, &class));
            }
            let lower = path.to_ascii_lowercase();
            let area = lower.strip_prefix("vdata/system/quests_").and_then(|p| p.strip_suffix(".txt"));
            if let Some(area) = area
                && let Ok(file) = load_data(vfs, path)
            {
                out.set_quests(area, file.nodes());
            }
        }
        out.items.sort_by_key(|i| (i.name.to_lowercase(), i.value.clone()));
        for (id, about, points) in rewards_in(&reward_table(vfs)) {
            out.rewards.push(entry(id, about, &format!("{points} point{}", if points == 1 { "" } else { "s" })));
        }
        out.points = known_points(vfs);
        out.effects = known_effects(vfs);
        out.sheets = Sheets::read(vfs);
        out.names = remembered_names(vfs);
        out
    }

    /// Takes over the quests of an area from its file.
    pub fn set_quests(&mut self, area: &str, nodes: &[Node]) {
        self.quests.retain(|q| q.area != area);
        for (_, q) in quests_in(nodes) {
            let text = |n: &Node, key: &str| shown(n.get(key).unwrap_or_default());
            let stages = stages_of(q).filter_map(|(_, s)| Some(entry(s.get("ID")?, &text(s, "Description"), s.get("Type").unwrap_or_default())));
            let title = q.get("Title").unwrap_or_default().to_owned();
            let name = Some(text(q, "DisplayName")).filter(|n| !n.is_empty()).unwrap_or_else(|| title.clone());
            self.quests.push(Quest { title, name, area: area.to_owned(), stages: stages.collect() });
        }
        self.quests.sort_by_key(|q| q.name.to_lowercase());
    }

    pub fn item(&self, class: &str) -> Option<&Entry> {
        self.items.iter().find(|i| i.value.eq_ignore_ascii_case(class))
    }

    pub fn quest(&self, title: &str) -> Option<&Quest> {
        self.quests.iter().find(|q| q.title.eq_ignore_ascii_case(title))
    }
}

fn remembered_names(vfs: &VirtualFs) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for e in vfs.entries().filter(|e| e.path.to_ascii_lowercase().ends_with(".dlg")) {
        let Ok(bytes) = vfs.read(&e.path) else { continue };
        for name in names_in(&decode(&bytes)) {
            *out.entry(name.to_owned()).or_insert(0) += 1;
        }
    }
    out
}

/// The names behind `G.` in a script.
pub fn names_in(text: &str) -> impl Iterator<Item = &str> {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices("G.").filter(move |(i, _)| !text[..*i].ends_with(is_name)).filter_map(move |(i, _)| {
        let rest = &text[i + 2..];
        let name = &rest[..rest.find(|c| !is_name(c)).unwrap_or(rest.len())];
        name.starts_with(|c: char| c.is_ascii_alphabetic()).then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_rewards() {
        let found: Vec<_> = names_in("G.Met == 1 and G.Met_2 > PG.No; \"Hi, G. Bye G.\" G.3").collect();
        assert_eq!(found, ["Met", "Met_2"]);
        assert_eq!(rewards_in("> no | x | 5\nTutor01  | Escaped | 201\n\nBad | x\n").collect::<Vec<_>>(), [("Tutor01", "Escaped", 2)]);
    }

    #[test]
    #[ignore = "needs the game"]
    fn real_catalog() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let start = std::time::Instant::now();
        let c = Catalog::read(&vfs);
        let first = start.elapsed();
        assert!(first.as_secs() < 5, "{first:?}");
        println!("{first:?}, then {:?}: {} items, {} quests, {} rewards, {} names", start.elapsed(), c.items.len(), c.quests.len(), c.rewards.len(), c.names.len());
        println!("{:?}\n{:?}\n{:?}", c.item("item_w_katana"), c.quests.first(), c.rewards.get(9));
        assert!(c.items.len() > 150 && c.quests.len() > 50 && c.rewards.len() > 50 && c.names.len() > 300);
    }
}
