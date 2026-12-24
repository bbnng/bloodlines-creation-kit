//! Mods that change the same thing: whose change is lost, and to whom.
//!
//! The mods are applied one after another as BLSE does it. Something a mod wanted that is no longer
//! there at a later step was lost to the mod of that step.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use bck_formats::blse_patch::{KeyValues, PatchOp, entity_matches, is_worldspawn, missing_from};
use bck_formats::dlg::DlgFile;
use bck_formats::keyvalues::Node;
use bck_vfs::vpk::{VpkArchive, parse_pack_index};
use bck_vfs::{BlseModInfo, VirtualFs};

use crate::data_files::data_steps;
use crate::export::{EntitySource, Tracked, dialogue_steps, map_steps};
use crate::items::registered;
use crate::mod_files::read_text;
use crate::search::map_entities;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clash {
    /// Both bring the whole file.
    WholeFile,
    /// Both give a value; `None` for one that takes it out.
    Value { key: String, lost: String, wins: Option<String> },
    /// One changes what the other takes out.
    Removed,
    /// The change looks for something that the other mod has changed, so it does nothing.
    NotFound,
    /// Both make a new item with this class.
    SameItem,
}

/// `loser` and `winner` are folder names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The game's file it is about.
    pub path: String,
    /// The object, the line, the block; empty for a whole file.
    pub what: String,
    /// Where that is, as the game-wide search counts it, if it is still there.
    pub place: Option<usize>,
    pub loser: String,
    pub winner: String,
    pub clash: Clash,
}

// ------------------------------------------------------------------- what each mod touches

#[derive(Default)]
struct Touched {
    whole: BTreeSet<String>,
    merged: BTreeSet<String>,
    maps: BTreeSet<String>,
}

fn touched(m: &BlseModInfo) -> Touched {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Some(p) = path.strip_prefix(root).ok().and_then(Path::to_str) {
                out.push(p.replace('\\', "/").to_ascii_lowercase());
            }
        }
    }
    let mut files = Vec::new();
    walk(&m.path, &m.path, &mut files);
    let mut out = Touched::default();
    for file in files {
        if let Some(path) = file.strip_prefix("blse/merge/") {
            out.merged.insert(path.trim_end_matches(".append").trim_end_matches(".prepend").to_owned());
        } else if let Some(map) = file.strip_prefix("blse/maps/").and_then(|f| f.strip_suffix(".txt")) {
            out.maps.insert(map.to_owned());
        } else if let Some(index) = parse_pack_index(&file) {
            let pack = VpkArchive::open(m.path.join(&file), index).ok().flatten();
            out.whole.extend(pack.into_iter().flat_map(|p| p.entries).map(|e| e.path.to_ascii_lowercase()));
        } else if file.contains('/') && !["blse/", "save/"].iter().any(|p| file.starts_with(p)) && file != "cfg/config.cfg" {
            out.whole.insert(file);
        }
    }
    out
}

// ------------------------------------------------------------------------------ comparing

struct Thing {
    label: String,
    place: usize,
    pairs: KeyValues,
}

/// Everything in a file by something that stays the same when its values change.
type State = BTreeMap<String, Thing>;

/// `states` has one more entry than `mods`: how it is before the first.
fn compare(path: &str, states: &[State], mods: &[&BlseModInfo], out: &mut Vec<Conflict>) {
    let last = &states[states.len() - 1];
    let nothing = KeyValues::new();
    for (i, m) in mods.iter().enumerate() {
        for (id, after) in &states[i + 1] {
            let before = states[i].get(id).map_or(&nothing, |t| &t.pairs);
            let mut wanted = missing_from(&after.pairs, before);
            if wanted.is_empty() {
                continue;
            }
            let mut add = |winner: &BlseModInfo, clash| {
                out.push(Conflict {
                    path: path.to_owned(),
                    what: after.label.clone(),
                    place: last.get(id).map(|t| t.place),
                    loser: m.folder_name.clone(),
                    winner: winner.folder_name.clone(),
                    clash,
                });
            };
            for (j, winner) in mods.iter().enumerate().skip(i + 1) {
                let Some(now) = states[j + 1].get(id) else {
                    add(winner, Clash::Removed);
                    break;
                };
                let mut new = missing_from(&now.pairs, &states[j].get(id).map_or_else(KeyValues::new, |t| t.pairs.clone()));
                for (key, lost) in missing_from(&wanted, &now.pairs) {
                    let at = new.iter().position(|(k, _)| k.eq_ignore_ascii_case(&key));
                    let wins = at.map(|at| new.remove(at).1);
                    if let Some(at) = wanted.iter().position(|(k, v)| *k == key && *v == lost) {
                        wanted.remove(at);
                    }
                    add(winner, Clash::Value { key, lost, wins });
                }
            }
        }
    }
}

