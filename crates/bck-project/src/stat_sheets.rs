//! The stats of characters: sheets that a character in a map names as its `stattemplate`.
//!
//! What the game does with them (vampire.dll): it reads every `vdata/system/npctemplate*.txt`, and
//! the first sheet with a name counts. A sheet takes what it does not say from its parent, apart from
//! a few things; a parent that is not read yet by then ends the game with an error, and the order of
//! the files is not ours to choose. So a sheet made here has no parent, and says everything itself.

use bck_formats::keyvalues::Node;
use bck_vfs::VirtualFs;

use crate::data_files::{DataFile, load_data};

/// The sorts of sheets, in the order of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SheetKind {
    Person,
    Vampire,
    Creature,
}

impl SheetKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Person => "Humans",
            Self::Vampire => "Vampires",
            Self::Creature => "Creatures",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub path: String,
    node: Node,
}

/// All sheets, in the order the game finds them.
#[derive(Debug, Default, Clone)]
pub struct Sheets(Vec<Sheet>);

impl Sheet {
    /// The name in words: `SOC_eliteGuard` -> `SOC elite Guard`.
    pub fn shown(&self) -> String {
        let mut out = String::new();
        let mut rest = self.name.chars().peekable();
        while let Some(c) = rest.next() {
            let word_after = out.ends_with(|l: char| l.is_ascii_uppercase()) && rest.peek().is_some_and(char::is_ascii_lowercase);
            if c.is_ascii_uppercase() && (word_after || out.ends_with(|l: char| l.is_ascii_lowercase())) {
                out.push(' ');
            }
            out.push(if c == '_' { ' ' } else { c });
        }
        out
    }
}

/// What a sheet does not get from its parent.
const OWN: [&str; 5] = ["Clan", "M_Body", "F_Body", "Gender", "DamageFilterFlame"];
const BLOCKS: [&str; 6] = ["General", "Attributes", "Abilities", "Disciplines", "Numina", "Reactions"];
/// Longer than any line of parents.
const DEEPEST: usize = 16;

pub fn is_sheet_file(vfs_path: &str) -> bool {
    let path = vfs_path.to_ascii_lowercase();
    path.strip_prefix("vdata/system/npctemplate").is_some_and(|p| p.ends_with(".txt") && !p.contains('/'))
}

fn block<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.children().iter().find(|n| n.is_block() && n.named(name))
}

fn text_of<'a>(node: &'a Node, name: &str) -> &'a str {
    block(node, "Text").and_then(|t| t.get(name)).unwrap_or_default().trim()
}

/// The sheets of a file, each with its place.
pub fn sheets_in(nodes: &[Node]) -> impl Iterator<Item = ([usize; 2], &str, &Node)> {
    let tables = nodes.iter().enumerate().filter(|(_, n)| n.is_block() && n.named("ClanDataTables"));
    tables.flat_map(|(i, t)| {
        let sheets = t.children().iter().enumerate().filter(|(_, n)| n.is_block() && n.named("ClanData"));
        sheets.map(move |(j, n)| ([i, j], text_of(n, "TemplateName"), n)).filter(|s| !s.1.is_empty())
    })
}

impl Sheets {
    pub fn read(vfs: &VirtualFs) -> Self {
        let mut out = Self::default();
        for path in vfs.entries().map(|e| e.path.as_str()).filter(|p| is_sheet_file(p)) {
            if let Ok(file) = load_data(vfs, path) {
                out.set_file(path, file.nodes());
            }
        }
        out
    }

    /// Takes over the sheets of one file.
    pub fn set_file(&mut self, path: &str, nodes: &[Node]) {
        self.0.retain(|s| !s.path.eq_ignore_ascii_case(path));
        self.0.extend(sheets_in(nodes).map(|(_, name, node)| Sheet { name: name.to_owned(), path: path.to_owned(), node: node.clone() }));
        self.0.sort_by_key(|s| s.path.to_ascii_lowercase()); // stable: the order in a file stays
    }

