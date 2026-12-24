//! Tools for quests.

use bck_formats::keyvalues::Node;
use bck_formats::text::encode;
use bck_mcp::{Nature, Tool};
use bck_project::quests::{
    AREAS, Points, StageKind, add_quest, add_stage, known_points, money_of, new_title, points_of, quest_file, quest_problem, quests_in, reward_for,
    shown, stages_of, stored,
};
use bck_project::{DataFile, load_data};
use serde_json::{Value, json};

use super::args::{Args, boolean, integer, list_of, object, one_of, string};
use super::tools::{Run, need_game, tool};
use super::{Outcome, done, then};
use crate::EditorState;
use crate::docs::Doc;
use crate::quests::{event_code, place_words};

const KINDS: [&str; 3] = ["goes_on", "success", "failure"];

pub fn tools() -> Vec<(Tool, Run)> {
    use Nature::*;
    let areas = AREAS.map(|a| a.0);
    let stage = object(&["stage"], json!({
        "stage": integer("Its number: one that is there, or the next one to add it"),
        "text": string("What the journal says"),
        "kind": one_of(&KINDS, "Where the quest stands from now on (new stages: goes_on)"),
        "experience": integer("Points for reaching it, once in a game; 0 for none"),
        "money": integer("Dollars for reaching it; 0 for none"),
        "action": string("Python that runs when the quest gets here, like G.My_Door = 1 or FindPlayer().GiveItem('item_g_x'). No pc or npc here. Empty for none"),
    }));
    vec![
        tool("read_quests", "Read quests", Read, "Without `quest`: lists the quests. With it: its stages with the journal's text, what each gives, and every conversation, map and script that moves the quest there (`moved_here_by`) or asks for that stage (`asked_for_by`).", object(&[], json!({
            "quest": string("The quest's title in scripts"),
            "search": string("Only quests with all these words in their name, title or journal"),
            "area": one_of(&areas, "Only this part of the journal"),
        })), read_quests),
        tool("change_quest", "Make or change a quest", Change, "Changes a quest's name and stages, or makes a new quest with `new`; the answer has the title that scripts use. Stages are numbered 1, 2, 3 and can only be added at the end, since conversations know them by number. A quest begins and moves on only when something sets it: pc.SetQuest(\"Title\", 1) as the action of a reply, FindPlayer().SetQuest('Title', 1) as the script of a connection. All of it counts together or, if something fails, not at all. Nothing is written until you use save; the game reads quests when it starts.", object(&[], json!({
            "quest": string("The title in scripts of a quest that is there"),
            "new": object(&["name", "area"], json!({ "name": string("Its heading in the journal"), "area": one_of(&areas, "The part of the journal") })),
            "name": string("A new heading in the journal"),
            "stages": list_of(stage, "In order"),
            "remove_last_stage": boolean("Take out the last stage first"),
        })), change_quest),
    ]
}

/// The quests of an area as they are now, with what is not saved yet.
fn file_of(s: &EditorState, area: &str) -> Result<DataFile, String> {
    let path = quest_file(area);
    let open = s.docs.iter().find(|d| d.path().eq_ignore_ascii_case(&path));
    match open {
        Some(Doc::Data(d)) => Ok(d.file().clone()),
        _ => load_data(&s.vfs, &path),
    }
}

fn text<'a>(node: &'a Node, key: &str) -> &'a str {
    node.get(key).unwrap_or_default()
}

/// The area of a quest and the quest.
fn find(s: &EditorState, title: &str) -> Result<(&'static str, Node), String> {
    for (area, _) in AREAS {
        let Ok(file) = file_of(s, area) else { continue };
        if let Some((_, q)) = quests_in(file.nodes()).find(|(_, q)| text(q, "Title").eq_ignore_ascii_case(title)) {
            return Ok((area, q.clone()));
        }
    }
    Err(format!("There is no quest with the title `{title}`. read_quests lists them."))
}

pub fn area(s: &EditorState, title: &str) -> Result<&'static str, String> {
    find(s, title).map(|f| f.0)
}

