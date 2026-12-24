//! Tools for characters: putting one into the map in one call, and their stats.

use bck_mcp::{Nature, Tool};
use bck_project::format_vec3;
use bck_project::outfits::{ARMOR, CLANS, HANDS, clans_in, set_body};
use bck_project::stat_sheets::{Amount, FIELDS, SheetKind, sheet_problem, sheets_in};
use serde_json::{Map, Value, json};

use super::args::{Args, boolean, integer, number, object, one_of, string, xyz};
use super::map_tools::{brief, check_pair, the_map, touched};
use super::tools::{Run, need_game, need_mod, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::character::{ANSWERS, FEELINGS, SORTS, USUAL, is_person};
use crate::docs::Doc;
use crate::quests::place_words;

/// So many places an answer lists.
const PLACES: usize = 60;
const KINDS: [(&str, &str); 7] = [
    ("fighter", "npc_VHumanCombatant"),
    ("patrol", "npc_VHumanCombatPatrol"),
    ("police", "npc_VCop"),
    ("vampire", "npc_VVampire"),
    ("passer_by", "npc_VPedestrian"),
    ("talking_passer_by", "npc_VDialogPedestrian"),
    ("person", "npc_VHuman"),
];
const CLAN_NAMES: [&str; 7] = ["Brujah", "Gangrel", "Malkavian", "Nosferatu", "Toreador", "Tremere", "Ventrue"];
const FEELS: [&str; 3] = ["friend", "neutral", "enemy"];
const SORT_NAMES: [(&str, SheetKind); 3] = [("person", SheetKind::Person), ("vampire", SheetKind::Vampire), ("creature", SheetKind::Creature)];

pub fn tools() -> Vec<(Tool, Run)> {
    use Nature::*;
    debug_assert!(KINDS.iter().zip(SORTS).all(|(k, s)| k.1 == s.0));
    let answers = ANSWERS.map(|a| a.0);
    let mut stats: Map<String, Value> = FIELDS.iter().map(|f| {
        let about = if f.help.is_empty() { f.label.to_owned() } else { format!("{}. {}", f.label, f.help) };
        let schema = match f.amount {
            Amount::Whole(_) => integer(&about),
            Amount::Decimal => number(&about),
            Amount::Switch => boolean(&about),
        };
        (f.id.to_owned(), schema)
    }).collect();
    stats.insert("stats".into(), string("Their name, like ClinicGuard"));
    stats.insert("like".into(), string("Makes new stats with the name `stats`, as a copy of these"));
    vec![
        tool("add_character", "Add a character", Change, "Puts a new character into the open map, with everything the game wants to know about one. Leave out what should be usual: somebody neutral who can fight, unarmed. Later changes: change_objects, with the properties the answer shows.", object(&["look", "at"], json!({
            "look": string("The model, like models/character/npc/unique/santa_monica/heather/heather.mdl; list_files finds them, take_picture shows them"),
            "at": xyz("Where they stand; they are set down on the floor below"),
            "yaw": number("Where they look, in degrees; 0 is along +X, 90 along +Y"),
            "name": string("targetname, by which scripts, objects and goods find them; has to be new"),
            "kind": one_of(&KINDS.map(|k| k.0), "How they behave. Passers-by never fight"),
            "feels": one_of(&FEELS, "Towards the player: an enemy attacks on sight, a friend helps in a fight"),
            "stats": string("Name of their stats, see read_stats"),
            "weapon": string("Item class like item_w_knife"),
            "second_weapon": string("Item class they change to"),
            "conversation": string("Like dlg/my_mod/x.dlg"),
            "sees_crime": one_of(&answers, "What they do when the player breaks the law in front of them"),
            "sees_discipline": one_of(&answers, "What they do when the player uses a Discipline in front of them"),
            "cannot_die": boolean("The player cannot kill them"),
            "hidden": boolean("Not there until a script or object unhides them (input ScriptUnhide)"),
        })), add_character),
        tool("read_stats", "Read characters' stats", Read, "Health, strength, skills and more of characters. A character in a map names its stats in the property stattemplate; many can share them. With `stats`: all values as the game reads them, and who has them. Without: the list.", object(&[], json!({
            "stats": string("Their name, like ClinicGuard"),
            "search": string("Only names with all these words"),
            "kind": one_of(&SORT_NAMES.map(|n| n.0), "Only these"),
        })), read_stats),
        tool("change_outfit", "Change what the player looks like", Change, "The player's body depends on clan, sex and the protection of the armor they wear. Without `model` it lists the bodies. With it, the player gets another one: any character of the game, or one from change_character_look (give that the player's old body as `from`, so that it has all the player's movements). A saved game shows it once the player puts on or takes off armor. Nothing is written until you use save.", object(&[], json!({
            "clan": one_of(&CLAN_NAMES, "Usual: all clans"),
            "sex": one_of(&["man", "woman"], "Usual: both"),
            "protection": integer("Of the armor, 0 (light clothing) to 5 (riot gear). Usual: all"),
            "model": string("Like models/character/pc/female/brujah/armor0/brujah_female_armor_0.mdl"),
            "hands": string("The hands seen in first person, one pair for all armor of a clan and sex: a model below models/hands/, or `outfit` to make them from the arms of the outfit with this `protection` (then `clan`, `sex` and `protection` have to be there)"),
        })), change_outfit),
        tool("change_stats", "Change characters' stats", Change, "Changes stats, for everybody who has them; with `like` it makes new ones, for a character to name in stattemplate. Leave out what stays. A hit with a weapon gets stronger with strength + brawl or melee, or perception + firearms; protection soaks it. Nothing is written until you use save.", object(&["stats"], Value::Object(stats)), change_stats),
    ]
}

fn pick<'a, T>(a: &Args, key: &str, list: &'a [T], name: impl Fn(&T) -> &str) -> Result<Option<&'a T>, String> {
    let Some(wanted) = a.text(key) else { return Ok(None) };
    let found = list.iter().find(|i| name(i) == wanted);
    found.map(Some).ok_or_else(|| format!("`{key}` is one of {}.", list.iter().map(&name).collect::<Vec<_>>().join(", ")))
}

