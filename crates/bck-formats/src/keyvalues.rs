//! The game's data files (`vdata`, `scripts`, `resource`): `"key" "value"` pairs in named blocks.
//!
//! Reading, and BLSE's merge files on top (`blse/merge/<path>`), follow BLSE's
//! `src/keyvalues_merge.cpp` exactly, so the editor shows what the game will read.

use std::collections::HashSet;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Block(Vec<Node>),
}

#[derive(Debug, Clone, Eq)]
pub struct Node {
    pub key: String,
    pub value: Value,
    /// Line of the key in the file, from 1 (0 for nodes made by code).
    pub line: usize,
    /// The whole entry in the file, from its key to the end of its value.
    pub outer: Range<usize>,
    /// The value's text without its quotes, or what is between a block's braces.
    pub span: Range<usize>,
}

/// Two nodes are equal if they say the same, wherever they were written.
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.value == other.value
    }
}

impl Node {
    pub fn text(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self { key: key.into(), value: Value::Text(value.into()), line: 0, outer: 0..0, span: 0..0 }
    }

    pub fn block(key: impl Into<String>, children: Vec<Node>) -> Self {
        Self { key: key.into(), value: Value::Block(children), line: 0, outer: 0..0, span: 0..0 }
    }

    pub fn as_text(&self) -> Option<&str> {
        match &self.value {
            Value::Text(t) => Some(t),
            Value::Block(_) => None,
        }
    }

    pub fn children(&self) -> &[Node] {
        match &self.value {
            Value::Text(_) => &[],
            Value::Block(c) => c,
        }
    }

    pub fn is_block(&self) -> bool {
        matches!(self.value, Value::Block(_))
    }

    pub fn named(&self, key: &str) -> bool {
        self.key.eq_ignore_ascii_case(key)
    }

    /// The text of the first `key` directly in this block.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.children().iter().find(|n| n.named(key) && !n.is_block()).and_then(Node::as_text)
    }
}

enum Token<'a> {
    End,
    Open,
    Close,
    Text(&'a str, Range<usize>),
    Unclosed,
}

struct Lexer<'a> {
    src: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn next(&mut self) -> Token<'a> {
        let b = self.src.as_bytes();
        loop {
            while let Some(c) = b.get(self.at).filter(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0)) {
                self.line += usize::from(*c == b'\n');
                self.at += 1;
            }
            if !b[self.at..].starts_with(b"//") {
                break;
            }
            self.at += b[self.at..].iter().position(|c| *c == b'\n').unwrap_or(b.len() - self.at);
        }
        let start = self.at;
        match b.get(start) {
            None => Token::End,
            Some(b'{') => {
                self.at += 1;
                Token::Open
            }
            Some(b'}') => {
                self.at += 1;
                Token::Close
            }
            Some(b'"') => {
                self.at += 1;
                while let Some(c) = b.get(self.at).filter(|c| **c != b'"') {
                    self.line += usize::from(*c == b'\n');
                    // `\"` does not end a value
                    self.at += if *c == b'\\' && b.get(self.at + 1) == Some(&b'"') { 2 } else { 1 };
                }
                if self.at >= b.len() {
                    return Token::Unclosed;
                }
                self.at += 1;
                Token::Text(&self.src[start + 1..self.at - 1], start + 1..self.at - 1)
            }
            Some(_) => {
                while let Some(c) = b.get(self.at) {
                    let ends = matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'"');
                    if ends || b[self.at..].starts_with(b"//") {
                        break;
                    }
                    self.at += 1;
                }
                Token::Text(&self.src[start..self.at], start..self.at)
            }
        }
    }

    fn list(&mut self, depth: usize) -> Result<Vec<Node>, String> {
        if depth > 64 {
            return Err(format!("line {}: blocks are nested too deeply", self.line));
        }
        let mut out = Vec::new();
        loop {
            let token = self.next();
            let key_end = self.at;
            let key = match token {
                Token::End if depth == 0 => return Ok(out),
                Token::End => return Err("a `}` is missing at the end of the file".into()),
                Token::Close if depth > 0 => return Ok(out),
                Token::Close => return Err(format!("line {}: a `}}` too many", self.line)),
                Token::Open => return Err(format!("line {}: a name is missing before `{{`", self.line)),
                Token::Unclosed => return Err(format!("line {}: a quote is never closed", self.line)),
                Token::Text(key, inner) => {
                    let quoted = usize::from(self.src.as_bytes().get(key_end - 1) == Some(&b'"') && key_end > inner.end);
                    (key.to_owned(), inner.start - quoted)
                }
            };
            let (key, start) = key;
            let line = self.line;
            let (value, span) = match self.next() {
                Token::Open => {
                    let start = self.at;
                    let children = self.list(depth + 1)?;
                    (Value::Block(children), start..self.at - 1)
                }
                Token::Text(text, span) => (Value::Text(text.to_owned()), span),
                _ => return Err(format!("line {line}: `{key}` has no value")),
            };
            out.push(Node { key, value, line, outer: start..self.at, span });
        }
    }
}

