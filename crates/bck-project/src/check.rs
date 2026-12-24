//! Looks for things in a map that cannot work: names nobody has, files that are not there.

use std::collections::{HashMap, HashSet};

use bck_formats::connection::Connection;
use bck_formats::fgd::{Definitions, ValueKind};
use bck_vfs::VirtualFs;

use crate::export::EntitySource;
use crate::links::SPECIAL_TARGETS;
use crate::scene::{ProjectScene, SceneEntity, SceneEntityId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProblemKind {
    /// An output the game cannot read.
    BrokenOutput,
    /// A name no object in the map has.
    NobodyCalled,
    /// The object told to do something does not know how.
    UnknownInput,
    MissingFile,
    UnknownClass,
}

impl ProblemKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::BrokenOutput => "Connections the game cannot read",
            Self::NobodyCalled => "Names nobody has",
            Self::UnknownInput => "Commands the target may not know",
            Self::MissingFile => "Missing files",
            Self::UnknownClass => "Unknown classes",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub entity: SceneEntityId,
    pub kind: ProblemKind,
    /// The property it is about.
    pub key: String,
    pub what: String,
    /// The game's own map does not have it.
    pub new: bool,
}

/// The problems the game's own map has, to tell them from new ones.
#[derive(Debug, Clone, Default)]
pub struct KnownProblems(HashSet<(Option<EntitySource>, String, String)>);

/// Looks at the open map as the game brings it.
pub fn known_problems(scene: &ProjectScene, defs: &Definitions, vfs: &VirtualFs) -> KnownProblems {
    let mut game = ProjectScene::default();
    for (i, e) in scene.base_entities.iter().enumerate() {
        let mut ent = SceneEntity::new(e.properties.clone());
        ent.source = Some(EntitySource::Map(i));
        game.entities.insert(ent);
    }
    let problems = check_map(&game, defs, vfs, &KnownProblems::default());
    KnownProblems(problems.into_iter().map(|p| (game.entities[p.entity].source.clone(), p.key, p.what)).collect())
}

/// Every problem in the map, worst kind first.
pub fn check_map(scene: &ProjectScene, defs: &Definitions, vfs: &VirtualFs, before: &KnownProblems) -> Vec<Problem> {
    let mut names: HashSet<String> = HashSet::new();
    let mut classes_of: HashMap<String, HashSet<String>> = HashMap::new();
    for (_, e) in scene.active_entities() {
        let class = e.classname.to_ascii_lowercase();
        names.insert(class.clone());
        // Makers give their name to what they make: `NPCTargetname`.
        for (_, name) in e.properties.iter().filter(|(k, v)| !v.is_empty() && k.to_ascii_lowercase().contains("targetname")) {
            names.insert(name.to_ascii_lowercase());
        }
        if !e.name.is_empty() {
            classes_of.entry(e.name.to_ascii_lowercase()).or_default().insert(class);
        }
    }
    let one_known = |name: &str| {
        let name = name.trim().to_ascii_lowercase();
        name.is_empty()
            || SPECIAL_TARGETS.contains(&name.as_str())
            || name.starts_with('!')
            || match name.strip_suffix('*') {
                Some(start) => names.iter().any(|n| n.starts_with(start)),
                None => names.contains(&name),
            }
    };
    // Some properties take several names.
    let known = |name: &str| one_known(name) || (name.trim().contains(' ') && name.split_whitespace().all(one_known));
    let mut out = Vec::new();
    for (id, e) in scene.active_entities().filter(|(_, e)| !e.classname.eq_ignore_ascii_case("worldspawn")) {
        let mut add = |kind, key: &str, what: String| {
            let mark = (e.source.clone(), key.to_owned(), what);
            let new = !before.0.contains(&mark);
            out.push(Problem { entity: id, kind, key: mark.1, what: mark.2, new });
        };
        let class = defs.get(&e.classname);
        if class.is_none() && !defs.classes.is_empty() {
            add(ProblemKind::UnknownClass, "classname", format!("The game's definitions have no `{}`.", e.classname));
        }
        for (key, value) in &e.properties {
            let is_output = class.is_some_and(|c| c.output(key).is_some());
            if is_output && !value.trim().is_empty() && Connection::parse(value).is_none() {
                add(ProblemKind::BrokenOutput, key, format!("{key}: {value}"));
            }
        }
        for (_, key, c) in e.connections() {
            if c.too_long() {
                add(ProblemKind::BrokenOutput, key, format!("{key}: a part is longer than the 255 characters the game has room for"));
            }
            if !known(&c.target) {
                add(ProblemKind::NobodyCalled, key, format!("{key}: nothing is called `{}`", c.target));
            } else if !c.target.is_empty() && c.input.is_empty() {
                if c.script.is_empty() {
                    add(ProblemKind::BrokenOutput, key, format!("{key}: `{}` is not told what to do", c.target));
                }
            } else if !c.target.is_empty() && !knows_input(defs, &classes_of, e, &c) {
                add(ProblemKind::UnknownInput, key, format!("{key}: `{}` does not know `{}`", c.target, c.input));
            }
        }
        for property in class.iter().flat_map(|c| &c.properties) {
            let Some(value) = e.get(&property.key).map(str::trim).filter(|v| !v.is_empty()) else { continue };
            match property.kind {
                ValueKind::Target if !property.key.eq_ignore_ascii_case("targetname") && !known(value) => {
                    add(ProblemKind::NobodyCalled, &property.key, format!("{}: nothing is called `{value}`", property.label));
                }
                ValueKind::Model if value.to_ascii_lowercase().ends_with(".mdl") && vfs.get(value).is_none() => {
                    add(ProblemKind::MissingFile, &property.key, format!("{}: {value}", property.label));
                }
                ValueKind::Sound if value.to_ascii_lowercase().ends_with(".wav") || value.to_ascii_lowercase().ends_with(".mp3") => {
                    let file = format!("sound/{}", value.trim_start_matches(['*', '#', '@', '>', '<', '^', ')', '(']));
                    if vfs.get(&file).is_none() {
                        add(ProblemKind::MissingFile, &property.key, format!("{}: {file}", property.label));
                    }
                }
                _ => {}
            }
        }
    }
    out.sort_by_key(|p| p.kind); // stable: entities stay in the map's order
    out
}