fn add_character(s: &mut EditorState, a: &Args) -> Outcome {
    the_map(s)?;
    s.need_catalog();
    let look = a.need("look")?.replace('\\', "/");
    if s.vfs.get(&look).is_none() {
        return Err(format!("The game has no {look}. list_files with `character` and part of the name finds models."));
    }
    let mut notes = Vec::new();
    if !is_person(&look) {
        notes.push("This model is no person's: check with take_picture that it stands as it should.".to_owned());
    }
    let kind = pick(a, "kind", &KINDS, |k| k.0)?.map_or(KINDS[0].1, |k| k.1);
    let mut pairs: Vec<(String, String)> = USUAL.map(|(k, v)| (k.to_owned(), v.to_owned())).to_vec();
    let mut set = |key: &str, value: &str| match pairs.iter_mut().find(|p| p.0 == key) {
        Some(p) => value.clone_into(&mut p.1),
        None => pairs.push((key.to_owned(), value.to_owned())),
    };
    set("model", &look);
    if let Some(feels) = pick(a, "feels", &FEELS, |f| f)? {
        set("player_reaction", FEELINGS[FEELS.iter().position(|f| f == feels).unwrap_or(1)].2);
    }
    for (key, about) in [("sees_crime", "criminal"), ("sees_discipline", "supernatural")] {
        if let Some((.., [flee, attack])) = pick(a, key, &ANSWERS, |n| n.0)? {
            set(&format!("pl_{about}_flee"), flee);
            set(&format!("pl_{about}_attack"), attack);
        }
    }
    let catalog = s.catalog.clone().ok_or("The game's items and stats could not be read.")?;
    if let Some(stats) = a.text("stats") {
        let sheet = catalog.sheets.get(stats).ok_or_else(|| format!("There are no stats called `{stats}`. read_stats lists them."))?;
        set("stattemplate", &sheet.name);
    }
    for (key, property) in [("weapon", "additionalequipment"), ("second_weapon", "alternateequipment")] {
        if let Some(class) = a.text(key) {
            let item = catalog.item(class).ok_or_else(|| format!("The game has no item `{class}`. read_items lists them."))?;
            if !catalog.item_kinds.get(&item.value).is_some_and(|k| k.is_weapon()) {
                return Err(format!("`{class}` is no weapon."));
            }
            set(property, &item.value);
        }
    }
    if let Some(talk) = a.text("conversation") {
        if s.vfs.get(talk).is_none() && !super::file_tools::is_open(s, talk) {
            notes.push(format!("There is no {talk} yet: change_dialogue makes it."));
        }
        set("dialogname", talk);
    }
    for (key, property) in [("cannot_die", "invincible"), ("hidden", "starthidden")] {
        if a.flag(key) {
            set(property, "1");
        }
    }
    let name = a.text("name").unwrap_or_default();
    if !name.is_empty() && s.map_scene().active_entities().any(|(_, e)| e.name.eq_ignore_ascii_case(name)) {
        return Err(format!("`{name}` is taken. Outputs reach everything with a name, so give new characters one of their own."));
    }
    let mut own = vec![("classname".to_owned(), kind.to_owned())];
    if !name.is_empty() {
        own.push(("targetname".into(), name.to_owned()));
    }
    own.push(("origin".into(), format_vec3(a.point("at").ok_or("`at` is the point where they stand.")?, 2)));
    own.push(("angles".into(), format!("0 {} 0", a.number("yaw").unwrap_or(0.0))));
    own.extend(pairs);
    for (key, value) in &own {
        check_pair(key, value)?;
    }
    let vfs = s.vfs.clone();
    let shown = own.iter().filter(|p| !USUAL.contains(&(p.0.as_str(), p.1.as_str()))).map(|p| (p.0.clone(), json!(p.1))).collect::<Map<_, _>>();
    let id = s.map_scene_mut().as_one("Add character", |scene| {
        let id = scene.insert("Add", vec![own])[0];
        scene.refresh_shapes(Some(&vfs));
        scene.select([id]);
        scene.drop_to_floor();
        id
    });
    touched(s);
    let mut out = json!({ "added": brief(s.map_scene(), id), "properties": shown });
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }
    done(out)
}