/// Reads a data file. The error names the line.
pub fn parse(src: &str) -> Result<Vec<Node>, String> {
    let at = if src.starts_with('\u{feff}') { 3 } else if src.starts_with("ï»¿") { "ï»¿".len() } else { 0 };
    Lexer { src, at, line: 1 }.list(0)
}

/// Writes nodes the way BLSE writes merged files.
pub fn to_text(nodes: &[Node]) -> String {
    text_at(nodes, 0)
}

/// The same for entries that stand inside of `depth` blocks.
fn text_at(nodes: &[Node], depth: usize) -> String {
    fn write(nodes: &[Node], depth: usize, out: &mut String) {
        let indent = "\t".repeat(depth);
        for n in nodes {
            match &n.value {
                Value::Text(t) => out.push_str(&format!("{indent}\"{}\"\t\"{t}\"\r\n", n.key)),
                Value::Block(children) => {
                    out.push_str(&format!("{indent}\"{}\"\r\n{indent}{{\r\n", n.key));
                    write(children, depth + 1, out);
                    out.push_str(&format!("{indent}}}\r\n"));
                }
            }
        }
    }
    let mut out = String::new();
    write(nodes, depth, &mut out);
    out
}

/// Replaces the text of one value in the file and leaves every other byte alone.
pub fn with_value(src: &str, node: &Node, value: &str) -> String {
    let quoted = src[..node.span.start].ends_with('"');
    let value = if quoted { value.to_owned() } else { format!("\"{value}\"") };
    format!("{}{value}{}", &src[..node.span.start], &src[node.span.end..])
}

/// Takes one entry out of the file, with its line and the comment behind it.
pub fn without(src: &str, node: &Node) -> String {
    let (mut start, mut end) = (node.outer.start, node.outer.end);
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[end..].find('\n').map_or(src.len(), |i| end + i + 1);
    let behind = src[end..line_end].trim();
    if src[line_start..start].trim().is_empty() && (behind.is_empty() || behind.starts_with("//")) {
        (start, end) = (line_start, line_end);
    }
    format!("{}{}", &src[..start], &src[end..])
}

/// Adds entries at the end of a block, or of the file, in the file's own style.
pub fn with_entries(src: &str, block: Option<&Node>, depth: usize, entries: &[Node]) -> String {
    let mut new = text_at(entries, depth);
    if !src.contains("\r\n") && src.contains('\n') {
        new = new.replace("\r\n", "\n");
    }
    let Some(block) = block else {
        let gap = if src.is_empty() || src.ends_with('\n') { "" } else { "\r\n" };
        return format!("{src}{gap}{new}");
    };
    let brace = block.span.end;
    let line_start = src[..brace].rfind('\n').map_or(0, |i| i + 1);
    if src[line_start..brace].trim().is_empty() {
        format!("{}{new}{}", &src[..line_start], &src[line_start..])
    } else {
        format!("{} {} {}", src[..brace].trim_end(), new.trim(), &src[brace..]) // `{ "a" "b" }`
    }
}

