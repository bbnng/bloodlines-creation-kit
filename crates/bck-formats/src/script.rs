//! The conditions and actions of conversations and of connections in maps as plain phrases: "Has the
//! item X" instead of `pc.HasItem("X")`. What no phrase fits stays code, and what nobody changed is
//! written back as it was.
//!
//! What the game does with them (`CDialogDependency`, vampire.dll): an action is cut at every `;` and
//! `&`. A condition is cut once, at a `|` (or) or `&` (and); of the two halves one can be a skill check
//! (`Persuasion 4`, `Humanity -5`: below 5) and one Python. A second one of either kind gets lost.
//! Connections are all Python, without the `pc` and `npc` of a conversation (see `connection.rs`).

/// What stands in a gap of a phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// An item's class.
    Item,
    /// A quest's title in the quest files.
    Quest,
    /// A number of the quest before it.
    Stage,
    Number,
    /// `==`, `>=`...
    Compare,
    Skill,
    /// A skill by its name in `feats.txt`.
    Feat,
    /// Empty: at least; `-`: below.
    Reach,
    Clan,
    /// A name behind `G.`, kept in saved games.
    Memory,
    /// A line of the experience table.
    Reward,
    /// An object's name in the map.
    Object,
    Mood,
    /// How strong a mood is.
    Strength,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Actions,
    Conditions,
    /// Those of a connection.
    EventActions,
    EventConditions,
    /// What happens when a quest gets to a stage: Python without `pc` and `npc` as well.
    QuestActions,
}

impl List {
    pub fn is_actions(self) -> bool {
        matches!(self, Self::Actions | Self::EventActions | Self::QuestActions)
    }

    pub fn is_event(self) -> bool {
        !matches!(self, Self::Actions | Self::Conditions)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Phrase {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    /// How it is written, then other ways the game's files write it. `$0` is a gap, `$*` anything.
    code: &'static [&'static str],
    /// The gaps and what they have in a new phrase.
    pub slots: &'static [(Slot, &'static str)],
}

