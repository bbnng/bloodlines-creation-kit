//! Quests: their stages, what reaching one gives, and what in the game moves them on.
//!
//! What the game does with them (vampire.dll): `SetQuest(title, n)` takes the n-th stage of the file,
//! whatever its `ID` says, and there is room for 20. A quest is found by the first title that begins
//! with the name asked for. Experience is a line of `experience_table.txt`, and each line counts only
//! once in a game; so every stage gets a line of its own here, and the line's name tells the points.

use std::collections::BTreeMap;

use bck_formats::keyvalues::Node;
use bck_formats::text::decode;
use bck_vfs::VirtualFs;

use crate::data_files::{DataFile, with_ends};
use crate::mod_files::{encode, mods_with, read_text, write_file};
use crate::search::{Found, GameText, TextSort};

/// The hubs with quests of their own, by their files' names and as people know them.
pub const AREAS: [(&str, &str); 4] =
    [("santamonica", "Santa Monica"), ("downtown", "Downtown"), ("hollywood", "Hollywood"), ("chinatown", "Chinatown")];
/// The game forgets stages behind this one.
pub const MOST_STAGES: usize = 20;
const TABLE: &str = "vdata/system/experience_table.txt";
/// The game cuts a title at 47 letters in saved games, and the names of rewards too.
const LONGEST_TITLE: usize = 32;

pub fn quest_file(area: &str) -> String {
    format!("vdata/system/quests_{area}.txt")
}

/// The area of a file with quests: its short name and the shown one.
pub fn area_of(path: &str) -> Option<(&'static str, &'static str)> {
    let path = path.to_ascii_lowercase();
    let area = path.strip_prefix("vdata/system/quests_")?.strip_suffix(".txt")?;
    AREAS.into_iter().find(|a| a.0 == area)
}

/// What a stage is for the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageKind {
    GoesOn,
    Success,
    Failure,
}

impl StageKind {
    pub const ALL: [Self; 3] = [Self::GoesOn, Self::Success, Self::Failure];

    /// As the game reads it: any other word goes on.
    pub fn of(stage: &Node) -> Self {
        let word = stage.get("Type").unwrap_or_default().to_ascii_lowercase();
        match () {
            () if word.contains("incomplete") => Self::GoesOn,
            () if word.contains("success") => Self::Success,
            () if word.contains("fail") || word.contains("botch") => Self::Failure,
            () => Self::GoesOn,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::GoesOn => "incomplete",
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GoesOn => "Goes on",
            Self::Success => "Success",
            Self::Failure => "Failure",
        }
    }
}

/// A text of the journal as it is read; in the file a quote has a `\` before it.
pub fn shown(value: &str) -> String {
    value.replace("\\\"", "\"")
}

/// A text as it stands in the file.
pub fn stored(text: &str) -> String {
    let text = text.replace("\\\"", "\"").replace(['\r', '\n', '\t'], " ");
    text.trim_end_matches('\\').replace('"', "\\\"")
}

// ------------------------------------------------------------------------------- the file

/// The quests of a file: where each is.
pub fn quests_in(nodes: &[Node]) -> impl Iterator<Item = ([usize; 2], &Node)> {
    nodes.iter().enumerate().flat_map(|(i, table)| {
        let quests = table.children().iter().enumerate().filter(|(_, n)| n.is_block() && n.named("Quest"));
        quests.map(move |(j, quest)| ([i, j], quest))
    })
}

/// The stages of a quest: where each is in it.
pub fn stages_of(quest: &Node) -> impl Iterator<Item = (usize, &Node)> {
    quest.children().iter().enumerate().filter(|(_, n)| n.is_block() && n.named("CompletionState"))
}

fn stage(number: usize) -> Node {
    let id = number.to_string();
    Node::block("CompletionState", [("ID", id.as_str()), ("Description", ""), ("Type", "incomplete")].map(|(k, v)| Node::text(k, v)).to_vec())
}

