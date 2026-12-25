//! Outputs: `OnTrigger` = `door_1,Open,,1.5,-1,,`. When something happens to an entity, another
//! one is told to do something, or a line of Python runs.

use crate::dlg::unbalanced;
use crate::inputs::{Takes, input};
use crate::script::cut;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Connection {
    /// Name of the entity that is told; empty when only a script runs.
    pub target: String,
    pub input: String,
    pub parameter: String,
    /// Seconds, as written.
    pub delay: String,
    /// How often it works; -1 for always.
    pub times: String,
    /// Python for the game to run as well; several commands are separated by `;`.
    pub script: String,
    /// Python that has to be true, or nothing happens; usually empty.
    pub condition: String,
    /// Whatever stands behind the script; the game's files leave it empty.
    pub rest: String,
}

impl Connection {
    pub fn new() -> Self {
        Self { delay: "0".into(), times: "-1".into(), ..Self::default() }
    }

    /// `None` if the value has not the form the game reads.
    pub fn parse(value: &str) -> Option<Self> {
        let parts: Vec<&str> = value.splitn(7, ',').collect();
        if parts.len() < 5 {
            return None;
        }
        let at = |i: usize| parts.get(i).copied().unwrap_or("").trim().to_owned();
        let mut out = Self {
            target: at(0),
            input: at(1),
            parameter: at(2),
            delay: at(3),
            times: at(4),
            script: at(5),
            condition: String::new(),
            rest: at(6),
        };
        if let Some(plain) = out.unwrapped().filter(|p| p.to_value() == out.to_value()) {
            out = plain;
        }
        (out.delay.parse::<f32>().is_ok() && out.times.parse::<i32>().is_ok()).then_some(out)
    }

    pub fn to_value(&self) -> String {
        let c = self;
        let script = c.written_script();
        let call = if c.condition.is_empty() { [&*c.target, &*c.input, &*c.parameter] } else { [""; 3] };
        [call[0], call[1], call[2], &*c.delay, &*c.times, &*script, &*c.rest].join(",")
    }

    /// The script as it stands in the map. With a condition all of the connection is in it.
    fn written_script(&self) -> String {
        let script = plain_quotes(self.script.trim());
        let condition = plain_quotes(&self.condition);
        if self.condition.is_empty() {
            // `__main__.if` would be nonsense
            let word = script.split(|c: char| !c.is_ascii_lowercase()).next().unwrap_or("");
            let hide = script.contains(',') || ["if", "for", "while", "print", "import", "from", "del", "exec", "not"].contains(&word);
            // the game's own maps have texts in \"
            return if hide { wrap(&script) } else if self.script.contains('\\') { self.script.clone() } else { script };
        }
        let mut parts = Vec::from_iter(self.call());
        parts.extend((!script.is_empty()).then_some(script));
        wrap(&format!("if {condition}: {}", if parts.is_empty() { "pass".into() } else { parts.join("; ") }))
    }

    /// What the object is told, as Python. All objects with the name are told, as a connection does.
    fn call(&self) -> Option<String> {
        if self.target.is_empty() {
            return None;
        }
        let (input, takes) = input(&self.input).unwrap_or((&self.input, Takes::Text));
        let value = &self.parameter;
        let value = match takes {
            Takes::Nothing => String::new(),
            Takes::Text => format!("'{value}'"),
            Takes::YesNo => i32::from(!matches!(value.to_ascii_lowercase().as_str(), "" | "0" | "false" | "no")).to_string(),
            Takes::Number | Takes::Whole => if value.is_empty() { "0" } else { value }.to_owned(),
        };
        let who = if self.target.eq_ignore_ascii_case("!player") { "[FindPlayer()]".to_owned() } else { format!("FindEntitiesByName('{}')", self.target) };
        Some(format!("[e.{input}({value}) for e in {who}]"))
    }