    pub fn iter(&self) -> impl Iterator<Item = &Sheet> {
        self.0.iter()
    }

    pub fn get(&self, name: &str) -> Option<&Sheet> {
        self.0.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim()))
    }

    /// The sheet and those it takes the rest from.
    fn line<'a>(&'a self, node: &'a Node) -> impl Iterator<Item = &'a Node> {
        let up = |n: &&'a Node| self.get(text_of(n, "ParentTemplateName")).map(|s| &s.node);
        std::iter::successors(Some(node), up).take(DEEPEST)
    }

    /// How far up the line of parents the game looks for a value.
    fn reach(&self, node: &Node, key: &str) -> usize {
        // half the blows count for vampires, whatever their parent says
        let bashing = key.eq_ignore_ascii_case("DamageFilterBashing") && self.is_on(node, "Kindred");
        if bashing || OWN.iter().any(|o| o.eq_ignore_ascii_case(key)) { 1 } else { DEEPEST }
    }

    /// What the game reads for a value, if any sheet in the line says something.
    fn found<'a>(&'a self, node: &'a Node, part: &str, key: &str) -> Option<&'a str> {
        self.line(node).take(self.reach(node, key)).find_map(|s| Some(block(s, part)?.get(key)?.trim()))
    }

    fn is_on(&self, node: &Node, key: &str) -> bool {
        self.found(node, "General", key).is_some_and(|v| v.parse::<f32>().is_ok_and(|v| v != 0.0))
    }

    fn kind(&self, node: &Node) -> SheetKind {
        match () {
            () if self.is_on(node, "Kindred") => SheetKind::Vampire,
            () if self.is_on(node, "Supernatural") => SheetKind::Creature,
            () => SheetKind::Person,
        }
    }

    pub fn kind_of(&self, sheet: &Sheet) -> SheetKind {
        self.kind(&sheet.node)
    }

    /// A value as the game reads it for a named sheet, or its usual one.
    pub fn value(&self, name: &str, field: &str) -> Option<String> {
        let field = FIELDS.iter().find(|f| f.id == field)?;
        let node = &self.get(name)?.node;
        Some(self.found(node, field.block, field.key).map_or_else(|| self.usual(node, field), str::to_owned))
    }

    fn usual(&self, node: &Node, field: &Field) -> String {
        match field.id {
            "blunt" if self.is_on(node, "Kindred") => "0.5".into(),
            // fire counts as the worst harm does
            "fire" => self.found(node, "General", "DamageFilterAggravated").unwrap_or("1").to_owned(),
            _ => field.usual.into(),
        }
    }

    /// What counts if the sheet itself says nothing.
    pub fn otherwise(&self, node: &Node, field: &Field) -> String {
        let parents = self.line(node).take(self.reach(node, field.key)).skip(1);
        let theirs = parents.into_iter().find_map(|s| block(s, field.block)?.get(field.key));
        theirs.map_or_else(|| self.usual(node, field), |v| v.trim().to_owned())
    }

    /// The sheet under another name, with everything its parents add to it.
    fn copy(&self, from: &Sheet, name: &str) -> Node {
        let text = [("TemplateName", name), ("ParentTemplateName", ""), ("Name", text_of(&from.node, "Name")), ("Description", "")];
        let mut out = vec![Node::block("Text", text.map(|(k, v)| Node::text(k, v)).to_vec())];
        // the game reads only one of these two
        let powers = if self.line(&from.node).any(|s| block(s, "Disciplines").is_some()) { "Numina" } else { "Disciplines" };
        for part in BLOCKS.into_iter().filter(|p| *p != powers) {
            let mut all: Vec<Node> = Vec::new();
            for (n, sheet) in self.line(&from.node).enumerate() {
                for entry in block(sheet, part).map(Node::children).unwrap_or_default() {
                    let theirs = n > 0 && (part == "General" && self.found(&from.node, part, &entry.key).is_none());
                    if !theirs && !all.iter().any(|a| a.named(&entry.key)) {
                        all.push(entry.clone());
                    }
                }
            }
            if !all.is_empty() {
                out.push(Node::block(part, all));
            }
        }
        Node::block("ClanData", out)
    }
}