/// Adds a quest with its first stage. Returns where it is.
pub fn add_quest(file: &mut DataFile, title: &str, name: &str) -> Result<[usize; 2], String> {
    let table = file.nodes().iter().position(|n| n.is_block()).ok_or("The file has no list of quests.")?;
    let texts = [Node::text("Title", title), Node::text("DisplayName", stored(name.trim())), stage(1)];
    file.add(&[table], Node::block("Quest", texts.to_vec()))?;
    Ok([table, file.nodes()[table].children().len() - 1])
}

/// Adds a stage behind the others. Returns its number.
pub fn add_stage(file: &mut DataFile, quest: &[usize]) -> Result<usize, String> {
    let there = file.at(quest).map_or(0, |q| stages_of(q).count());
    if there >= MOST_STAGES {
        return Err(format!("The game has room for {MOST_STAGES} stages in a quest."));
    }
    file.add(quest, stage(there + 1))?;
    Ok(there + 1)
}

/// What is wrong with a quest for the game, if anything.
pub fn quest_problem(quest: &Node) -> Option<String> {
    let ids: Vec<&str> = stages_of(quest).map(|(_, s)| s.get("ID").unwrap_or_default()).collect();
    if ids.is_empty() {
        return Some("It has no stage, so it can never begin.".into());
    }
    if ids.len() > MOST_STAGES {
        return Some(format!("The game has room for {MOST_STAGES} stages; it forgets the others."));
    }
    let wrong = ids.iter().enumerate().find(|(i, id)| id.parse() != Ok(i + 1));
    wrong.map(|(i, id)| format!("Stage {} has the number {id}. The game counts them from the top, so the numbers have to be 1, 2, 3…", i + 1))
}

/// A title for scripts that the game cannot mix up with another one.
pub fn new_title<'a>(mod_folder: &str, name: &str, others: impl Iterator<Item = &'a str> + Clone) -> String {
    let plain = |t: &str| {
        let t: String = t.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        t.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_")
    };
    let or = |t: String, other: &str| if t.is_empty() { other.to_owned() } else { t };
    let short = |t: String, most: usize| t.chars().take(most).collect::<String>().trim_end_matches('_').to_owned();
    let (own, name) = (short(or(plain(mod_folder), "my_mod"), 12), or(plain(name), "quest"));
    let clash = |t: &str| {
        let begins = |a: &str, b: &str| a.get(..b.len()).is_some_and(|a| a.eq_ignore_ascii_case(b));
        others.clone().any(|o| begins(o, t) || begins(t, o))
    };
    let tries = (1..100).map(|n| match n {
        1 => own.clone(),
        2..10 => format!("{own}{n}"),
        _ => format!("q{n}_{own}"), // a very short title can begin all of the others
    });
    let mut titles = tries.map(|own| short(format!("{own}_{name}"), LONGEST_TITLE));
    titles.find(|t| !clash(t)).unwrap_or_default()
}

// ----------------------------------------------------------------------------- experience

/// The points of a reward's name that this editor gave it: `my_mod_knife_2_3xp`.
fn own_points(id: &str) -> Option<u32> {
    let (stem, points) = id.strip_suffix("xp")?.rsplit_once('_')?;
    stem.rsplit_once('_')?.1.parse::<u32>().ok()?;
    points.parse().ok()
}

/// The reward for a stage, by the points the player gets.
pub fn reward_for(title: &str, stage: usize, points: u32) -> String {
    let title: String = title.chars().map(|c| if c == '|' { '_' } else { c }).collect();
    format!("{title}_{stage}_{points}xp")
}

/// The points of each reward by its name in small letters.
pub type Points = BTreeMap<String, u32>;

/// How many points a stage gives.
pub fn points_of(stage: &Node, known: &Points) -> u32 {
    let id = stage.get("AwardXP").unwrap_or_default().trim();
    known.get(&id.to_ascii_lowercase()).copied().or_else(|| own_points(id)).unwrap_or(0)
}

