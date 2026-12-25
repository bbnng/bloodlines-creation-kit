use std::fs;
use std::path::PathBuf;

use bck_project::{LoadedMap, ProjectScene};
use serde_json::{Value, json};

use super::*;

/// A small game folder and an editor without a window on it.
struct Desk {
    root: PathBuf,
    s: EditorState,
}

const DLG: &str = "{ 1 }{ Hi }{ Hi }{ # }{ }{ }\n{ 2 }{ Bye }{ Bye }{ 0 }{ }{ }\n{ 11 }{ Well }{ Well }{ # }{ }{ }\n";

impl Desk {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("bck-assistant-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (path, text) in [
            ("dlg/a.dlg", DLG),
            ("vdata/q.txt", "Table\r\n{\r\n\t\"XP\" \"1\" // points\r\n\t\"Old\" \"1\"\r\n}\r\n"),
            ("vdata/items/item_w_knife.txt", "WeaponData { \"printname\" \"Knife\" \"item_type\" \"weapon_melee\" }"),
            ("vdata/system/vendors.txt", "VendorData { Vendor { \"Name\" \"Trip\" } }"),
            ("python/a.py", "x = 1\n"),
            ("python/q.py", "def begin():\n    __main__.FindPlayer().SetQuest(\"Old\", 1)\n"),
            ("vdata/system/quests_downtown.txt", "QuestTable\r\n{\r\n\tQuest\r\n\t{\r\n\t\t\"Title\" \"Old\"\r\n\t\t\"DisplayName\" \"Old Times\"\r\n\t\tCompletionState\r\n\t\t{\r\n\t\t\t\"ID\" \"1\"\r\n\t\t\t\"Description\" \"Go.\"\r\n\t\t\t\"Type\" \"incomplete\"\r\n\t\t\t\"AwardXP\" \"Old01\"\r\n\t\t}\r\n\t}\r\n}\r\n"),
            ("vdata/system/npctemplate000.txt", "ClanDataTables\r\n{\r\n\tClanData\r\n\t{\r\n\t\tText { \"TemplateName\" \"Guard\" }\r\n\t\tAttributes { \"Max_Health\" \"60\" \"Strength\" \"3\" }\r\n\t}\r\n}\r\n"),
            ("models/character/npc/man.mdl", "x"),
            ("vdata/system/experience_table.txt", "> notes\r\nOld01 | Went | 201\r\n"),
        ] {
            let path = root.join("Vampire").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        bck_vfs::vpk::VpkArchive::write(root.join("Vampire/pack000.vpk"), &[("vdata/packed.txt", b"x")]).unwrap();
        let mut s = EditorState::default();
        s.mount(root.clone());
        assert!(!s.vfs.is_empty(), "{:?}", s.notices);
        Self { root, s }
    }

    fn ask(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let ask = Ask::Call { tool: tool.into(), arguments: arguments.as_object().unwrap().clone() };
        let reply = self.s.assist_now(&ask);
        let text = reply.plain();
        if reply.is_error { Err(text) } else { Ok(serde_json::from_str(&text).unwrap_or(Value::String(text))) }
    }