    /// Reads back what [`wrap`] hid.
    fn unwrapped(&self) -> Option<Self> {
        let body = unwrap(&self.script)?;
        let mut out = self.clone();
        let Some(rest) = body.strip_prefix("if ") else {
            return Some(Self { script: body, ..out });
        };
        if !self.target.is_empty() {
            return None;
        }
        let condition = *cut(rest, |t, _| usize::from(t.starts_with(':'))).first()?;
        let steps = rest.get(condition.len() + 1..)?.trim();
        out.condition = condition.trim().to_owned();
        let first = *cut(steps, |t, _| usize::from(t.starts_with(';'))).first()?;
        (out.target, out.input, out.parameter) = read_call(first).unwrap_or_default();
        let script = if out.target.is_empty() { steps } else { steps[first.len()..].trim_start_matches(';').trim() };
        out.script = if script == "pass" { String::new() } else { script.to_owned() };
        Some(out)
    }

    pub fn once(&self) -> bool {
        self.times == "1"
    }

    /// Why the game would not read this as meant, if so: commas separate the parts.
    pub fn problem(&self) -> Option<&'static str> {
        if [&self.target, &self.input, &self.parameter].iter().any(|p| p.contains(',')) {
            return Some("Commas are not allowed in target, input, or parameter fields.");
        }
        if [&self.target, &self.input, &self.parameter].iter().any(|p| p.contains('"')) {
            return Some("Double quotes (\") are not allowed in target, input, or parameter fields.");
        }
        if self.delay.parse::<f32>().is_err() {
            return Some("Delay must be a valid number of seconds.");
        }
        if self.target.is_empty() && self.script.is_empty() {
            return Some("Select a target entity or add an action.");
        }
        if !self.target.is_empty() && self.input.is_empty() {
            return Some("Select an input for the target entity.");
        }
        if [&self.condition, &self.script].iter().any(|p| unbalanced(p).is_some()) {
            return Some("Unclosed bracket or quote in script/condition.");
        }
        let (condition, script) = (plain_quotes(&self.condition), plain_quotes(&self.script));
        if script.contains('"') || (self.written_script().starts_with(WRAP.0.trim_end_matches('\'')) && NOT_IN_CODE.iter().any(|n| condition.contains(n) || script.contains(n))) {
            return Some("Code cannot contain \", \\, $, or ''' here.");
        }
        if !self.condition.is_empty() && !self.target.is_empty() {
            let known = input(&self.input);
            if self.target.starts_with('!') && !self.target.eq_ignore_ascii_case("!player") {
                return Some("Conditional outputs require an explicit entity targetname (not !self/!activator).");
            }
            if self.target.contains('\'') || self.parameter.contains('\'') {
                return Some("Single quotes (') are not allowed in target or parameter when a condition is set.");
            }
            let Some((_, takes)) = known else {
                return Some("This input cannot be called directly under a condition. Trigger a logic_relay instead.");
            };
            let value = &self.parameter;
            let wrong = match takes {
                Takes::Number => value.parse::<f32>().is_err(),
                Takes::Whole => value.parse::<i32>().is_err(),
                _ => false,
            };
            if wrong && !value.is_empty() {
                return Some("Parameter must be a number.");
            }
        }
        self.too_long().then_some("Output exceeds the 255-character limit. Split it into two outputs or use shorter names.")
    }

    /// The game copies each part into 256 bytes without looking, and writes over other things if it is longer.
    pub fn too_long(&self) -> bool {
        self.to_value().split(',').any(|part| part.len() > LONGEST_PART)
    }

    /// `door_1: Open, after 1.5 s, once`
    pub fn sentence(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.target.is_empty() || !self.input.is_empty() {
            let mut call = if self.target.is_empty() { self.input.clone() } else { format!("{}: {}", self.target, self.input) };
            if !self.parameter.is_empty() {
                call.push_str(&format!(" ({})", self.parameter));
            }
            parts.push(call);
        }
        if !self.script.is_empty() {
            parts.push(format!("run {}", self.script));
        }
        if !self.condition.is_empty() {
            parts.push(format!("only if {}", self.condition));
        }
        if self.delay.parse::<f32>().is_ok_and(|d| d > 0.0) {
            parts.push(format!("after {} s", self.delay));
        }
        if self.once() {
            parts.push("once".into());
        }
        parts.join(", ")
    }
}