/// What each reward gives, with all mods' lines.
pub fn known_points(vfs: &VirtualFs) -> Points {
    let mut out = Points::new();
    for (id, _, points) in rewards_in(&reward_table(vfs)) {
        out.entry(id.to_ascii_lowercase()).or_insert(points); // the game takes the first
    }
    out
}

/// The money a stage gives.
pub fn money_of(stage: &Node) -> u32 {
    stage.get("AwardMoney").and_then(|m| m.trim().parse().ok()).unwrap_or(0)
}

/// `Merc01  | Located Mercurio | 101`: the last two digits are not part of the points.
pub(crate) fn rewards_in(table: &str) -> impl Iterator<Item = (&str, &str, u32)> {
    table.lines().filter(|l| !l.trim_start().starts_with('>')).filter_map(|line| {
        let mut parts = line.split('|').map(str::trim);
        let (id, about, points) = (parts.next()?, parts.next()?, parts.next()?);
        (!id.is_empty()).then_some((id, about, points.parse::<u32>().ok()? / 100))
    })
}

/// The experience table with all mods' lines.
pub(crate) fn reward_table(vfs: &VirtualFs) -> String {
    let base = vfs.read(TABLE).map(|b| decode(&b)).unwrap_or_default();
    let mods = vfs.current_blse_mods();
    mods.iter().filter(|m| m.enabled).fold(base, |text, m| with_ends(text.clone(), &m.path.join("blse/merge"), TABLE).unwrap_or(text))
}

/// Puts the lines for this file's own rewards into the mod, behind the game's experience table.
pub fn save_rewards(vfs: &VirtualFs, nodes: &[Node], mod_folder: &str) -> Result<(), String> {
    let root = vfs.mounted_root.as_deref().ok_or("Open the game folder first.")?;
    let (mods, at) = mods_with(root, mod_folder)?;
    let known: Vec<String> = rewards_in(&reward_table(vfs)).map(|r| r.0.to_ascii_lowercase()).collect();
    let path = mods[at].path.join("blse/merge").join(format!("{TABLE}.append"));
    let old = read_text(&path)?.unwrap_or_default();
    let here = |id: &str| rewards_in(&old).any(|r| r.0.eq_ignore_ascii_case(id));
    let mut text = old.clone();
    for (_, quest) in quests_in(nodes) {
        for id in stages_of(quest).filter_map(|(_, s)| s.get("AwardXP")) {
            let Some(points) = own_points(id).filter(|_| !here(id) && !known.contains(&id.to_ascii_lowercase())) else { continue };
            // the same stage's line with other points has had its day
            let stem = |id: &str| own_points(id).and_then(|_| Some(id.rsplit_once('_')?.0.to_ascii_lowercase()));
            let same = |line: &str| rewards_in(line).any(|r| stem(r.0) == stem(id));
            text = text.split_inclusive('\n').filter(|l| !same(l)).collect();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str("\r\n");
            }
            let about = shown(quest.get("DisplayName").unwrap_or_default()).replace('|', "/");
            text.push_str(&format!("{id} | {about} | {}\r\n", points * 100 + 1));
        }
    }
    if text == old { Ok(()) } else { write_file(&path, &encode("in a quest's name", &text)?) }
}

// ------------------------------------------------------------------------ who moves it on

/// A place in the game that sets a quest's stage or asks for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestUse {
    pub title: String,
    pub sets: bool,
    /// Asking can be about more than one, or no number that can be read.
    pub stage: Option<u32>,
    pub found: Found,
}