const fn p(id: &'static str, label: &'static str, help: &'static str, code: &'static [&'static str], slots: &'static [(Slot, &'static str)]) -> Phrase {
    Phrase { id, label, help, code, slots }
}

pub static ACTIONS: &[Phrase] = &[
    p("shop", "Open their shop", "Give the reply a next line, and the talk goes on there when the shop closes. What they sell: Tools > Merchants.", &["npc.StartBarter(max(G.Story_State, 0), 0)", "npc.StartBarter($*)"], &[]),
    p("give", "Give an item", "The player gets it.", &["pc.GiveItem($0)"], &[(Slot::Item, "")]),
    p("take", "Take an item", "The player loses it.", &["pc.RemoveItem($0)"], &[(Slot::Item, "")]),
    p("ammo", "Give ammunition", "For a weapon the player already has, so many rounds.", &["pc.GiveAmmo($0, $1)"], &[(Slot::Item, ""), (Slot::Number, "10")]),
    p("pay", "Give money", "The player gets so many dollars.", &["pc.MoneyAdd($0)"], &[(Slot::Number, "50")]),
    p("charge", "Take money", "The player pays so many dollars.", &["pc.MoneyRemove($0)"], &[(Slot::Number, "50")]),
    p("quest", "Move a quest on", "To this stage. The first one puts the quest into the journal.", &["pc.SetQuest($0, $1)"], &[(Slot::Quest, ""), (Slot::Stage, "1")]),
    p("reward", "Give experience", "As much as this line of the experience table says.", &["pc.AwardExperience($0)"], &[(Slot::Reward, "")]),
    p("remember", "Remember", "A note that stays in the saved game, under a name of your own. Before it is set, it is 0.", &["G.$0 = $1"], &[(Slot::Memory, ""), (Slot::Number, "1")]),
    p("count", "Count up", "Adds to a remembered number.", &["G.$0 = G.$0 + $1"], &[(Slot::Memory, ""), (Slot::Number, "1")]),
    p("countdown", "Count down", "Takes away from a remembered number.", &["G.$0 = G.$0 - $1"], &[(Slot::Memory, ""), (Slot::Number, "1")]),
    p("mood", "Change their mood", "It stays after the talk, until something changes it.", &["npc.SetDisposition($0, $1)"], &[(Slot::Mood, "Neutral"), (Slot::Strength, "1")]),
    p("attack", "They attack the player", "", &["npc.SetRelationship(\"player D_HT 5\")"], &[]),
    p("flee", "They are afraid of the player", "", &["npc.SetRelationship(\"player D_FR 5\")"], &[]),
    p("trigger", "Set off a map object", "A logic_relay in the map, by its name. Its connections do the rest.", &["FindEntityByName($0).Trigger()", "__main__.FindEntityByName($0).Trigger()", "Find($0).Trigger()"], &[(Slot::Object, "")]),
    p("humanity", "Change Humanity", "1 is one more, -1 one less. Toreador get twice as much of both.", &["pc.HumanityAdd($0)"], &[(Slot::Number, "1")]),
    p("masquerade", "Masquerade violations", "1 is one more, -1 takes one back.", &["pc.ChangeMasqueradeLevel($0)"], &[(Slot::Number, "1")]),
    p("blood", "The player loses blood", "So many blood points.", &["pc.Bloodloss($0)"], &[(Slot::Number, "1")]),
    p("feed", "The player feeds on them", "", &["pc.SeductiveFeed(npc)"], &[]),
];

pub static CONDITIONS: &[Phrase] = &[
    p("feat", "Skill", "", &["pc.CalcFeat($0) $1 $2"], &[(Slot::Feat, "Persuasion"), (Slot::Compare, ">="), (Slot::Number, "3")]),
    p("skill", "Skill", "Only one per reply. Disciplines need enough blood too.", &[], &[(Slot::Skill, "Persuasion"), (Slot::Reach, ""), (Slot::Number, "3")]),
    p("has", "Has the item", "", &["pc.HasItem($0)"], &[(Slot::Item, "")]),
    p("lacks", "Does not have the item", "", &["not pc.HasItem($0)"], &[(Slot::Item, "")]),
    p("money", "Has at least so much money", "", &["pc.CurrentMoney() >= $0"], &[(Slot::Number, "50")]),
    p("quest", "Quest", "The stage the quest is in. 0: not begun.", &["pc.GetQuestState($0) $1 $2"], &[(Slot::Quest, ""), (Slot::Compare, "=="), (Slot::Stage, "1")]),
    p("clan", "Is of the clan", "", &["IsClan(pc, $0)"], &[(Slot::Clan, "Malkavian")]),
    p("noclan", "Is not of the clan", "", &["not IsClan(pc, $0)"], &[(Slot::Clan, "Nosferatu")]),
    p("level", "Humanity", "", &["pc.humanity $0 $1"], &[(Slot::Compare, ">="), (Slot::Number, "5")]),
    p("remembered", "Remembered", "A note an action set with \"Remember\". Before that it is 0.", &["G.$0 $1 $2"], &[(Slot::Memory, ""), (Slot::Compare, "=="), (Slot::Number, "1")]),
    p("first", "They talk for the first time", "", &["npc.times_talked == 1"], &[]),
    p("again", "They have talked before", "", &["npc.times_talked > 1"], &[]),
    p("man", "The player is a man", "", &["IsMale(pc)", "pc.IsMale()"], &[]),
    p("woman", "The player is a woman", "", &["not IsMale(pc)", "not pc.IsMale()"], &[]),
    p("turn", "Only one of several", "Number them: 1 of 3, 2 of 3, 3 of 3. The game picks one of them.", &["OneOfSet($0, $1)"], &[(Slot::Number, "1"), (Slot::Number, "2")]),
    p("dead", "This character is dead", "By the name in the map.", &["IsDead($0)"], &[(Slot::Object, "")]),
    p("alive", "This character is alive", "By the name in the map.", &["not IsDead($0)"], &[(Slot::Object, "")]),
];

pub const COMPARE: [(&str, &str); 6] = [("==", "is"), ("!=", "is not"), (">=", "at least"), ("<=", "at most"), (">", "more than"), ("<", "less than")];
pub const REACH: [(&str, &str); 2] = [("", "at least"), ("-", "below")];
pub const CLANS: [&str; 7] = ["Brujah", "Gangrel", "Malkavian", "Nosferatu", "Toreador", "Tremere", "Ventrue"];
/// Those the game's own conversations check.
pub const SKILLS: [&str; 14] = [
    "Persuasion", "Seduction", "Intimidate", "Haggle", "Humanity", "Dominate", "Dementation", "Presence", "Thaumaturgy", "Appearance", "Wits",
    "Intelligence", "Firearms", "Research",
];

/// The skills people use, from the game's `feats.txt`.
pub const FEATS: [&str; 9] = ["Persuasion", "Seduction", "Intimidate", "Haggle", "Intrusion", "Hacking", "Sneaking", "Inspection", "Research"];

/// Phrases about the one who talks, or that a connection says in another way.
const ONLY_TALKS: [&str; 10] = ["shop", "mood", "attack", "flee", "trigger", "feed", "skill", "first", "again", "turn"];
const ONLY_EVENTS: [&str; 2] = ["feat", "level"];
/// A stage has values of its own for money and experience.
const NOT_IN_QUESTS: [&str; 7] = ["shop", "mood", "attack", "flee", "feed", "pay", "reward"];

pub fn phrases(list: List) -> impl Iterator<Item = &'static Phrase> {
    let all = if list.is_actions() { ACTIONS } else { CONDITIONS };
    let not_here: &[&str] = match list {
        List::QuestActions => &NOT_IN_QUESTS,
        _ if list.is_event() => &ONLY_TALKS,
        _ => &ONLY_EVENTS,
    };
    all.iter().filter(|p| !not_here.contains(&p.id))
}

// ----------------------------------------------------------------------------------- reading

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Number(String),
    Text(String),
    Sign(String),
}

/// `None` if a text is not closed.
fn tokens(code: &str) -> Option<Vec<Token>> {
    let mut out: Vec<Token> = Vec::new();
    let mut rest = code.trim_start();
    while let Some(c) = rest.chars().next() {
        let run = |f: fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
        let before_number = matches!(out.last(), None | Some(Token::Sign(_))) && !matches!(out.last(), Some(Token::Sign(s)) if s == ")");
        let length = if c == '"' || c == '\'' {
            let end = rest[1..].find(c)? + 1;
            out.push(Token::Text(rest[1..end].to_owned()));
            end + 1
        } else if c.is_ascii_digit() || (c == '-' && before_number && rest[1..].starts_with(|c: char| c.is_ascii_digit())) {
            let end = 1 + rest[1..].find(|c: char| !c.is_ascii_alphanumeric() && c != '.').unwrap_or(rest.len() - 1);
            out.push(Token::Number(rest[..end].to_owned()));
            end
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let end = c.len_utf8() + rest[c.len_utf8()..].find(|c: char| !c.is_alphanumeric() && c != '_' && c != '*').unwrap_or(rest.len() - c.len_utf8());
            // only a gap may have a star
            let end = if c == '$' { end } else { run(|c| c.is_alphanumeric() || c == '_') };
            out.push(Token::Word(rest[..end].to_owned()));
            end
        } else {
            let end = if ["==", "!=", ">=", "<=", "<>"].iter().any(|s| rest.starts_with(s)) { 2 } else { c.len_utf8() };
            out.push(Token::Sign(rest[..end].to_owned()));
            end
        };
        rest = rest[length..].trim_start();
    }
    Some(out)
}

/// The first one is only there in conversations.
const PLAYER: [&str; 3] = ["pc", "FindPlayer()", "__main__.FindPlayer()"];

fn fits(slot: Slot, token: &Token) -> Option<&str> {
    match (slot, token) {
        (Slot::Item | Slot::Quest | Slot::Clan | Slot::Feat | Slot::Reward | Slot::Object | Slot::Mood, Token::Text(t)) => Some(t),
        (Slot::Stage | Slot::Number | Slot::Strength, Token::Number(n)) if n.parse::<i64>().is_ok() => Some(n),
        (Slot::Compare, Token::Sign(s)) if COMPARE.iter().any(|c| c.0 == s) => Some(s),
        (Slot::Memory, Token::Word(w)) => Some(w),
        _ => None,
    }
}

fn read(list: List, phrase: &Phrase, code: &[Token]) -> Option<Vec<String>> {
    'ways: for way in phrase.code {
        let mut values: Vec<Option<String>> = vec![None; phrase.slots.len()];
        let mut left = code;
        let way = tokens(way)?;
        for (i, want) in way.iter().enumerate() {
            match want {
                Token::Word(w) if w == "$*" => {
                    let behind = way.len() - i - 1;
                    left = &left[left.len().checked_sub(behind)?..];
                }
                Token::Word(w) if w.starts_with('$') => {
                    let n: usize = w[1..].parse().ok()?;
                    let Some(value) = left.first().and_then(|t| fits(phrase.slots[n].0, t)) else { continue 'ways };
                    if values[n].as_deref().is_some_and(|v| v != value) {
                        continue 'ways;
                    }
                    values[n] = Some(value.to_owned());
                    left = &left[1..];
                }
                Token::Word(w) if w == "pc" => {
                    let who = PLAYER.iter().skip(usize::from(list.is_event())).filter_map(|p| tokens(p)).find(|p| left.starts_with(p));
                    let Some(who) = who else { continue 'ways };
                    left = &left[who.len()..];
                }
                _ if left.first() == Some(want) => left = &left[1..],
                _ => continue 'ways,
            }
        }
        if left.is_empty() {
            return values.into_iter().collect();
        }
    }
    None
}

/// `Persuasion 4`, `Humanity -5`: the name, `-` for below, the number.
fn read_skill(code: &str) -> Option<Vec<String>> {
    let code = code.trim();
    let end = code.find(|c: char| !c.is_ascii_alphabetic() && c != '_')?;
    let (name, rest) = code.split_at(end);
    let (below, number) = match rest.trim_start().strip_prefix('-') {
        Some(n) => ("-", n.trim()),
        None => ("", rest.trim()),
    };
    let ok = !name.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    ok.then(|| [name, below, number].map(str::to_owned).to_vec())
}

/// Cuts at top-level separators, which stand outside of texts and brackets.
pub(crate) fn cut<'a>(code: &'a str, separator: impl Fn(&str, bool) -> usize) -> Vec<&'a str> {
    let (mut out, mut from, mut depth, mut quote) = (Vec::new(), 0, 0_i32, None);
    let mut at = 0;
    let mut in_word = false;
    while let Some(c) = code[at..].chars().next() {
        match quote {
            Some(q) => quote = (c != q).then_some(q),
            None => {
                let n = if depth == 0 { separator(&code[at..], in_word) } else { 0 };
                if n > 0 {
                    out.push(&code[from..at]);
                    at += n;
                    from = at;
                    in_word = false;
                    continue;
                }
                match c {
                    '"' | '\'' => quote = Some(c),
                    '(' | '[' => depth += 1,
                    ')' | ']' => depth -= 1,
                    _ => {}
                }
            }
        }
        in_word = c.is_alphanumeric() || c == '_';
        at += c.len_utf8();
    }
    out.push(&code[from..]);
    out
}