fn value(amount: Amount, v: &str) -> Value {
    match amount {
        Amount::Switch => json!(v != "0"),
        _ => v.parse::<f64>().map_or(json!(v), |n| if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }),
    }
}

/// The stats as the game reads them, with what is not saved yet.
fn stats_json(s: &EditorState, name: &str) -> Result<Value, String> {
    let sheets = s.catalog.as_deref().map(|c| &c.sheets).ok_or("The game's stats could not be read.")?;
    let sheet = sheets.get(name).ok_or_else(|| format!("There are no stats called `{name}`. read_stats lists them."))?;
    let kind = sheets.kind_of(sheet);
    let mut out = json!({ "stats": sheet.name, "kind": SORT_NAMES.iter().find(|n| n.1 == kind).map(|n| n.0), "file": sheet.path });
    for f in &FIELDS {
        if let Some(v) = sheets.value(name, f.id) {
            out[f.id] = value(f.amount, &v);
        }
    }
    Ok(out)
}

fn change_outfit(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let text = super::file_tools::text_of(s, CLANS)?;
    let nodes = bck_formats::keyvalues::parse(&text)?;
    let clans: Vec<String> = clans_in(&nodes).map(|c| c.name.to_owned()).filter(|c| a.text("clan").is_none_or(|w| w.eq_ignore_ascii_case(c))).collect();
    if clans.is_empty() {
        return Err("`clan` is none the player can be of.".into());
    }
    let sexes: Vec<bool> = match a.text("sex") {
        None => vec![false, true],
        Some("man") => vec![false],
        Some("woman") => vec![true],
        Some(_) => return Err("`sex` is man or woman.".into()),
    };
    let armor: Vec<usize> = match a.whole("protection") {
        None => (0..6).collect(),
        Some(n @ 0..=5) => vec![n as usize],
        Some(_) => return Err("`protection` is a number from 0 to 5.".into()),
    };
    let list = |nodes: &[bck_formats::keyvalues::Node]| {
        let mut out = Vec::new();
        for clan in clans_in(nodes).filter(|c| clans.iter().any(|w| w == c.name)) {
            for woman in &sexes {
                out.extend(armor.iter().map(|n| json!({ "clan": clan.name, "sex": if *woman { "woman" } else { "man" }, "protection": n, "worn_with": ARMOR[*n], "model": clan.body(*woman, *n) })));
            }
        }
        Value::from(out)
    };
    let hands_of = |nodes: &[bck_formats::keyvalues::Node]| -> Value {
        clans_in(nodes).filter(|c| clans.iter().any(|w| w == c.name)).flat_map(|c| sexes.iter().map(move |w| json!({ "clan": c.name, "sex": if *w { "woman" } else { "man" }, "model": c.body(*w, HANDS) }))).collect()
    };
    if let Some(hands) = a.text("hands").map(|h| h.replace('\\', "/")) {
        if a.text("model").is_some() {
            return Err("Either `model` or `hands` in one call.".into());
        }
        if hands == "outfit" {
            let ([clan], [woman], [n]) = (&clans[..], &sexes[..], &armor[..]) else { return Err("`clan`, `sex` and `protection` say whose outfit.".into()) };
            need_mod(s)?;
            let model = clans_in(&nodes).find(|c| c.name == clan).map(|c| c.body(*woman, *n)).unwrap_or_default();
            let (before, clan, woman) = (s.last_notice(), clan.clone(), *woman);
            s.hands_from(&clan, woman, model);
            return then(move |s| {
                let bad: Vec<_> = s.notices.iter().filter(|n| n.id > before && n.tone == crate::state::Tone::Bad).cloned().collect();
                if !bad.is_empty() {
                    return Err(super::tools::spoken(&bad));
                }
                let text = super::file_tools::text_of(s, CLANS)?;
                let nodes = bck_formats::keyvalues::parse(&text)?;
                let model = clans_in(&nodes).find(|c| c.name == clan).map(|c| c.body(woman, HANDS));
                done(json!({ "hands": model, "note": "The model is in the mod's folder. That the player has these hands is not saved yet." }))
            });
        }
        if !hands.to_ascii_lowercase().starts_with("models/hands/") || s.vfs.get(&hands).is_none() {
            return Err(format!("{hands} are no hands. list_files with `search` models/hands finds them."));
        }
        let (front, was_open) = (s.front, super::file_tools::is_open(s, CLANS));
        let Doc::Data(d) = super::file_tools::doc(s, CLANS, true)? else { return Err("The file with the clans cannot be read.".into()) };
        let result = d.rewrite(|file| clans.iter().try_for_each(|c| sexes.iter().try_for_each(|w| set_body(file, c, *w, &[HANDS], &hands))));
        let now = hands_of(d.file().nodes());
        s.front = front;
        super::file_tools::tidy(s, CLANS, was_open);
        result.map_err(|e| format!("{e} Nothing was changed."))?;
        return done(json!({ "hands": now, "note": "Not saved yet. The game reads this when it starts." }));
    }
    let Some(model) = a.text("model").map(|m| m.replace('\\', "/")) else { return done(json!({ "outfits": list(&nodes), "hands": hands_of(&nodes) })) };
    if !is_person(&model) || s.vfs.get(&model).is_none() {
        return Err(format!("{model} is no model of a character. list_files with `search` models/character finds them."));
    }
    let (front, was_open) = (s.front, super::file_tools::is_open(s, CLANS));
    let Doc::Data(d) = super::file_tools::doc(s, CLANS, true)? else { return Err("The file with the clans cannot be read.".into()) };
    let result = d.rewrite(|file| clans.iter().try_for_each(|c| sexes.iter().try_for_each(|w| set_body(file, c, *w, &armor, &model))));
    let now = list(d.file().nodes());
    s.front = front;
    super::file_tools::tidy(s, CLANS, was_open);
    result.map_err(|e| format!("{e} Nothing was changed."))?;
    done(json!({ "outfits": now, "note": "Not saved yet. The game reads this when it starts." }))
}