/// The comment behind an entry on its line; the game's files explain many values that way.
pub fn comment<'a>(src: &'a str, node: &Node) -> Option<&'a str> {
    let after = if node.is_block() { node.outer.start + node.key.len() } else { node.outer.end };
    let line = src.get(after..)?.lines().next()?;
    let text = line.split_once("//")?.1.trim_matches(['/', ' ', '\t', '-', '*']);
    (!text.is_empty()).then_some(text)
}

/// Whether a value can stand between quotes in a data file.
pub fn is_writable(value: &str) -> bool {
    let unescaped_quote = value.bytes().enumerate().any(|(i, b)| b == b'"' && (i == 0 || value.as_bytes()[i - 1] != b'\\'));
    !unescaped_quote && !value.ends_with('\\')
}

// ------------------------------------------------------------------------------ merging

fn is_match_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("@match")
}

/// `Path=Value` against a block; the path is `Key` or `Sub/Key`.
fn has_path(nodes: &[Node], path: &str, value: &str) -> bool {
    match path.split_once('/') {
        None => nodes.iter().any(|n| n.named(path) && n.as_text().is_some_and(|t| t.eq_ignore_ascii_case(value))),
        Some((head, rest)) => nodes.iter().any(|n| n.is_block() && n.named(head) && has_path(n.children(), rest, value)),
    }
}

type Conditions<'a> = Vec<(&'a str, &'a str)>;

/// The `@match` lines of a merge block. `None` if one is ill-formed.
fn conditions(block: &Node) -> Option<Conditions<'_>> {
    block
        .children()
        .iter()
        .filter(|c| is_match_key(&c.key))
        .filter_map(Node::as_text)
        .map(|t| t.split_once('=').filter(|(path, _)| !path.is_empty()))
        .collect()
}

fn matches(block: &Node, conditions: &Conditions) -> bool {
    conditions.iter().all(|(path, value)| has_path(block.children(), path, value))
}

/// A block as an addition puts it in: without the merge marks.
fn fresh(node: &Node, key: &str) -> Node {
    let Value::Block(children) = &node.value else { return Node { key: key.to_owned(), ..node.clone() } };
    let children = children
        .iter()
        .filter(|c| !is_match_key(&c.key) && !c.key.starts_with('-') && c.key != "+")
        .map(|c| fresh(c, c.key.strip_prefix('+').unwrap_or(&c.key)))
        .collect();
    Node { key: key.to_owned(), value: Value::Block(children), ..node.clone() }
}

/// Applies a mod's merge file to a data file.
pub fn merge(base: &mut Vec<Node>, changes: &[Node]) {
    for m in changes {
        if is_match_key(&m.key) || matches!(m.key.as_str(), "+" | "-") {
            continue;
        }
        if let Some(key) = m.key.strip_prefix('+') {
            base.push(fresh(m, key));
            continue;
        }
        let Some(conditions) = conditions(m) else { continue };
        if let Some(key) = m.key.strip_prefix('-') {
            base.retain(|b| {
                let hit = match &m.value {
                    Value::Block(_) => b.is_block() && matches(b, &conditions),
                    Value::Text(t) => t.is_empty() || b.as_text() == Some(t),
                };
                !(b.named(key) && hit)
            });
            continue;
        }
        let target = base
            .iter_mut()
            .find(|b| b.named(&m.key) && b.is_block() == m.is_block() && matches(b, &conditions));
        match (target, &m.value) {
            (Some(Node { value: Value::Block(children), .. }), Value::Block(new)) => merge(children, new),
            (Some(b), _) => b.value = m.value.clone(),
            (None, _) => base.push(fresh(m, &m.key)),
        }
    }
}

/// What a merge file has to say to turn one file into another.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub changes: Vec<Node>,
    /// False if the result holds the same entries in another order: a merge adds at the end.
    pub same_order: bool,
}

/// The merge that turns `from` into `to`, or `None` if merging cannot express the change.
/// The result is checked by applying it.
pub fn difference(from: &[Node], to: &[Node]) -> Option<Difference> {
    let changes = changes(from, to)?;
    let mut check = from.to_vec();
    merge(&mut check, &changes);
    let same_order = check == to;
    (same_order || same_content(&check, to)).then_some(Difference { changes, same_order })
}