fn cut_word<'a>(code: &'a str, word: &str) -> Vec<&'a str> {
    let ends = |t: &str| !t.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    cut(code, |t, in_word| if !in_word && t.strip_prefix(word).is_some_and(ends) { word.len() } else { 0 })
}

/// One condition or action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// `None`: only code.
    phrase: Option<&'static Phrase>,
    list: List,
    values: Vec<String>,
    code: String,
}

impl Piece {
    pub fn new(list: List, id: &str) -> Self {
        let phrase = phrases(list).find(|p| p.id == id);
        let values = phrase.map(|p| p.slots.iter().map(|s| s.1.to_owned()).collect()).unwrap_or_default();
        let mut new = Self { phrase, list, values, code: String::new() };
        new.render();
        new
    }

    fn read(list: List, code: &str) -> Self {
        let code = code.trim();
        let found = tokens(code).and_then(|t| {
            let bare = |t: &[Token]| phrases(list).find_map(|p| Some((p, read(list, p, t)?)));
            // brackets around all of it do nothing
            let inner = match t.as_slice() {
                [Token::Sign(a), inner @ .., Token::Sign(b)] if a == "(" && b == ")" => Some(inner),
                _ => None,
            };
            bare(&t).or_else(|| bare(inner?))
        });
        let (phrase, values) = found.map_or((None, Vec::new()), |(p, v)| (Some(p), v));
        Self { phrase, list, values, code: code.to_owned() }
    }

