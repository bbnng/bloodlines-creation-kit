//! A character of the map in plain words: looks, attitude, stats, weapons, conversation and shop,
//! instead of the game's many properties. And new characters, that start with a look.

use bck_formats::keyvalues::Node;
use bck_project::{Kind, SceneEntity, SceneEntityId};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl, glyphs};

use crate::EditorState;
use crate::data_doc::{VENDORS, merchants};
use crate::dialogs::Dialog;
use crate::docs::Doc;
use crate::import_dialog::After;
use crate::inspector::{PropTarget, cell, property_label};
use crate::pick_dialog::{FileKind, For, PickFile};
use crate::state::Tone;
use crate::steps::dropdown;
use crate::theme::{hint, icon_button, line};

/// The classes most people in the game are made of. Creatures and bosses have their own.
pub const SORTS: [(&str, &str); 7] = [
    ("npc_VHumanCombatant", "Combatant"),
    ("npc_VHumanCombatPatrol", "Patrolling guard"),
    ("npc_VCop", "Police"),
    ("npc_VVampire", "Vampire"),
    ("npc_VPedestrian", "Pedestrian"),
    ("npc_VDialogPedestrian", "Dialogue NPC"),
    ("npc_VHuman", "Generic human"),
];

/// How they feel about the player: how a map says it, how a person does.
pub const FEELINGS: [(&str, &str, &str); 3] = [("D_LI", "Friendly", "D_LI 5"), ("D_NU", "Neutral", "D_NU 0"), ("D_HT", "Hostile", "D_HT 5")];

/// What they do about something: from which level on they flee and attack. 6 is never.
pub const ANSWERS: [(&str, &str, [&str; 2]); 3] = [("no", "Ignore", ["6", "6"]), ("flee", "Flee", ["1", "6"]), ("attack", "Attack", ["6", "1"])];

/// Properties that are switches, and whether the switch says the opposite.
const SWITCHES: [(&str, &str, &str, bool); 4] = [
    ("invincible", "Essential (cannot die)", "", false),
    ("starthidden", "Start hidden", "Remains disabled until unhidden by a connection or script", false),
    ("cantdropweapons", "Drops weapon on death", "Allows the player to loot their weapon", true),
    ("is_bossmonster", "Boss", "Displays a boss health bar during combat", false),
];

/// What nearly all characters in the game's maps say.
pub const USUAL: [(&str, &str); 38] = [
    ("stattemplate", "NPCGeneric"),
    ("player_reaction", "D_NU 0"),
    ("additionalequipment", "0"),
    ("default_disposition", "Neutral"),
    ("default_camera", "DialogDefault"),
    ("demo_sequence", "None"),
    ("spawnflags", "4"),
    ("npc_perception", "3"),
    ("vision", "-1"),
    ("hearing", "-1.00"),
    ("investigate_mode", "4"),
    ("investigate_mode_combat", "4"),
    ("pl_investigate", "6"),
    ("pl_criminal_flee", "6"),
    ("pl_criminal_attack", "6"),
    ("pl_supernatural_flee", "6"),
    ("pl_supernatural_attack", "6"),
    ("percent_occluded_wait", "10"),
    ("percent_occluded_cover", "30"),
    ("percent_occluded_walk", "10"),
    ("percent_occluded_flank", "20"),
    ("percent_occluded_chase", "30"),
    ("allow_kick_hint_use", "1"),
    ("allow_alert_lookaround", "1"),
    ("combat_start_activity", "-1"),
    ("follower_type", "Default"),
    ("hint_groups", "1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32"),
    ("use_interesting", "0"),
    ("interesting_place_groups", "0"),
    ("physdamagescale", "1.0"),
    ("crossfade_skin_time", "2.0"),
    ("skin", "0"),
    ("npc_transparent", "1"),
    ("disableshadows", "1"),
    ("renderamt", "255"),
    ("rendercolor", "255 255 255"),
    ("rendermode", "0"),
    ("renderfx", "0"),
];

/// Whether the plain form fits: a character with stats, and not a camera or a telephone.
pub fn is_character(e: &SceneEntity) -> bool {
    let class = e.classname.to_ascii_lowercase();
    let thing = ["camera", "payphone", "newscaster", "maker"].iter().any(|t| class.contains(t));
    Kind::of(&e.classname) == Kind::Npc && class.starts_with("npc_") && !thing
}

fn get<'a>(e: &'a SceneEntity, key: &str) -> &'a str {
    e.get(key).unwrap_or_default().trim()
}

