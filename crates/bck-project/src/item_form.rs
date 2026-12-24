//! Items in plain words: what sort of thing one is, which of its values a person wants to change,
//! and what each of them means.
//!
//! How the game uses them (vampire.dll): a hit is worth `BaseLethality` plus the wielder's skill
//! minus `SkillRequirement`; what the target soaks is taken off, and the rest counts times the first
//! number of `Dmg`. It reads `weight` and the buckets, but nothing in it asks for them.

use bck_formats::keyvalues::Node;

use crate::data_files::DataFile;
use crate::quests::{shown, stored};

/// The sorts of items, in the order of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemKind {
    Melee,
    Gun,
    Thrown,
    Armor,
    Blood,
    Occult,
    Book,
    Key,
    Other,
    Hidden,
}

impl ItemKind {
    pub const ALL: [Self; 10] = [
        Self::Melee,
        Self::Gun,
        Self::Thrown,
        Self::Armor,
        Self::Blood,
        Self::Occult,
        Self::Book,
        Self::Key,
        Self::Other,
        Self::Hidden,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Melee => "Melee weapons",
            Self::Gun => "Guns",
            Self::Thrown => "Thrown weapons",
            Self::Armor => "Armor",
            Self::Blood => "Blood",
            Self::Occult => "Occult items",
            Self::Book => "Books that teach",
            Self::Key => "Keys",
            Self::Other => "Everything else",
            Self::Hidden => "Attacks of creatures",
        }
    }

    pub fn of(class: &str, nodes: &[Node]) -> Self {
        let item = nodes.iter().find(|n| n.is_block());
        let get = |key: &str| item.and_then(|n| n.get(key)).unwrap_or_default();
        let sort = get("item_type").to_ascii_lowercase();
        match sort.as_str() {
            _ if class.starts_with("item_k_") => Self::Key,
            s if s.contains("hidden") || class.starts_with("item_d_") => Self::Hidden,
            "weapon_melee" => Self::Melee,
            "weapon_firearm" => Self::Gun,
            "weapon_thrown" => Self::Thrown,
            "armor" => Self::Armor,
            "bloodpack" => Self::Blood,
            _ if !get("upgrade_ability").is_empty() => Self::Book,
            _ if !get("occult_power").is_empty() => Self::Occult,
            _ => Self::Other,
        }
    }

    pub fn is_weapon(self) -> bool {
        matches!(self, Self::Melee | Self::Gun | Self::Thrown | Self::Hidden)
    }
}

/// How a value is entered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Line,
    Text,
    /// A whole number up to this.
    Whole(u32),
    Decimal,
    Switch,
    Model,
    /// A picture under `materials/`, without its ending.
    Picture,
    Choice(&'static [(&'static str, &'static str)]),
}

/// The part of an item a value belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Item,
    /// One of its attacks, counted from 0.
    Attack(usize),
    Ammo,
    Looks,
}

#[derive(Debug)]
pub struct Field {
    /// Its name for assistants.
    pub id: &'static str,
    key: &'static str,
    /// Which word of the entry it is, if the entry holds several.
    word: Option<usize>,
    pub label: &'static str,
    pub help: &'static str,
    pub input: Input,
    /// What the game takes if the file says nothing.
    pub usual: &'static str,
    /// Shown for these sorts even if the file has none.
    always: &'static [ItemKind],
}

const EVERY: &[ItemKind] = &ItemKind::ALL;
const NONE: &[ItemKind] = &[];
const NOT_WORN: &[ItemKind] = &[ItemKind::Melee, ItemKind::Gun, ItemKind::Thrown, ItemKind::Blood, ItemKind::Occult, ItemKind::Book, ItemKind::Key, ItemKind::Other];
const HARMS: &[(&str, &str)] = &[("Bashing", "Blunt"), ("Lethal", "Lethal"), ("Aggravated", "Aggravated")];
const GRADES: &[(&str, &str)] = &[("low", "Low"), ("mid", "Middle"), ("high", "High")];
const TAUGHT: &[(&str, &str)] = &[
    ("brawl", "Brawl"),
    ("computer", "Computer"),
    ("dodge", "Dodge"),
    ("finance", "Finance"),
    ("firearms", "Firearms"),
    ("melee", "Melee"),
    ("security", "Security"),
    ("stealth", "Stealth"),
];

