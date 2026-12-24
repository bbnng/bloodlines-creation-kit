//! What the player looks like: for each clan, a man's and a woman's body for every protection.
//!
//! What the game does with them (vampire.dll): it loads all bodies of the file when it starts, and
//! puts one on when armor is put on or taken off and when the clan is chosen. Between those the
//! player keeps the body they have, also in a saved game. A place without a model wears the first.
//! The hands seen in first person are loaded anew with every map and weapon.

use bck_formats::keyvalues::Node;

use crate::data_files::DataFile;

pub const CLANS: &str = "vdata/system/clandoc000.txt";
/// The protections from 0 to 5, by the armor that gives them.
pub const ARMOR: [&str; 6] = ["Light clothing", "Heavy clothing", "Light leather", "Heavy leather", "Body armor", "Riot gear"];

/// The place after the armors: the hands that the player sees before them.
pub const HANDS: usize = 6;

/// The game's hands for whoever has none of their own.
pub fn plain_hands(woman: bool) -> &'static str {
    if woman { "models/hands/female/shared/v_shared_female_hands.mdl" } else { "models/hands/male/shared/v_shared_male_hands.mdl" }
}

/// A clan the player can be of.
#[derive(Debug, Clone, Copy)]
pub struct Clan<'a> {
    pub place: [usize; 2],
    pub name: &'a str,
    /// Where in its block the bodies are, and the block with them.
    at: usize,
    general: &'a Node,
}

/// The clans of a file, without those of other people and of matches between players.
pub fn clans_in(nodes: &[Node]) -> impl Iterator<Item = Clan<'_>> {
    nodes.iter().enumerate().flat_map(|(i, n)| n.children().iter().enumerate().map(move |(j, c)| ([i, j], c))).filter_map(|(place, clan)| {
        let part = |name: &str| clan.children().iter().position(|n| n.is_block() && n.named(name));
        let template = clan.children()[part("Text")?].get("TemplateName")?;
        let at = part("General").filter(|_| clan.named("ClanData") && template.to_ascii_lowercase().starts_with("player_"))?;
        let general = &clan.children()[at];
        Some(Clan { place, name: general.get("Clan")?.trim(), at, general })
    })
}

fn key(woman: bool, protection: usize) -> String {
    let sex = if woman { 'F' } else { 'M' };
    if protection == HANDS { format!("{sex}_Hands") } else { format!("{sex}_Body{}", protection.min(5)) }
}

impl Clan<'_> {
    /// The model for a protection, or the hands.
    pub fn body(&self, woman: bool, protection: usize) -> String {
        let of = |n: usize| self.general.get(&key(woman, n)).map(|m| m.trim().replace('\\', "/")).filter(|m| !m.is_empty());
        if protection == HANDS {
            return of(HANDS).unwrap_or_else(|| plain_hands(woman).to_owned());
        }
        of(protection).or_else(|| of(0)).unwrap_or_default()
    }

    /// Whether this body is another one than in the file as it was saved.
    pub fn differs(&self, before: &[Node], woman: bool, protection: usize) -> bool {
        clans_in(before).find(|c| c.name == self.name).is_some_and(|c| !c.body(woman, protection).eq_ignore_ascii_case(&self.body(woman, protection)))
    }
}

/// Gives a clan a body for these protections.
pub fn set_body(file: &mut DataFile, clan: &str, woman: bool, protections: &[usize], model: &str) -> Result<(), String> {
    let found = clans_in(file.nodes()).find(|c| c.name.eq_ignore_ascii_case(clan)).map(|c| [c.place[0], c.place[1], c.at]);
    let place = found.ok_or_else(|| format!("There is no clan {clan}."))?;
    protections.iter().try_for_each(|n| file.set(&place, &key(woman, *n), Some(model)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "ClanDocs\n{\n\tClanData\n\t{\n\t\tText\n\t\t{\n\t\t\t\"TemplateName\" \"Human\"\n\t\t}\n\t\tGeneral\n\t\t{\n\t\t\t\"Clan\" \"None\"\n\t\t\t\"M_Body\" \"models/a.mdl\"\n\t\t}\n\t}\n\tClanData\n\t{\n\t\tText\n\t\t{\n\t\t\t\"TemplateName\" \"Player_Brujah\"\n\t\t}\n\t\tGeneral\n\t\t{\n\t\t\t\"Clan\" \"Brujah\"\n\t\t\t\"M_Body0\" \"models\\m0.mdl\"\n\t\t\t\"M_Body1\" \"models/m1.mdl\" // light\n\t\t\t\"F_Body0\" \"models/f0.mdl\"\n\t\t}\n\t}\n\tClanData\n\t{\n\t\tText\n\t\t{\n\t\t\t\"TemplateName\" \"mp-brujah\"\n\t\t}\n\t\tGeneral\n\t\t{\n\t\t\t\"Clan\" \"Brujah\"\n\t\t\t\"M_Body0\" \"models/m0.mdl\"\n\t\t}\n\t}\n}\n";

    #[test]
    fn a_clan_gets_dressed() {
        let mut file = DataFile::new(FILE).unwrap();
        let bodies = |file: &DataFile| {
            let clans: Vec<_> = clans_in(file.nodes()).collect();
            assert_eq!((clans.len(), clans[0].name), (1, "Brujah"));
            [(false, 0), (false, 1), (false, 4), (true, 5)].map(|(w, n)| clans[0].body(w, n))
        };
        assert_eq!(bodies(&file), ["models/m0.mdl", "models/m1.mdl", "models/m0.mdl", "models/f0.mdl"]);
        let before = file.nodes().to_vec();
        set_body(&mut file, "brujah", false, &[1, 4], "models/new.mdl").unwrap();
        assert_eq!(bodies(&file), ["models/m0.mdl", "models/new.mdl", "models/new.mdl", "models/f0.mdl"]);
        let clan = clans_in(file.nodes()).next().unwrap();
        assert_eq!([0, 1, 4, 5].map(|n| clan.differs(&before, false, n)), [false, true, true, false]);
        assert!(file.text().contains("\"models/new.mdl\" // light"));
        assert_eq!(clan.body(true, HANDS), plain_hands(true));
        set_body(&mut file, "Brujah", true, &[HANDS], "models/hands/new.mdl").unwrap();
        assert!(file.text().contains("\"F_Hands\"") && clans_in(file.nodes()).next().unwrap().body(true, HANDS) == "models/hands/new.mdl");
        assert!(set_body(&mut file, "Giovanni", false, &[0], "models/new.mdl").is_err());
    }
}