fn feeling(e: &SceneEntity) -> Option<usize> {
    let now = get(e, "player_reaction").to_ascii_uppercase();
    FEELINGS.iter().position(|f| now.starts_with(f.0)).or(now.is_empty().then_some(1))
}

/// What they do about crimes or the supernatural: fleeing comes before attacking.
fn answer(e: &SceneEntity, about: &str) -> usize {
    let acts = |what: &str| matches!(get(e, &format!("pl_{about}_{what}")).parse(), Ok(1..=5));
    match () {
        () if acts("flee") => 1,
        () if acts("attack") => 2,
        () => 0,
    }
}

/// The action that opens a character's shop.
const OPENS: &str = "StartBarter";

/// What the form says about the character's shop and conversation, kept until something changes.
#[derive(Default)]
pub struct CharacterFacts {
    of: Option<(String, String, u64, Option<u64>, Option<bool>)>,
    /// How many goods they sell, if they are a merchant.
    goods: Option<usize>,
    /// Whether the conversation opens the shop.
    opens: bool,
}

impl EditorState {
    /// Looks up what other files say about the selected character.
    pub fn refresh_character(&mut self) -> bool {
        let Some(e) = self.scene.selected().and_then(|id| self.scene.get(id)).filter(|e| is_character(e)) else { return false };
        let dialogue = get(e, "dialogname").to_owned();
        let vendors = self.docs.iter().find_map(|d| match d {
            Doc::Data(d) if d.path.eq_ignore_ascii_case(VENDORS) => Some(d),
            _ => None,
        });
        // a conversation that is open counts as it is now
        let talk = self.docs.iter().find_map(|d| match d {
            Doc::Dialogue(d) if d.path.eq_ignore_ascii_case(&dialogue) => {
                Some(d.file.rows.iter().any(|r| r.cols.iter().any(|c| c.contains(OPENS))))
            }
            _ => None,
        });
        let of = Some((e.name.clone(), dialogue.clone(), self.catalog_number, vendors.map(|d| d.edits), talk));
        if self.character.of == of {
            return false;
        }
        let goods = |nodes: &[Node]| {
            let (place, ..) = merchants(nodes, "").into_iter().find(|m| m.1.eq_ignore_ascii_case(&e.name))?;
            let vendor = nodes.get(place[0])?.children().get(place[1])?;
            Some(vendor.children().iter().filter(|n| n.is_block()).count())
        };
        let goods = match vendors {
            _ if e.name.is_empty() => None,
            Some(d) => goods(d.file().nodes()),
            None => bck_project::load_data(&self.vfs, VENDORS).ok().and_then(|f| goods(f.nodes())),
        };
        let saved = || self.vfs.read(&dialogue).is_ok_and(|b| bck_formats::text::decode(&b).contains(OPENS));
        self.character = CharacterFacts { of, goods, opens: talk.unwrap_or_else(saved) };
        true
    }

    /// Asks how a new character should look; the rest is chosen beside the map.
    pub fn choose_character(&mut self) {
        self.commit_property();
        self.dialog = Some(Dialog::Pick(PickFile::new(FileKind::Character, For::NewCharacter, "")));
    }

    /// Puts a new character into the map, where the camera looks: on the floor, facing it.
    pub fn add_character(&mut self, model: &str) {
        let taken = |n: &str| self.scene.active_entities().any(|(_, e)| e.name.eq_ignore_ascii_case(n));
        let name = (1..).map(|n| format!("character_{n}")).find(|n| !taken(n)).unwrap_or_default();
        let eye = self.viewport.camera.eye();
        let back = (eye - self.point_in_front()).with_z(0.0);
        let at = self.point_in_front() + back.normalize_or_zero() * 24.0; // not in the wall it looks at
        let angles = format!("0 {:.0} 0", back.y.atan2(back.x).to_degrees());
        let mut pairs = vec![("targetname", name.as_str()), ("model", model)];
        pairs.extend(USUAL);
        let vfs = self.vfs.clone();
        self.scene.as_one("Add character", |scene| {
            let id = scene.spawn(SORTS[0].0, at, &pairs);
            scene.set_property(&[id], "angles", &angles, None);
            scene.select([id]);
            scene.refresh_shapes(Some(&vfs));
            scene.drop_to_floor();
        });
        self.show_all_properties = false;
        self.right.set_open(true);
        self.refresh();
        self.selection_changed();
    }

    /// Opens the goods of a character; a new merchant starts with nothing to sell.
    fn goods_of_character(&mut self, name: &str) {
        if !self.open_shop(name)
            && let Err(problem) = self.new_shop(name)
        {
            self.tell(Tone::Bad, "Invalid merchant name", problem);
        }
    }

