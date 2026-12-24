//! BLSE map entity patches (`blse/maps/<map>.txt`, Stripper:Source format).
//!
//! This follows BLSE's `src/entity_lump.cpp` rule for rule, because an export is only right if the
//! game reads it the way the editor does. The rules that are easy to get wrong:
//! - `replace` sets **every** key of that name, and does nothing if the entity has none.
//! - `modify` runs replace, delete, insert in that order, whatever order they are written in.
//! - `delete` and `match` values are wildcards (`*`, `?`) and compare without case.
//! - `match` applies to every entity that matches, never to `worldspawn`.
//! - A label may be followed by several `{ }` blocks; one syntax error discards the whole file.

pub type KeyValues = Vec<(String, String)>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModifyBlock {
    pub match_kvs: KeyValues,
    pub replace_kvs: KeyValues,
    pub delete_kvs: KeyValues,
    pub insert_kvs: KeyValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchOp {
    Filter(KeyValues),
    Add(KeyValues),
    Modify(ModifyBlock),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlseMapPatch {
    pub ops: Vec<PatchOp>,
}

/// Anything that carries an entity's key/value pairs.
pub trait HasKeyValues {
    fn key_values(&self) -> &KeyValues;
    fn key_values_mut(&mut self) -> &mut KeyValues;
}

impl BlseMapPatch {
    /// Parses a patch file. BLSE skips a file with a syntax error completely, so this fails too.
    pub fn parse(text: &str) -> Result<Self, String> {
        #[derive(Clone, Copy)]
        enum Kind {
            Filter,
            Add,
            Modify,
        }
        let mut lx = Lexer::new(text);
        let mut ops = Vec::new();
        let mut kind: Option<Kind> = None;
        loop {
            match (lx.next(), kind) {
                (Tok::End, _) => return Ok(Self { ops }),
                (Tok::Label(l), _) => {
                    kind = Some(match l.to_ascii_lowercase().as_str() {
                        "filter" | "remove" => Kind::Filter,
                        "add" => Kind::Add,
                        "modify" => Kind::Modify,
                        _ => return lx.fail("unknown section (filter:, add: or modify: expected)"),
                    });
                }
                (Tok::Open, Some(Kind::Filter)) => {
                    let kvs = lx.pairs()?;
                    if kvs.is_empty() {
                        return lx.fail("an empty filter would remove every entity");
                    }
                    ops.push(PatchOp::Filter(kvs));
                }
                (Tok::Open, Some(Kind::Add)) => ops.push(PatchOp::Add(lx.pairs()?)),
                (Tok::Open, Some(Kind::Modify)) => {
                    let mut block = ModifyBlock::default();
                    loop {
                        let label = match lx.next() {
                            Tok::Close => break,
                            Tok::Label(l) => l.to_ascii_lowercase(),
                            _ => return lx.fail("match:, replace:, delete: or insert: expected"),
                        };
                        let target = match label.as_str() {
                            "match" => &mut block.match_kvs,
                            "replace" => &mut block.replace_kvs,
                            "delete" => &mut block.delete_kvs,
                            "insert" => &mut block.insert_kvs,
                            _ => return lx.fail("match:, replace:, delete: or insert: expected"),
                        };
                        if lx.next() != Tok::Open {
                            return lx.fail("'{' was expected");
                        }
                        target.extend(lx.pairs()?);
                    }
                    if block.match_kvs.is_empty() {
                        return lx.fail("modify: without match:");
                    }
                    ops.push(PatchOp::Modify(block));
                }
                _ => return lx.fail("a section (filter:, add:, modify:) or '{' was expected"),
            }
        }
    }

    /// Applies the patch. `added` builds the caller's entity type for each `add:` block.
    /// Returns how many entities were removed, added or changed.
    pub fn apply<E: HasKeyValues>(
        &self,
        entities: &mut Vec<E>,
        mut added: impl FnMut(KeyValues) -> E,
    ) -> usize {
        let mut applied = 0;
        for op in &self.ops {
            match op {
                PatchOp::Add(kvs) => {
                    if !kvs.is_empty() {
                        entities.push(added(kvs.clone()));
                        applied += 1;
                    }
                }
                PatchOp::Filter(m) => {
                    let before = entities.len();
                    entities.retain(|e| !entity_matches(e.key_values(), m));
                    applied += before - entities.len();
                }
                PatchOp::Modify(block) => {
                    for ent in entities.iter_mut() {
                        if entity_matches(ent.key_values(), &block.match_kvs) {
                            block.apply(ent.key_values_mut());
                            applied += 1;
                        }
                    }
                }
            }
        }
        applied
    }

    /// Writes the patch in BLSE's syntax.
    pub fn to_text(&self) -> String {
        fn block(out: &mut String, indent: &str, label: &str, kvs: &KeyValues) {
            out.push_str(&format!("{indent}{label}:\n{indent}{{\n"));
            for (k, v) in kvs {
                out.push_str(&format!("{indent}    \"{k}\" \"{v}\"\n"));
            }
            out.push_str(&format!("{indent}}}\n"));
        }
        let mut out = String::new();
        for op in &self.ops {
            match op {
                PatchOp::Filter(kvs) => block(&mut out, "", "filter", kvs),
                PatchOp::Add(kvs) => block(&mut out, "", "add", kvs),
                PatchOp::Modify(m) => {
                    out.push_str("modify:\n{\n");
                    block(&mut out, "    ", "match", &m.match_kvs);
                    for (label, kvs) in [
                        ("replace", &m.replace_kvs),
                        ("delete", &m.delete_kvs),
                        ("insert", &m.insert_kvs),
                    ] {
                        if !kvs.is_empty() {
                            block(&mut out, "    ", label, kvs);
                        }
                    }
                    out.push_str("}\n");
                }
            }
            out.push('\n');
        }
        out
    }
}

impl ModifyBlock {
    /// The replace/delete/insert lists that turn `old` into `new` (`match_kvs` is left empty).
    pub fn between(old: &KeyValues, new: &KeyValues) -> Self {
        let mut block = Self::default();
        // A key that exists exactly once on both sides can be replaced in place.
        for (k, v) in new {
            let mut before = old.iter().filter(|(ok, _)| ok.eq_ignore_ascii_case(k));
            if let (Some((_, ov)), None) = (before.next(), before.next())
                && ov != v
                && count_key(new, k) == 1
            {
                block.replace_kvs.push((k.clone(), v.clone()));
            }
        }
        // Repeated keys (entity outputs): remove exactly the old pairs, then insert the new ones.
        let mut rest = old.clone();
        block.apply(&mut rest);
        block.delete_kvs = missing_from(&rest, new);
        let mut rest = old.clone();
        block.apply(&mut rest);
        block.insert_kvs = missing_from(new, &rest);
        block
    }

    pub fn is_noop(&self) -> bool {
        self.replace_kvs.is_empty() && self.delete_kvs.is_empty() && self.insert_kvs.is_empty()
    }

    pub fn apply(&self, kvs: &mut KeyValues) {
        for (rk, rv) in &self.replace_kvs {
            for (k, v) in kvs.iter_mut() {
                if k.eq_ignore_ascii_case(rk) {
                    v.clone_from(rv);
                }
            }
        }
        for (dk, dv) in &self.delete_kvs {
            kvs.retain(|(k, v)| !(k.eq_ignore_ascii_case(dk) && wildcard_match_ci(dv, v)));
        }
        kvs.extend(self.insert_kvs.iter().cloned());
    }
}

fn count_key(kvs: &KeyValues, key: &str) -> usize {
    kvs.iter().filter(|(k, _)| k.eq_ignore_ascii_case(key)).count()
}

/// The pairs of `a` that `b` does not have (counting repeated pairs).
pub fn missing_from(a: &KeyValues, b: &KeyValues) -> KeyValues {
    let mut left: Vec<&(String, String)> = b.iter().collect();
    a.iter()
        .filter(|(k, v)| {
            match left
                .iter()
                .position(|(bk, bv)| bk.eq_ignore_ascii_case(k) && bv == v)
            {
                Some(i) => {
                    left.swap_remove(i);
                    false
                }
                None => true,
            }
        })
        .cloned()
        .collect()
}

/// Same pairs, in any order.
pub fn same_pairs(a: &KeyValues, b: &KeyValues) -> bool {
    a.len() == b.len() && missing_from(a, b).is_empty()
}

pub fn is_worldspawn(ent: &KeyValues) -> bool {
    ent.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("classname"))
        .is_some_and(|(_, v)| v.eq_ignore_ascii_case("worldspawn"))
}

pub fn entity_matches(ent: &KeyValues, match_kvs: &KeyValues) -> bool {
    !is_worldspawn(ent)
        && match_kvs.iter().all(|(mk, mv)| {
            ent.iter()
                .any(|(ek, ev)| ek.eq_ignore_ascii_case(mk) && wildcard_match_ci(mv, ev))
        })
}

/// Case-insensitive (ASCII) glob matcher supporting `*` and `?`.
pub fn wildcard_match_ci(pattern: &str, text: &str) -> bool {
    let lower = |s: &str| -> Vec<char> { s.chars().map(|c| c.to_ascii_lowercase()).collect() };
    let (p, t) = (lower(pattern), lower(text));
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if p.get(pi) == Some(&'*') {
            star = Some((pi, ti));
            pi += 1;
        } else if p.get(pi).is_some_and(|&c| c == '?' || c == t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some((sp, st)) = star {
            star = Some((sp, st + 1));
            pi = sp + 1;
            ti = st + 1;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// True if `value` can stand between quotes in a patch file and be read back unchanged.
pub fn is_writable(value: &str) -> bool {
    let quoted = format!("\"{value}\"");
    let mut lx = Lexer::new(&quoted);
    !value.contains(['\n', '\r', '\0'])
        && lx.next() == Tok::Str(value.to_owned())
        && lx.next() == Tok::End
}

#[derive(Debug, PartialEq, Eq)]
enum Tok {
    End,
    Open,
    Close,
    Str(String),
    Label(String),
    Error,
}

struct Lexer<'a> {
    text: &'a str,
    i: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a str) -> Self {
        // A UTF-8 byte order mark, as itself or as Windows-1252 shows it.
        let text = text
            .strip_prefix('\u{feff}')
            .or_else(|| text.strip_prefix("ï»¿"))
            .unwrap_or(text);
        Self { text, i: 0, line: 1 }
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} on line {}", self.line))
    }

    fn at_line_start(&self) -> bool {
        let before = self.text[..self.i].trim_end_matches([' ', '\t']);
        before.is_empty() || before.ends_with(['\n', '\r'])
    }

    fn next(&mut self) -> Tok {
        let s = self.text.as_bytes();
        loop {
            while self.i < s.len() && matches!(s[self.i], b' ' | b'\t' | b'\r' | b'\n' | 0) {
                if s[self.i] == b'\n' {
                    self.line += 1;
                }
                self.i += 1;
            }
            if self.i >= s.len() {
                return Tok::End;
            }
            let comment = s[self.i..].starts_with(b"//")
                || (matches!(s[self.i], b';' | b'#') && self.at_line_start());
            if !comment {
                break;
            }
            while self.i < s.len() && s[self.i] != b'\n' {
                self.i += 1;
            }
        }
        match s[self.i] {
            b'{' => {
                self.i += 1;
                Tok::Open
            }
            b'}' => {
                self.i += 1;
                Tok::Close
            }
            b'"' => {
                self.i += 1;
                let start = self.i;
                // `\"` does not end a value (`masterRefill(\"box1 2\")`); it is kept as written.
                while self.i < s.len() && s[self.i] != b'"' {
                    if s[self.i] == b'\n' {
                        self.line += 1;
                    }
                    if s[self.i] == b'\\' && s.get(self.i + 1) == Some(&b'"') {
                        self.i += 1;
                    }
                    self.i += 1;
                }
                if self.i >= s.len() {
                    return Tok::Error;
                }
                self.i += 1;
                Tok::Str(self.text[start..self.i - 1].to_owned())
            }
            _ => {
                let start = self.i;
                while self.i < s.len()
                    && !matches!(s[self.i], b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'"')
                {
                    self.i += 1;
                }
                let word = &self.text[start..self.i];
                match word.strip_suffix(':') {
                    Some(label) => Tok::Label(label.to_owned()),
                    None => Tok::Str(word.to_owned()),
                }
            }
        }
    }

    /// The pairs of one block, after its `{`.
    fn pairs(&mut self) -> Result<KeyValues, String> {
        let mut out = Vec::new();
        loop {
            match self.next() {
                Tok::Close => return Ok(out),
                Tok::Str(k) => match self.next() {
                    Tok::Str(v) => out.push((k, v)),
                    _ => return self.fail("a value was expected"),
                },
                _ => return self.fail("a key or '}' was expected"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bsp::BspEntity;

    fn kvs(pairs: &[(&str, &str)]) -> KeyValues {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }
    fn ent(pairs: &[(&str, &str)]) -> BspEntity {
        BspEntity { properties: kvs(pairs) }
    }
    fn apply(patch: &BlseMapPatch, ents: &mut Vec<BspEntity>) -> usize {
        patch.apply(ents, |properties| BspEntity { properties })
    }

    #[test]
    fn parses_and_applies_like_blse() {
        let mut ents = vec![
            ent(&[("classname", "worldspawn"), ("targetname", "bum_0")]),
            ent(&[("classname", "npc_VBum"), ("targetname", "bum_1")]),
            ent(&[("classname", "npc_VBum"), ("targetname", "rat_1")]),
            ent(&[
                ("classname", "func_door"),
                ("targetname", "door_pawn"),
                ("spawnflags", "256"),
                ("OnOpen", "a"),
                ("OnOpen", "b"),
            ]),
        ];
        let patch = BlseMapPatch::parse(
            r#"
            // several blocks under one label
            filter: { "targetname" "bum_*" } { "targetname" "rat_?" }
            modify:
            {
                insert:  { "OnOpen" "say(\"hi\")" }
                match:   { "classname" "FUNC_door" }
                replace: { "OnOpen" "c" "missing" "x" }
            }
            add: { "classname" "prop_dynamic" }
            "#,
        )
        .unwrap();
        assert_eq!(apply(&patch, &mut ents), 4);
        assert_eq!(ents.len(), 3, "worldspawn is never removed");
        // `replace` sets every key of that name and never creates one.
        assert_eq!(
            ents[1].properties[3..],
            kvs(&[("OnOpen", "c"), ("OnOpen", "c"), ("OnOpen", r#"say(\"hi\")"#)])
        );
        assert!(ents[1].get("missing").is_none());
        assert_eq!(BlseMapPatch::parse(&patch.to_text()).unwrap(), patch);
    }

    #[test]
    fn a_syntax_error_discards_the_file() {
        for bad in ["filter: { }", "modify: { replace: { a b } }", "add: { a }", "oops: { }", "{ a b }"] {
            assert!(BlseMapPatch::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn modify_between_handles_repeated_outputs() {
        let cases = [
            // move an entity that has two outputs of the same name
            (vec![("origin", "0 0 0"), ("OnT", "a"), ("OnT", "b")], vec![("origin", "1 0 0"), ("OnT", "a"), ("OnT", "b")]),
            // change one of them, the wildcard in it must not take its neighbour along
            (vec![("OnT", "a*"), ("OnT", "ab"), ("OnT", "c")], vec![("OnT", "x"), ("OnT", "ab"), ("OnT", "c")]),
            // the same pair twice, one of them removed
            (vec![("OnT", "a"), ("OnT", "a")], vec![("OnT", "a")]),
            // one becomes two, two become one, differing only in case
            (vec![("OnT", "a")], vec![("OnT", "a"), ("OnT", "A")]),
            (vec![("OnT", "a"), ("OnT", "b")], vec![("OnT", "c")]),
            (vec![("skin", "1"), ("gone", "")], vec![("skin", "2"), ("new", "")]),
        ];
        for (old, new) in cases {
            let (old, new) = (kvs(&old), kvs(&new));
            let mut got = old.clone();
            ModifyBlock::between(&old, &new).apply(&mut got);
            assert!(same_pairs(&got, &new), "{old:?} -> {new:?}, got {got:?}");
        }
    }

    #[test]
    fn values_that_cannot_be_written_are_recognised() {
        assert!(is_writable("") && is_writable("a // b") && is_writable(r#"f(\"x\")"#));
        assert!(!is_writable("a\"b") && !is_writable("ends in \\") && !is_writable("two\nlines"));
    }
}