const LONGEST_PART: usize = 255;

/// The game puts `__main__.` before a script and runs it as one line. This keeps the condition on that
/// line: `__doc__` is nothing, but a name to put `__main__.` before.
const WRAP: (&str, &str) = ("__doc__; exec '''", "'''");
/// The same with commas, which would end the script in the map. `$` means nothing in Python. (`\54` does
/// not work: the game takes every backslash out of a map's values.)
const WRAP_COMMAS: (&str, &str) = ("__doc__; exec chr(44).join('''", "'''.split('$'))");
/// What code in the map cannot hold.
const NOT_IN_CODE: [&str; 4] = ["\"", "\\", "'''", "$"];

fn wrap(code: &str) -> String {
    // a quote at the end would run into those of the text
    let space = if code.ends_with('\'') { " " } else { "" };
    let (from, to) = if code.contains(',') { WRAP_COMMAS } else { WRAP };
    format!("{from}{}{space}{to}", code.replace(',', "$"))
}

fn unwrap(script: &str) -> Option<String> {
    let inside = |(from, to): (&str, &str)| script.strip_prefix(from)?.strip_suffix(to).map(str::trim_end);
    inside(WRAP).map(str::to_owned).or_else(|| Some(inside(WRAP_COMMAS)?.replace('$', ",")))
}

/// The code with `'` around its texts: a `"` would end the value in the map.
fn plain_quotes(code: &str) -> String {
    let code = code.replace("\\\"", "\"");
    let mut out = String::new();
    let mut rest = code.as_str();
    while let Some(at) = rest.find(['"', '\'']) {
        let quote = &rest[at..=at];
        let Some(end) = rest[at + 1..].find(quote).map(|e| at + 1 + e) else { break };
        let inside = &rest[at + 1..end];
        let quote = if inside.contains('\'') { quote } else { "'" };
        out.push_str(&format!("{}{quote}{inside}{quote}", &rest[..at]));
        rest = &rest[end + 1..];
    }
    out + rest
}