/// The calls in a line of script: whether it sets, the title, the number.
fn calls(line: &str) -> Vec<(bool, &str, Option<u32>)> {
    let mut out = Vec::new();
    for (name, sets) in [("SetQuest", true), ("GetQuestState", false)] {
        for (at, _) in line.match_indices(name) {
            let mut call = || {
                let rest = line[at + name.len()..].trim_start().strip_prefix('(')?.trim_start();
                let rest = rest.strip_prefix('\\').unwrap_or(rest);
                let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                let (title, rest) = rest[1..].split_once(quote)?;
                let rest = rest.trim_start();
                let rest = match sets {
                    // a connection in a map cannot hold a comma: `$` stands for it (see `Connection`)
                    true => rest.strip_prefix([',', '$'])?,
                    false => rest.strip_prefix(')').map_or("", |r| r.trim_start().trim_start_matches(['=', '<', '>', '!'])),
                };
                let rest = rest.trim_start();
                let number = rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().ok();
                out.push((sets, title.trim_end_matches('\\'), number));
                Some(())
            };
            call();
        }
    }
    out
}

/// Every place that sets a quest's stage or asks for it.
pub fn quest_uses(texts: &GameText) -> Vec<QuestUse> {
    let mut out: Vec<QuestUse> = Vec::new();
    for word in ["SetQuest", "GetQuestState"] {
        for found in texts.find(word, false, usize::MAX) {
            let line = texts.line(found);
            let note = match texts.files[found.file].sort {
                TextSort::Script => line.starts_with('#'),
                TextSort::Data => line.starts_with("//"),
                _ => false,
            };
            if note {
                continue;
            }
            for (sets, title, stage) in calls(line).into_iter().filter(|c| c.0 == (word == "SetQuest")) {
                let new = QuestUse { title: title.to_owned(), sets, stage, found };
                if out.last() != Some(&new) {
                    out.push(new);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_files::{load_data, save_data};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn calls_in_all_their_forms() {
        let line = r#"pc.GetQuestState("Merc") == 2 and G.X; FindPlayer().SetQuest('A b', 3); x = GetQuestState( \"C\" )"#;
        assert_eq!(calls(line), [(true, "A b", Some(3)), (false, "Merc", Some(2)), (false, "C", None)]);
        assert_eq!(calls("SetQuest(name, 2) SetQuestX SetQuest('a'"), []);
        let wrapped = "exec chr(44).join('''if FindPlayer().GetQuestState('A') == 1: FindPlayer().SetQuest('A'$ 2)'''.split('$'))";
        assert_eq!(calls(wrapped), [(true, "A", Some(2)), (false, "A", Some(1))]);
    }

    #[test]
    fn titles_nobody_mixes_up() {
        let t = |name: &str, others: &[&str]| new_title("Asylum Stranger", name, others.iter().copied());
        assert_eq!(t("The Lost Knife!", &[]), "asylum_stran_the_lost_knife");
        assert_eq!(t("Lost", &["asylum_stran_lost_knife"]), "asylum_stran2_lost");
        assert_eq!(t("Lost", &["A"]), "q10_asylum_stran_lost");
        assert_eq!(new_title("", "", [].into_iter()), "my_mod_quest");
        assert!(t(&"long ".repeat(20), &[]).len() <= LONGEST_TITLE);
    }

    #[test]
    fn a_new_quest_with_its_rewards_in_a_mod() {
        let root = std::env::temp_dir().join(format!("bck-quests-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, text: &str| {
            let path = root.join("Vampire").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let path = quest_file("downtown");
        write(&path, "QuestTable\r\n{\r\n\tQuest\r\n\t{\r\n\t\t\"Title\" \"Old\"\r\n\t\tCompletionState\r\n\t\t{\r\n\t\t\t\"ID\" \"1\"\r\n\t\t\t\"AwardXP\" \"Old01\"\r\n\t\t}\r\n\t}\r\n}\r\n");
        write(TABLE, "> notes\r\nOld01 | Did it | 201");
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let table = |vfs: &VirtualFs| rewards_in(&reward_table(vfs)).map(|r| (r.0.to_owned(), r.2)).collect::<Vec<_>>();

        let mut file = load_data(&vfs, &path).unwrap();
        let at = add_quest(&mut file, "m_new", "A \"new\" one").unwrap();
        assert_eq!(at, [0, 1]);
        assert_eq!(add_stage(&mut file, &at), Ok(2));
        for points in [3, 5] {
            let place = [&at[..], &[3]].concat();
            file.set(&place, "AwardXP", Some(&reward_for("m_new", 2, points))).unwrap();
            save_data(&vfs, &path, &mut file, "m").unwrap();
            save_rewards(&vfs, file.nodes(), "m").unwrap();
            save_rewards(&vfs, file.nodes(), "m").unwrap();
            assert_eq!(table(&vfs), [("Old01".to_owned(), 2), (format!("m_new_2_{points}xp"), points)]);
        }
        let known = known_points(&vfs);
        let file = load_data(&vfs, &path).unwrap();
        let (_, quest) = quests_in(file.nodes()).nth(1).unwrap();
        assert_eq!((shown(quest.get("DisplayName").unwrap()).as_str(), quest_problem(quest)), ("A \"new\" one", None));
        let points: Vec<u32> = quests_in(file.nodes()).flat_map(|(_, q)| stages_of(q)).map(|(_, s)| points_of(s, &known)).collect();
        assert_eq!(points, [2, 0, 5]);
        let _ = fs::remove_dir_all(&root);
    }

    /// Every quest of a real install: what moves it on, and that each value can be changed alone.
    #[test]
    #[ignore = "needs the game"]
    fn real_quests() {
        let root = PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let texts = GameText::read(&vfs, "");
        let start = std::time::Instant::now();
        let uses = quest_uses(&texts);
        println!("{} uses in {:?}", uses.len(), start.elapsed());
        let known = known_points(&vfs);
        let mut titles: Vec<String> = Vec::new();
        let (mut stages, mut unset, mut free) = (0, Vec::new(), 0);
        for (area, _) in AREAS {
            let mut file = load_data(&vfs, &quest_file(area)).unwrap();
            let places: Vec<[usize; 2]> = quests_in(file.nodes()).map(|q| q.0).collect();
            for place in places {
                let quest = file.at(&place).unwrap().clone();
                assert_eq!(quest_problem(&quest), None);
                let title = quest.get("Title").unwrap().to_owned();
                for (i, s) in stages_of(&quest) {
                    stages += 1;
                    let number: u32 = s.get("ID").unwrap().parse().unwrap();
                    if !uses.iter().any(|u| u.sets && u.stage == Some(number) && u.title.eq_ignore_ascii_case(&title)) {
                        unset.push(format!("{title} {number}"));
                    }
                    let id = s.get("AwardXP").unwrap_or_default();
                    assert!(id.is_empty() || known.contains_key(&id.to_ascii_lowercase()), "{id}");
                    free += usize::from(id.is_empty());
                    let text = s.get("Description").unwrap();
                    assert_eq!(stored(&shown(text)), text.replace(['\r', '\n', '\t'], " "));
                    let deep = [place[0], place[1], i];
                    for (key, value) in [("Description", "x \\\"y\\\""), ("AwardMoney", "5"), ("Type", "failure")] {
                        let before = file.nodes().to_vec();
                        file.set(&deep, key, Some(value)).unwrap();
                        assert_eq!(file.at(&deep).unwrap().get(key), Some(value));
                        file.set(&deep, key, s.get(key)).unwrap();
                        assert_eq!(before, file.nodes(), "{title} {number} {key}");
                    }
                }
                titles.push(title);
            }
        }
        let lost: Vec<_> = uses.iter().filter(|u| !titles.iter().any(|t| t.eq_ignore_ascii_case(&u.title))).map(|u| (&u.title, texts.line(u.found))).collect();
        println!("{} quests, {stages} stages, {free} without experience; set by nothing: {unset:?}\nunknown quests: {lost:?}", titles.len());
        println!("uses by sort: {:?}", [TextSort::Map, TextSort::Dialogue, TextSort::Data, TextSort::Script].map(|s| uses.iter().filter(|u| texts.files[u.found.file].sort == s).count()));
        assert!(uses.len() > 800 && unset.len() < stages / 4);
    }
}