fn map_label(pairs: &KeyValues) -> String {
    let get = |key: &str| pairs.iter().find(|p| p.0.eq_ignore_ascii_case(key)).map(|p| p.1.as_str()).unwrap_or_default();
    match (get("targetname"), get("classname")) {
        ("", class) => class.to_owned(),
        (name, class) => format!("{name} ({class})"),
    }
}

fn map_state(entities: &[Tracked]) -> State {
    let shown = entities.iter().filter(|t| !is_worldspawn(&t.properties)).enumerate();
    let id = |source: &EntitySource| match source {
        EntitySource::Map(i) => format!("map {i:08}"),
        other => format!("{other:?}"),
    };
    shown.map(|(place, t)| (id(&t.source), Thing { label: map_label(&t.properties), place, pairs: t.properties.clone() })).collect()
}

/// Changes that find nothing to change, because an earlier mod has changed or removed it.
fn lost_searches(path: &str, states: &[Vec<Tracked>], ops: &[Vec<PatchOp>], mods: &[&BlseModInfo], out: &mut Vec<Conflict>) {
    for (j, ops) in ops.iter().enumerate() {
        for op in ops {
            let wanted = match op {
                PatchOp::Filter(m) => m,
                PatchOp::Modify(b) => &b.match_kvs,
                PatchOp::Add(_) => continue,
            };
            let hit = |state: &Vec<Tracked>| state.iter().position(|t| entity_matches(&t.properties, wanted));
            let (Some(meant), None) = (hit(&states[0]), hit(&states[j])) else { continue };
            let Some(first) = (0..j).find(|i| hit(&states[i + 1]).is_none()) else { continue };
            // Both removing the same object is no loss.
            let meant = &states[0][meant];
            let there = |state: &[Tracked]| state.iter().filter(|t| !is_worldspawn(&t.properties)).position(|t| t.source == meant.source);
            if matches!(op, PatchOp::Filter(_)) && there(&states[j]).is_none() {
                continue;
            }
            out.push(Conflict {
                path: path.to_owned(),
                what: map_label(&meant.properties),
                place: there(&states[states.len() - 1]),
                loser: mods[j].folder_name.clone(),
                winner: mods[first].folder_name.clone(),
                clash: Clash::NotFound,
            });
        }
    }
}

fn dialogue_state(file: &DlgFile) -> State {
    const COLUMNS: [(usize, &str); 6] = [(1, "Text"), (2, "Text for a female player"), (3, "Next line"), (4, "Condition"), (5, "Action"), (12, "Text for a Malkavian")];
    let thing = |r: &bck_formats::dlg::DlgRow| Thing {
        label: format!("Line {}", r.id()),
        place: r.id().max(0) as usize,
        // the text for a female player only where it is one of its own
        pairs: COLUMNS.iter().filter(|(c, _)| *c != 2 || r.female_text() != r.male_text()).map(|(c, name)| (name.to_string(), r.cols.get(*c).cloned().unwrap_or_default())).collect(),
    };
    file.rows.iter().map(|r| (format!("{:08}", r.id()), thing(r))).collect()
}

fn data_state(nodes: &[Node]) -> State {
    fn walk(nodes: &[Node], id: &str, label: &str, place: usize, out: &mut State) {
        let mut seen: HashMap<String, usize> = HashMap::new();
        for n in nodes.iter().filter(|n| n.is_block()) {
            let title = ["InternalName", "Tag", "ID", "Title", "Name"].iter().find_map(|k| n.get(k)).unwrap_or_default();
            let own = if title.is_empty() { n.key.clone() } else { format!("{} \"{title}\"", n.key) };
            let count = seen.entry(own.to_ascii_lowercase()).or_default();
            *count += 1;
            let shown = if *count > 1 { format!("{own} #{count}") } else { own };
            let label = if label.is_empty() { shown } else { format!("{label} / {shown}") };
            walk(n.children(), &label.to_ascii_lowercase(), &label, n.outer.start, out);
        }
        let pairs: KeyValues = nodes.iter().filter_map(|n| Some((n.key.clone(), n.as_text()?.to_owned()))).collect();
        out.insert(id.to_owned(), Thing { label: label.to_owned(), place, pairs });
    }
    let mut out = State::new();
    walk(nodes, "", "", 0, &mut out);
    out
}