const fn field(id: &'static str, key: &'static str, label: &'static str, input: Input, usual: &'static str, always: &'static [ItemKind], help: &'static str) -> Field {
    Field { id, key, word: None, label, help, input, usual, always }
}

const fn word(n: usize, f: Field) -> Field {
    Field { word: Some(n), ..f }
}

use Input::*;

static ITEM: [Field; 11] = [
    field("name", "printname", "Name", Line, "", EVERY, "What the player reads"),
    field("description", "description", "Description", Text, "", EVERY, "The text in the inventory"),
    field("price", "item_worth", "Price", Whole(999_999), "0", EVERY, "In dollars. Merchants ask for more or less, by how well the player haggles"),
    field("sells_for", "player_sell", "Merchants pay", Whole(999_999), "", EVERY, "In dollars, before haggling. Empty: the same as the price"),
    field("teaches", "upgrade_ability", "Teaches", Choice(TAUGHT), "", NONE, "The ability that reading it raises"),
    field("research", "knowledge_min", "Research it takes", Whole(10), "0", NONE, "The player's Research has to be this high to learn from it"),
    field("grade", "grade", "Grade", Choice(GRADES), "", NONE, "As the game calls its books"),
    field("blood", "bloodpoints_restored", "Blood it gives", Whole(15), "1", &[ItemKind::Blood], "Blood points for drinking it"),
    field("can_drop", "is_droppable", "Can be dropped and sold", Switch, "1", EVERY, "Without it the player cannot get rid of it"),
    field("stacks", "is_stackable", "Several in one place", Switch, "0", EVERY, "In the inventory they share one place, with a number on it"),
    field("most", "stack_limit", "At most", Whole(999), "10", NONE, "So many of them share one place"),
];

static ATTACK: [Field; 8] = [
    field("power", "BaseLethality", "Power", Whole(999), "5", EVERY, "How hard it hits. The skill of whoever uses it counts on top, what the target soaks is taken off"),
    word(0, field("damage", "Dmg", "Damage per point", Whole(999), "", EVERY, "What gets through is multiplied by this")),
    word(1, field("harm", "Dmg", "Kind of harm", Choice(HARMS), "", EVERY, "Blunt harm is easiest to soak, aggravated harm the hardest: fire, claws, the sun")),
    field("skill", "SkillRequirement", "Skill it takes", Whole(99), "1", EVERY, "Each point of combat skill above it makes the attack one stronger, each point below one weaker"),
    field("seconds", "Attack_Rate", "Seconds between attacks", Decimal, "1", EVERY, "A smaller number is faster"),
    field("spread", "SpreadAngle", "Spread", Decimal, "3", &[ItemKind::Gun], "In degrees: how far shots go astray"),
    field("range", "Range", "Range", Whole(9999), "0", &[ItemKind::Gun], "Pistols have 20 to 35, rifles 200"),
    field("crime", "CriminalLevel", "How much the police mind", Whole(5), "0", EVERY, "From 0, not at all, to 5"),
];

static AMMO: [Field; 6] = [
    field("ammo_name", "ammoprintname", "Name", Line, "", EVERY, "What the player reads"),
    field("ammo_description", "ammodescription", "Description", Text, "", EVERY, "The text in the inventory"),
    field("ammo_price", "ammo_worth", "Price", Whole(99_999), "123", EVERY, "In dollars, for one magazine"),
    field("ammo_size", "Size", "Shots in a magazine", Whole(999), "0", EVERY, "Then it has to be reloaded"),
    field("ammo_reload", "ReloadTime", "Seconds to reload", Decimal, "", EVERY, ""),
    field("ammo_model", "ammoinfomodel", "Model", Model, "", EVERY, "How a magazine looks in the inventory"),
];

static LOOKS: [Field; 6] = [
    field("model_inventory", "infomodel", "In the inventory", Model, "", EVERY, "The model that turns beside the description"),
    field("model_ground", "playermodel", "Lying around", Model, "", NOT_WORN, "The model in the world, before someone picks it up"),
    field("model_man", "wieldmodel_m", "In a man's hand", Model, "", &[ItemKind::Melee, ItemKind::Gun, ItemKind::Thrown], "What others see"),
    field("model_woman", "wieldmodel_f", "In a woman's hand", Model, "", &[ItemKind::Melee, ItemKind::Gun, ItemKind::Thrown], "What others see"),
    field("model_first_person", "viewmodel", "Through the player's eyes", Model, "", &[ItemKind::Gun], "Hands and gun in first person. It needs its own animations"),
    field("picture", "file", "Picture in lists", Picture, "", NONE, "The small picture in the inventory and at merchants"),
];