// ------------------------------------------------------------------------------ the values

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// A whole number up to this.
    Whole(u32),
    Decimal,
    Switch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Body,
    Combat,
    Mind,
    Skills,
    Nature,
    Harm,
    Powers,
}

impl Part {
    pub const ALL: [Self; 7] = [Self::Body, Self::Combat, Self::Mind, Self::Skills, Self::Harm, Self::Powers, Self::Nature];

    pub fn label(self) -> &'static str {
        match self {
            Self::Body => "Physical",
            Self::Combat => "Combat",
            Self::Mind => "Mental & Social",
            Self::Skills => "Skills",
            Self::Nature => "Flags",
            Self::Harm => "Damage multipliers",
            Self::Powers => "Disciplines",
        }
    }
}

#[derive(Debug)]
pub struct Field {
    /// Its name for assistants.
    pub id: &'static str,
    block: &'static str,
    key: &'static str,
    pub part: Part,
    pub label: &'static str,
    pub help: &'static str,
    pub amount: Amount,
    /// What the game takes if no sheet says anything.
    usual: &'static str,
}

const fn attribute(id: &'static str, key: &'static str, part: Part, label: &'static str, usual: &'static str, help: &'static str) -> Field {
    Field { id, block: "Attributes", key, part, label, help, amount: Amount::Whole(99), usual }
}

const fn ability(id: &'static str, key: &'static str, part: Part, label: &'static str, help: &'static str) -> Field {
    Field { id, block: "Abilities", key, part, label, help, amount: Amount::Whole(99), usual: "0" }
}

const fn nature(id: &'static str, key: &'static str, label: &'static str, help: &'static str) -> Field {
    Field { id, block: "General", key, part: Part::Nature, label, help, amount: Amount::Switch, usual: "0" }
}

const fn harm(id: &'static str, key: &'static str, label: &'static str, help: &'static str) -> Field {
    Field { id, block: "General", key, part: Part::Harm, label, help, amount: Amount::Decimal, usual: "1" }
}

const fn power(id: &'static str, key: &'static str) -> Field {
    Field { id, block: "Disciplines", key, part: Part::Powers, label: key, help: "Discipline level (0-5)", amount: Amount::Whole(5), usual: "0" }
}