/// Same entries in any order; only plain values repeated under one key must keep theirs.
pub fn same_content(a: &[Node], b: &[Node]) -> bool {
    let texts = |nodes: &[Node]| {
        let mut out: Vec<(String, String)> =
            nodes.iter().filter_map(|n| Some((n.key.to_ascii_lowercase(), n.as_text()?.to_owned()))).collect();
        out.sort_by(|x, y| x.0.cmp(&y.0)); // stable: repeats stay in order
        out
    };
    let blocks = |nodes: &'_ [Node]| nodes.iter().filter(|n| n.is_block()).cloned().collect::<Vec<_>>();
    let mut left = blocks(b);
    a.len() == b.len()
        && texts(a) == texts(b)
        && blocks(a).iter().all(|x| {
            let twin = left.iter().position(|y| x.named(&y.key) && same_content(x.children(), y.children()));
            twin.map(|i| left.swap_remove(i)).is_some()
        })
}

/// Entries that tell blocks with the same name apart, best first.
const IDENTITY: [&str; 9] = ["Title", "Name", "InternalName", "Tag", "ID", "Class", "Classname", "File", "Map"];

/// The `@match` lines that pick `list[at]`: as the first hit, or as the only one if `alone`
/// (removing takes every hit). `None` if nothing tells it apart.
fn selector(list: &[Node], at: usize, alone: bool) -> Option<Vec<Node>> {
    fn texts(nodes: &[Node], path: &str, out: &mut Vec<(String, String)>) {
        for n in nodes.iter().filter(|n| !n.key.is_empty() && !n.key.contains(['/', '='])) {
            match &n.value {
                Value::Text(t) => out.push((format!("{path}{}", n.key), t.clone())),
                Value::Block(children) => texts(children, &format!("{path}{}/", n.key), out),
            }
        }
    }
    let block = &list[at];
    let picks = |c: &Conditions| {
        let mut hits = (0..list.len()).filter(|i| list[*i].is_block() && list[*i].named(&block.key) && matches(&list[*i], c));
        hits.next() == Some(at) && !(alone && hits.next().is_some())
    };
    if picks(&Vec::new()) {
        return Some(Vec::new());
    }
    let mut all = Vec::new();
    texts(block.children(), "", &mut all);
    all.sort_by_key(|(key, _)| {
        let known = IDENTITY.iter().position(|k| key.eq_ignore_ascii_case(k)).unwrap_or(IDENTITY.len());
        (key.matches('/').count(), known) // stable: otherwise in file order
    });
    let all: Conditions = all.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let line = |(key, value): (&str, &str)| Node::text("@match", format!("{key}={value}"));
    let one = all.iter().map(|pair| vec![*pair]).find(|c| picks(c));
    one.or_else(|| picks(&all).then_some(all)).map(|c| c.into_iter().map(line).collect())
}

/// For each entry of `from` its counterpart in `to`: equal ones first, then the most alike.
fn pair_up(from: &[Node], to: &[Node]) -> Vec<Option<usize>> {
    let mut partner: Vec<Option<usize>> = vec![None; from.len()];
    let mut taken = vec![false; to.len()];
    for (i, old) in from.iter().enumerate() {
        let equal = |j: &usize| !taken[*j] && to[*j].named(&old.key) && to[*j].value == old.value;
        if let Some(j) = (0..to.len()).find(equal) {
            partner[i] = Some(j);
            taken[j] = true;
        }
    }
    let mut alike = Vec::new();
    for (i, old) in from.iter().enumerate().filter(|(i, _)| partner[*i].is_none()) {
        for (j, new) in to.iter().enumerate().filter(|(j, _)| !taken[*j]) {
            if !new.named(&old.key) || new.is_block() != old.is_block() {
                continue;
            }
            let shared = old.children().iter().filter(|c| new.children().contains(c)).count();
            let id = IDENTITY.iter().find_map(|k| old.get(k).map(|v| (*k, v)));
            let same_id = id.is_none_or(|(k, v)| new.get(k) == Some(v));
            if same_id || shared * 2 >= old.children().len() {
                alike.push((std::cmp::Reverse(shared + usize::from(same_id)), i.abs_diff(j), i, j));
            }
        }
    }
    alike.sort_unstable();
    for (_, _, i, j) in alike {
        if partner[i].is_none() && !taken[j] {
            partner[i] = Some(j);
            taken[j] = true;
        }
    }
    partner
}

