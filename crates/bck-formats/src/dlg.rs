//! Troika VTMB Dialogue (`.dlg`) parser, editor model, and BLSE merge exporter.
//!
//! Each row in a VTMB `.dlg` file consists of 13 brace-delimited columns:
//! `{ id }{ male_text }{ female_text }{ link_id }{ condition }{ action }{ ... }`
//!
//! BLSE supports non-destructive dialogue overrides via `blse/merge/dlg/<area>/<npc>.dlg`,
//! containing only the modified or newly added rows.

use crate::script::{self, List};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlgRow {
    /// The columns without the padding around them.
    pub cols: Vec<String>,
    /// The columns exactly as the file has them, so unchanged ones are written back unchanged.
    raw: Vec<String>,
}

/// The game shows no more replies than this at once.
pub const MOST_REPLIES: usize = 4;
/// The game copies a condition or action into a space of this size.
const LONGEST_SCRIPT: usize = 255;

impl DlgRow {
    /// A spare line: only its number.
    pub fn empty(id: i32) -> Self {
        let mut cols = vec![String::new(); 13];
        cols[0] = id.to_string();
        Self { cols, raw: vec!["\t".into(); 13] }
    }

    /// The game skips lines without a first text.
    pub fn is_there(&self) -> bool {
        !self.male_text().is_empty()
    }

    /// Said by the character, not one of the player's replies.
    pub fn is_npc(&self) -> bool {
        self.link_id().starts_with('#')
    }

    fn says(&self, marker: &str) -> bool {
        self.male_text().to_ascii_lowercase().contains(marker)
    }

    /// Not a reply but a rule: start with the line it links to if its condition is true.
    pub fn is_start(&self) -> bool {
        self.says("(starting condition)")
    }

    /// The conversation goes on by itself, without a choice.
    pub fn is_automatic(&self) -> bool {
        self.says("(auto-link)") || self.says("(auto-end)")
    }

    /// Sets the text. The one for a female player changes with it unless it was another.
    pub fn say(&mut self, text: &str) {
        if self.female_text() == self.male_text() {
            self.set_col(2, text.to_owned());
        }
        self.set_col(1, text.to_owned());
    }

    /// Takes out everything but the number.
    pub fn clear(&mut self) {
        self.cols.iter_mut().skip(1).for_each(String::clear);
    }

    /// Parses one line of a `.dlg` file. `None` if the line is no row.
    pub fn parse(line: &str) -> Option<Self> {
        row_number(line)?;
        let mut raw = Vec::with_capacity(13);
        let mut rest = line;
        while let Some(open) = rest.find('{') {
            let inner = &rest[open + 1..];
            let close = inner.find('}').unwrap_or(inner.len());
            raw.push(inner[..close].to_owned());
            rest = inner.get(close + 1..).unwrap_or("");
        }
        if raw.len() < 4 {
            return None;
        }
        raw.resize(raw.len().max(13), "\t".to_owned());
        let cols = raw.iter().map(|c| c.trim().to_owned()).collect();
        Some(Self { cols, raw })
    }

    pub fn id(&self) -> i32 {
        self.cols
            .first()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(0)
    }

    pub fn male_text(&self) -> &str {
        self.cols.get(1).map(String::as_str).unwrap_or("")
    }

    pub fn female_text(&self) -> &str {
        self.cols.get(2).map(String::as_str).unwrap_or("")
    }

    pub fn link_id(&self) -> &str {
        self.cols.get(3).map(String::as_str).unwrap_or("")
    }

    pub fn condition(&self) -> &str {
        self.cols.get(4).map(String::as_str).unwrap_or("")
    }

    pub fn action(&self) -> &str {
        self.cols.get(5).map(String::as_str).unwrap_or("")
    }

    pub fn set_col(&mut self, idx: usize, val: String) {
        if self.cols.len() <= idx {
            self.cols.resize(idx + 1, String::new());
        }
        self.cols[idx] = val.trim().to_owned();
    }