pub static FIELDS: [Field; 45] = [
    Field { amount: Amount::Whole(99_999), ..attribute("health", "Max_Health", Part::Body, "Health", "100", "Typical values: civilians 20-50, thugs 60, guards 100, bosses 200-1400") },
    attribute("protection", "Armor_Rating", Part::Body, "Armor", "0", "Soaks bashing and lethal damage (thugs 0, police 2, top armor 5)"),
    attribute("strength", "Strength", Part::Body, "Strength", "1", "Adds to unarmed and melee damage"),
    attribute("dexterity", "Dexterity", Part::Body, "Dexterity", "1", ""),
    attribute("stamina", "Stamina", Part::Body, "Stamina", "1", "Soaks bashing damage"),
    Field { amount: Amount::Whole(99_999), ..attribute("blood", "BloodPool", Part::Body, "Blood pool", "10", "Blood available when fed on") },
    ability("brawl", "Brawl", Part::Combat, "Brawl", "Unarmed combat (combined with Strength)"),
    ability("melee", "Melee", Part::Combat, "Melee", "Melee weapons (combined with Strength)"),
    ability("firearms", "Firearms", Part::Combat, "Firearms", "Ranged weapons (combined with Perception)"),
    ability("dodge", "Dodge", Part::Combat, "Dodge", "Defense rating (combined with Wits)"),
    attribute("perception", "Perception", Part::Mind, "Perception", "1", "Adds to ranged attack rating"),
    attribute("intelligence", "Intelligence", Part::Mind, "Intelligence", "1", ""),
    attribute("wits", "Wits", Part::Mind, "Wits", "1", "Adds to defense rating"),
    attribute("charisma", "Charisma", Part::Mind, "Charisma", "1", ""),
    attribute("manipulation", "Manipulation", Part::Mind, "Manipulation", "1", ""),
    attribute("appearance", "Appearance", Part::Mind, "Appearance", "1", ""),
    Field { amount: Amount::Whole(999), ..attribute("faith", "FaithPoints", Part::Mind, "Faith", "0", "Resource pool used by Hunter powers") },
    ability("security", "Security", Part::Skills, "Security", ""),
    ability("stealth", "Stealth", Part::Skills, "Stealth", ""),
    ability("computer", "Computer", Part::Skills, "Computer", ""),
    ability("finance", "Finance", Part::Skills, "Finance", ""),
    ability("investigation", "Investigation", Part::Skills, "Investigation", ""),
    ability("intimidation", "Intimidation", Part::Skills, "Intimidation", ""),
    ability("subterfuge", "Subterfuge", Part::Skills, "Subterfuge", ""),
    nature("vampire", "Kindred", "Vampire (Kindred)", "Halves incoming bashing damage by default"),
    nature("supernatural", "Supernatural", "Supernatural", "Set for vampires and supernatural creatures"),
    nature("no_feeding", "NoBiting", "Unfeedable", "Prevents the player from feeding on this NPC"),
    nature("sees_hidden", "HasTrueSight", "True Sight", "Can see through Obfuscate"),
    nature("innocent", "AlwaysInnocent", "Always innocent", "Killing this NPC costs Humanity"),
    nature("guilty", "NeverInnocent", "Never innocent", "Killing this NPC never costs Humanity"),
    nature("stands_firm", "Disallow_Knockbacks", "Immune to knockback", ""),
    harm("blunt", "DamageFilterBashing", "Bashing", "Damage multiplier (1 = full, 0.5 = half, 0 = immune) for blunt attacks"),
    harm("lethal", "DamageFilterLethal", "Lethal", "Damage multiplier (1 = full, 0.5 = half, 0 = immune) for blades and firearms"),
    harm("aggravated", "DamageFilterAggravated", "Aggravated", "Damage multiplier (1 = full, 0.5 = half, 0 = immune) for claws and sunlight"),
    harm("fire", "DamageFilterFlame", "Fire", "Damage multiplier for fire (defaults to Aggravated multiplier)"),
    power("animalism", "Animalism"),
    power("auspex", "Auspex"),
    power("celerity", "Celerity"),
    power("dementation", "Dementation"),
    power("fortitude", "Fortitude"),
    power("obfuscate", "Obfuscate"),
    power("potence", "Potence"),
    power("presence", "Presence"),
    power("protean", "Protean"),
    power("thaumaturgy", "Thaumaturgy"),
];

impl Field {
    /// The sheet's own value; empty if it says nothing.
    pub fn value(&self, sheet: &Node) -> String {
        block(sheet, self.block).and_then(|b| b.get(self.key)).unwrap_or_default().trim().to_owned()
    }

    /// Why this cannot be the value, if so.
    pub fn problem(&self, value: &str) -> Option<String> {
        let value = value.trim();
        match self.amount {
            _ if value.is_empty() => None,
            Amount::Whole(most) => value.parse::<u32>().map_or(true, |v| v > most).then(|| format!("Enter a whole number from 0 to {most}.")),
            Amount::Decimal => value.parse::<f32>().map_or(true, |v| !(0.0..100.0).contains(&v)).then(|| "Enter a decimal number (e.g. 0.5).".to_owned()),
            Amount::Switch => (!matches!(value, "0" | "1")).then(|| "Must be 0 or 1.".to_owned()),
        }
    }