fn quest_json(area: &str, quest: &Node, known: &Points) -> Value {
    let one = |(n, (_, s)): (usize, (usize, &Node))| {
        let kind = StageKind::ALL.iter().position(|k| *k == StageKind::of(s)).unwrap_or(0);
        let mut out = json!({ "stage": n + 1, "text": shown(text(s, "Description")), "kind": KINDS[kind] });
        for (key, amount) in [("experience", points_of(s, known)), ("money", money_of(s))] {
            if amount > 0 {
                out[key] = json!(amount);
            }
        }
        if !text(s, "Event").is_empty() {
            out["action"] = json!(shown(text(s, "Event")));
        }
        out
    };
    let mut out = json!({
        "title": text(quest, "Title"),
        "name": shown(text(quest, "DisplayName")),
        "area": area,
        "stages": stages_of(quest).enumerate().map(one).collect::<Value>(),
    });
    if let Some(problem) = quest_problem(quest) {
        out["problem"] = json!(problem);
    }
    out
}

fn read_quests(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let known = known_points(&s.vfs);
    if let Some(title) = a.text("quest") {
        find(s, title)?;
        let title = title.to_owned();
        s.need_catalog();
        if s.texts.is_none() {
            s.read_texts();
        }
        return then(move |s| {
            let (area, quest) = find(s, &title)?;
            let texts = s.texts.clone().ok_or("The game's texts could not be read.")?;
            let mut out = quest_json(area, &quest, &known);
            let mut loose = Vec::new();
            for u in s.uses_of(text(&quest, "Title")) {
                let (sort, place, what) = place_words(s, &texts, u.found);
                let place = json!({ "what": sort.to_lowercase(), "file": texts.files[u.found.file].path, "place": place, "there": what.chars().take(200).collect::<String>() });
                let stage = u.stage.and_then(|n| out["stages"].get_mut((n as usize).checked_sub(1)?));
                let Some(stage) = stage else {
                    loose.push(place);
                    continue;
                };
                let list = &mut stage[if u.sets { "moved_here_by" } else { "asked_for_by" }];
                match list.as_array_mut() {
                    Some(l) => l.push(place),
                    None => *list = json!([place]),
                }
            }
            if !loose.is_empty() {
                out["also_looked_at_by"] = json!(loose);
            }
            out["note"] = json!("Places are from what is saved: unsaved changes in conversations and maps are not in them.");
            done(out)
        });
    }
    let words = a.text("search").unwrap_or_default().to_lowercase();
    let (mut out, mut bad) = (Vec::new(), Vec::new());
    for (area, _) in AREAS.into_iter().filter(|x| a.text("area").is_none_or(|only| only == x.0)) {
        let file = match file_of(s, area) {
            Ok(file) => file,
            Err(e) => {
                bad.push(format!("{area}: {e}"));
                continue;
            }
        };
        for (_, q) in quests_in(file.nodes()) {
            let stages: String = stages_of(q).map(|(_, s)| format!(" {}", text(s, "Description"))).collect();
            let all = format!("{} {}{stages}", text(q, "Title"), text(q, "DisplayName")).to_lowercase();
            if words.split_whitespace().all(|w| all.contains(w)) {
                out.push(json!({ "title": text(q, "Title"), "name": shown(text(q, "DisplayName")), "area": area, "stages": stages_of(q).count() }));
            }
        }
    }
    let mut out = json!({ "found": out.len(), "quests": out });
    if !bad.is_empty() {
        out["cannot_be_read"] = json!(bad);
    }
    done(out)
}