fn read_stats(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    s.need_catalog();
    s.refresh_stats();
    if let Some(name) = a.text("stats").map(str::to_owned) {
        stats_json(s, &name)?;
        if s.texts.is_none() {
            s.read_texts();
        }
        return then(move |s| {
            let mut out = stats_json(s, &name)?;
            let texts = s.texts.clone().ok_or("The game's texts could not be read.")?;
            let all = crate::stat_window::users(&texts, &name);
            let place = |f: &bck_project::Found| {
                let (_, place, what) = place_words(s, &texts, *f);
                json!({ "file": texts.files[f.file].path, "place": place, "who": what })
            };
            out["who_has_them"] = all.iter().take(PLACES).map(place).collect();
            if all.len() > PLACES {
                out["more"] = json!(all.len() - PLACES);
            }
            done(out)
        });
    }
    let sheets = s.catalog.as_deref().map(|c| &c.sheets).ok_or("The game's stats could not be read.")?;
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let only = pick(a, "kind", &SORT_NAMES, |n| n.0)?.map(|n| n.1);
    let one = |sheet: &bck_project::stat_sheets::Sheet| {
        let get = |id: &str| value(Amount::Whole(0), &sheets.value(&sheet.name, id).unwrap_or_default());
        let kind = sheets.kind_of(sheet);
        json!({ "stats": sheet.name, "kind": SORT_NAMES.iter().find(|n| n.1 == kind).map(|n| n.0), "health": get("health"), "protection": get("protection") })
    };
    let fits = |sheet: &&bck_project::stat_sheets::Sheet| {
        let all = format!("{} {}", sheet.shown(), sheet.name).to_lowercase();
        words.split_whitespace().all(|w| all.contains(w)) && only.is_none_or(|k| k == sheets.kind_of(sheet))
    };
    let out: Vec<Value> = sheets.iter().filter(fits).map(one).collect();
    done(json!({ "found": out.len(), "list": out }))
}