    /// Writes the value into the sheet at a place. An empty one takes the entry out.
    pub fn set(&self, file: &mut DataFile, sheet: &[usize; 2], value: &str) -> Result<(), String> {
        if let Some(problem) = self.problem(value) {
            return Err(problem);
        }
        let node = file.at(sheet).ok_or("This is not in the file any more.")?;
        let at = node.children().iter().position(|n| n.is_block() && n.named(self.block));
        let value = Some(value.trim()).filter(|v| !v.is_empty());
        match (at, value) {
            (Some(at), _) => file.set(&[sheet[0], sheet[1], at], self.key, value),
            (None, Some(value)) => file.add(sheet, Node::block(self.block, vec![Node::text(self.key, value)])),
            (None, None) => Ok(()),
        }
    }
}

// ------------------------------------------------------------------------------ new sheets

/// Why a new sheet cannot have this name, if so.
pub fn sheet_problem(sheets: &Sheets, name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 48 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)) {
        return Some("Use up to 48 characters (a-z, 0-9, _, -).".into());
    }
    sheets.get(name).map(|s| format!("Template `{}` already exists.", s.name))
}

/// A file without sheets yet.
pub const EMPTY_FILE: &str = "ClanDataTables\r\n{\r\n}\r\n";

/// The file that holds a mod's own sheets.
pub fn sheet_file(mod_folder: &str) -> String {
    let own: String = mod_folder.trim().to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("vdata/system/npctemplate_{own}.txt")
}

