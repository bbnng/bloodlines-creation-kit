//! Tools for what an item is like: its values in plain words, its effects, who sells it.

use bck_formats::text::encode;
use bck_mcp::{Nature, Tool};
use bck_project::effects::{CARRIED, Effect, Effects, PROTECTION, TRAITS, WORN, effects_of, name_for};
use bck_project::item_form::{FIELDS, Input, ItemKind, Part, Slot, slots};
use bck_project::{DataFile, load_data};
use serde_json::{Map, Value, json};

use super::args::{Args, integer, list_of, object, one_of, string};
use super::tools::{Run, need_game, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::data_doc::{VENDORS, merchants};
use crate::docs::Doc;
use crate::quests::place_words;

/// So many places an answer lists.
const PLACES: usize = 60;
const KINDS: [&str; 10] = ["melee", "gun", "thrown", "armor", "blood", "occult", "book", "key", "other", "creature_attack"];

fn schema(input: Input, about: &str) -> Value {
    match input {
        Input::Whole(_) => integer(about),
        Input::Decimal => super::args::number(about),
        Input::Switch => super::args::boolean(about),
        Input::Choice(list) => one_of(&list.iter().map(|c| c.0).collect::<Vec<_>>(), about),
        _ => string(about),
    }
}

pub fn tools() -> Vec<(Tool, Run)> {
    use Nature::*;
    let fields = |attack: bool| {
        let own = FIELDS.iter().flat_map(|(a, list)| list.iter().filter(move |_| *a == attack));
        own.map(|f| (f.id.to_owned(), schema(f.input, &format!("{}. {}", f.label, f.help)))).collect::<Map<String, Value>>()
    };
    let traits = TRAITS.map(|t| t.0);
    let effects = |when: &str| {
        let one = object(&["what", "amount"], json!({ "what": one_of(&traits, "Armor_Rating is the protection, 0 to 5"), "amount": integer("Points it adds, or takes with a minus") }));
        json!({ "type": "array", "items": one, "description": format!("{when}: all effects, in place of what is there. Empty for none") })
    };
    let mut attack = fields(true);
    attack.insert("attack".into(), integer("Which one: 1 is the first"));
    let mut item = fields(false);
    item.insert("item".into(), string("The item's class"));
    item.insert("attacks".into(), list_of(object(&["attack"], Value::Object(attack)), "Changes to its attacks"));
    item.insert("while_worn".into(), effects("While it is worn, or in hand"));
    item.insert("while_carried".into(), effects("As long as it is in the inventory"));
    vec![
        tool("read_items", "Read items", Read, "Without `item`: lists the game's items. With it: what it is like (price, attacks, ammunition, effects on whoever has it, models), who sells it, and every map, conversation and script that names it.", object(&[], json!({
            "item": string("The item's class, like item_w_katana"),
            "search": string("Only items with all these words in their name or class"),
            "kind": one_of(&KINDS, "Only this sort"),
        })), read_items),
        tool("change_item", "Change an item", Change, "Changes what an item is like; for a new one use create_item first. A hit is worth power + the wielder's skill - the skill it takes; what the target soaks is taken off, the rest counts times the damage per point. Protection (Armor_Rating while worn) also decides which of the clan's six outfits the player wears. Leave out what stays. All of it counts together or, if something fails, not at all. Nothing is written until you use save.", object(&["item"], Value::Object(item)), change_item),
    ]
}

fn path_of(s: &EditorState, class: &str) -> Result<String, String> {
    let path = format!("vdata/items/{}.txt", class.to_ascii_lowercase());
    s.vfs.get(&path).map(|e| e.path.clone()).ok_or_else(|| format!("The game has no item `{class}`. read_items lists them."))
}

/// A data file as it is now, with what is not saved yet.
fn file_of(s: &EditorState, path: &str) -> Result<DataFile, String> {
    match s.docs.iter().find(|d| d.path().eq_ignore_ascii_case(path)) {
        Some(Doc::Data(d)) => Ok(d.file().clone()),
        _ => load_data(&s.vfs, path),
    }
}

fn value_of(slot: &Slot, file: &DataFile) -> Option<Value> {
    let v = slot.value(file);
    (!v.is_empty()).then(|| match slot.field.input {
        Input::Whole(_) => v.parse::<i64>().map_or(json!(v), |n| json!(n)),
        Input::Decimal => v.parse::<f64>().map_or(json!(v), |n| json!(n)),
        Input::Switch => json!(v != "0"),
        _ => json!(v),
    })
}

fn effect_list(file: &DataFile, key: &str, known: &Effects) -> Value {
    let name = file.nodes().iter().find(|n| n.is_block()).and_then(|n| n.get(key)).unwrap_or_default();
    let one = |e: &Effect| match e.points() {
        Some(n) => json!({ "what": e.what, "amount": n }),
        None => json!({ "what": e.what, "change": e.change }),
    };
    effects_of(name, known).iter().map(one).collect()
}

fn item_json(class: &str, file: &DataFile, known: &Effects) -> Value {
    let kind = ItemKind::of(class, file.nodes());
    let mut out = json!({ "item": class, "kind": KINDS[ItemKind::ALL.iter().position(|k| *k == kind).unwrap_or(0)] });
    let mut attacks: Vec<Value> = Vec::new();
    for slot in slots(kind, file) {
        let Some(value) = value_of(&slot, file) else { continue };
        match slot.part {
            Part::Attack(n) => {
                while attacks.len() <= n {
                    attacks.push(json!({ "attack": attacks.len() + 1 }));
                }
                attacks[n][slot.field.id] = value;
            }
            _ => out[slot.field.id] = value,
        }
    }
    if !attacks.is_empty() {
        out["attacks"] = json!(attacks);
    }
    for (name, key) in [("while_worn", WORN), ("while_carried", CARRIED)] {
        let list = effect_list(file, key, known);
        if list.as_array().is_some_and(|l| !l.is_empty()) {
            out[name] = list;
        }
    }
    out
}

fn known(s: &mut EditorState) -> Effects {
    s.need_catalog();
    s.catalog.as_deref().map(|c| c.effects.clone()).unwrap_or_default()
}

fn read_items(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let known = known(s);
    if let Some(class) = a.text("item") {
        let path = path_of(s, class)?;
        let class = class.to_ascii_lowercase();
        if s.texts.is_none() {
            s.read_texts();
        }
        return then(move |s| {
            let mut out = item_json(&class, &file_of(s, &path)?, &known);
            let goods = file_of(s, VENDORS).map(|f| merchants(f.nodes(), &class)).unwrap_or_default();
            out["sold_by"] = goods.into_iter().filter(|m| m.2).map(|m| m.1).collect();
            let texts = s.texts.clone().ok_or("The game's texts could not be read.")?;
            let elsewhere = |f: &bck_project::Found| {
                let p = &texts.files[f.file].path;
                !p.eq_ignore_ascii_case(&path) && !p.eq_ignore_ascii_case(VENDORS)
            };
            let all: Vec<_> = texts.find(&class, true, 1000).into_iter().filter(elsewhere).collect();
            let place = |f: &bck_project::Found| {
                let (sort, place, what) = place_words(s, &texts, *f);
                json!({ "what": sort.to_lowercase(), "file": texts.files[f.file].path, "place": place, "there": what.chars().take(120).collect::<String>() })
            };
            out["named_in"] = all.iter().take(PLACES).map(place).collect();
            if all.len() > PLACES {
                out["named_in_more"] = json!(all.len() - PLACES);
            }
            done(out)
        });
    }
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let only = a.text("kind").and_then(|k| KINDS.iter().position(|own| *own == k)).map(|i| ItemKind::ALL[i]);
    let catalog = s.catalog.clone().ok_or("The game's items could not be read.")?;
    let kind = |class: &str| catalog.item_kinds.get(class).copied().unwrap_or(ItemKind::Other);
    let fits = |i: &&bck_project::catalog::Entry| {
        let all = format!("{} {}", i.name, i.value).to_lowercase();
        words.split_whitespace().all(|w| all.contains(w)) && only.is_none_or(|k| k == kind(&i.value))
    };
    let one = |i: &bck_project::catalog::Entry| {
        let at = ItemKind::ALL.iter().position(|k| *k == kind(&i.value)).unwrap_or(0);
        json!({ "item": i.value, "name": i.name, "kind": KINDS[at] })
    };
    let out: Vec<Value> = catalog.items.iter().filter(fits).map(one).collect();
    done(json!({ "found": out.len(), "items": out }))
}

/// Writes the values the call gives for one part of the item.
fn set_values(file: &mut DataFile, class: &str, a: &Args, attack: Option<usize>) -> Result<(), String> {
    for (id, value) in a.0.iter().filter(|(id, _)| !["item", "attacks", "attack", "while_worn", "while_carried"].contains(&id.as_str())) {
        let value = match value {
            Value::String(t) => t.clone(),
            Value::Bool(b) => u8::from(*b).to_string(),
            other => other.to_string(),
        };
        encode(&value).map_err(|c| format!("The game cannot show the character `{c}`."))?;
        // the places move with every change
        let of_part = |s: &Slot| match (s.part, attack) {
            (Part::Attack(n), Some(wanted)) => n == wanted,
            (Part::Attack(_), None) | (_, Some(_)) => false,
            _ => true,
        };
        let slot = slots(ItemKind::of(class, file.nodes()), file).into_iter().find(|s| of_part(s) && s.field.id == id);
        let slot = slot.ok_or_else(|| match attack {
            Some(n) => format!("Attack {} has no `{id}`.", n + 1),
            None => format!("This item has no `{id}`."),
        })?;
        slot.set(file, &value).map_err(|e| format!("`{id}`: {e}"))?;
    }
    Ok(())
}

fn change_item(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let class = a.need("item")?.to_ascii_lowercase();
    let path = path_of(s, &class)?;
    let known = known(s);
    let was_open = super::file_tools::is_open(s, &path);
    let Doc::Data(d) = super::file_tools::doc(s, &path, false)? else { return Err("The item's file cannot be read.".into()) };
    let result = d.rewrite(|file| {
        set_values(file, &class, a, None)?;
        for c in a.objects("attacks") {
            let n = c.whole("attack").and_then(|n| usize::try_from(n - 1).ok()).ok_or("The first attack is 1.")?;
            set_values(file, &class, &c, Some(n))?;
        }
        let block = file.nodes().iter().position(|n| n.is_block()).ok_or("The item's file is empty.")?;
        for (name, key) in [("while_worn", WORN), ("while_carried", CARRIED)] {
            if a.0.get(name).is_none() {
                continue;
            }
            let mut list = Vec::new();
            for e in a.objects(name) {
                let (what, amount) = (e.need("what")?, e.whole("amount").unwrap_or(0));
                if !TRAITS.iter().any(|t| t.0 == what) {
                    return Err(format!("`{what}` is nothing an item can change."));
                }
                let most = if what == PROTECTION { 5 } else { 99 };
                if amount == 0 || amount.abs() > most {
                    return Err(format!("`{what}` goes from -{most} to {most}, without 0."));
                }
                list.push(Effect::new(what, amount as i32));
            }
            file.set(&[block], key, name_for(&list, &known)?.as_deref())?;
        }
        Ok(item_json(&class, file, &known))
    });
    super::file_tools::tidy(s, &path, was_open);
    let mut out = result.map_err(|e| format!("{e} Nothing was changed."))?;
    s.refresh_items();
    out["note"] = json!("Not saved yet.");
    done(out)
}