/// The places in `to` of everything that is new or different, with the blocks around it.
pub fn changed_places(from: &[Node], to: &[Node]) -> HashSet<Vec<usize>> {
    fn walk(from: &[Node], to: &[Node], at: &mut Vec<usize>, out: &mut HashSet<Vec<usize>>) {
        let mut old_of = vec![None; to.len()];
        pair_up(from, to).iter().enumerate().for_each(|(i, j)| {
            if let Some(j) = j {
                old_of[*j] = Some(i);
            }
        });
        for (j, new) in to.iter().enumerate() {
            let old = old_of[j].map(|i: usize| &from[i]);
            if old.is_some_and(|o| o.value == new.value) {
                continue;
            }
            at.push(j);
            out.insert(at.clone());
            if let Some(old) = old {
                walk(old.children(), new.children(), at, out);
            }
            at.pop();
        }
    }
    let mut out = HashSet::new();
    walk(from, to, &mut Vec::new(), &mut out);
    out
}

/// The merge from one list to the other, or `None` if BLSE's rules cannot say it. Each step is
/// written for the state the steps before it leave behind.
fn changes(from: &[Node], to: &[Node]) -> Option<Vec<Node>> {
    let partner = pair_up(from, to);
    let mut out = Vec::new();
    let mut state = from.to_vec();
    let mut ids: Vec<Option<usize>> = (0..from.len()).map(Some).collect();
    let added = |new: &Node| Node { key: format!("+{}", new.key), ..new.clone() };
    for (i, old) in from.iter().enumerate() {
        let new = partner[i].map(|j| &to[j]);
        if new.is_some_and(|n| n.value == old.value) {
            continue;
        }
        let at = ids.iter().position(|id| *id == Some(i))?;
        let changed = match (new, &old.value) {
            (Some(new), Value::Block(children)) => selector(&state, at, false).and_then(|mut inner| {
                inner.extend(changes(children, new.children())?);
                Some(Node::block(old.key.clone(), inner))
            }),
            (Some(new), Value::Text(_)) => {
                let first = state.iter().position(|n| n.named(&old.key) && !n.is_block()) == Some(at);
                first.then(|| new.clone())
            }
            (None, _) => None,
        };
        let mut steps = Vec::new();
        if let Some(change) = changed {
            steps.push(change);
        } else {
            // Take it out, and put the new one in.
            steps.push(match &old.value {
                Value::Block(_) => Node::block(format!("-{}", old.key), selector(&state, at, true)?),
                Value::Text(text) => Node::text(format!("-{}", old.key), text),
            });
            ids.remove(at);
            if let Some(new) = new {
                steps.push(added(new));
                ids.push(None);
            }
        }
        merge(&mut state, &steps);
        if state.len() != ids.len() {
            return None; // a removal took more than one entry
        }
        out.extend(steps);
    }
    let new: Vec<Node> = (0..to.len()).filter(|j| !partner.contains(&Some(*j))).map(|j| added(&to[j])).collect();
    merge(&mut state, &new);
    out.extend(new);
    same_content(&state, to).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = "// Katana\r\nWeaponData\r\n{\r\n\t\"printname\"\t\"Katana\"\r\n\t\"path\"\t\"a\\b.wav\" // note\r\n\tbucket 0\r\n\tSoundData\r\n\t{\r\n\t\t\"swish\" { \"sound1\" \"x\" }\r\n\t}\r\n}\r\n";

    #[test]
    fn reads_and_changes_one_value_in_place() {
        let nodes = parse(ITEM).unwrap();
        assert_eq!(nodes[0].get("PrintName"), Some("Katana"));
        assert_eq!((nodes[0].get("path"), nodes[0].children()[1].line), (Some("a\\b.wav"), 5));
        let new = with_value(ITEM, &nodes[0].children()[0], "Old Katana");
        assert_eq!(new, ITEM.replace("\"Katana\"", "\"Old Katana\""));
        let new = with_value(ITEM, &nodes[0].children()[2], "3");
        assert_eq!(new, ITEM.replace("bucket 0", "bucket \"3\""));
        assert_eq!(parse(&to_text(&nodes)).unwrap(), nodes);
        let sound = &nodes[0].children()[3];
        assert_eq!(&ITEM[sound.outer.clone()], &ITEM[ITEM.find("SoundData").unwrap()..ITEM.rfind('}').unwrap() - 2]);
        let gone = without(ITEM, &nodes[0].children()[1]);
        assert_eq!(gone, ITEM.replace("\t\"path\"\t\"a\\b.wav\" // note\r\n", ""));
        assert_eq!(without("a { b c d e }", &parse("a { b c d e }").unwrap()[0].children()[0]), "a {  d e }");
        let more = with_entries(ITEM, Some(sound), 2, &[Node::block("new", vec![Node::text("k", "v")])]);
        let again = parse(&more).unwrap();
        assert_eq!(again[0].children()[3].children()[1], Node::block("new", vec![Node::text("k", "v")]));
        assert!(more.contains("\t\t\"new\"\r\n\t\t{\r\n\t\t\t\"k\"\t\"v\"\r\n\t\t}\r\n\t}"), "{more}");
        assert_eq!(with_entries("a { b c }", Some(&parse("a { b c }").unwrap()[0]), 1, &[Node::text("d", "e")]), "a { b c \"d\"\t\"e\" }");
        assert_eq!((comment(ITEM, &nodes[0].children()[1]), comment(ITEM, &nodes[0])), (Some("note"), None));
        let places = changed_places(&nodes, &again);
        assert_eq!(places, HashSet::from([vec![0], vec![0, 3], vec![0, 3, 1]]));
        assert!(parse("a { b c").unwrap_err().contains('}'));
        assert!(parse("a \"b\" }").unwrap_err().contains("line 1"));
        assert!(is_writable("a \\\"b\\\"") && !is_writable("a \"b\"") && !is_writable("b\\"));
    }

    #[test]
    fn differences_are_merge_files_that_give_the_wanted_result() {
        let base = "T { Quest { \"Title\" \"A\" \"Name\" \"a\" State { \"ID\" \"1\" } State { \"ID\" \"2\" \"x\" \"1\" } } Quest { \"Title\" \"B\" \"n\" \"1\" \"n\" \"2\" } }";
        let cases = [
            base.replace("\"Name\" \"a\"", "\"Name\" \"changed\""),
            base.replace("\"x\" \"1\"", "\"x\" \"5\" \"y\" \"6\""),
            base.replace("\"n\" \"2\"", "\"n\" \"3\""),
            base.replace("\"n\" \"1\" ", ""),
            // the first quest now looks like the second one did
            base.replace("\"Title\" \"A\"", "\"Title\" \"B\"").replace("\"n\" \"2\"", "\"n\" \"2\" \"m\" \"1\""),
            base.replace("State { \"ID\" \"1\" }", ""),
            base.replace("State { \"ID\" \"2\" \"x\" \"1\" }", ""),
            base.replace(" Quest { \"Title\" \"B\"", " Quest { \"Title\" \"C\" \"n\" \"9\" } Quest { \"Title\" \"B\""),
        ];
        let from = parse(base).unwrap();
        for case in &cases {
            let to = parse(case).unwrap();
            let changes = difference(&from, &to).unwrap_or_else(|| panic!("{case}")).changes;
            let mut merged = from.clone();
            merge(&mut merged, &parse(&to_text(&changes)).unwrap());
            assert!(same_content(&merged, &to), "{case}\n{}", to_text(&changes));
        }
        assert_eq!(difference(&from, &from), Some(Difference { changes: Vec::new(), same_order: true }));
        // only the changed value is in the file
        let one = to_text(&difference(&from, &parse(&cases[1]).unwrap()).unwrap().changes);
        assert!(one.contains("ID=2") && one.contains("\"x\"\t\"5\"") && !one.contains("Title"), "{one}");
    }
}