/// Adds a copy of a sheet to an open file.
pub fn add_sheet(sheets: &Sheets, file: &mut DataFile, from: &str, name: &str) -> Result<(), String> {
    if let Some(problem) = sheet_problem(sheets, name) {
        return Err(problem);
    }
    let from = sheets.get(from).ok_or_else(|| format!("Stat template `{from}` not found."))?;
    let table = file.nodes().iter().position(|n| n.is_block() && n.named("ClanDataTables")).ok_or("File is missing a ClanDataTables block.")?;
    file.add(&[table], sheets.copy(from, name.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_formats::keyvalues;

    const FILE: &str = r#"ClanDataTables
{
	ClanData
	{
		Text { "TemplateName" "Old" "ParentTemplateName" "" "Name" "None" }
		General { "Clan" "Brujah" "Kindred" "1" "Boss" "0" "DamageFilterBashing" "0.8" "DamageFilterFlame" "2" }
		Attributes { "Strength" "4" "Wits" "3" }
		Disciplines { "Potence" "2" }
	}
	ClanData
	{
		Text { "TemplateName" "Young" "ParentTemplateName" "old" "Name" "None" }
		General { "Boss" "1" }
		Attributes { "Strength" "2" } // weak
	}
	ClanData { Text { "TemplateName" "" } }
}
"#;

    fn both() -> (DataFile, Sheets) {
        let mut file = DataFile::default();
        file.set_text(FILE.to_owned()).unwrap();
        let mut sheets = Sheets::default();
        sheets.set_file("vdata/system/npctemplate_x.txt", file.nodes());
        (file, sheets)
    }

    fn field(id: &str) -> &'static Field {
        FIELDS.iter().find(|f| f.id == id).unwrap()
    }

    #[test]
    fn a_sheet_takes_the_rest_from_its_parent() {
        let (mut file, mut sheets) = both();
        let read = |s: &Sheets, id: &str| s.value("young", id).unwrap();
        assert_eq!(["strength", "wits", "health", "vampire", "potence", "brawl"].map(|id| read(&sheets, id)), ["2", "3", "100", "1", "2", "0"]);
        // these two are never taken from a parent
        assert_eq!([read(&sheets, "blunt"), read(&sheets, "fire")], ["0.5", "1"]);
        assert_eq!(sheets.kind_of(sheets.get("Young").unwrap()), SheetKind::Vampire);
        assert_eq!(Sheet { name: "NPCGeneric_eliteGuard2".into(), ..sheets.get("Young").unwrap().clone() }.shown(), "NPC Generic elite Guard2");
        let node = |f: &DataFile| f.at(&[0, 1]).unwrap().clone();
        assert_eq!((field("strength").value(&node(&file)), sheets.otherwise(&node(&file), field("strength"))), ("2".into(), "4".into()));

        field("strength").set(&mut file, &[0, 1], "").unwrap();
        field("potence").set(&mut file, &[0, 1], "4").unwrap();
        field("dodge").set(&mut file, &[0, 1], "").unwrap();
        assert!(field("health").set(&mut file, &[0, 1], "-1").is_err() && field("blunt").set(&mut file, &[0, 1], "x").is_err());
        sheets.set_file("VDATA/system/npctemplate_x.txt", file.nodes());
        assert_eq!((read(&sheets, "strength"), read(&sheets, "potence"), sheets.iter().count()), ("4".into(), "4".into(), 2));
        assert!(!file.text().contains("Abilities") && file.text().contains("// weak"));
    }

    #[test]
    fn a_copy_says_everything_itself() {
        let (mut file, mut sheets) = both();
        assert!(add_sheet(&sheets, &mut file, "Young", "old").is_err() && add_sheet(&sheets, &mut file, "Young", "a b").is_err());
        add_sheet(&sheets, &mut file, "Young", "Mine").unwrap();
        sheets.set_file("vdata/system/npctemplate_x.txt", file.nodes());
        for f in &FIELDS {
            assert_eq!(sheets.value("Mine", f.id), sheets.value("Young", f.id), "{}", f.id);
        }
        let mine = &sheets.get("Mine").unwrap().node;
        assert_eq!((text_of(mine, "ParentTemplateName"), block(mine, "General").unwrap().get("Clan")), ("", None));
        assert_eq!(sheet_file(" My Mod! "), "vdata/system/npctemplate_my_mod_.txt");
        assert!(is_sheet_file("vdata/system/NPCTemplate_a.txt") && !is_sheet_file("vdata/system/npctemplate/a.txt"));
    }

    #[test]
    #[ignore = "needs the game"]
    fn real_sheets() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let sheets = Sheets::read(&vfs);
        assert!(sheets.iter().count() > 120);
        let mut merged = 0;
        for sheet in sheets.iter() {
            let file = load_data(&vfs, &sheet.path).unwrap();
            let (place, ..) = sheets_in(file.nodes()).find(|s| s.1 == sheet.name).unwrap();
            for f in &FIELDS {
                let value = f.value(&sheet.node);
                if let Some(problem) = f.problem(&value) {
                    println!("{} {}: {value:?} {problem}", sheet.name, f.id);
                }
            }
            // each sheet can be changed on its own by a mod
            let mut changed = file.clone();
            for id in ["health", "firearms", "innocent", "potence"] {
                field(id).set(&mut changed, &place, if id == "innocent" { "1" } else { "4" }).unwrap();
            }
            let difference = keyvalues::difference(file.nodes(), changed.nodes()).unwrap_or_else(|| panic!("{}", sheet.name));
            let mut check = file.nodes().to_vec();
            keyvalues::merge(&mut check, &difference.changes);
            assert!(keyvalues::same_content(&check, changed.nodes()), "{}", sheet.name);
            merged += 1;

            let mut own = DataFile::new(EMPTY_FILE).unwrap();
            add_sheet(&sheets, &mut own, &sheet.name, "zz_copy").unwrap();
            let mut with = sheets.clone();
            with.set_file("vdata/system/npctemplate_zz.txt", own.nodes());
            for f in &FIELDS {
                assert_eq!(with.value("zz_copy", f.id), sheets.value(&sheet.name, f.id), "{} {}", sheet.name, f.id);
            }
        }
        for kind in [SheetKind::Person, SheetKind::Vampire, SheetKind::Creature] {
            let names: Vec<_> = sheets.iter().filter(|s| sheets.kind_of(s) == kind).map(|s| s.name.as_str()).collect();
            println!("{}: {} ({})", kind.label(), names.len(), names.join(" "));
        }
        println!("{merged} changed and merged");
    }
}
