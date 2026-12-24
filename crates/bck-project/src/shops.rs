//! Merchants and their goods.
//!
//! What the game does with them (vampire.dll): the goods are found by the character's name. The
//! reply that opens the shop says how far the story is, `StartBarter(story, state)`, and an article
//! is there if its `MinStage` and `MinVendorState` are not above that. Ammunition is offered only to
//! who has the weapon. The article is found by its `Name`; `InternalName` is not read.

use bck_formats::keyvalues::Node;

use crate::data_files::DataFile;

pub const VENDORS: &str = "vdata/system/vendors.txt";
/// The picture of a shop that has none of its own.
pub const PLAIN_PICTURE: &str = "hud/catagory_icons/cashregister";

/// How far the story is, as the game counts it in `G.Story_State`, and what has happened then.
pub const STORY: [(i32, &str); 21] = [
    (0, "From the beginning"),
    (1, "After Trip trusts the player"),
    (5, "After Beckett's first visit"),
    (10, "After Nines helped in Downtown"),
    (15, "After the Elizabeth Dane"),
    (20, "After Grout's mansion"),
    (25, "After LaCroix heard of Grout"),
    (30, "After meeting Beckett at the museum"),
    (35, "After the sarcophagus was stolen"),
    (40, "After meeting Andrei in Hollywood"),
    (45, "After meeting Gary"),
    (50, "After the Mandarin's tests"),
    (55, "After Barabus was freed"),
    (60, "After the Chang brothers' fight at the Giovanni"),
    (65, "After LaCroix got the sarcophagus"),
    (70, "After finding Johansen"),
    (75, "After LaCroix heard of the key"),
    (80, "After Ming-Xiao told of LaCroix's plan"),
    (85, "After LaCroix heard who has the key"),
    (90, "After the fire in Griffith Park"),
    (150, "Never"),
];

/// A point of the story in words.
pub fn story_words(stage: i32) -> String {
    match STORY.iter().rev().find(|s| s.0 <= stage) {
        Some(s) if s.0 == stage || stage > 125 => s.1.to_owned(),
        _ if stage <= 0 => STORY[0].1.to_owned(),
        _ => format!("From story point {stage}"),
    }
}

/// Something a merchant sells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goods {
    /// Which entry of the merchant's block it is.
    pub at: usize,
    pub item: String,
    /// The rounds for it, not the weapon itself.
    pub ammo: bool,
    /// The point of the story from which on it is there.
    pub from: i32,
    /// Only while a script opens the shop with a state as high as this.
    pub state: i32,
}

/// The merchants of a file: their place and their name.
pub fn shops_in(nodes: &[Node]) -> impl Iterator<Item = ([usize; 2], &str, &Node)> {
    nodes.iter().enumerate().filter(|(_, n)| n.named("VendorData")).flat_map(|(i, data)| {
        let shops = data.children().iter().enumerate().filter(|(_, n)| n.is_block() && n.named("Vendor"));
        shops.map(move |(j, n)| ([i, j], n.get("Name").unwrap_or_default(), n))
    })
}

pub fn goods_of(shop: &Node) -> Vec<Goods> {
    let number = |n: &Node, key: &str| n.get(key).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let entries = shop.children().iter().enumerate().filter(|(_, n)| n.is_block() && n.named("VendorItem"));
    entries
        .map(|(at, n)| Goods { at, item: n.get("Name").unwrap_or_default().to_ascii_lowercase(), ammo: number(n, "AmmoOnly") != 0, from: number(n, "MinStage"), state: number(n, "MinVendorState") })
        .collect()
}

/// An article as an entry of a merchant's block.
pub fn goods_entry(item: &str, ammo: bool, from: i32) -> Node {
    let entries = [("Name", item), ("InternalName", item), ("AmmoOnly", if ammo { "1" } else { "0" }), ("MinStage", &from.to_string())];
    Node::block("VendorItem", entries.map(|(k, v)| Node::text(k, v)).to_vec())
}

/// A new merchant with nothing to sell.
pub fn shop_entry(name: &str) -> Node {
    let entries = [("Name", name), ("InternalName", name), ("VendorImage", PLAIN_PICTURE)];
    Node::block("Vendor", entries.map(|(k, v)| Node::text(k, v)).to_vec())
}

/// Puts an article among the goods, or sets from when on it is there.
pub fn sell(file: &mut DataFile, shop: &[usize; 2], item: &str, ammo: bool, from: i32) -> Result<(), String> {
    let known = file.at(shop).map(goods_of).unwrap_or_default().into_iter().find(|g| g.item.eq_ignore_ascii_case(item) && g.ammo == ammo && g.state == 0);
    match known {
        Some(g) => file.set(&[shop[0], shop[1], g.at], "MinStage", Some(&from.to_string())),
        None => file.add(shop, goods_entry(item, ammo, from)),
    }
}

/// Takes an article away, every time it is among the goods.
pub fn sell_no_more(file: &mut DataFile, shop: &[usize; 2], item: &str, ammo: bool) -> Result<(), String> {
    let mut all = file.at(shop).map(goods_of).unwrap_or_default();
    all.retain(|g| g.item.eq_ignore_ascii_case(item) && g.ammo == ammo);
    all.iter().rev().try_for_each(|g| file.remove(&[shop[0], shop[1], g.at]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\"VendorData\"\r\n{\r\n\t\"Name\" \"Vendors\"\r\n\t\"Vendor\"\r\n\t{\r\n\t\t\"Name\" \"Trip\"\r\n\t\t\"VendorItem\"\r\n\t\t{\r\n\t\t\t\"Name\" \"item_w_Knife\"\r\n\t\t\t\"AmmoOnly\" \"0\"\r\n\t\t\t\"MinVendorState\" \"1\"\r\n\t\t}\r\n\t}\r\n}\r\n";

    #[test]
    fn goods_come_and_go() {
        let mut file = DataFile::new(FILE).unwrap();
        let shop = shops_in(file.nodes()).next().map(|s| (s.0, s.1.to_owned())).unwrap();
        assert_eq!(shop, ([0, 1], "Trip".to_owned()));
        let goods = |file: &DataFile| goods_of(file.at(&[0, 1]).unwrap()).into_iter().map(|g| (g.item, g.ammo, g.from, g.state)).collect::<Vec<_>>();
        // the special offer stays what it is
        sell(&mut file, &[0, 1], "item_w_knife", false, 5).unwrap();
        sell(&mut file, &[0, 1], "item_w_uzi", true, 45).unwrap();
        sell(&mut file, &[0, 1], "item_w_uzi", true, 35).unwrap();
        assert_eq!(goods(&file), [("item_w_knife".into(), false, 0, 1), ("item_w_knife".into(), false, 5, 0), ("item_w_uzi".into(), true, 35, 0)]);
        sell_no_more(&mut file, &[0, 1], "item_w_knife", false).unwrap();
        assert_eq!(goods(&file), [("item_w_uzi".into(), true, 35, 0)]);
    }

    #[test]
    fn the_story_in_words() {
        assert_eq!([story_words(0), story_words(35), story_words(37), story_words(200)], ["From the beginning", "After the sarcophagus was stolen", "From story point 37", "Never"]);
        assert!(STORY.is_sorted_by_key(|s| s.0));
    }
}