/// Whether anything with that name takes the input; also true if nobody can say.
fn knows_input(defs: &Definitions, classes_of: &HashMap<String, HashSet<String>>, from: &SceneEntity, c: &Connection) -> bool {
    let target = c.target.to_ascii_lowercase();
    let mut classes: Vec<String> = match target.strip_suffix('*') {
        _ if target == "!self" => vec![from.classname.to_ascii_lowercase()],
        Some(start) => classes_of.iter().filter(|(n, _)| n.starts_with(start)).flat_map(|(_, c)| c.clone()).collect(),
        None => classes_of.get(&target).into_iter().flatten().cloned().collect(),
    };
    classes.dedup();
    classes.is_empty()
        || classes.iter().any(|class| match defs.get(class) {
            Some(class) => class.inputs.iter().any(|i| i.name.eq_ignore_ascii_case(&c.input)),
            None => true,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_cannot_work_and_what_is_new() {
        let ent = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let mut defs = Definitions::default();
        let fgd = "@PointClass = btn : \"\" [ output OnPressed(void) : \"\" friend(target_destination) : \"Friend\" : : \"\" ]
            @PointClass = door : \"\" [ input Open(void) : \"\" ]";
        defs.read(fgd, &|_| None);
        let mut scene = ProjectScene::default();
        let ids = scene.insert(
            "x",
            vec![
                ent(&[("classname", "btn"), ("OnPressed", "d1,Open,,0,-1,,"), ("OnPressed", "d*,Shut,,0,-1,,"), ("OnPressed", "d1,Open,0,-1,,"), ("friend", "d1 gone")]),
                ent(&[("classname", "door"), ("targetname", "D1")]),
            ],
        );
        let kinds = |scene: &ProjectScene| -> Vec<ProblemKind> {
            check_map(scene, &defs, &VirtualFs::new(), &KnownProblems::default()).into_iter().map(|p| p.kind).collect()
        };
        assert_eq!(kinds(&scene), [ProblemKind::BrokenOutput, ProblemKind::NobodyCalled, ProblemKind::UnknownInput]);
        scene.select([ids[1]]);
        scene.delete_selected();
        assert_eq!(kinds(&scene)[1..], [ProblemKind::NobodyCalled; 3]);
    }

    /// What the check says about the game's own maps (`BCK_GAME`).
    #[test]
    #[ignore = "needs the game"]
    fn real_check() {
        use bck_formats::script::{List, read_list, write_list};
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let read = |name: &str| std::fs::read(root.join("SDKBinaries").join(name)).ok().map(|b| bck_formats::text::decode(&b));
        let mut defs = Definitions::default();
        defs.read(&read("vampire.fgd").unwrap(), &read);
        let maps: Vec<String> = vfs.entries().map(|e| e.path.clone()).filter(|p| p.ends_with(".bsp")).collect();
        let mut connections = 0;
        let mut counts: std::collections::BTreeMap<(ProblemKind, String), usize> = Default::default();
        for path in &maps {
            let Ok(bsp) = bck_formats::bsp::BspMap::parse(&vfs.read(path).unwrap()) else { continue };
            let mut scene = ProjectScene::default();
            scene.insert("map", bsp.entities.into_iter().map(|e| e.properties).collect());
            // the window for connections writes back what it read
            for (e, (i, _, c)) in scene.active_entities().flat_map(|(_, e)| e.connections().map(move |c| (e, c))) {
                let trimmed = |v: &str| v.split(',').map(str::trim).collect::<Vec<_>>().join(",").trim_end_matches(',').to_owned();
                assert_eq!(trimmed(&c.to_value()), trimmed(&e.properties[i].1), "{path}");
                let pieces = read_list(List::EventActions, &c.script);
                let same = |code: &str| code.replace([' ', ';'], "");
                assert_eq!(same(&write_list(List::EventActions, &pieces)), same(&c.script), "{path}");
                connections += 1;
            }
            for p in check_map(&scene, &defs, &vfs, &KnownProblems::default()) {
                let class = &scene.get(p.entity).unwrap().classname;
                let what = if std::env::var("BCK_FULL").is_ok() { format!("{path} {class} {}", p.what) } else { format!("{class}.{}", p.key) };
                *counts.entry((p.kind, what)).or_default() += 1;
            }
        }
        let mut kinds: std::collections::BTreeMap<ProblemKind, usize> = Default::default();
        counts.iter().for_each(|((k, _), n)| *kinds.entry(*k).or_default() += n);
        println!("{} maps, {connections} connections, {kinds:?}", maps.len());
        let mut top: Vec<_> = counts.into_iter().collect();
        top.sort_by_key(|(k, n)| (k.0, std::cmp::Reverse(*n)));
        let mut last = None;
        let mut shown = 0;
        for ((kind, what), n) in top {
            if last != Some(kind) { shown = 0; last = Some(kind); }
            shown += 1;
            if shown <= 22 { println!("{kind:?} {n} {what}"); }
        }
    }
}
