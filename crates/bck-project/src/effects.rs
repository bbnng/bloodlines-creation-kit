//! What an item does for whoever wears or carries it: armor, better skills, worse ones.
//!
//! The game keeps these as named groups in `traiteffects000.txt`; an item names one for when it is
//! worn or in hand (`wield_effect`) and one for as long as it is carried (`equip_effect`). Saved
//! games know the groups by name. A group made here has its content as its name, so it never has to
//! change, and two items with the same bonuses share it.
//!
//! `Armor_Rating` also decides what the player looks like: the clan's outfit of that number, 0 to 5.

use std::collections::BTreeMap;

use bck_formats::keyvalues::Node;
use bck_vfs::VirtualFs;

use crate::data_files::{load_data, save_data};

const TABLE: &str = "vdata/system/traiteffects000.txt";
/// The game keeps 127 letters of a name.
const LONGEST: usize = 120;
pub const WORN: &str = "wield_effect";
pub const CARRIED: &str = "equip_effect";
pub const PROTECTION: &str = "Armor_Rating";

/// What can get better or worse, by the game's name, as the player knows it.
pub const TRAITS: [(&str, &str); 34] = [
    (PROTECTION, "Protection"),
    ("Soak_Pool", "Soaking damage"),
    ("Strength", "Strength"),
    ("Dexterity", "Dexterity"),
    ("Stamina", "Stamina"),
    ("Charisma", "Charisma"),
    ("Manipulation", "Manipulation"),
    ("Appearance", "Appearance"),
    ("Perception", "Perception"),
    ("Intelligence", "Intelligence"),
    ("Wits", "Wits"),
    ("Brawl", "Brawl"),
    ("Dodge", "Dodge"),
    ("Intimidation", "Intimidation"),
    ("Subterfuge", "Subterfuge"),
    ("Firearms", "Firearms"),
    ("Melee", "Melee"),
    ("Security", "Security"),
    ("Stealth", "Stealth"),
    ("Computer", "Computer"),
    ("Finance", "Finance"),
    ("Investigation", "Investigation"),
    ("Academics", "Scholarship"),
    ("Close_Combat_Brawl", "Unarmed combat"),
    ("Close_Combat_Melee", "Melee combat"),
    ("Defensive_Maneuvers", "Defense"),
    ("Intrusion", "Lockpicking"),
    ("Hacking", "Hacking"),
    ("Inspection", "Inspection"),
    ("Seduction", "Seduction"),
    ("Frenzy_Check_Mod", "Resisting frenzy"),
    ("Experience_Modifier", "Experience gained"),
    ("Thaumaturgy", "Thaumaturgy"),
    ("VampHeal_Type", "Healing"),
];

/// One change: what, and how the game writes it (`+2`, `Damage 140%`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    pub what: String,
    pub change: String,
}

impl Effect {
    pub fn new(what: &str, amount: i32) -> Self {
        Self { what: what.to_owned(), change: format!("{amount:+}") }
    }

    /// The points it adds or takes, if it is that simple.
    pub fn points(&self) -> Option<i32> {
        self.change.strip_prefix('+').unwrap_or(&self.change).parse().ok()
    }

    pub fn label(&self) -> String {
        trait_name(&self.what)
    }
}

pub fn trait_name(what: &str) -> String {
    TRAITS.iter().find(|t| t.0.eq_ignore_ascii_case(what)).map_or_else(|| what.replace('_', " "), |t| t.1.to_owned())
}

/// The effects of every group, by the group's name in small letters.
pub type Effects = BTreeMap<String, Vec<Effect>>;

fn groups(nodes: &[Node]) -> impl Iterator<Item = &Node> {
    let categories = nodes.iter().flat_map(Node::children).filter(|n| n.is_block() && n.named("TraitEffectCategory"));
    // the file has its categories in one outer block, or stands without it
    let bare = nodes.iter().filter(|n| n.is_block() && n.named("TraitEffectCategory"));
    categories.chain(bare).flat_map(Node::children).filter(|n| n.is_block() && n.named("TraitEffectGroup"))
}