    pub fn phrase(&self) -> Option<&'static Phrase> {
        self.phrase
    }

    pub fn is(&self, id: &str) -> bool {
        self.phrase().is_some_and(|p| p.id == id)
    }

    pub fn values(&self) -> &[String] {
        &self.values
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn set_code(&mut self, code: &str) {
        self.code = code.trim().to_owned();
    }

    /// Fills a gap. What would break the code is left out.
    pub fn set(&mut self, slot: usize, value: &str) {
        let Some(kind) = self.phrase().and_then(|p| p.slots.get(slot)).map(|s| s.0) else { return };
        let value: String = match kind {
            Slot::Memory => value.trim().replace(' ', "_").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect(),
            Slot::Number | Slot::Stage | Slot::Strength => {
                let minus = if value.trim().starts_with('-') { "-" } else { "" };
                let digits: String = value.chars().filter(char::is_ascii_digit).take(7).collect();
                format!("{minus}{digits}")
            }
            _ => value.trim().chars().filter(|c| !"\"'\\{};&|".contains(*c)).collect(),
        };
        self.values[slot] = value;
        self.render();
    }

    /// Whether a gap is still open, so that the code would be wrong or do nothing.
    pub fn is_open(&self) -> bool {
        let Some(phrase) = self.phrase() else { return self.code.is_empty() };
        phrase.slots.iter().zip(&self.values).any(|(s, v)| match s.0 {
            Slot::Reach => false,
            Slot::Memory => v.is_empty() || v.starts_with(|c: char| c.is_ascii_digit()),
            Slot::Number | Slot::Stage | Slot::Strength => v.parse::<i64>().is_err(),
            _ => v.is_empty(),
        })
    }

    fn render(&mut self) {
        let Some(phrase) = self.phrase() else { return };
        if phrase.id == "skill" {
            self.code = format!("{} {}{}", self.values[0], self.values[1], self.values[2]);
            return;
        }
        let (mut code, quote) = (phrase.code[0].to_owned(), if self.list.is_event() { '\'' } else { '"' });
        if self.list.is_event() {
            code = code.replace("pc", PLAYER[1]);
        }
        for (i, (slot, _)) in phrase.slots.iter().enumerate() {
            let value = &self.values[i];
            let text = match slot {
                Slot::Item | Slot::Quest | Slot::Clan | Slot::Feat | Slot::Reward | Slot::Object | Slot::Mood => format!("{quote}{value}{quote}"),
                Slot::Number | Slot::Stage | Slot::Strength if value.parse::<i64>().is_err() => "0".to_owned(),
                _ => value.clone(),
            };
            code = code.replace(&format!("${i}"), &text);
        }
        self.code = code;
    }
}