fn change_stats(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    s.need_catalog();
    s.refresh_stats();
    let name = a.need("stats")?.to_owned();
    let mut values = Vec::new();
    for (id, v) in a.0.iter().filter(|(id, _)| !["stats", "like"].contains(&id.as_str())) {
        let field = FIELDS.iter().find(|f| f.id == id).ok_or_else(|| format!("Stats have no `{id}`."))?;
        let v = match v {
            Value::String(t) => t.clone(),
            Value::Bool(b) => u8::from(*b).to_string(),
            other => other.to_string(),
        };
        if let Some(problem) = field.problem(&v) {
            return Err(format!("`{id}`: {problem} Nothing was changed."));
        }
        values.push((field, v));
    }
    let front = s.front;
    let (path, was_open) = match a.text("like") {
        Some(like) => {
            need_mod(s)?;
            let sheets = s.catalog.as_deref().map(|c| c.sheets.clone()).unwrap_or_default();
            if let Some(problem) = sheet_problem(&sheets, &name) {
                return Err(format!("`{name}` cannot be the name of new stats: {problem}"));
            }
            s.add_stats(like, &name)?;
            (s.front_doc().map(|d| d.path().to_owned()).unwrap_or_default(), true)
        }
        None => {
            let sheet = s.catalog.as_deref().and_then(|c| c.sheets.get(&name));
            let path = sheet.map(|s| s.path.clone()).ok_or_else(|| format!("There are no stats called `{name}`. read_stats lists them; `like` makes new ones."))?;
            let open = super::file_tools::is_open(s, &path);
            (path, open)
        }
    };
    s.front = front;
    let Doc::Data(d) = super::file_tools::doc(s, &path, true)? else { return Err("The file with the stats cannot be read.".into()) };
    let result = d.rewrite(|file| {
        for (field, v) in &values {
            let place = sheets_in(file.nodes()).find(|s| s.1.eq_ignore_ascii_case(&name)).map(|s| s.0).ok_or("The stats are not in their file any more.")?;
            field.set(file, &place, v)?;
        }
        Ok(())
    });
    s.refresh_stats();
    let out = stats_json(s, &name);
    super::file_tools::tidy(s, &path, was_open);
    result.map_err(|e| format!("{e} Nothing was changed."))?;
    let mut out = out?;
    out["note"] = json!("Not saved yet. The game reads stats when it starts.");
    done(out)
}