/// Every value there can be, those of attacks marked.
pub static FIELDS: [(bool, &[Field]); 4] = [(false, &ITEM), (true, &ATTACK), (false, &AMMO), (false, &LOOKS)];

/// A value of an item and where it is in the file.
#[derive(Debug, Clone)]
pub struct Slot {
    pub part: Part,
    pub field: &'static Field,
    block: Vec<usize>,
}

fn block_of(nodes: &[Node], from: &[usize], key: &str) -> Vec<Vec<usize>> {
    let children = from.iter().fold(Some(nodes), |n, i| n?.get(*i).map(Node::children)).unwrap_or_default();
    children.iter().enumerate().filter(|(_, n)| n.is_block() && n.named(key)).map(|(i, _)| [from, &[i]].concat()).collect()
}

/// Whether the attack hurts by itself; others only switch the weapon over or zoom.
fn hurts(attack: &Node) -> bool {
    attack.get("Dmg").is_some_and(|d| !d.trim().is_empty())
}

/// Whether a model is the game's one without anything in it.
pub fn is_nothing(model: &str) -> bool {
    model.trim().to_ascii_lowercase().ends_with("w_null.mdl")
}

/// The values worth changing on this item, part by part.
pub fn slots(kind: ItemKind, file: &DataFile) -> Vec<Slot> {
    let nodes = file.nodes();
    let Some(item) = nodes.iter().position(Node::is_block) else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |part: Part, fields: &'static [Field], block: &[usize], all: bool| {
        // some values are there and say nothing: a range of 0, a model without anything in it
        let says = |f: &Field, v: &str| match f.input {
            Model => !v.trim().is_empty() && !is_nothing(v),
            _ => f.id != "range" || v.trim() != "0",
        };
        let has = |f: &Field| file.at(block).and_then(|b| b.get(f.key)).is_some_and(|v| says(f, v));
        let wanted = fields.iter().filter(|f| has(f) || (all && f.always.contains(&kind)));
        out.extend(wanted.map(|field| Slot { part, field, block: block.to_vec() }));
    };
    add(Part::Item, &ITEM, &[item], true);
    let attacks = block_of(nodes, &[item], "Activation");
    for (n, block) in attacks.iter().filter(|b| file.at(b).is_some_and(hurts)).enumerate() {
        add(Part::Attack(n), &ATTACK, block, true);
    }
    if let Some(block) = block_of(nodes, &[item], "Magazine").first().filter(|_| matches!(kind, ItemKind::Gun | ItemKind::Thrown)) {
        add(Part::Ammo, &AMMO, block, false);
    }
    add(Part::Looks, &LOOKS, &[item], true);
    let picture = ["SpriteData", "weapon", "640"].iter().try_fold(vec![item], |at, key| block_of(nodes, &at, key).into_iter().next());
    if let Some(block) = picture {
        add(Part::Looks, &LOOKS, &block, false);
    }
    // without places that are shared nobody asks how many fit
    let stacks = out.iter().find(|s| s.field.id == "stacks").is_some_and(|s| s.value(file) == "1");
    match out.iter().position(|s| s.field.id == "most") {
        Some(at) if !stacks => drop(out.remove(at)),
        None if stacks => {
            let at = out.iter().position(|s| s.field.id == "stacks").map_or(0, |i| i + 1);
            let most = ITEM.iter().find(|f| f.id == "most");
            out.extend(most.map(|field| Slot { part: Part::Item, field, block: vec![item] }));
            out[at..].rotate_right(1);
        }
        _ => {}
    }
    out
}