/// What the groups of the game and its mods do.
pub fn known_effects(vfs: &VirtualFs) -> Effects {
    let mut out = Effects::new();
    for group in load_data(vfs, TABLE).iter().flat_map(|f| groups(f.nodes())) {
        let name = group.get("InternalName").unwrap_or_default().to_ascii_lowercase();
        let one = |n: &Node| Some(Effect { what: n.get("Trait")?.to_owned(), change: n.get("Modifier")?.to_owned() });
        out.entry(name).or_insert_with(|| group.children().iter().filter(|n| n.named("TraitEffect")).filter_map(one).collect());
    }
    out
}

/// The effects a name of ours stands for: `Item (Armor_Rating +2, Dexterity -1)`.
fn own_effects(name: &str) -> Option<Vec<Effect>> {
    let inner = name.trim().strip_prefix("Item (")?.strip_suffix(')')?;
    let known = |c: &str| ["Damage ", "Duration ", "BloodCost ", "Max ", "Value "].iter().any(|w| c.starts_with(w));
    let one = |part: &str| {
        let (what, change) = part.split_once(' ')?;
        let simple = change.starts_with(['+', '-']) && change[1..].parse::<u32>().is_ok();
        (simple || known(change)).then(|| Effect { what: what.to_owned(), change: change.to_owned() })
    };
    inner.split(", ").map(one).collect()
}

/// What an item's entry gives.
pub fn effects_of(name: &str, known: &Effects) -> Vec<Effect> {
    let name = name.trim();
    known.get(&name.to_ascii_lowercase()).cloned().or_else(|| own_effects(name)).unwrap_or_default()
}

/// The entry for these effects; `None` for none.
pub fn name_for(effects: &[Effect], known: &Effects) -> Result<Option<String>, String> {
    if effects.is_empty() {
        return Ok(None);
    }
    let parts: Vec<String> = effects.iter().map(|e| format!("{} {}", e.what, e.change)).collect();
    let name = format!("Item ({})", parts.join(", "));
    if own_effects(&name).as_deref() != Some(effects) {
        // it cannot be written as a name; then a group of the game has to have it
        let there = known.iter().find(|(_, v)| v.as_slice() == effects);
        return there.map(|t| Some(t.0.clone())).ok_or_else(|| "The game cannot keep this combination.".into());
    }
    if name.len() > LONGEST {
        return Err("The game has no room for more effects on one item.".into());
    }
    Ok(Some(name))
}

/// Puts the groups an item names into the mod, if nobody has them yet.
pub fn save_effects(vfs: &VirtualFs, item: &[Node], mod_folder: &str) -> Result<(), String> {
    let names = item.iter().filter(|n| n.is_block()).flat_map(|n| [n.get(WORN), n.get(CARRIED)]).flatten();
    let own: Vec<(&str, Vec<Effect>)> = names.filter_map(|n| Some((n.trim(), own_effects(n)?))).collect();
    if own.is_empty() {
        return Ok(());
    }
    let mut file = load_data(vfs, TABLE)?;
    for (name, effects) in own {
        if groups(file.nodes()).any(|g| g.get("InternalName").is_some_and(|n| n.trim().eq_ignore_ascii_case(name))) {
            continue;
        }
        let is_items = |n: &Node| n.is_block() && n.named("TraitEffectCategory") && n.get("InternalName").is_some_and(|n| n.eq_ignore_ascii_case("Item"));
        let place = file.nodes().iter().enumerate().find_map(|(i, n)| {
            if is_items(n) { Some(vec![i]) } else { Some(vec![i, n.children().iter().position(is_items)?]) }
        });
        let place = place.ok_or("The game's list of effects has no part for items.")?;
        let mut entries = vec![Node::text("InternalName", name)];
        entries.extend(effects.iter().map(|e| Node::block("TraitEffect", vec![Node::text("Trait", e.what.as_str()), Node::text("Modifier", e.change.as_str())])));
        file.add(&place, Node::block("TraitEffectGroup", entries))?;
    }
    if file.is_changed() { save_data(vfs, TABLE, &mut file, mod_folder).map(drop) } else { Ok(()) }
}