/// Everything these mods take from each other, loaded in this order. Mods that are off do not count.
pub fn find_conflicts(vfs: &VirtualFs, mods: &[BlseModInfo]) -> Vec<Conflict> {
    let mods: Vec<&BlseModInfo> = mods.iter().filter(|m| m.enabled).collect();
    let all: Vec<Touched> = mods.iter().map(|m| touched(m)).collect();
    /// Files that two or more mods touch, with those mods.
    fn shared<'a>(all: &'a [Touched], of: impl Fn(&'a Touched) -> &'a BTreeSet<String>) -> Vec<(&'a str, Vec<usize>)> {
        let mut by: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, t) in all.iter().enumerate() {
            of(t).iter().for_each(|f| by.entry(f).or_default().push(i));
        }
        by.into_iter().filter(|(_, m)| m.len() > 1).collect()
    }
    let pick = |who: &[usize]| -> (Vec<&BlseModInfo>, Vec<BlseModInfo>) {
        (who.iter().map(|i| mods[*i]).collect(), who.iter().map(|i| mods[*i].clone()).collect())
    };
    let mut out = Vec::new();

    for (path, who) in shared(&all, |t| &t.whole) {
        let bytes = |i: usize| std::fs::read(mods[i].path.join(path)).ok();
        let winner = who[who.len() - 1];
        let wins = bytes(winner);
        for loser in &who[..who.len() - 1] {
            if wins.is_some() && bytes(*loser) == wins {
                continue; // the same file twice
            }
            out.push(Conflict {
                path: path.to_owned(),
                what: String::new(),
                place: None,
                loser: mods[*loser].folder_name.clone(),
                winner: mods[winner].folder_name.clone(),
                clash: Clash::WholeFile,
            });
        }
    }
    for (stem, who) in shared(&all, |t| &t.maps) {
        let path = format!("maps/{stem}.bsp");
        let Some(base) = map_entities(vfs, &path) else { continue };
        let (names, infos) = pick(&who);
        let (states, ops) = map_steps(&base, &infos, stem);
        compare(&path, &states.iter().map(|s| map_state(s)).collect::<Vec<_>>(), &names, &mut out);
        lost_searches(&path, &states, &ops, &names, &mut out);
    }
    for (path, who) in shared(&all, |t| &t.merged) {
        let (names, infos) = pick(&who);
        let states: Option<Vec<State>> = if path.ends_with(".dlg") {
            dialogue_steps(vfs, &infos, path).ok().map(|s| s.iter().map(dialogue_state).collect())
        } else {
            data_steps(vfs, &infos, path).ok().map(|s| s.iter().map(|n| data_state(n)).collect())
        };
        if let Some(states) = states {
            compare(path, &states, &names, &mut out);
        }
    }
    let mut made: HashMap<String, usize> = HashMap::new();
    for (i, m) in mods.iter().enumerate() {
        let list = read_text(&m.path.join("blse/items.txt")).ok().flatten().unwrap_or_default();
        for (class, _) in registered(&list) {
            // BLSE keeps the first one.
            let first = *made.entry(class.to_ascii_lowercase()).or_insert(i);
            if first != i {
                out.push(Conflict {
                    path: format!("vdata/items/{}.txt", class.to_ascii_lowercase()),
                    what: class.to_owned(),
                    place: None,
                    loser: m.folder_name.clone(),
                    winner: mods[first].folder_name.clone(),
                    clash: Clash::SameItem,
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path)); // stable: a file's own order stays
    out
}

impl Conflict {
    /// In one sentence, without the names of file and object.
    pub fn sentence(&self) -> String {
        let (loser, winner) = (&self.loser, &self.winner);
        match &self.clash {
            Clash::WholeFile => format!("{winner} brings its own copy, so the one of {loser} is not used"),
            Clash::Value { key, lost, wins: Some(wins) } => format!("{key}: {winner} sets \"{wins}\", {loser} wanted \"{lost}\""),
            Clash::Value { key, lost, wins: None } => format!("{key}: {winner} takes out \"{lost}\" of {loser}"),
            Clash::Removed => format!("{winner} removes it, {loser} changes it"),
            Clash::NotFound => format!("{loser} does not find it any more, because {winner} changed it first"),
            Clash::SameItem => format!("{winner} and {loser} both make this item; the one of {winner} counts"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn what_a_later_mod_takes_from_an_earlier_one() {
        let root = std::env::temp_dir().join(format!("bck-conflicts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let in_mod = |path: &str, text: &str| write(&format!("Bin/loader/blse/mods/{path}"), text);
        write("Vampire/dlg/a.dlg", "{ 1 }{ Hi }{ Hi }{ # }{ }{ }\n{ 2 }{ Bye }{ Bye }{ 0 }{ }{ }\n");
        write("Vampire/vdata/q.txt", "Table { Quest { \"Title\" \"A\" \"XP\" \"1\" \"Note\" \"n\" } Quest { \"Title\" \"B\" \"XP\" \"1\" } }");
        let entity = |pairs: &str| format!("{{\n{pairs}}}\n");
        let lump = [
            entity("\"classname\" \"worldspawn\"\n"),
            entity("\"classname\" \"npc\"\n\"targetname\" \"trip\"\n\"origin\" \"1 2 3\"\n"),
            entity("\"classname\" \"door\"\n\"targetname\" \"d1\"\n"),
            entity("\"classname\" \"door\"\n\"targetname\" \"d2\"\n"),
        ];
        // only the head of a map and its first lump, the entities
        let mut map = [&b"VBSP"[..], &17i32.to_le_bytes(), &16i32.to_le_bytes(), &(lump.concat().len() as i32).to_le_bytes()].concat();
        map.extend(lump.concat().bytes());
        fs::create_dir_all(root.join("Vampire/maps")).unwrap();
        fs::write(root.join("Vampire/maps/m.bsp"), map).unwrap();

        let modify = |name: &str, what: &str| format!("modify:\n{{\n match:\n {{ \"targetname\" \"{name}\" }}\n {what}\n}}\n");
        in_mod("a/python/x.py", "a = 1");
        in_mod("b/python/x.py", "a = 2");
        in_mod("a/python/same.py", "s");
        in_mod("b/python/same.py", "s");
        in_mod("a/blse/items.txt", "item_w_new item_w_katana\n");
        in_mod("b/blse/items.txt", "item_w_new item_w_knife\nitem_w_other item_w_knife\n");
        in_mod("a/blse/merge/dlg/a.dlg", "{ 1 }{ Hello }{ Hello }{ # }{ }{ }\n");
        in_mod("b/blse/merge/dlg/a.dlg", "{ 1 }{ Howdy }{ Howdy }{ # }{ }{ }\n{ 2 }{ Bye }{ Bye }{ 1 }{ }{ }\n");
        in_mod("a/blse/merge/vdata/q.txt", "Table { Quest { \"@match\" \"Title=A\" \"XP\" \"5\" } Quest { \"@match\" \"Title=B\" \"XP\" \"7\" } }");
        in_mod("b/blse/merge/vdata/q.txt", "Table { Quest { \"@match\" \"Title=A\" \"XP\" \"9\" \"Note\" \"m\" } }");
        let a = [
            modify("trip", "replace:\n { \"origin\" \"5 5 5\" }\n insert:\n { \"OnDeath\" \"x,Open,,0,-1\" }"),
            modify("d1", "insert:\n { \"locked\" \"1\" }"),
            modify("d2", "replace:\n { \"targetname\" \"renamed\" }"),
        ];
        let b = [
            modify("trip", "replace:\n { \"origin\" \"9 9 9\" }\n insert:\n { \"OnDeath\" \"y,Open,,0,-1\" }"),
            "filter:\n{ \"targetname\" \"d1\" }\n".to_owned(),
            modify("d2", "insert:\n { \"locked\" \"1\" }"),
        ];
        in_mod("a/blse/maps/m.txt", &a.concat());
        in_mod("b/blse/maps/m.txt", &b.concat());

        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let mut mods = vfs.current_blse_mods();
        let found = find_conflicts(&vfs, &mods);
        let short: Vec<String> = found.iter().map(|c| format!("{} | {} | {}", c.path, c.what, c.sentence())).collect();
        assert_eq!(
            short,
            [
                "dlg/a.dlg | Line 1 | Text: b sets \"Howdy\", a wanted \"Hello\"",
                "maps/m.bsp | trip (npc) | origin: b sets \"9 9 9\", a wanted \"5 5 5\"",
                "maps/m.bsp | d1 (door) | b removes it, a changes it",
                "maps/m.bsp | d2 (door) | b does not find it any more, because a changed it first",
                "python/x.py |  | b brings its own copy, so the one of a is not used",
                "vdata/items/item_w_new.txt | item_w_new | a and b both make this item; the one of a counts",
                "vdata/q.txt | Table / Quest \"A\" | XP: b sets \"9\", a wanted \"5\"",
            ]
        );
        assert_eq!(found[1].place, Some(0));
        assert_eq!(found[2].place, None);
        // the other way round, and with one of them off
        mods.reverse();
        assert!(find_conflicts(&vfs, &mods).iter().any(|c| c.sentence() == "origin: a sets \"5 5 5\", b wanted \"9 9 9\""));
        mods[0].enabled = false;
        assert!(find_conflicts(&vfs, &mods).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    /// The conflicts among the mods of a real install (`BCK_GAME`).
    #[test]
    #[ignore = "needs the game"]
    fn real_conflicts() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let start = std::time::Instant::now();
        let found = find_conflicts(&vfs, &vfs.current_blse_mods());
        println!("{} conflicts in {:?}", found.len(), start.elapsed());
        found.iter().take(60).for_each(|c| println!("{} | {} | {}", c.path, c.what, c.sentence()));
    }
}