/// What an attack is called: the first, the second, or the one behind a switch.
pub fn attack_name(file: &DataFile, slot: &Slot) -> &'static str {
    let tag = file.at(&slot.block).and_then(|b| b.get("Tag")).unwrap_or_default().to_ascii_lowercase();
    match (slot.part, tag.as_str()) {
        (_, "secondary") => "Second attack",
        (_, "throw") => "Thrown",
        (_, "roll") => "Rolled",
        (_, t) if t.contains("mode2") => "Other mode",
        (Part::Attack(0), _) => "Attack",
        _ => "Another attack",
    }
}

impl Slot {
    /// The value as a person reads it; empty if the file does not say.
    pub fn value(&self, file: &DataFile) -> String {
        let whole = file.at(&self.block).and_then(|b| b.get(self.field.key)).unwrap_or_default();
        match (self.field.word, self.field.input) {
            (Some(n), _) => whole.split_whitespace().nth(n).unwrap_or_default().to_owned(),
            (_, Line) => shown(whole),
            (_, Text) => shown(whole).replace('\r', ""),
            (_, Model | Picture) => whole.trim().replace('\\', "/"),
            _ => whole.trim().to_owned(),
        }
    }

    /// The part of its texture that a picture uses, from the left upper corner.
    pub fn picture_size(&self, file: &DataFile) -> Option<[u32; 2]> {
        let side = |key: &str| file.at(&self.block)?.get(key)?.trim().parse().ok();
        Some([side("width")?, side("height")?])
    }

    /// Why this cannot be the value, if so.
    pub fn problem(&self, value: &str) -> Option<String> {
        let value = value.trim();
        if value.is_empty() {
            return self.field.word.map(|_| "It cannot be empty.".to_owned());
        }
        match self.field.input {
            Whole(_) if value == "-1" => None, // the game has it on things nobody trades
            Whole(most) => value.parse::<u32>().map_or(true, |v| v > most).then(|| format!("A whole number from 0 to {most}.")),
            Decimal => value.parse::<f32>().map_or(true, |v| !(0.0..10_000.0).contains(&v)).then(|| "A number like 1.5.".to_owned()),
            Switch => (!matches!(value, "0" | "1")).then(|| "0 or 1.".to_owned()),
            Choice(list) => (!list.iter().any(|c| c.0.eq_ignore_ascii_case(value))).then(|| {
                format!("One of {}.", list.iter().map(|c| c.0).collect::<Vec<_>>().join(", "))
            }),
            Model => (!value.to_ascii_lowercase().ends_with(".mdl")).then(|| "A file like models/x.mdl.".to_owned()),
            Line | Text | Picture => None,
        }
    }