/// The player's models for a protection, a man's and a woman's, of the first clan that has them.
pub fn worn_models(vfs: &VirtualFs, protection: i32) -> Option<[String; 2]> {
    let file = load_data(vfs, "vdata/system/clandoc000.txt").ok()?;
    let n = protection.clamp(0, 5);
    let mut clans = file.nodes().iter().flat_map(Node::children).filter(|c| c.named("ClanData"));
    clans.find_map(|clan| {
        let model = |sex: &str| clan.children().iter().find_map(|part| part.get(&format!("{sex}_Body{n}"))).map(|m| m.replace('\\', "/"));
        Some([model("M")?, model("F")?])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FILE: &str = "TraitEffectTables\n{\n\tTraitEffectCategory\n\t{\n\t\t\"InternalName\" \"Clan\"\n\t}\n\tTraitEffectCategory\n\t{\n\t\t\"InternalName\" \"Item\"\n\t\t\"Name\" \"Item\"\n\t\tTraitEffectGroup\n\t\t{\n\t\t\t\"InternalName\" \"Item (Heavy Cloth)\"\n\t\t\tTraitEffect { \"Trait\" \"Armor_Rating\" \"Modifier\" \"+1\" }\n\t\t}\n\t}\n}\n";

    #[test]
    fn names_say_what_they_do() {
        let all = vec![Effect::new(PROTECTION, 2), Effect::new("Dexterity", -1), Effect { what: "Thaumaturgy".into(), change: "Damage 140%".into() }];
        let name = name_for(&all, &Effects::new()).unwrap().unwrap();
        assert_eq!(name, "Item (Armor_Rating +2, Dexterity -1, Thaumaturgy Damage 140%)");
        assert_eq!(effects_of(&name, &Effects::new()), all);
        assert_eq!(all.iter().map(Effect::points).collect::<Vec<_>>(), [Some(2), Some(-1), None]);
        assert_eq!((all[0].label(), trait_name("Sneaking_Up")), ("Protection".into(), "Sneaking Up".into()));
        for of_the_game in ["Item (Heavy Cloth)", "Item (Soak Pool)", "Item (Occult Blood Buff)", "", "Item ()"] {
            assert!(own_effects(of_the_game).is_none(), "{of_the_game}");
        }
        assert_eq!(name_for(&[], &Effects::new()), Ok(None));
        let many: Vec<Effect> = TRAITS.iter().map(|t| Effect::new(t.0, 1)).collect();
        assert!(name_for(&many, &Effects::new()).is_err());
    }

    #[test]
    fn groups_are_saved_once() {
        let root = std::env::temp_dir().join(format!("bck-effects-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Vampire/vdata/system")).unwrap();
        fs::write(root.join("Vampire").join(TABLE), FILE).unwrap();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let name = "Item (Armor_Rating +4, Wits -1)";
        let item = |worn: &str| vec![Node::block("WeaponData", vec![Node::text(WORN, worn), Node::text(CARRIED, "Item (Heavy Cloth)")])];
        save_effects(&vfs, &item("Item (Heavy Cloth)"), "m").unwrap();
        let merge = bck_vfs::blse_mods_dir(&root).join("m/blse/merge").join(TABLE);
        assert!(!merge.exists());
        save_effects(&vfs, &item(name), "m").unwrap();
        let first = fs::read_to_string(&merge).unwrap();
        save_effects(&vfs, &item(name), "m").unwrap();
        assert_eq!(first, fs::read_to_string(&merge).unwrap());
        let known = known_effects(&vfs);
        assert_eq!(known[&name.to_ascii_lowercase()], [Effect::new(PROTECTION, 4), Effect::new("Wits", -1)]);
        assert_eq!(known["item (heavy cloth)"], [Effect::new(PROTECTION, 1)]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[ignore = "needs the game"]
    fn real_effects() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let known = known_effects(&vfs);
        for (name, effects) in known.iter().filter(|(n, _)| n.starts_with("item")) {
            println!("{name}: {:?}", effects.iter().map(|e| format!("{} {}", e.label(), e.change)).collect::<Vec<_>>());
        }
        assert_eq!(effects_of("Item (Light Leather)", &known), [Effect::new(PROTECTION, 2), Effect::new("Dexterity", -1)]);
        for n in 0..6 {
            println!("{:?}", worn_models(&vfs, n).unwrap());
        }
    }
}