/// A condition that says "or" at its top, or is cut by the game in a way of its own.
fn is_closed(code: &str) -> bool {
    cut(code, |t, _| usize::from(t.starts_with(['|', '&']))).len() > 1
}

pub fn read_list(list: List, code: &str) -> Vec<Piece> {
    let code = code.trim();
    if code.is_empty() {
        return Vec::new();
    }
    let all = |parts: Vec<&str>| parts.into_iter().filter(|p| !p.trim().is_empty()).map(|p| Piece::read(list, p)).collect();
    if list.is_actions() {
        let ends: &[char] = if list.is_event() { &[';'] } else { &[';', '&'] };
        return all(cut(code, |t, _| usize::from(t.starts_with(ends))));
    }
    let only_code = |code: &str| Piece { phrase: None, list, values: Vec::new(), code: code.trim().to_owned() };
    let phrase = phrases(list).find(|p| p.id == "skill");
    let skill = |code: &str| read_skill(code).map(|values| Piece { phrase, list, values, code: code.trim().to_owned() });
    // an "or" is one condition; its halves are not on their own
    let python = |code: &str| if cut_word(code, "or").len() > 1 { vec![only_code(code)] } else { all(cut_word(code, "and")) };
    if list.is_event() {
        return python(code);
    }
    let either = cut(code, |t, _| usize::from(t.starts_with('|'))).len() > 1;
    match cut(code, |t, _| usize::from(t.starts_with('&'))).as_slice() {
        _ if either => vec![only_code(code)],
        [one] => skill(one).map_or_else(|| python(one), |s| vec![s]),
        [a, b] => match (skill(a), skill(b)) {
            (Some(s), None) => [vec![s], python(b)].concat(),
            (None, Some(s)) => [vec![s], python(a)].concat(),
            _ => vec![only_code(code)],
        },
        _ => vec![only_code(code)],
    }
}