    fn set_of_selected(&mut self, pairs: &[(&str, &str)]) {
        self.commit_property();
        let ids = self.scene.selection().to_vec();
        self.scene.as_one("Change character", |scene| {
            for (key, value) in pairs {
                scene.set_property(&ids, key, value, None);
            }
        });
        self.refresh();
    }
}

// --------------------------------------------------------------------------------- the view

/// The switch between the plain form and all properties.
pub fn faces(s: &EditorState) -> El {
    SegmentedControl::new(&["Character", "All properties"], Some(usize::from(s.show_all_properties)))
        .label("How the character is shown")
        .width(None)
        .on_pick(|s: &mut EditorState, i, _| {
            s.commit_property();
            s.show_all_properties = i == 1;
        })
        .build(crate::theme::switch_kit())
        .key("character-faces")
}

fn labeled(k: &Kit, label: &str, help: &str, input: El) -> El {
    row().w_full().center_y().gap(4.0).child(property_label(k, label, help, false)).child(input)
}

/// A file by its name; a click opens it, the folder chooses another.
fn file_row(k: &'static Kit, s: &EditorState, label: &str, help: &str, key: &'static str, kind: FileKind, e: &SceneEntity, ids: Vec<SceneEntityId>) -> El {
    let value = get(e, key).replace('\\', "/");
    let none = value.is_empty();
    let shown = if none { "None".to_owned() } else { value.rsplit('/').next().unwrap_or(&value).to_owned() };
    let mut name = crate::theme::well(k, row())
        .key(format!("character-{key}"))
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h(24.0)
        .px(6.0)
        .center_y()
        .child(text(shown).font(k.ty.small).color(if none { k.c.text_faint } else { k.c.text_base }).truncate());
    if !none {
        name = name.help(value.clone());
    }
    let mut out = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).center_y();
    let pick_value = value.clone();
    let target = PropTarget { key: key.to_owned(), index: None, part: None };
    let pick = icon_button(k, &format!("character-pick-{key}"), &glyphs::FOLDER, "Choose", move |s, _| {
        s.commit_property();
        s.dialog = Some(Dialog::Pick(PickFile::new(kind, For::Objects(ids.clone(), target.clone()), &pick_value)));
    });
    let path = kind.path(&value);
    let can_open = !none && EditorState::can_open(&path) && (s.vfs.get(&path).is_some() || s.docs.iter().any(|d| d.path().eq_ignore_ascii_case(&path)));
    out = out.child(name);
    if can_open {
        out = out.child(icon_button(k, &format!("character-open-{key}"), &glyphs::ARROW_RIGHT, "Open file", move |s, _| s.open(&path)));
    }
    labeled(k, label, help, out.child(pick))
}

/// The weapons somebody can have, by kind.
fn weapons(s: &EditorState) -> Vec<(String, String, String)> {
    let mut out = vec![("0".to_owned(), "None".to_owned(), String::new())];
    if let Some(c) = s.catalog.as_deref() {
        let mut all: Vec<_> = c.items.iter().filter_map(|i| Some((*c.item_kinds.get(&i.value)?, i))).filter(|i| i.0.is_weapon()).collect();
        all.sort_by_key(|(kind, i)| (*kind, i.name.to_lowercase()));
        out.extend(all.into_iter().map(|(kind, i)| (i.value.clone(), i.name.clone(), kind.label().to_owned())));
    }
    out
}

fn weapon_row(s: &EditorState, k: &'static Kit, label: &str, help: &str, key: &'static str, e: &SceneEntity, layer: &mut Vec<El>) -> El {
    let now = get(e, key);
    let none = matches!(now, "" | "0");
    let entry = s.catalog.as_deref().and_then(|c| c.item(now));
    let name = if none { "None".to_owned() } else { entry.map_or(now, |i| &i.name).to_owned() };
    let current = if none { "0" } else { now };
    let set = move |s: &mut EditorState, v: &str| s.set_of_selected(&[(key, v)]);
    let mut input = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).center_y();
    input = input.child(dropdown(s, k, format!("character-{key}"), label, name, Some(current), || weapons(s), set, layer));
    if let Some(class) = entry.map(|i| i.value.clone()) {
        input = input.child(icon_button(k, &format!("character-open-{key}"), &glyphs::ARROW_RIGHT, "Open item", move |s, _| s.open_item(&class)));
    }
    labeled(k, label, help, input)
}