    /// Writes the value. An empty one takes the entry out, so that the game's usual value counts.
    pub fn set(&self, file: &mut DataFile, value: &str) -> Result<(), String> {
        if let Some(problem) = self.problem(value) {
            return Err(problem);
        }
        let key = self.field.key;
        if let Some(n) = self.field.word {
            let old = file.at(&self.block).and_then(|b| b.get(key)).unwrap_or_default();
            let mut words: Vec<&str> = old.split_whitespace().collect();
            *words.get_mut(n).ok_or("The attack does not say what it does.")? = value.trim();
            return file.set(&self.block, key, Some(&words.join(" ")));
        }
        let value = match self.field.input {
            Line => stored(value),
            // letters and notes have lines of their own
            Text => {
                let text = value.replace("\\\"", "\"").replace('\r', "").replace('\n', "\r\n");
                text.trim_end_matches('\\').replace('"', "\\\"")
            }
            _ => value.trim().to_owned(),
        };
        if self.field.id == "ammo_size" {
            // a found gun is full, and stays so
            let old = self.value(file);
            for same in ["Default_Size", "Dropped_Ammo"] {
                if file.at(&self.block).and_then(|b| b.get(same)).is_some_and(|v| v.trim() == old) {
                    file.set(&self.block, same, Some(&value))?;
                }
            }
        }
        let keep = matches!(self.field.input, Line | Text | Model | Picture);
        file.set(&self.block, key, (keep || !value.is_empty()).then_some(&value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_files::load_data;
    use bck_vfs::VirtualFs;

    fn file(text: &str) -> DataFile {
        let mut f = DataFile::default();
        f.set_text(text.to_owned()).unwrap();
        f
    }

    const SWORD: &str = r#"WeaponData
{
	"printname" "A \"good\" sword"
	"item_type" "weapon_melee"
	"item_worth" "20"
	"infomodel" "models\a\i.mdl"
	Activation { "Tag" "Primary" "BaseLethality" "9" "Dmg" "2 Lethal Close_Combat_Melee DMG_SLASH" }
	Activation { "Tag" "PrimaryMode2" "Type" "Toggle_Primary_Mode" }
	Activation { "Tag" "Secondary" "Dmg" "3 Bashing Close_Combat_Melee" }
	Magazine { "Size" "6" "Default_Size" "6" "Dropped_Ammo" "2" "ammo_worth" "4" }
}
"#;

    #[test]
    fn values_are_read_and_written() {
        let mut f = file(SWORD);
        let kind = ItemKind::of("item_w_x", f.nodes());
        assert_eq!(kind, ItemKind::Melee);
        let find = |f: &DataFile, kind, part, id: &str| slots(kind, f).into_iter().find(|s| s.part == part && s.field.id == id);
        let name = find(&f, kind, Part::Item, "name").unwrap();
        assert_eq!(name.value(&f), "A \"good\" sword");
        let about = find(&f, kind, Part::Item, "description").unwrap();
        about.set(&mut f, "Dear \"V\",\n\n\tbye\\").unwrap();
        assert_eq!(about.value(&f), "Dear \"V\",\n\n\tbye");
        name.set(&mut f, "\"Best\"").unwrap();
        assert!(f.text().contains(r#""printname" "\"Best\"""#));
        assert_eq!(find(&f, kind, Part::Looks, "model_inventory").unwrap().value(&f), "models/a/i.mdl");

        // the block that only switches is no attack
        let second = find(&f, kind, Part::Attack(1), "harm").unwrap();
        assert_eq!((second.value(&f), attack_name(&f, &second)), ("Bashing".into(), "Second attack"));
        second.set(&mut f, "Aggravated").unwrap();
        assert!(f.text().contains("3 Aggravated Close_Combat_Melee") && second.set(&mut f, "").is_err() && second.set(&mut f, "Bad").is_err());
        assert!(find(&f, kind, Part::Attack(2), "power").is_none());

        let price = find(&f, kind, Part::Item, "price").unwrap();
        assert!(price.set(&mut f, "-2").is_err() && price.set(&mut f, "2.5").is_err());
        price.set(&mut f, "").unwrap();
        assert!(!f.text().contains("item_worth"));

        // how many share a place is asked once they do
        assert!(find(&f, kind, Part::Item, "most").is_none());
        find(&f, kind, Part::Item, "stacks").unwrap().set(&mut f, "1").unwrap();
        let ids: Vec<_> = slots(kind, &f).iter().take(7).map(|s| s.field.id).collect();
        assert_eq!(ids[5..], ["stacks", "most"]);

        let size = find(&f, ItemKind::Gun, Part::Ammo, "ammo_size").unwrap();
        size.set(&mut f, "9").unwrap();
        assert!(f.text().contains(r#""Size" "9" "Default_Size" "9" "Dropped_Ammo" "2""#));
    }

    #[test]
    #[ignore = "needs the game"]
    fn real_items() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let mut kinds = std::collections::BTreeMap::new();
        let mut written = 0;
        for path in vfs.entries().map(|e| e.path.clone()).collect::<Vec<_>>() {
            let Some(class) = crate::items::item_class_of(&path) else { continue };
            let file = load_data(&vfs, &path).unwrap();
            let kind = ItemKind::of(&class, file.nodes());
            kinds.entry(kind).or_insert_with(Vec::new).push(class.clone());
            for slot in slots(kind, &file) {
                let value = slot.value(&file);
                if let Some(p) = slot.problem(&value).filter(|_| !value.is_empty()) {
                    println!("{class} {}: {value:?} {p}", slot.field.id);
                }
                // writing back what is there changes nothing that is read
                let mut copy = file.clone();
                if !value.is_empty() && slot.set(&mut copy, &value).is_ok() {
                    assert_eq!(slot.value(&copy), value, "{class} {}", slot.field.id);
                    assert_eq!(slots(kind, &copy).len(), slots(kind, &file).len());
                    written += 1;
                }
            }
        }
        println!("{written} values written back");
        for (kind, classes) in kinds {
            println!("{}: {} ({})", kind.label(), classes.len(), classes.join(" "));
        }
        assert!(written > 1000);
    }
}