pub fn write_list(list: List, pieces: &[Piece]) -> String {
    let there: Vec<&Piece> = pieces.iter().filter(|p| !p.code.is_empty()).collect();
    if list.is_actions() {
        return there.iter().map(|p| p.code()).collect::<Vec<_>>().join("; ");
    }
    let (skills, rest): (Vec<&Piece>, Vec<&Piece>) = there.into_iter().partition(|p| p.is("skill"));
    let several = rest.len() > 1;
    let python = rest.iter().map(|p| match several && cut_word(p.code(), "or").len() > 1 {
        true => format!("({})", p.code()),
        false => p.code().to_owned(),
    });
    let python = python.collect::<Vec<_>>().join(" and ");
    let all = skills.iter().map(|s| s.code()).chain((!python.is_empty()).then_some(python.as_str()));
    all.collect::<Vec<_>>().join(" & ")
}

/// Whether another phrase can join these.
pub fn can_add(list: List, pieces: &[Piece], id: &str) -> bool {
    list.is_actions() || list.is_event() || (!pieces.iter().any(|p| is_closed(p.code())) && (id != "skill" || !pieces.iter().any(|p| p.is("skill"))))
}

/// The Python in a condition, without its skill check.
pub fn python_in(condition: &str) -> Vec<&str> {
    let cut_at = |c: char| cut(condition, |t, _| usize::from(t.starts_with(c)));
    let parts = [cut_at('|'), cut_at('&')].into_iter().find(|p| p.len() > 1).unwrap_or_else(|| vec![condition]);
    parts.into_iter().map(str::trim).filter(|p| !p.is_empty() && read_skill(p).is_none()).collect()
}

/// What the game would lose of a condition, if anything.
pub fn lost(condition: &str) -> Option<&'static str> {
    let cut_at = |c: char| cut(condition, |t, _| usize::from(t.starts_with(c)));
    let parts = [cut_at('|'), cut_at('&')].into_iter().find(|p| p.len() > 1)?;
    let skills = parts.iter().filter(|p| read_skill(p).is_some()).count();
    (parts.len() > 2 || skills != 1).then_some("the game reads one skill check and one other part, joined by & or |, and forgets the rest; join other parts with \"and\"")
}

// -------------------------------------------------------------------------------------- mood

const MOOD: &str = "npc.SetDisposition(";

/// The mood in the script that runs when a character's line comes: its name and strength.
pub fn mood(script: &str) -> Option<(String, String)> {
    let (from, to) = mood_place(script)?;
    let values = Piece::read(List::Actions, &script[from..to]);
    values.is("mood").then(|| (values.values[0].clone(), values.values[1].clone()))
}

fn mood_place(script: &str) -> Option<(usize, usize)> {
    let from = script.find(MOOD)?;
    let to = from + script[from..].find(')')? + 1;
    Some((from, to))
}