/// The character's form.
pub fn view(s: &EditorState, k: &'static Kit, id: SceneEntityId, e: &SceneEntity, layer: &mut Vec<El>) -> El {
    let ids = vec![id];
    let mut who = col().w_full().gap(4.0);
    let target = PropTarget { key: "targetname".into(), index: None, part: None };
    who = who.child(labeled(k, "Name", "Internal targetname used by scripts, connections, and vendors", cell(s, k, target, e.name.clone(), e.name.clone())));
    who = who.child(file_row(k, s, "Model", "Character model", "model", FileKind::Character, e, ids.clone()));
    let model = get(e, "model").replace('\\', "/").to_ascii_lowercase();
    if bck_import::Body::is_one(&model) {
        let small = |label: &str, help: &str| Button::new(label).variant(ButtonVariant::Ghost).control_size(ControlSize::Small).help(help);
        let saved = model.clone();
        let own = small("Import model…", "Import a custom model from Blender or another 3D tool using this character's rig")
            .on_press(move |s: &mut EditorState, tx: &mut Tx| crate::body_dialog::choose_body(s, tx, model.clone(), After::Character(Some(id))));
        let save = small("Export for Blender…", "Export this model and its skeleton as .glb for Blender")
            .on_press(move |s: &mut EditorState, tx: &mut Tx| crate::look_dialog::choose_place(s, tx, crate::look_dialog::Export::Model(saved.clone())));
        who = who.child(row().w_full().gap(4.0).justify_end().child(save.build(k).key("character-save-model")).child(own.build(k).key("character-own-model")));
    }

    let known = SORTS.iter().find(|c| c.0.eq_ignore_ascii_case(&e.classname));
    let sorts = || SORTS.map(|(v, l)| (v.to_owned(), l.to_owned(), String::new())).to_vec();
    let set = |s: &mut EditorState, v: &str| s.set_of_selected(&[("classname", v)]);
    let sort = dropdown(s, k, "character-class".into(), "Archetype", known.map_or(e.classname.clone(), |c| c.1.to_owned()), Some(&e.classname), sorts, set, layer);
    who = who.child(labeled(k, "Archetype", "AI behavior class (pedestrians never enter combat)", sort));

    let now = feeling(e);
    let feelings = || FEELINGS.map(|(_, l, v)| (v.to_owned(), l.to_owned(), String::new())).to_vec();
    let shown = now.map_or_else(|| get(e, "player_reaction").to_owned(), |i| FEELINGS[i].1.to_owned());
    let set = |s: &mut EditorState, v: &str| s.set_of_selected(&[("player_reaction", v)]);
    let feels = dropdown(s, k, "character-feeling".into(), "Attitude", shown, now.map(|i| FEELINGS[i].2), feelings, set, layer);
    who = who.child(labeled(k, "Attitude", "Hostile NPCs attack on sight; friendly NPCs assist in combat", feels));
    for (about, label, help) in [("criminal", "On crime", "Reaction when the player commits a crime nearby"), ("supernatural", "On Discipline", "Reaction when the player uses Disciplines nearby")] {
        let now = ANSWERS[answer(e, about)];
        let set = move |s: &mut EditorState, v: &str| {
            let Some(a) = ANSWERS.iter().find(|a| a.0 == v) else { return };
            s.set_of_selected(&[(&format!("pl_{about}_flee"), a.2[0]), (&format!("pl_{about}_attack"), a.2[1])]);
        };
        let options = || ANSWERS.map(|a| (a.0.to_owned(), a.1.to_owned(), String::new())).to_vec();
        who = who.child(labeled(k, label, help, dropdown(s, k, format!("character-{about}"), label, now.1.to_owned(), Some(now.0), options, set, layer)));
    }

    // ---- fighting
    let stats = get(e, "stattemplate").to_owned();
    let sheets = s.catalog.as_deref().map(|c| &c.sheets);
    let sheet = sheets.and_then(|all| all.get(&stats));
    let shown = sheet.map_or_else(|| stats.clone(), |s| s.shown());
    let options = || {
        let all = crate::stat_window::grouped(s, "");
        all.into_iter().map(|(group, shown, name)| (name, shown, group.to_owned())).collect()
    };
    let set = |s: &mut EditorState, v: &str| s.set_of_selected(&[("stattemplate", v)]);
    let current = sheet.map_or(stats.as_str(), |s| s.name.as_str());
    let pick = dropdown(s, k, "character-stats".into(), "Stats", shown, Some(current), options, set, layer);
    let mut input = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).center_y().child(pick);
    if sheet.is_some() {
        let name = stats.clone();
        input = input.child(icon_button(k, "character-open-stats", &glyphs::ARROW_RIGHT, "Open stat template", move |s, _| s.open_sheet(&name)));
    }
    let mut fight = col().w_full().gap(4.0).child(labeled(k, "Stats", "Stat template (health, attributes, skills). Can be shared across NPCs", input));
    let short = match (sheets, sheet) {
        (Some(all), Some(sheet)) => hint(k, crate::stat_window::in_short(all, &sheet.name)),
        (Some(_), None) if !stats.is_empty() => hint(k, format!("Unknown stat template: {stats}")).color(k.c.warning.fg),
        _ => hint(k, "Default NPC stats."),
    };
    let own = Button::new("Duplicate stats…")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .help("Create a dedicated copy of this template for this NPC only")
        .on_press({
            let (from, ids) = (sheet.map_or("NPCGeneric", |s| s.name.as_str()).to_owned(), ids.clone());
            move |s: &mut EditorState, _: &mut Tx| s.new_sheet(&from, ids.clone())
        });
    fight = fight.child(row().w_full().gap(8.0).center_y().child(short.grow(1.0).min_w(0.0)).child(own.build(k).key("character-own-stats")));
    fight = fight.child(weapon_row(s, k, "Weapon", "Primary equipped weapon", "additionalequipment", e, layer));
    fight = fight.child(weapon_row(s, k, "Backup weapon", "Secondary weapon (e.g. melee at close range)", "alternateequipment", e, layer));

    // ---- talking
    let mut talk = col().w_full().gap(4.0).child(file_row(k, s, "Conversation", "Dialogue file (.dlg) used when talking to this NPC", "dialogname", FileKind::Dialogue, e, ids));
    let name = e.name.clone();
    let facts = &s.character;
    let words = match facts.goods {
        Some(0) => "Empty inventory".to_owned(),
        Some(1) => "1 item stocked".to_owned(),
        Some(n) => format!("{n} items stocked"),
        None => "None".to_owned(),
    };
    let button = Button::new(if facts.goods.is_some() { "Edit shop" } else { "Make merchant" })
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(name.is_empty())
        .on_press(move |s: &mut EditorState, _: &mut Tx| s.goods_of_character(&name));
    let shop = row()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .center_y()
        .px(6.0)
        .child(text(words).font(k.ty.small).color(if facts.goods.is_some() { k.c.text_base } else { k.c.text_faint }).truncate().grow(1.0).min_w(0.0))
        .child(button.build(k).key("character-shop"));
    talk = talk.child(labeled(k, "Shop", "Vendor inventory matched by this NPC's targetname", shop));
    if facts.goods.is_some() && !facts.opens {
        talk = talk.child(hint(k, "No dialogue line opens this shop yet. Add Actions > Open shop to a reply.").color(k.c.warning.fg));
    }

    let mut more = col().w_full().gap(6.0);
    for (key, label, help, opposite) in SWITCHES {
        let on = !matches!(get(e, key), "" | "0") != opposite;
        let toggle = Checkbox::new(on)
            .label(label)
            .hide_label()
            .description(label) // the smaller text, like the rest of the panel
            .on_toggle(move |s: &mut EditorState| s.set_of_selected(&[(key, if on == opposite { "1" } else { "0" })]))
            .build(k)
            .key(format!("character-{key}"));
        more = more.child(if help.is_empty() { toggle } else { toggle.help(help) });
    }
    col().w_full().gap(10.0).child(who).child(line(k)).child(fight).child(line(k)).child(talk).child(line(k)).child(more)
}

/// Whether a model is one that people of the game have.
pub fn is_person(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    ["models/character/npc/", "models/character/pc/"].iter().any(|p| path.starts_with(p)) && path.ends_with(".mdl")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_in_plain_words() {
        let mut e = SceneEntity::default();
        e.classname = "npc_VHumanCombatant".into();
        assert!(is_character(&e));
        assert_eq!((feeling(&e), answer(&e, "criminal")), (Some(1), 0));
        for (key, value) in [("player_reaction", "d_ht 10"), ("pl_criminal_flee", "-1"), ("pl_criminal_attack", "2"), ("pl_supernatural_flee", "1"), ("pl_supernatural_attack", "1")] {
            e.set(key, value);
        }
        assert_eq!((feeling(&e), answer(&e, "criminal"), answer(&e, "supernatural")), (Some(2), 2, 1));
        e.classname = "npc_VCameraSecurity".into();
        assert!(!is_character(&e));
        assert!(is_person("models/Character/NPC/a.mdl") && !is_person("models/character/monster/a.mdl"));
        let mut keys: Vec<_> = USUAL.iter().map(|u| u.0).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), USUAL.len());
    }
}