    fn mod_file(&self, path: &str) -> String {
        fs::read_to_string(self.root.join("Bin/loader/blse/mods/m").join(path)).unwrap_or_default()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn every_tool_is_described_and_asks_for_what_it_names() {
    let offer = tools::offer();
    let mut names = std::collections::HashSet::new();
    for t in &offer.tools {
        assert!(names.insert(t.name) && !t.title.is_empty() && t.about.len() > 20, "{}", t.name);
        let known = t.input["properties"].as_object().unwrap();
        for needed in t.input["required"].as_array().unwrap() {
            assert!(known.contains_key(needed.as_str().unwrap()), "{} {needed}", t.name);
        }
    }
    // names of tools in the guide are tools
    for word in guide::LONG.split('`').skip(1).step_by(2).filter(|w| ["get_", "read_", "check_", "take_", "copy_", "search_", "create_", "sell_", "show_", "choose_"].iter().any(|p| w.starts_with(p))) {
        assert!(names.contains(word), "{word}");
    }
}

#[test]
fn files_conversations_and_items() {
    let mut d = Desk::new("files");
    assert!(d.ask("save", json!({})).unwrap_err().contains("choose_mod"));
    assert!(d.ask("choose_mod", json!({ "folder": "../x" })).is_err());
    assert_eq!(d.ask("choose_mod", json!({ "folder": "m" })).unwrap()["new"], true);

    // data
    let edit = |old: &str, new: &str| json!({ "path": "vdata/q.txt", "edits": [{ "old": old, "new": new }] });
    assert!(d.ask("edit_file", edit("\"1\"", "\"2\"")).unwrap_err().contains("2 times"));
    assert!(d.ask("edit_file", edit("gone", "x")).unwrap_err().contains("not in the file"));
    assert!(d.ask("edit_file", edit("}", "")).unwrap_err().contains("mistake"));
    assert!(d.s.docs.is_empty()); // nothing changed, nothing left open
    d.ask("edit_file", edit("\"XP\" \"1\" // points\n", "\"XP\" \"5\" // points\n")).unwrap();
    assert_eq!(d.ask("read_file", json!({ "path": "vdata/q.txt", "from_line": 3, "lines": 1 })).unwrap(), "[lines 3 to 3 of 5]\n\t\"XP\" \"5\" // points");

    // scripts, also new ones and those of BLSE
    d.ask("edit_file", json!({ "path": "python/a.py", "edits": [{ "old": "1", "new": "2" }] })).unwrap();
    assert_eq!(d.ask("write_file", json!({ "path": "blse/scripts/new.py", "text": "import blse\n" })).unwrap()["new"], true);
    for bad in ["blse/maps/x.txt", "../a.py", "python/../../a.py", "C:/a/b.py", "a.py", "bin/x.dll"] {
        assert!(d.ask("write_file", json!({ "path": bad, "text": "" })).is_err(), "{bad}");
    }
    assert!(d.ask("write_file", json!({ "path": "python/b.py", "text": "\u{4e00}" })).is_err());
    let said = d.ask("write_file", json!({ "path": "blse/scripts/new.py", "text": "def f()\n  pass\n" })).unwrap();
    assert!(said["problems"][0]["line"] == 1 && said["problems"][0]["problem"].as_str().unwrap().contains("`:`"), "{said}");
    assert!(d.ask("write_file", json!({ "path": "blse/scripts/new.py", "text": "import blse\n" })).unwrap().get("problems").is_none());
    assert!(d.ask("check_scripts", json!({ "all": true })).unwrap()["count"].is_number());

    // a conversation: all or nothing
    let talk = |changes: Value| json!({ "path": "dlg/a.dlg", "changes": changes });
    let half = talk(json!([{ "do": "change", "line": 1, "text": "Hello" }, { "do": "change", "line": 5, "text": "x" }]));
    assert!(d.ask("change_dialogue", half).unwrap_err().contains("Change 2: There is no line 5"));
    let read = d.ask("read_dialogue", json!({ "path": "dlg/a.dlg" })).unwrap();
    assert_eq!((&read["lines"][0]["text"], &read["nothing_leads_to"]), (&json!("Hi"), &json!([11])));
    assert!(d.ask("change_dialogue", talk(json!([{ "do": "add_line", "line": 2, "text": "x" }]))).unwrap_err().contains("is there already"));
    assert!(d.ask("change_dialogue", talk(json!([{ "do": "change", "line": 1, "text": "a {b}" }]))).is_err());
    assert!(d.ask("change_dialogue", talk(json!([{ "do": "change", "line": 1, "next": 2 }]))).is_err());
    let new = d.ask("change_dialogue", talk(json!([
        { "do": "add_line", "line": 31, "text": "A job?", "action": "G.x = 1" },
        { "do": "add_reply", "to": 1, "text": "Any work?", "next": 31, "condition": "G.x == 0" },
        { "do": "add_reply", "to": 31, "text": "No.", "next": 0 },
    ]))).unwrap();
    assert_eq!(new["numbers"], json!([31, 3, 32]));
    assert_eq!((&new["lines"][0]["who"], &new["lines"][0]["next"], new["lines"][0].get("problems")), (&json!("player"), &json!(31), None));
    assert_eq!(d.ask("undo", json!({ "path": "dlg/a.dlg" })).unwrap()["unsaved"], 0);
    d.ask("undo", json!({ "path": "dlg/a.dlg", "redo": true })).unwrap();

    // a new conversation
    let begin = |path: &str, new: bool| json!({ "path": path, "new": new, "changes": [{ "do": "add_line", "text": "Halt!" }, { "do": "add_reply", "to": 1, "text": "Show me.", "next": 0, "action": "npc.StartBarter(0, 0)" }, { "do": "add_line", "text": "You again.", "mood": "npc.SetDisposition('Joy', 1)" }, { "do": "add_start", "next": 11, "condition": "G.x == 1" }] });
    assert!(d.ask("change_dialogue", begin("dlg/m/guard.dlg", false)).is_err());
    assert!(d.ask("change_dialogue", begin("dlg/a.dlg", true)).unwrap_err().contains("already"));
    assert!(d.ask("change_dialogue", begin("guard.dlg", true)).is_err());
    assert_eq!(d.ask("change_dialogue", begin("dlg/m/guard.dlg", true)).unwrap()["numbers"], json!([1, 2, 11, 21]));
    assert!(d.ask("change_dialogue", json!({ "path": "dlg/m/guard.dlg", "changes": [{ "do": "change", "line": 1, "condition": "1" }] })).unwrap_err().contains("line 1 is none"));

    // items
    assert!(d.ask("create_item", json!({ "class": "item_w_new", "based_on": "item_w_nothing" })).is_err());
    d.ask("create_item", json!({ "class": "item_w_new", "based_on": "item_w_knife", "name": "Letter Opener" })).unwrap();
    assert_eq!(d.ask("sell_item", json!({ "item": "item_w_new" })).unwrap()["merchants"][0], json!({ "merchant": "Trip", "sells_it": false }));
    d.ask("sell_item", json!({ "item": "item_w_new", "merchant": "trip" })).unwrap();
    assert!(d.ask("sell_item", json!({ "item": "item_w_new", "merchant": "trip" })).is_err());
    let guard = |new: bool| json!({ "item": "item_w_knife", "merchant": "Guard_1", "new_merchant": new });
    assert!(d.ask("sell_item", guard(false)).unwrap_err().contains("new_merchant"));
    assert_eq!(d.ask("sell_item", guard(true)).unwrap()["merchant"], "Guard_1");
    let guard_with = |more: Value| {
        let mut all = guard(false);
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    assert_eq!(d.ask("sell_item", guard_with(json!({ "from_story": 35 }))).unwrap()["there"], "After the sarcophagus was stolen");
    d.ask("sell_item", guard_with(json!({ "ammunition": true }))).unwrap();
    d.ask("sell_item", guard_with(json!({ "ammunition": true, "stop": true }))).unwrap();
    assert!(d.ask("sell_item", guard_with(json!({ "ammunition": true, "stop": true }))).unwrap_err().contains("does not sell"));
    let goods = d.ask("sell_item", json!({ "merchant": "Guard_1" })).unwrap();
    assert_eq!(goods["goods"].as_array().unwrap().len(), 1);
    assert_eq!(goods["goods"][0]["from_story"], 35);
    assert!(d.ask("sell_item", guard(true)).unwrap_err().contains("already"));

    assert_eq!(d.mod_file("blse/merge/dlg/a.dlg"), ""); // nothing before saving
    assert_eq!(d.ask("save", json!({})).unwrap()["unsaved_left"], 0);
    assert!(d.mod_file("blse/merge/dlg/a.dlg").contains("Any work?"));
    assert!(d.mod_file("dlg/m/guard.dlg").starts_with("{\t1\t}{\tHalt!\t}{\tHalt!\t}{\t#\t}"));
    assert_eq!(d.ask("read_dialogue", json!({ "path": "dlg/m/guard.dlg" })).unwrap()["lines"][3], json!({ "line": 21, "text": "(Starting Condition)", "who": "start rule", "next": 11, "condition": "G.x == 1" }));
    assert!(d.mod_file("blse/merge/vdata/system/vendors.txt").contains("Guard_1"));
    assert!(d.mod_file("blse/merge/vdata/q.txt").contains("\"5\""));
    assert!(d.mod_file("blse/merge/vdata/system/vendors.txt").contains("item_w_new"));
    assert_eq!((d.mod_file("python/a.py").as_str(), d.mod_file("blse/scripts/new.py").as_str()), ("x = 2\n", "import blse\n"));
    assert_eq!(fs::read_to_string(d.root.join("Vampire/dlg/a.dlg")).unwrap(), DLG);
    assert!(d.ask("read_file", json!({ "path": "blse/scripts/new.py" })).unwrap().as_str().unwrap().contains("blse"));
    let mine = d.ask("list_files", json!({ "of_mod": true })).unwrap();
    assert_eq!(mine["files"], json!(["dlg/a.dlg", "dlg/m/guard.dlg", "python/a.py", "vdata/items/item_w_new.txt", "vdata/q.txt", "vdata/system/vendors.txt", "blse/items.txt", "blse/scripts/new.py"]));
    let hits = d.ask("search_game", json!({ "text": "any work", "in": "dialogue" })).unwrap();
    assert_eq!((&hits["found"], &hits["hits"][0]["line"]), (&json!(1), &json!(3)));
    assert_eq!(d.ask("list_mods", json!({})).unwrap()["mods"][0]["chosen"], true);
}

#[test]
fn quests() {
    let mut d = Desk::new("quests");
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    assert_eq!(d.ask("read_quests", json!({ "search": "times go" })).unwrap()["quests"], json!([{ "title": "Old", "name": "Old Times", "area": "downtown", "stages": 1 }]));
    let old = d.ask("read_quests", json!({ "quest": "old" })).unwrap();
    assert_eq!((&old["stages"][0]["experience"], &old["stages"][0]["moved_here_by"][0]["there"]), (&json!(2), &json!("begin()")));

    let new = |stages: Value| json!({ "new": { "name": "The Lost \"Knife\"", "area": "downtown" }, "stages": stages });
    assert!(d.ask("change_quest", new(json!([{ "stage": 3, "text": "x" }]))).unwrap_err().contains("next one is 2"));
    assert!(d.ask("change_quest", new(json!([{ "stage": 1, "action": "pc.MoneyAdd(5)" }]))).unwrap_err().contains("FindPlayer()"));
    assert!(d.s.docs.is_empty()); // nothing changed, nothing left open
    let made = d.ask("change_quest", new(json!([
        { "stage": 1, "text": "Find it." },
        { "stage": 2, "text": "You \"found\" it.", "kind": "success", "experience": 3, "money": 50, "action": "G.Knife = 1; FindPlayer().GiveItem(\"item_w_knife\")" },
    ]))).unwrap();
    assert_eq!((&made["title"], &made["stages"][1]["money"], made.get("problem")), (&json!("m_the_lost_knife"), &json!(50), None));
    d.ask("change_quest", json!({ "quest": "m_the_lost_knife", "stages": [{ "stage": 3 }] })).unwrap();
    d.ask("change_quest", json!({ "quest": "m_the_lost_knife", "remove_last_stage": true, "name": "Lost" })).unwrap();
    d.ask("change_quest", json!({ "quest": "Old", "stages": [{ "stage": 1, "text": "Go now.", "experience": 2 }] })).unwrap();
    // conversations can pick it before it is saved
    assert_eq!(d.s.catalog.as_ref().map(|c| c.quest("m_the_lost_knife").unwrap().stages.len()), Some(2));
    d.ask("change_dialogue", json!({ "path": "dlg/a.dlg", "changes": [{ "do": "add_reply", "to": 1, "text": "Here.", "next": 0, "action": "pc.SetQuest(\"m_the_lost_knife\", 2)" }] })).unwrap();
    assert_eq!(d.mod_file("blse/merge/vdata/system/experience_table.txt.append"), "");
    assert_eq!(d.ask("save", json!({})).unwrap()["unsaved_left"], 0);
    assert_eq!(d.mod_file("blse/merge/vdata/system/experience_table.txt.append"), "m_the_lost_knife_2_3xp | Lost | 301\r\n");
    let file = d.mod_file("blse/merge/vdata/system/quests_downtown.txt");
    assert!(file.contains("G.Knife = 1; FindPlayer().GiveItem('item_w_knife')") && file.contains("Go now.") && !file.contains("Old01"), "{file}");
    let read = d.ask("read_quests", json!({ "quest": "m_the_lost_knife" })).unwrap();
    assert_eq!((&read["stages"][1]["text"], &read["stages"][1]["moved_here_by"][0]["there"]), (&json!("You \"found\" it."), &json!("Here.")));
}

#[test]
fn items() {
    let mut d = Desk::new("items");
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    d.ask("create_item", json!({ "class": "item_w_new", "based_on": "item_w_knife", "name": "Letter Opener" })).unwrap();
    let found = d.ask("read_items", json!({ "search": "letter" })).unwrap();
    assert_eq!((&found["found"], &found["items"][0]["item"]), (&json!(1), &json!("item_w_new")));
    assert!(d.ask("change_item", json!({ "item": "item_w_new", "price": 5, "blood": 3 })).unwrap_err().contains("no `blood`"));
    assert!(d.ask("change_item", json!({ "item": "item_w_new", "while_worn": [{ "what": "Armor_Rating", "amount": 6 }] })).is_err());
    assert!(d.s.docs.is_empty());
    let now = d.ask("change_item", json!({ "item": "item_w_new", "price": 5, "description": "Sharp \"thing\"", "stacks": true, "while_carried": [{ "what": "Wits", "amount": 1 }, { "what": "Humanity", "amount": 1 }] }));
    assert!(now.is_err(), "only what is known to work");
    let now = d.ask("change_item", json!({ "item": "item_w_new", "price": 5, "description": "Sharp \"thing\"", "stacks": true, "while_carried": [{ "what": "Wits", "amount": 1 }] })).unwrap();
    assert_eq!((&now["price"], &now["description"], &now["stacks"], &now["while_carried"]), (&json!(5), &json!("Sharp \"thing\""), &json!(true), &json!([{ "what": "Wits", "amount": 1 }])));
    d.ask("sell_item", json!({ "item": "item_w_new", "merchant": "trip" })).unwrap();
    assert_eq!(d.ask("read_items", json!({ "item": "item_w_new" })).unwrap()["sold_by"], json!(["Trip"]));
    assert_eq!(d.ask("undo", json!({ "path": "vdata/items/item_w_new.txt" })).unwrap()["unsaved"], 0);
}

#[test]
fn objects_in_a_map() {
    let mut d = Desk::new("map");
    assert!(d.ask("find_objects", json!({})).unwrap_err().contains("open_map"));
    assert!(d.ask("open_map", json!({ "map": "nowhere" })).unwrap_err().contains("list_maps"));
    d.s.scene = ProjectScene::default();
    d.s.scene.loaded_map = Some(LoadedMap { name: "maps/x.bsp".into(), ..LoadedMap::default() });
    let add = json!({ "objects": [
        { "class": "npc_a", "name": "trip", "at": [0, 0, 0] },
        { "class": "door", "name": "d1", "at": [100, 0, 0], "angles": [0, 90, 0], "properties": { "speed": 50, "locked": true } },
    ] });
    assert_eq!(d.ask("add_objects", add.clone()).unwrap()["added"][1], json!({ "id": 1, "class": "door", "name": "d1", "at": [100, 0, 0] }));
    assert!(d.ask("add_objects", add).unwrap_err().contains("is taken"));
    assert!(d.ask("change_objects", json!({ "changes": [{ "ids": [0], "set": { "message": "say \"hi\"" } }] })).is_err());
    let connect = json!({ "connections": [{ "from": 0, "when": "OnDeath", "target": "d1", "input": "Open", "delay": 1.5 }, { "from": 0, "when": "OnDeath", "target": "gone", "input": "Kill" }] });
    assert_eq!(d.ask("connect_objects", connect).unwrap()["notes"].as_array().unwrap().len(), 1);
    let read = d.ask("read_objects", json!({ "ids": [0, 1] })).unwrap();
    assert_eq!(read["objects"][0]["connections"][0], json!({ "number": 4, "when": "OnDeath", "target": "d1", "input": "Open", "delay": "1.5" }));
    // a condition, and a command with a comma in it
    let when = |only_if: &str, input: &str| json!({ "connections": [{ "from": 0, "when": "OnDeath", "target": "d1", "input": input, "script": "FindPlayer().SetQuest(\"T\", 2)", "only_if": only_if }] });
    d.ask("connect_objects", when("FindPlayer().HasItem('key')", "Open")).unwrap();
    assert!(d.ask("connect_objects", when("G.x == 1", "Skin")).unwrap_err().contains("logic_relay"));
    let under = d.ask("read_objects", json!({ "ids": [0, 1] })).unwrap();
    let want = json!({ "number": 6, "when": "OnDeath", "target": "d1", "input": "Open", "script": "FindPlayer().SetQuest('T', 2)", "only_if": "FindPlayer().HasItem('key')" });
    assert_eq!((&under["objects"][0]["connections"][2], under["objects"][1]["set_off_by"].as_array().unwrap().len()), (&want, 2));
    d.ask("disconnect_objects", json!({ "id": 0, "connections": [6] })).unwrap();
    assert_eq!((&read["objects"][1]["set_off_by"][0]["id"], &read["objects"][1]["properties"]["locked"]), (&json!(0), &json!("1")));
    assert!(d.ask("disconnect_objects", json!({ "id": 0, "connections": [0] })).is_err());
    d.ask("disconnect_objects", json!({ "id": 0, "connections": [5] })).unwrap();

    // two objects turn around the first
    let moved = d.ask("move_objects", json!({ "ids": [0, 1], "to": [10, 0, 0], "turn": 90 })).unwrap();
    assert_eq!((&moved["objects"][0]["at"], &moved["objects"][1]["at"]), (&json!([10, 0, 0]), &json!([10, 100, 0])));
    let near = d.ask("find_objects", json!({ "near": [10, 90, 0], "radius": 50 })).unwrap();
    assert_eq!((&near["found"], &near["objects"][0]["distance"]), (&json!(1), &json!(10)));
    assert_eq!(d.ask("find_objects", json!({ "class": "npc_*", "text": "ondeath open" })).unwrap()["found"], 1);
    assert_eq!(d.ask("copy_objects", json!({ "ids": [1], "by": [0, 0, 5] })).unwrap()["added"][0]["name"], "d_1");
    let gone = d.ask("delete_objects", json!({ "ids": [1] })).unwrap();
    assert!(gone["notes"][0].as_str().unwrap().contains("still name `d1`"));
    assert!(d.ask("read_objects", json!({ "ids": [1] })).is_err());

    // each call was one step
    let steps = d.ask("undo", json!({ "steps": 50 })).unwrap();
    assert_eq!(steps["steps"].as_array().unwrap().len(), 8);
    assert_eq!(d.ask("get_status", json!({})).unwrap()["map"]["objects"], 0);
    assert_eq!(d.ask("undo", json!({ "steps": 2, "redo": true })).unwrap()["steps"].as_array().unwrap().len(), 2);
    assert!(d.ask("open_map", json!({ "map": "x" })).is_err() && d.s.map().is_some());
}

/// The code the guide recommends is what people see as plain phrases.
#[test]
fn the_guide_uses_known_phrases() {
    use bck_formats::script::{List, read_list};
    let guide = guide::LONG.replace("\r\n", "\n");
    for (list, from, to) in [(List::Actions, "  - Actions: ", " A `;` stands"), (List::Conditions, "  - Conditions: ", "\n- ")] {
        let part = guide.split_once(from).unwrap().1.split_once(to).unwrap().0;
        let examples: Vec<&str> = part.split('`').skip(1).step_by(2).collect();
        assert!(examples.len() >= 10);
        for e in examples {
            let pieces = read_list(list, e);
            assert!(pieces.len() == 1 && pieces[0].phrase().is_some(), "{e}");
        }
    }
}

#[test]
fn new_items_lie_in_maps() {
    let mut d = Desk::new("lying");
    fs::create_dir_all(d.root.join("SDKBinaries")).unwrap();
    fs::write(d.root.join("SDKBinaries/vampire.fgd"), "@PointClass = item_w_knife : \"A knife\" [ spawnflags(integer) : \"Flags\" : 1 ]\n").unwrap();
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    d.ask("create_item", json!({ "class": "item_w_opener", "based_on": "item_w_knife", "name": "Letter Opener" })).unwrap();
    d.ask("read_again", json!({})).unwrap();
    let class = d.ask("describe_class", json!({ "class": "item_w_opener" })).unwrap();
    assert!(class.to_string().contains("Letter Opener"), "{class}");
    d.ask("change_item", json!({ "item": "item_w_opener", "model_ground": "models/m/opener.mdl" })).unwrap();
    d.ask("save", json!({})).unwrap();
    d.s.scene.loaded_map = Some(LoadedMap { name: "maps/x.bsp".into(), ..LoadedMap::default() });
    let added = d.ask("add_objects", json!({ "objects": [{ "class": "item_w_opener", "at": [1, 2, 3] }] })).unwrap();
    assert!(added.to_string().contains("item_w_opener"), "{added}");
    assert_eq!(d.s.scene.class_models["item_w_opener"], "models/m/opener.mdl");
}

#[test]
fn models_from_other_programs() {
    let mut d = Desk::new("models");
    let file = d.root.join("lamp.obj");
    fs::write(&file, "v 0 0 0\n").unwrap();
    let ask = |more: Value| {
        let mut all = json!({ "file": file, "name": "m/lamp" });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    assert!(d.ask("import_model", ask(json!({}))).unwrap_err().contains("choose_mod"));
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    for (wrong, says) in [
        (json!({ "file": "C:/no/lamp.obj" }), "no file"),
        (json!({ "file": "C:/lamp.blend" }), ".fbx"),
        (json!({ "name": "../lamp" }), "`name`"),
        (json!({ "scale": 0 }), "`scale`"),
        (json!({ "solid": "round" }), "`solid`"),
        (json!({ "made_of": "cheese" }), "`made_of`"),
        (json!({}), "studiomdl"),
    ] {
        let said = d.ask("import_model", ask(wrong)).unwrap_err();
        assert!(said.contains(says), "{said}");
    }
    let look = |more: Value| {
        let mut all = json!({ "item": "item_w_knife", "file": file });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    for (wrong, says) in [(json!({ "item": "item_w_no" }), "no item"), (json!({ "size": -1 }), "`size`"), (json!({ "made_of": "cheese" }), "`made_of`"), (json!({}), "studiomdl")] {
        let said = d.ask("change_item_look", look(wrong)).unwrap_err();
        assert!(said.contains(says), "{said}");
    }
    let body = |more: Value| {
        let mut all = json!({ "from": "models/character/npc/man.mdl", "file": file });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    for (wrong, says) in [(json!({ "file": "C:/no.fbx" }), "no file"), (json!({ "name": "guard" }), "`name`"), (json!({ "size": 0 }), "`size`"), (json!({}), "studiomdl")] {
        let said = d.ask("change_character_look", body(wrong)).unwrap_err();
        assert!(said.contains(says), "{said}");
    }
    assert!(!d.root.join("Bin/loader/blse/mods/m/models").exists());
    let out = d.root.join("new.glb");
    assert!(d.ask("save_for_blender", json!({ "file": out })).unwrap_err().contains("Either"));
    assert!(d.ask("save_for_blender", json!({ "file": file, "item": "item_w_knife" })).unwrap_err().contains(".glb"));
    assert!(d.ask("save_for_blender", json!({ "file": out, "item": "item_w_knife" })).unwrap_err().contains("no model"));
    assert!(!out.exists());
}

#[test]
fn characters_and_their_stats() {
    let mut d = Desk::new("characters");
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    assert_eq!(d.ask("read_stats", json!({})).unwrap()["list"], json!([{ "stats": "Guard", "kind": "person", "health": 60, "protection": 0 }]));
    assert!(d.ask("change_stats", json!({ "stats": "Mine", "health": 5 })).unwrap_err().contains("like"));
    assert!(d.ask("change_stats", json!({ "stats": "Mine", "like": "Guard", "health": -5 })).is_err());
    assert!(d.s.docs.is_empty()); // nothing half done
    let mine = d.ask("change_stats", json!({ "stats": "Mine", "like": "Guard", "health": 90, "vampire": true })).unwrap();
    assert_eq!([&mine["health"], &mine["strength"], &mine["vampire"], &mine["blunt"], &mine["kind"]], [&json!(90), &json!(3), &json!(true), &json!(0.5), &json!("vampire")]);
    d.ask("change_stats", json!({ "stats": "Guard", "health": 70 })).unwrap();

    d.s.scene = ProjectScene::default();
    d.s.scene.loaded_map = Some(LoadedMap { name: "maps/x.bsp".into(), ..LoadedMap::default() });
    let look = "models/character/npc/man.mdl";
    assert!(d.ask("add_character", json!({ "look": "models/no.mdl", "at": [0, 0, 0] })).unwrap_err().contains("list_files"));
    assert!(d.ask("add_character", json!({ "look": look, "at": [0, 0, 0], "stats": "None" })).unwrap_err().contains("read_stats"));
    let new = json!({ "look": look, "at": [1, 2, 3], "yaw": 90, "name": "bob", "kind": "vampire", "feels": "enemy", "stats": "mine", "weapon": "item_w_knife", "sees_crime": "attack" });
    let added = d.ask("add_character", new.clone()).unwrap();
    assert_eq!((&added["added"]["class"], &added["properties"]["stattemplate"], &added["properties"]["angles"]), (&json!("npc_VVampire"), &json!("Mine"), &json!("0 90 0")));
    assert!(d.ask("add_character", new).unwrap_err().contains("is taken"));
    let bob = d.s.scene.active_entities().next().unwrap().1;
    let say = |key: &str| bob.get(key).unwrap();
    assert_eq!([say("player_reaction"), say("pl_criminal_flee"), say("pl_criminal_attack"), say("additionalequipment"), say("vision")], ["D_HT 5", "6", "1", "item_w_knife", "-1"]);

    d.s.scene = ProjectScene::default();
    d.ask("save", json!({})).unwrap();
    // the mod's own are a file of their own, a change to the game's is a merge
    assert!(d.mod_file("vdata/system/npctemplate_m.txt").contains("\"Mine\""));
    let merge = d.mod_file("blse/merge/vdata/system/npctemplate000.txt");
    assert!(merge.contains("70") && !merge.contains("Mine"), "{merge}");
    d.ask("change_stats", json!({ "stats": "Mine", "health": 91 })).unwrap();
    d.ask("save", json!({})).unwrap();
    assert!(d.mod_file("vdata/system/npctemplate_m.txt").contains("\"91\"") && d.mod_file("blse/merge/vdata/system/npctemplate_m.txt").is_empty());
}

#[test]
fn voices_for_lines() {
    let mut d = Desk::new("voices");
    let file = d.root.join("mine.wav");
    let samples = (0..44_100).map(|i| (i as f32 * 0.03).sin() * 0.4).collect();
    fs::write(&file, bck_voice::audio::Sound { rate: 22_050, samples }.to_wav()).unwrap();
    let ask = |more: Value| {
        let mut all = json!({ "file": file });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    assert!(d.ask("add_voice", ask(json!({ "dialogue": "dlg/a.dlg", "line": 1 }))).unwrap_err().contains("choose_mod"));
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    for (wrong, says) in [
        (json!({ "file": "C:/no.wav", "dialogue": "dlg/a.dlg", "line": 1 }), "no recording"),
        (json!({}), "Either"),
        (json!({ "dialogue": "dlg/a.dlg", "line": 2 }), "not said by"),
        (json!({ "dialogue": "dlg/a.dlg", "line": 3 }), "no line 3"),
        (json!({ "dialogue": "dlg/a.dlg", "line": 1, "to_a_woman": true }), "same words"),
    ] {
        let said = d.ask("add_voice", ask(wrong)).unwrap_err();
        assert!(said.contains(says), "{said}");
    }
    assert!(d.ask("make_lip_sync", json!({ "dialogue": "dlg/a.dlg", "line": 1 })).unwrap_err().contains("no recording"));
    let added = d.ask("add_voice", ask(json!({ "dialogue": "dlg/a.dlg", "line": 1 }))).unwrap();
    assert_eq!((&added["voices"][0]["sound"], &added["voices"][0]["seconds"]), (&json!("sound/character/dlg/a/line1_col_e.wav"), &json!(2.0)));
    assert!(d.mod_file("sound/character/dlg/a/line1_col_e.lip").contains("VERSION 1.2"));

    // one that came without lips, found by itself
    let own = d.root.join("Bin/loader/blse/mods/m/sound/character/dlg/a/line11_col_e.wav");
    fs::copy(&file, &own).unwrap();
    d.ask("read_again", json!({})).unwrap();
    assert_eq!(d.ask("make_lip_sync", json!({})).unwrap()["count"], json!(1));
    assert!(own.with_extension("lip").is_file());
    assert!(d.ask("make_lip_sync", json!({})).unwrap()["note"].to_string().contains("have lip sync"));
}

#[test]
fn pictures_come_in() {
    let mut d = Desk::new("pictures");
    let file = d.root.join("red.bmp");
    image::RgbaImage::from_pixel(50, 40, image::Rgba([200, 20, 20, 255])).save(&file).unwrap();
    assert!(d.ask("import_picture", json!({ "file": file, "poster": "m/red" })).unwrap_err().contains("choose_mod"));
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    for (more, says) in [
        (json!({}), "Say one of"),
        (json!({ "texture": "a", "poster": "m/a" }), "Say one of"),
        (json!({ "texture": "materials/none" }), "is no texture"),
        (json!({ "item": "item_w_none" }), "no item"),
        (json!({ "item": "item_w_knife" }), "no small picture"),
        (json!({ "poster": "red" }), "folder of your own"),
        (json!({ "poster": "m/red", "width": 0 }), "width"),
        (json!({ "poster": "m/red", "at": [0, 0, 0] }), "No map"),
    ] {
        let mut ask = json!({ "file": file });
        ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let said = d.ask("import_picture", ask).unwrap_err();
        assert!(said.contains(says), "{said}");
    }
    let made = d.ask("import_picture", json!({ "file": file, "poster": "m/red" })).unwrap();
    assert_eq!(made["texture"], "materials/decals/m/red.tth");
    // it is a texture of the game now, and another picture can take its place
    let made = d.ask("import_picture", json!({ "file": file, "texture": "decals/m/red" })).unwrap();
    assert_eq!(made["size"], json!([64, 64]));
    assert!(d.ask("look_at_texture", json!({ "texture": "decals/m/red", "save_as": "red.png" })).unwrap_err().contains("full path"));
}

#[test]
fn replacing_in_the_whole_mod() {
    let mut d = Desk::new("replace");
    assert!(d.ask("replace_text", json!({ "text": "a", "with": "b" })).unwrap_err().contains("choose_mod"));
    d.ask("choose_mod", json!({ "folder": "m" })).unwrap();
    d.ask("write_file", json!({ "path": "blse/scripts/s.py", "text": "G.Old = 1\n" })).unwrap();
    d.ask("edit_file", json!({ "path": "python/a.py", "edits": [{ "old": "x = 1", "new": "G.Old = 2" }] })).unwrap();
    let ask = |more: Value| {
        let mut all = json!({ "text": "Old", "with": "Newer" });
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    // nothing is saved yet, then not everything
    assert!(d.ask("replace_text", ask(json!({}))).unwrap_err().contains("in what the mod has"));
    d.ask("save", json!({})).unwrap();
    let seen = d.ask("replace_text", ask(json!({ "only_show": true }))).unwrap();
    assert_eq!((&seen["places"], &seen["lines"][0]["new"]), (&json!(2), &json!("G.Newer = 1")));
    // the quest's title and others of the game stay
    assert!(d.ask("replace_text", ask(json!({ "only_show": true, "whole_game": true }))).unwrap()["places"].as_i64() > Some(2));
    d.ask("edit_file", json!({ "path": "python/a.py", "edits": [{ "old": "2", "new": "3" }] })).unwrap();
    assert!(d.ask("replace_text", ask(json!({}))).unwrap_err().contains("Save"));
    d.ask("save", json!({})).unwrap();
    let done = d.ask("replace_text", ask(json!({}))).unwrap();
    assert_eq!((&done["places"], &done["files"]), (&json!(2), &json!(["blse/scripts/s.py", "python/a.py"])));
    // open files show it too
    assert!(d.ask("read_file", json!({ "path": "blse/scripts/s.py" })).unwrap().as_str().unwrap().contains("G.Newer = 1"));
    assert!(d.ask("read_file", json!({ "path": "python/a.py" })).unwrap().as_str().unwrap().contains("G.Newer = 3"));
    d.ask("replace_text", json!({ "undo": true })).unwrap();
    assert!(d.ask("read_file", json!({ "path": "blse/scripts/s.py" })).unwrap().as_str().unwrap().contains("G.Old = 1"));
    assert!(d.ask("replace_text", json!({ "undo": true })).unwrap_err().contains("No replacement to undo"));
}