/// Writes a mood into that script, or takes it out. What else is in it (a camera) stays.
pub fn with_mood(script: &str, mood: Option<(&str, &str)>) -> String {
    let new = mood.map(|(name, strength)| {
        let mut p = Piece::new(List::Actions, "mood");
        p.set(0, name);
        p.set(1, strength);
        p.code
    });
    let joined = |parts: [&str; 3]| parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" or ");
    let Some((from, to)) = mood_place(script) else { return joined([script.trim(), new.as_deref().unwrap_or(""), ""]) };
    if let Some(new) = new {
        return format!("{}{new}{}", &script[..from], &script[to..]);
    }
    // `pc.SetCamera("x") or npc.SetDisposition(...)`: the game runs it as one expression
    let (before, after) = (script[..from].trim(), script[to..].trim());
    let word = |t: &str, w: &str| t.strip_suffix(w).or(t.strip_prefix(w)).unwrap_or(t).trim().to_owned();
    let (before, after) = (word(&word(before, "or"), "and"), word(&word(after, "or"), "and"));
    joined([&before, "", &after])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: List, code: &str) -> Vec<String> {
        let name = |p: &Piece| p.phrase().map_or_else(|| format!("code {}", p.code()), |f| [&[f.id.to_owned()], p.values()].concat().join(" "));
        read_list(list, code).iter().map(name).collect()
    }

    #[test]
    fn actions_become_phrases_and_stay_as_they_were() {
        let code = "G.Met = 1;pc.GiveItem( \"item_w_knife\" ) ; __main__.FindPlayer().HumanityAdd( -1 ); npc.StartBarter(G.Story_State, 0, G.Special); doIt(\"a;b\"); G.N = G.N + 2; G.N = G.M + 2";
        let want = ["remember Met 1", "give item_w_knife", "humanity -1", "shop", "code doIt(\"a;b\")", "count N 2", "code G.N = G.M + 2"];
        assert_eq!(words(List::Actions, code), want);
        let mut pieces = read_list(List::Actions, code);
        let same = write_list(List::Actions, &pieces);
        assert!(same.starts_with("G.Met = 1; pc.GiveItem( \"item_w_knife\" ); __main__.") && words(List::Actions, &same) == want);
        pieces[1].set(0, "item_\"w_axe{};");
        pieces[2].set(0, "2");
        assert_eq!((pieces[1].code(), pieces[2].code()), ("pc.GiveItem(\"item_w_axe\")", "pc.HumanityAdd(2)"));
        let mut new = Piece::new(List::Actions, "remember");
        assert!(new.is_open());
        new.set(0, "Met the guard!");
        assert!(!new.is_open() && new.code() == "G.Met_the_guard = 1");
    }

    #[test]
    fn conditions_keep_one_skill_and_one_script() {
        for (code, want) in [
            ("Persuasion 4", vec!["skill Persuasion  4"]),
            ("Humanity -5 & G.X == 1 and not IsClan(pc,\"Tremere\")", vec!["skill Humanity - 5", "remembered X == 1", "noclan Tremere"]),
            ("(G.X>=2) and pc.GetQuestState(\"A b\") < 3", vec!["remembered X >= 2", "quest A b < 3"]),
            ("G.X == 1 or G.Y == 1", vec!["code G.X == 1 or G.Y == 1"]),
            ("Dominate 2 | IsMale(pc)", vec!["code Dominate 2 | IsMale(pc)"]),
            ("G.Orphan == 1 and OneOfSet(1,2)", vec!["remembered Orphan == 1", "turn 1 2"]),
        ] {
            assert_eq!(words(List::Conditions, code), want, "{code}");
        }
        let mut pieces = read_list(List::Conditions, "G.X == 1 or G.Y == 1");
        pieces.push(Piece::new(List::Conditions, "man"));
        pieces.push(Piece::new(List::Conditions, "skill"));
        assert_eq!(write_list(List::Conditions, &pieces), "Persuasion 3 & (G.X == 1 or G.Y == 1) and IsMale(pc)");
        assert!(!can_add(List::Conditions, &pieces, "skill") && can_add(List::Conditions, &pieces, "has"));
        assert!(!can_add(List::Conditions, &read_list(List::Conditions, "Dominate 2 | IsMale(pc)"), "has"));
        assert!(lost("Humanity 5 & Persuasion 4").is_some() && lost("G.X == 1 & G.Y == 1").is_some());
        assert!(lost("Humanity 5 & G.X == 1").is_none() && lost("G.X == 1").is_none());
    }

    #[test]
    fn connections_have_phrases_of_their_own() {
        let list = List::EventActions;
        assert_eq!(words(list, "G.A = 1;daneQuest(); __main__.FindPlayer().MoneyAdd(5); pc.MoneyAdd(5)"), ["remember A 1", "code daneQuest()", "pay 5", "code pc.MoneyAdd(5)"]);
        let mut quest = Piece::new(list, "quest");
        quest.set(0, "Title");
        assert_eq!(quest.code(), "FindPlayer().SetQuest('Title', 1)");
        assert!(phrases(list).all(|p| p.id != "shop") && phrases(List::Conditions).all(|p| p.id != "feat"));
        let all = [List::EventConditions, List::EventActions, List::QuestActions];
        for (list, p) in all.into_iter().flat_map(|list| phrases(list).map(move |p| (list, p))) {
            let mut new = Piece::new(list, p.id);
            for (i, (slot, _)) in p.slots.iter().enumerate().filter(|(_, s)| s.1.is_empty()) {
                new.set(i, if *slot == Slot::Memory { "Name" } else { "name" });
            }
            let code = write_list(list, &[new.clone(), new.clone()]);
            assert!(!code.contains("pc.") && !code.contains("(pc"), "{code}");
            assert_eq!(read_list(list, &code), [new.clone(), new], "{code}");
        }
        let code = "FindPlayer().CalcFeat('Persuasion') >= 3 and IsClan(FindPlayer(), 'Malkavian') and G.X == 2";
        assert_eq!(words(List::EventConditions, code), ["feat Persuasion >= 3", "clan Malkavian", "remembered X == 2"]);
        assert_eq!(words(List::EventConditions, "G.X == 1 & G.Y"), ["code G.X == 1 & G.Y"]);
    }

    #[test]
    fn a_mood_changes_without_the_rest() {
        let both = "pc.SetCamera(\"DialogDefault\") or npc.SetDisposition(\"Anger\", 2)";
        assert_eq!(mood(both), Some(("Anger".into(), "2".into())));
        assert_eq!(with_mood(both, Some(("Joy", "1"))), "pc.SetCamera(\"DialogDefault\") or npc.SetDisposition(\"Joy\", 1)");
        assert_eq!(with_mood(both, None), "pc.SetCamera(\"DialogDefault\")");
        assert_eq!(with_mood("", Some(("Joy", "1"))), "npc.SetDisposition(\"Joy\", 1)");
        assert_eq!(with_mood("npc.SetDisposition(\"Joy\", 1)", None), "");
        assert_eq!(mood("talkGaryLeft()"), None);
    }

    /// All conditions and actions of a real install (`BCK_DLG`: its dlg folder) survive.
    #[test]
    #[ignore = "needs the game"]
    fn real_scripts() {
        fn walk(folder: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(folder).unwrap().flatten() {
                match e.path() {
                    p if p.is_dir() => walk(&p, out),
                    p if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dlg")) => out.push(crate::text::decode(&std::fs::read(p).unwrap())),
                    _ => {}
                }
            }
        }
        let mut files = Vec::new();
        walk(std::path::Path::new(&std::env::var("BCK_DLG").unwrap()), &mut files);
        let (mut known, mut all, mut unknown) = ([0; 2], [0; 2], std::collections::BTreeMap::new());
        let plain = |t: &str| t.chars().filter(|c| !c.is_whitespace() && !";&()".contains(*c)).collect::<String>();
        for row in files.iter().flat_map(|f| crate::dlg::DlgFile::parse(f).rows).filter(|r| r.is_there()) {
            for (n, list, code) in [(0, List::Conditions, row.condition()), (1, List::Actions, row.action())] {
                if (n == 0 && row.is_npc()) || code.is_empty() {
                    continue;
                }
                let pieces = read_list(list, code);
                let mut twice = pieces.clone();
                for piece in &mut twice {
                    // what is filled in again with the same means the same
                    let before = piece.values.clone();
                    (0..before.len()).for_each(|i| piece.set(i, &before[i]));
                    assert_eq!(piece.values, before, "{code}");
                }
                let mut a: Vec<char> = plain(&write_list(list, &pieces)).chars().collect();
                let mut b: Vec<char> = plain(code).chars().collect();
                (a.sort_unstable(), b.sort_unstable()); // the skill comes first
                assert_eq!(a, b, "{code}");
                assert_eq!(read_list(list, &write_list(list, &twice)).iter().map(|p| (p.phrase, p.values.clone())).collect::<Vec<_>>(), pieces.iter().map(|p| (p.phrase, p.values.clone())).collect::<Vec<_>>(), "{code}");
                for p in &pieces {
                    all[n] += 1;
                    known[n] += usize::from(p.phrase.is_some());
                    if p.phrase.is_none() {
                        *unknown.entry(p.code.split(['(', '=']).next().unwrap().trim().to_owned()).or_insert(0) += 1;
                    }
                }
            }
        }
        let mut unknown: Vec<_> = unknown.into_iter().collect();
        unknown.sort_by_key(|u| std::cmp::Reverse(u.1));
        println!("conditions {} of {}, actions {} of {}\n{:?}", known[0], all[0], known[1], all[1], &unknown[..40.min(unknown.len())]);
    }
}