/// Writes what the call says about the stages.
fn change_stages(file: &mut DataFile, place: [usize; 2], known: &Points, a: &Args) -> Result<(), String> {
    let count = |file: &DataFile| file.at(&place).map_or(0, |q| stages_of(q).count());
    if a.flag("remove_last_stage") {
        let last = file.at(&place).and_then(|q| stages_of(q).last()).map(|(i, _)| i).ok_or("The quest has no stage to take out.")?;
        file.remove(&[place[0], place[1], last])?;
    }
    for c in a.objects("stages") {
        let n = c.whole("stage").and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
        let there = count(file);
        if n == there + 1 {
            add_stage(file, &place)?;
        } else if n == 0 || n > there {
            return Err(format!("The quest has {}, so the next one is {}, not {n}.", crate::theme::plural(there, "stage"), there + 1));
        }
        let quest = file.at(&place).ok_or("The quest is gone.")?;
        let title = text(quest, "Title").to_owned();
        let (i, node) = stages_of(quest).nth(n - 1).ok_or("The stage is gone.")?;
        let points_now = points_of(node, known);
        let block = [place[0], place[1], i];
        let amount = |key: &str, most: i64| match c.whole(key) {
            Some(v) if !(0..=most).contains(&v) => Err(format!("`{key}` goes from 0 to {most}")),
            v => Ok(v.and_then(|v| u32::try_from(v).ok())),
        };
        if let Some(t) = c.raw("text") {
            file.set(&block, "Description", Some(&stored(t.trim())))?;
        }
        if let Some(kind) = c.text("kind").and_then(|k| KINDS.iter().position(|own| *own == k)) {
            file.set(&block, "Type", Some(StageKind::ALL[kind].word()))?;
        }
        if let Some(points) = amount("experience", 999)?.filter(|p| *p != points_now) {
            file.set(&block, "AwardXP", (points > 0).then(|| reward_for(&title, n, points)).as_deref())?;
        }
        if let Some(money) = amount("money", 999_999)? {
            file.set(&block, "AwardMoney", (money > 0).then(|| money.to_string()).as_deref())?;
        }
        if let Some(code) = c.raw("action").map(str::trim) {
            let of_talks = |w: &str| code.match_indices(w).any(|(at, _)| !code[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.')));
            if of_talks("pc.") || of_talks("npc.") {
                return Err("The action of a stage has no `pc` and no `npc`: use FindPlayer() and FindEntityByName('x').".into());
            }
            file.set(&block, "Event", (!code.is_empty()).then(|| event_code(code)).as_deref())?;
        }
    }
    Ok(())
}

fn change_quest(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    for key in ["name"].into_iter().filter_map(|k| a.raw(k)).chain(a.objects("stages").flat_map(|c| [c.raw("text"), c.raw("action")]).flatten()) {
        encode(key).map_err(|c| format!("The game cannot show the character `{c}`."))?;
    }
    let known = known_points(&s.vfs);
    let new = a.0.get("new").and_then(Value::as_object).map(Args);
    let (area, title, name) = match (&new, a.text("quest")) {
        (Some(_), Some(_)) => return Err("Give either `quest` or `new`.".into()),
        (None, None) => return Err("Give the title of a `quest`, or `new` to make one.".into()),
        (None, Some(title)) => (find(s, title)?.0, title.to_owned(), a.raw("name").map(str::to_owned)),
        (Some(new), None) => {
            let (name, area) = (new.need("name")?, new.need("area")?);
            encode(name).map_err(|c| format!("The game cannot show the character `{c}`."))?;
            let titles: Vec<String> = AREAS.iter().filter_map(|x| file_of(s, x.0).ok()).flat_map(|f| {
                quests_in(f.nodes()).map(|(_, q)| text(q, "Title").to_owned()).collect::<Vec<_>>()
            }).collect();
            let title = new_title(&s.settings.mod_folder, name, titles.iter().map(String::as_str));
            let area = AREAS.iter().find(|x| x.0 == area).map(|x| x.0).ok_or("There is no such area.")?;
            (area, title, Some(name.to_owned()))
        }
    };
    let path = quest_file(area);
    let was_open = super::file_tools::is_open(s, &path);
    let Doc::Data(d) = super::file_tools::doc(s, &path, false)? else { return Err("The game's file of quests cannot be read.".into()) };
    let result = d.rewrite(|file| {
        if new.is_some() {
            add_quest(file, &title, name.as_deref().unwrap_or_default())?;
        }
        let place = quests_in(file.nodes()).find(|(_, q)| text(q, "Title").eq_ignore_ascii_case(&title)).map(|q| q.0).ok_or("The quest is gone.")?;
        if let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            file.set(&place, "DisplayName", Some(&stored(name)))?;
        }
        change_stages(file, place, &known, a)?;
        file.at(&place).map(|q| quest_json(area, q, &known)).ok_or_else(|| "The quest is gone.".into())
    });
    super::file_tools::tidy(s, &path, was_open);
    let mut out = result.map_err(|e| format!("{e} Nothing was changed."))?;
    s.refresh_quests();
    out["note"] = json!("Not saved yet. Something has to move the quest to each stage: a reply's action or a map connection.");
    done(out)
}