    /// Returns true if male or female text contains `[bracket]` notes (which VTMB strips at runtime).
    pub fn has_bracket_note(&self) -> bool {
        (self.male_text().contains('[') && self.male_text().contains(']'))
            || (self.female_text().contains('[') && self.female_text().contains(']'))
    }

    /// Writes the row in the game's format (`{\tvalue\t}` columns).
    pub fn to_dlg_line(&self) -> String {
        let mut out = String::new();
        for (i, val) in self.cols.iter().enumerate() {
            match self.raw.get(i) {
                Some(raw) if raw.trim() == val => out.push_str(&format!("{{{raw}}}")),
                _ if val.is_empty() => out.push_str("{\t}"),
                _ => out.push_str(&format!("{{\t{val}\t}}")),
            }
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct DlgFile {
    pub rows: Vec<DlgRow>,
    pub original_rows: Vec<DlgRow>,
}

impl DlgFile {
    /// Parses a VTMB `.dlg` file into structured rows.
    pub fn parse(text: &str) -> Self {
        let mut rows: Vec<DlgRow> = text.lines().filter_map(DlgRow::parse).collect();
        rows.sort_by_key(DlgRow::id); // as the game does; lines of mods stand at the end
        Self {
            original_rows: rows.clone(),
            rows,
        }
    }

    /// The rows edited since the file was opened or last exported.
    pub fn changed_rows(&self) -> impl Iterator<Item = &DlgRow> {
        self.rows.iter().filter(|row| self.is_changed(row))
    }

    pub fn is_changed(&self, row: &DlgRow) -> bool {
        let at = self.original_rows.partition_point(|r| r.id() < row.id());
        !self.original_rows[at..].iter().take_while(|r| r.id() == row.id()).any(|r| r == row)
    }

    pub fn index_of(&self, id: i32) -> Option<usize> {
        let at = self.rows.partition_point(|r| r.id() < id);
        self.rows.get(at).filter(|r| r.id() == id).map(|_| at)
    }

    /// The replies the player can give to a line of the character: what follows it, up to the next
    /// line of the character.
    pub fn replies(&self, at: usize) -> Vec<usize> {
        if !self.rows.get(at).is_some_and(DlgRow::is_npc) {
            return Vec::new();
        }
        let after = self.rows.iter().enumerate().skip(at + 1).filter(|(_, r)| r.is_there());
        after.take_while(|(_, r)| !r.is_npc() && !r.is_start()).map(|(i, _)| i).collect()
    }

    /// The character's line that comes after a reply.
    pub fn next(&self, at: usize) -> Option<usize> {
        self.index_of(self.rows.get(at)?.link_id().parse().ok()?)
    }

    /// Replies and starting rules that lead to a line.
    pub fn leading_to(&self, at: usize) -> Vec<usize> {
        let Some(id) = self.rows.get(at).map(|r| r.id().to_string()) else { return Vec::new() };
        self.rows.iter().enumerate().filter(|(_, r)| r.is_there() && r.link_id() == id).map(|(i, _)| i).collect()
    }

    /// The character's line a reply belongs to.
    pub fn said_before(&self, at: usize) -> Option<usize> {
        let row = self.rows.get(at).filter(|r| !r.is_npc() && !r.is_start())?;
        let before = self.rows[..at].iter().rposition(|r| r.is_there() && (r.is_npc() || r.is_start()))?;
        (self.rows[before].is_npc() && row.id() > 0).then_some(before)
    }

    /// Makes room for a line with this number and returns its place.
    fn put(&mut self, id: i32) -> usize {
        let at = self.rows.partition_point(|r| r.id() < id);
        if self.rows.get(at).is_none_or(|r| r.id() != id) {
            self.rows.insert(at, DlgRow::empty(id));
        }
        at
    }

    /// Puts a whole line in, in place of the one with its number. Returns its place.
    pub fn set_row(&mut self, row: DlgRow) -> usize {
        let at = self.put(row.id());
        self.rows[at] = row;
        at
    }

    /// Adds a reply to a line of the character. Fails if the numbers up to the next line are used up.
    pub fn add_reply(&mut self, to: usize) -> Result<usize, String> {
        let last = self.replies(to).last().copied().unwrap_or(to);
        let id = self.rows[last].id() + 1;
        if let Some(next) = self.rows.iter().find(|r| r.id() == id && r.is_there()) {
            return Err(format!("No number is free here: the next line already has {}. Use one of the replies, or let one lead to a new line.", next.id()));
        }
        let at = self.put(id);
        self.rows[at].say("New reply");
        self.rows[at].set_col(3, "0".into());
        Ok(at)
    }

    /// Adds a line of the character behind all others, with room for replies after it. The first is 1.
    pub fn add_line(&mut self) -> usize {
        let last = self.rows.iter().filter(|r| r.is_there()).map(DlgRow::id).max();
        let at = self.put(last.map_or(1, |last| (last / 10 + 1) * 10 + 1));
        self.rows[at].say("New line");
        self.rows[at].set_col(3, "#".into());
        at
    }

    /// Adds a rule behind all others that starts the conversation with this line of the character.
    pub fn add_start(&mut self, with: usize) -> usize {
        let there = self.rows.iter().filter(|r| r.is_there());
        let (last, is_start) = there.map(|r| (r.id(), r.is_start())).next_back().unwrap_or_default();
        let id = self.rows[with].id().to_string();
        let at = self.put(if is_start { last + 1 } else { (last / 10 + 1) * 10 + 1 });
        self.rows[at].say("(Starting Condition)");
        self.rows[at].set_col(3, id);
        at
    }

    /// What is wrong with a line, in plain words.
    pub fn problems(&self, at: usize) -> Vec<String> {
        let Some(row) = self.rows.get(at).filter(|r| r.is_there()) else { return Vec::new() };
        let mut out = Vec::new();
        if row.is_npc() {
            let free = self.replies(at).into_iter().filter(|r| self.rows[*r].condition().is_empty()).count();
            if free > MOST_REPLIES {
                out.push(format!("The game shows only {MOST_REPLIES} replies; {free} have no condition, so some never appear."));
            }
        } else if !row.says("(auto-end)") {
            match row.link_id().parse::<i32>() {
                Ok(0) => {}
                Ok(n) => match self.index_of(n).map(|i| &self.rows[i]) {
                    Some(next) if next.is_there() && next.is_npc() => {}
                    Some(next) if next.is_there() => out.push(format!("It leads to {n}, which is a reply, not a line of the character.")),
                    _ => out.push(format!("It leads to line {n}, which is empty or does not exist.")),
                },
                Err(_) => out.push("The next line has to be a number, or 0 for the end.".into()),
            }
        }
        if let Some(lost) = script::lost(row.condition()).filter(|_| !row.is_npc()) {
            out.push(format!("Part of the condition does nothing: {lost}."));
        }
        let conditions = if row.is_npc() { Vec::new() } else { script::read_list(List::Conditions, row.condition()) };
        for piece in conditions.iter().chain(&script::read_list(List::Actions, row.action())).filter(|p| p.is_open()) {
            out.push(format!("\"{}\" is not filled in.", piece.phrase().map_or("Code", |p| p.label)));
        }
        for (what, script) in [("condition", row.condition()), ("action", row.action())] {
            if script.len() > LONGEST_SCRIPT {
                out.push(format!("The {what} is too long: the game reads {LONGEST_SCRIPT} characters."));
            }
            if let Some(problem) = unbalanced(script) {
                out.push(format!("In the {what}, {problem}."));
            }
        }
        out
    }

    pub fn changed_row_count(&self) -> usize {
        self.changed_rows().count()
    }
}

/// A bracket or quote that is not closed.
pub(crate) fn unbalanced(script: &str) -> Option<String> {
    let mut open: Vec<char> = Vec::new();
    let mut quote: Option<char> = None;
    for c in script.chars() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[') => open.push(c),
            (None, ')' | ']') => {
                if open.pop() != Some(if c == ')' { '(' } else { '[' }) {
                    return Some(format!("a `{c}` has no beginning"));
                }
            }
            _ => {}
        }
    }
    let left = quote.or(open.pop())?;
    Some(format!("a `{left}` is not closed"))
}

/// The number of a `.dlg` row (`{ 11 }{ text }...`), or `None` if the line is no row.
/// Same rule as BLSE's `dlg_row_number`.
pub fn row_number(line: &str) -> Option<i32> {
    let line = line.trim_start_matches([' ', '\t', '\u{feff}', 'ï', '»', '¿']);
    let number = line.strip_prefix('{')?.split_once('}')?.0.trim();
    let digits = !number.is_empty() && number.len() <= 9 && number.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| number.parse().ok()).flatten()
}

/// Applies a `blse/merge/dlg/...` file the way BLSE's `merge_dlg_lines` does: each row replaces the
/// row with its number or is added at the end. Returns `base` unchanged if `merge` has no rows.
pub fn apply_merge(base: &str, merge: &str) -> String {
    let mut rows: Vec<(i32, &str)> = Vec::new();
    for line in merge.lines() {
        if let Some(n) = row_number(line) {
            match rows.iter_mut().find(|r| r.0 == n) {
                Some(r) => r.1 = line, // the last row of a number wins
                None => rows.push((n, line)),
            }
        }
    }
    if rows.is_empty() {
        return base.to_owned();
    }
    let mut done: Vec<i32> = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    for line in base.lines() {
        match row_number(line).and_then(|n| rows.iter().find(|r| r.0 == n)) {
            Some((n, _)) if done.contains(n) => {} // a second row with that number
            Some((n, new)) => {
                done.push(*n);
                lines.push(new);
            }
            None => lines.push(line),
        }
    }
    lines.extend(rows.iter().filter(|r| !done.contains(&r.0)).map(|r| r.1));
    lines.retain(|l| !l.is_empty());
    lines.iter().map(|l| format!("{l}\r\n")).collect()
}

/// Updates a merge file: `Some(line)` sets the row with that number, `None` takes it out.
/// Everything else in the file (other rows, comments) stays as it is.
pub fn update_merge(existing: &str, changes: &[(i32, Option<String>)]) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut done: Vec<i32> = Vec::new();
    for line in existing.lines() {
        match row_number(line).and_then(|n| changes.iter().find(|c| c.0 == n)) {
            None => out.push(line),
            Some((n, Some(new))) if !done.contains(n) => {
                done.push(*n);
                out.push(new);
            }
            Some(_) => {}
        }
    }
    for (n, new) in changes {
        if let Some(new) = new
            && !done.contains(n)
        {
            out.push(new);
        }
    }
    out.iter().map(|l| format!("{l}\r\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "{\t1\t}{\tHello there.\t}{ Hi  }{\t11\t}{\t\t}{\t\t}{\t}{\t}{\t}{\t}{\t}{\t}{\t}\r\n\
                       {\t11\t}{\tTake a seat.\t}{\tTake a seat.\t}{\t#\t}{\t\t}{\tG.Talk = 1\t}{\t}{\t}{\t}{\t}{\t}{\t}{\t}\r\n";

    #[test]
    fn unchanged_columns_are_written_back_exactly() {
        let mut dlg = DlgFile::parse(SRC);
        assert_eq!((dlg.rows.len(), dlg.rows[1].id()), (2, 11));
        assert_eq!(dlg.rows[1].action(), "G.Talk = 1");
        assert_eq!(dlg.changed_row_count(), 0);
        for (row, line) in dlg.rows.iter().zip(SRC.lines()) {
            assert_eq!(row.to_dlg_line(), line);
        }
        dlg.rows[0].set_col(1, "Bye.".into());
        assert_eq!(dlg.changed_row_count(), 1);
        assert_eq!(dlg.rows[0].to_dlg_line(), SRC.lines().next().unwrap().replace("Hello there.", "Bye."));
    }

    #[test]
    fn lines_follow_each_other_as_in_the_game() {
        let line = |id: i32, text: &str, next: &str, condition: &str| format!("{{ {id} }}{{ {text} }}{{ {text} }}{{ {next} }}{{ {condition} }}{{ }}\n");
        let src = [
            line(3, "(Starting Condition)", "11", "G.x == 1"),
            line(11, "Hello.", "#", ""),
            line(12, "Hi.", "21", ""),
            line(13, "Bye.", "0", "G.f((1)"),
            line(14, "", "", ""),
            line(21, "And now?", "#", ""),
            line(22, "Lost.", "14", ""),
        ]
        .concat();
        let mut d = DlgFile::parse(&src);
        let at = |d: &DlgFile, id| d.index_of(id).unwrap();
        assert_eq!(d.replies(at(&d, 11)), [2, 3]);
        assert_eq!((d.next(2), d.said_before(3), d.said_before(0)), (Some(5), Some(1), None));
        assert_eq!(d.leading_to(1), [0]);
        assert_eq!((d.problems(1), d.problems(2)), (vec![], vec![]));
        assert!(d.problems(3)[0].contains("not closed") && d.problems(6)[0].contains("line 14"));
        // the spare 14 is used first, then new numbers, until 21 is in the way
        assert_eq!(d.add_reply(1), Ok(4));
        for id in 15..=20 {
            let new = d.add_reply(1).unwrap();
            assert_eq!(d.rows[new].id(), id);
        }
        assert!(d.add_reply(1).unwrap_err().contains("21"));
        assert_eq!(d.changed_row_count(), 7);
        assert!(d.problems(1)[0].contains("only 4"));
        let new = d.add_line();
        assert_eq!((d.rows[new].id(), d.rows[new].is_npc()), (31, true));
        let rules = [d.add_start(1), d.add_start(new)].map(|r| (d.rows[r].id(), d.rows[r].is_start(), d.rows[r].link_id().to_owned()));
        assert_eq!(rules, [(41, true, "11".into()), (42, true, "31".into())]);
        assert!(d.replies(new).is_empty() && d.add_reply(new).is_ok());
        let again = DlgFile::parse(&d.rows.iter().map(|r| r.to_dlg_line() + "\n").collect::<String>());
        assert_eq!(again.rows.iter().map(|r| &r.cols).collect::<Vec<_>>(), d.rows.iter().map(|r| &r.cols).collect::<Vec<_>>());
    }

    #[test]
    fn updating_a_merge_keeps_its_other_rows() {
        let first = update_merge("// mine\n", &[(1, Some("{\t1\t}{\ta\t}{\t}{\t}".into()))]);
        let both = update_merge(&first, &[(11, Some("{\t11\t}{\tb\t}{\t}{\t}".into()))]);
        assert!(both.contains("// mine") && both.contains("\ta\t") && both.contains("\tb\t"));
        let merged = DlgFile::parse(&apply_merge(SRC, &both));
        assert_eq!((merged.rows[0].male_text(), merged.rows[1].male_text()), ("a", "b"));
        // changed again, then taken back
        let again = update_merge(&both, &[(1, Some("{\t1\t}{\tc\t}{\t}{\t}".into())), (11, None)]);
        assert!(again.contains("\tc\t") && !again.contains("\ta\t") && !again.contains("\tb\t"));
        assert_eq!(apply_merge(SRC, "// nothing"), SRC);
    }
}