/// `[e.Open() for e in FindEntitiesByName('door_1')]`: who, what, the value.
fn read_call(code: &str) -> Option<(String, String, String)> {
    let (call, who) = code.trim().strip_prefix("[e.")?.strip_suffix(']')?.split_once(") for e in ")?;
    let (input, value) = call.split_once('(')?;
    let who = match who {
        "[FindPlayer()]" => "!player",
        named => named.strip_prefix("FindEntitiesByName('")?.strip_suffix("')")?,
    };
    let value = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')).unwrap_or(value);
    Some((who.to_owned(), input.to_owned(), value.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(target: &str, input: &str, parameter: &str, script: &str, condition: &str) -> Connection {
        let [target, input, parameter, script, condition] = [target, input, parameter, script, condition].map(str::to_owned);
        Connection { target, input, parameter, script, condition, ..Connection::new() }
    }

    #[test]
    fn conditions_and_commas_come_back() {
        let quest = "FindPlayer().SetQuest('Title', 2)";
        for c in [
            made("door_1", "Open", "", "", "FindPlayer().HasItem('key')"),
            made("door_*", "Unlock", "", quest, "IsClan(FindPlayer(), 'Tremere') and G.x == 1"),
            made("!player", "AwardExperience", "Tut01", "G.x = 1; f(1,2)", "G.f('a:b') or 1"),
            made("", "", "", quest, "G.x == 1"),
            made("", "", "", "f('a','b'); g(''); h('x') + 'y'", ""),
            made("d", "FadeOut", "1.5", "x = 'end'", "G.x"),
        ] {
            let value = c.to_value();
            assert_eq!((c.problem(), value.matches(',').count(), value.contains('"')), (None, 6, false), "{value}");
            assert!(!value.contains('\\'), "{value}");
            assert_eq!(Connection::parse(&value), Some(c), "{value}");
        }
        let first = made("door_1", "open", "", "", "G.x == 1").to_value();
        assert_eq!(first, ",,,0,-1,__doc__; exec '''if G.x == 1: [e.Open() for e in FindEntitiesByName('door_1')]''',");
        let own = made("", "", "", "if G.x: f()", "").to_value();
        assert_eq!(Connection::parse(&own), Some(made("", "", "", "f()", "G.x")));
        let quotes = made("", "", "", "f(\"a\", 'b')", "G.x == \"it's\"");
        assert_eq!(quotes.problem(), Some("Code cannot contain \", \\, $, or ''' here."));
        assert_eq!(Connection::parse(&Connection { condition: "1".into(), ..quotes }.to_value()).unwrap().script, "f('a', 'b')");
        let of_the_game = ",,,0,-1,setArea(\\\"chinatown\\\"),";
        let c = Connection::parse(of_the_game).unwrap();
        assert_eq!((c.to_value().as_str(), c.problem()), (of_the_game, None));
        assert!(Connection { condition: "G.x".into(), ..c }.to_value().contains("if G.x: setArea('chinatown')"));
        // written by hand, in a form that would not come back the same: left alone
        let by_hand = ",,,0,-1,__doc__; exec '''if G.x==1 :f()''',";
        let c = Connection::parse(by_hand).unwrap();
        assert!(c.condition.is_empty() && c.script.starts_with("__doc__") && c.to_value() == by_hand);
    }

    #[test]
    fn a_condition_needs_what_python_can_do() {
        let says = |c: Connection, what: &str| assert!(c.problem().is_some_and(|p| p.contains(what)), "{:?}", c.problem());
        says(made("!self", "Kill", "", "", "G.x"), "targetname");
        says(made("a", "Skin", "1", "", "G.x"), "logic_relay");
        says(made("a", "FadeOut", "soon", "", "G.x"), "number");
        says(made("a", "Open", "", "f((1)", ""), "Unclosed");
        says(made("a", "Open", "", &"f(); ".repeat(60), ""), "255-character");
        says(made("", "", "", "", "G.x"), "Select");
        assert_eq!(made("!self", "Skin", "1", "", "").problem(), None);
    }

    #[test]
    fn values_come_back_as_written() {
        for v in ["door_1,Open,,1.5,-1,,", ",,,0,-1,SetOxDeathQuestState(),", "a,B,x y,0,1,G.x = 1,"] {
            assert_eq!(Connection::parse(v).unwrap().to_value(), v);
        }
        let say = |v: &str| Connection::parse(v).map(|c| c.sentence());
        assert_eq!(say("door_1,Open,,1.5,-1,,").as_deref(), Some("door_1: Open, after 1.5 s"));
        assert_eq!(say("door_1,Open,2,0,1,f(),").as_deref(), Some("door_1: Open (2), run f(), once"));
        // the map maker forgot the parameter: the game reads this shifted
        assert_eq!(say("logic_yukie1,Test,0,-1,,"), None);
        assert_eq!(say("1 2 3"), None);
    }

    #[test]
    fn what_the_game_cannot_read_is_named() {
        let mut c = Connection::new();
        assert!(c.problem().is_some());
        c.target = "door".into();
        assert!(c.problem().unwrap().contains("input"));
        c.input = "Open".into();
        assert_eq!(c.problem(), None);
        c.parameter = "1, 2".into();
        assert!(c.problem().unwrap().to_ascii_lowercase().contains("comma"));
    }
}
