//! Reads scripts as the game's Python 2.1 does: whether it can read them at all, and which names they
//! make, use and call. It says in plain words what is wrong, also where a newer Python would agree.

/// A place in a script that cannot be, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    /// Where, in bytes from the start.
    pub at: usize,
    pub what: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    Module,
    Function,
    Class,
}

/// What belongs together: a whole file, a function, a class.
#[derive(Debug, Clone)]
pub struct Scope {
    pub kind: ScopeKind,
    pub parent: Option<usize>,
    /// Names that get a value here.
    pub makes: Vec<String>,
    /// Names said to be the file's (`global`).
    pub globals: Vec<String>,
    /// More names than can be seen: `from x import *`, `exec`.
    pub open: bool,
}

/// How many values a function takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    pub at: usize,
    pub scope: usize,
    pub least: usize,
    /// `None`: any number.
    pub most: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct NameUse {
    pub name: String,
    pub at: usize,
    pub scope: usize,
    /// Inside a `try`: it may be missing.
    pub tried: bool,
}

/// `who.name`, where `who` is a plain name.
#[derive(Debug, Clone)]
pub struct Member {
    pub who: String,
    pub name: String,
    pub at: usize,
    pub tried: bool,
    /// It gets a value here.
    pub set: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(String),
    Other,
}

#[derive(Debug, Clone)]
pub struct Call {
    pub name: String,
    /// Called on something: `who.name()`, with `who` where it is a plain name.
    pub on: Option<Option<String>>,
    pub at: usize,
    pub scope: usize,
    pub tried: bool,
    /// The values in their order; those with a name are not among them.
    pub values: Vec<(Value, usize)>,
    pub named: usize,
    /// `*more` or `**more`.
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub module: String,
    /// `None`: the module itself. `*`: all of it.
    pub name: Option<String>,
    pub at: usize,
    pub tried: bool,
    pub scope: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Script {
    /// The first thing the game cannot read. Nothing of the file runs then.
    pub mistake: Option<Mistake>,
    pub scopes: Vec<Scope>,
    pub functions: Vec<Function>,
    pub classes: Vec<String>,
    pub uses: Vec<NameUse>,
    pub members: Vec<Member>,
    pub calls: Vec<Call>,
    pub imports: Vec<Import>,
    /// Lines that only compare something: `x == 1` where `x = 1` was meant.
    pub idle: Vec<usize>,
}

const KEYWORDS: [&str; 28] = [
    "and", "assert", "break", "class", "continue", "def", "del", "elif", "else", "except", "exec", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "not", "or", "pass", "print", "raise", "return", "try", "while",
];

#[derive(Debug, Clone, PartialEq)]
enum T {
    Name(String),
    Key(&'static str),
    Number(String),
    Text(String),
    Sign(&'static str),
    Line,
    In,
    Out,
    /// What cannot be read, with the reason.
    Bad(String),
    End,
}

/// The longest first.
const SIGNS: [&str; 45] = [
    "**=", ">>=", "<<=", "...", "**", ">>", "<<", "<=", ">=", "==", "!=", "<>", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "//", "->", ":=", "+", "-", "*", "/", "%", "&",
    "|", "^", "~", "<", ">", "(", ")", "[", "]", "{", "}", ",", ":", ".", "`", "=",
];
const SET_SIGNS: [&str; 11] = ["+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", ">>=", "<<=", "**="];

struct Lexer<'a> {
    text: &'a str,
    at: usize,
    out: Vec<(T, usize)>,
    /// Open brackets.
    open: Vec<(char, usize)>,
}

fn starts_name(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn push(&mut self, t: T, at: usize) {
        self.out.push((t, at));
    }

    /// `single`: one line, as in a conversation; how far it is indented says nothing.
    fn run(&mut self, single: bool) {
        let mut depths = vec![0];
        let mut fresh = !single;
        if single {
            self.at = self.text.len() - self.text.trim_start().len();
        }
        loop {
            if fresh {
                fresh = false;
                let (mut wide, line) = (0, self.at);
                while let Some(c) = self.rest().chars().next().filter(|c| [' ', '\t', '\x0c'].contains(c)) {
                    wide = match c {
                        ' ' => wide + 1,
                        '\t' => wide / 8 * 8 + 8,
                        _ => 0,
                    };
                    self.at += 1;
                }
                // empty lines and notes say nothing
                let rest = self.rest();
                if !(rest.is_empty() || rest.starts_with(['#', '\n', '\r'])) {
                    if wide > *depths.last().unwrap_or(&0) {
                        depths.push(wide);
                        self.push(T::In, self.at);
                    }
                    while wide < *depths.last().unwrap_or(&0) {
                        depths.pop();
                        self.push(T::Out, self.at);
                    }
                    if wide != *depths.last().unwrap_or(&0) {
                        let tabs = self.text[line..self.at].contains('\t') || self.text.contains("\n\t");
                        let why = if tabs { " Tabs and spaces are mixed: the game counts a tab as up to 8 spaces." } else { "" };
                        self.push(T::Bad(format!("This line does not start below any line above it.{why}")), self.at);
                        return;
                    }
                }
            }
            let start = self.at;
            let Some(c) = self.rest().chars().next() else { break };
            match c {
                ' ' | '\t' | '\x0c' => self.at += 1,
                '#' => self.at += self.rest().find('\n').unwrap_or(self.rest().len()),
                '\r' | '\n' => {
                    self.at += if self.rest().starts_with("\r\n") { 2 } else { 1 };
                    if self.open.is_empty() {
                        if !matches!(self.out.last(), None | Some((T::Line | T::In | T::Out, _))) {
                            self.push(T::Line, start);
                        }
                        fresh = true;
                    }
                }
                '\\' => {
                    let after = self.rest()[1..].strip_prefix('\r').unwrap_or(&self.rest()[1..]);
                    if !after.starts_with('\n') {
                        self.push(T::Bad("A `\\` outside of a text may only stand at the very end of a line.".into()), start);
                        return;
                    }
                    self.at = self.text.len() - after.len() + 1;
                }
                '"' | '\'' => {
                    if !self.string(start, false) {
                        return;
                    }
                }
                c if starts_name(c) => {
                    let end = self.rest().find(|c| !in_name(c)).unwrap_or(self.rest().len());
                    let word = self.rest()[..end].to_owned();
                    self.at += end;
                    if self.rest().starts_with(['"', '\'']) {
                        let kind = word.to_ascii_lowercase();
                        if ["r", "u", "ur"].contains(&kind.as_str()) {
                            if !self.string(start, kind.contains('r')) {
                                return;
                            }
                            continue;
                        }
                        if ["f", "b", "rf", "fr", "br", "rb"].contains(&kind.as_str()) {
                            let instead = if kind.contains('f') { " Write `\"%s\" % x` instead." } else { "" };
                            self.push(T::Bad(format!("The game's Python 2.1 has no `{word}\"…\"` texts.{instead}")), start);
                            return;
                        }
                    }
                    let t = KEYWORDS.iter().find(|k| **k == word).map_or(T::Name(word), |k| T::Key(k));
                    self.push(t, start);
                }
                c if c.is_ascii_digit() || (c == '.' && self.rest()[1..].starts_with(|c: char| c.is_ascii_digit())) => {
                    let hex = self.rest().starts_with("0x") || self.rest().starts_with("0X");
                    let mut end = 0;
                    let bytes = self.rest().as_bytes();
                    while let Some(b) = bytes.get(end) {
                        let sign = !hex && [b'+', b'-'].contains(b) && end > 0 && [b'e', b'E'].contains(&bytes[end - 1]);
                        if !(b.is_ascii_alphanumeric() || *b == b'.' || *b == b'_' || sign) {
                            break;
                        }
                        end += 1;
                    }
                    let word = self.rest()[..end].to_owned();
                    let plain = word.trim_end_matches(['l', 'L', 'j', 'J']);
                    let good = if hex { u64::from_str_radix(&plain[2..], 16).is_ok() } else { plain.parse::<f64>().is_ok() };
                    if !good {
                        self.push(T::Bad(format!("`{word}` is no number, and names cannot start with a digit.")), start);
                        return;
                    }
                    self.at += end;
                    self.push(T::Number(word), start);
                }
                ';' => {
                    self.at += 1;
                    self.push(T::Sign(";"), start);
                }
                _ => {
                    let Some(sign) = SIGNS.iter().find(|s| self.rest().starts_with(**s)) else {
                        let why = match c {
                            '\u{2018}'..='\u{201f}' => "This is a quotation mark for print. Python only knows the straight ones, \" and '.".to_owned(),
                            '@' => "The game's Python 2.1 has no `@`.".to_owned(),
                            '!' => "`!` alone means nothing in Python: write `not`.".to_owned(),
                            '$' | '?' => format!("`{c}` means nothing in Python."),
                            c => format!("`{c}` may only stand in texts and notes."),
                        };
                        self.push(T::Bad(why), start);
                        return;
                    };
                    self.at += sign.len();
                    match c {
                        '(' | '[' | '{' => self.open.push((c, start)),
                        ')' | ']' | '}' => {
                            let fits = |o: char| matches!((o, c), ('(', ')') | ('[', ']') | ('{', '}'));
                            match self.open.pop() {
                                Some((o, _)) if fits(o) => {}
                                Some((o, _)) => return self.push(T::Bad(format!("`{c}` closes a `{o}`.")), start),
                                None => return self.push(T::Bad(format!("This `{c}` closes nothing: there is no opening one before it.")), start),
                            }
                        }
                        _ => {}
                    }
                    self.push(T::Sign(sign), start);
                }
            }
        }
        let end = self.text.len();
        if !matches!(self.out.last(), None | Some((T::Line | T::Out, _))) {
            self.push(T::Line, end);
        }
        depths.iter().skip(1).for_each(|_| self.push(T::Out, end));
    }

    /// Reads a text whose first quote is next. `false` if it never ends.
    fn string(&mut self, start: usize, raw: bool) -> bool {
        let quote = &self.rest()[..1];
        let long = self.rest().starts_with(&quote.repeat(3));
        let end = if long { quote.repeat(3) } else { quote.to_owned() };
        let mut at = self.at + end.len();
        let mut out = String::new();
        loop {
            let rest = &self.text[at..];
            if rest.starts_with(&end) {
                self.at = at + end.len();
                self.push(T::Text(out), start);
                return true;
            }
            match rest.chars().next() {
                Some('\\') => {
                    let next = rest[1..].chars().next();
                    match next {
                        Some(c) if !raw && ['\\', '"', '\''].contains(&c) => out.push(c),
                        Some('n') if !raw => out.push('\n'),
                        Some('\n') if !raw => {}
                        Some(c) => out.extend(['\\', c]),
                        None => {}
                    }
                    at += 1 + next.map_or(0, char::len_utf8);
                    if next == Some('\r') && self.text[at..].starts_with('\n') {
                        at += 1;
                    }
                }
                Some(c) if long || !['\n', '\r'].contains(&c) => {
                    out.push(c);
                    at += c.len_utf8();
                }
                _ => {
                    self.push(T::Bad(format!("This text is not closed: there is no `{end}` at its end.")), start);
                    return false;
                }
            }
        }
    }
}

/// What an expression is, as far as it matters.
#[derive(Debug, Clone)]
enum E {
    /// With its place in `uses`.
    Name(String, usize),
    /// With its place in `members`, if it is one.
    Member(String, Option<String>, Option<usize>),
    Text(String),
    Number(String),
    /// A list or tuple: can take values if all its parts can.
    Many(Vec<E>),
    Item,
    Call,
    /// `a == b`
    Same,
    Other,
}

type Read<X> = Result<X, Mistake>;

struct Parser<'a> {
    tokens: &'a [(T, usize)],
    n: usize,
    text: &'a str,
    out: Script,
    scope: usize,
    tried: usize,
    loops: usize,
}

impl Parser<'_> {
    fn t(&self) -> &T {
        self.tokens.get(self.n).map_or(&T::End, |t| &t.0)
    }

    fn after(&self) -> &T {
        self.tokens.get(self.n + 1).map_or(&T::End, |t| &t.0)
    }

    fn at(&self) -> usize {
        self.tokens.get(self.n).map_or(self.text.len(), |t| t.1)
    }

    fn is(&self, sign: &str) -> bool {
        matches!(self.t(), T::Sign(s) | T::Key(s) if *s == sign)
    }

    fn word(&self, word: &str) -> bool {
        matches!(self.t(), T::Name(n) if n == word)
    }

    fn take(&mut self, sign: &str) -> bool {
        let is = self.is(sign);
        self.n += usize::from(is);
        is
    }

    fn fail<X>(&self, what: impl Into<String>) -> Read<X> {
        self.fail_at(self.at(), what)
    }

    fn fail_at<X>(&self, at: usize, what: impl Into<String>) -> Read<X> {
        Err(Mistake { at, what: what.into() })
    }

    /// Something else stands here than could: says it as well as possible.
    fn wrong<X>(&self, wanted: &str) -> Read<X> {
        let what = match self.t() {
            T::Bad(why) => why.clone(),
            T::Sign("//") => "The game's Python 2.1 has no `//`. `/` between whole numbers does the same.".into(),
            T::Sign(":=") => "The game's Python 2.1 has no `:=`.".into(),
            T::Sign("->") => "The game's Python 2.1 cannot say what a function gives back.".into(),
            T::In => "This line is indented more than the one above, without a reason.".into(),
            T::Line | T::End | T::Out if wanted.is_empty() => "Something is missing at the end of this line.".into(),
            T::Line | T::End | T::Out => format!("At the end of this line {wanted} is missing."),
            T::Sign("=") => "`=` gives a name a value. To compare, write `==`.".into(),
            t => {
                let shown = match t {
                    T::Name(s) | T::Number(s) => s.clone(),
                    T::Text(_) => "a text".into(),
                    T::Key(s) | T::Sign(s) => (*s).to_owned(),
                    _ => String::new(),
                };
                let shown = if matches!(t, T::Text(_)) { shown } else { format!("`{shown}`") };
                if wanted.is_empty() { format!("{shown} cannot stand here.") } else { format!("Before {shown}, {wanted} is missing.") }
            }
        };
        self.fail(what)
    }

    fn want(&mut self, sign: &str) -> Read<()> {
        if self.take(sign) {
            return Ok(());
        }
        self.wrong(&format!("`{sign}`"))
    }

    fn name(&mut self, what: &str) -> Read<(String, usize)> {
        let at = self.at();
        if let T::Name(n) = self.t() {
            let n = n.clone();
            self.n += 1;
            return Ok((n, at));
        }
        if let T::Key(k) = self.t() {
            return self.fail(format!("`{k}` is a word of Python itself and cannot be a name."));
        }
        if self.is("=")
            && let Some((T::Key(k), at)) = self.n.checked_sub(1).and_then(|n| self.tokens.get(n))
        {
            return self.fail_at(*at, format!("`{k}` is a word of Python itself and cannot be a name."));
        }
        self.wrong(what)
    }

    fn make(&mut self, name: &str) {
        let mut scope = self.scope;
        if self.out.scopes[scope].globals.iter().any(|g| g == name) {
            scope = 0;
        }
        let makes = &mut self.out.scopes[scope].makes;
        if !makes.iter().any(|m| m == name) {
            makes.push(name.to_owned());
        }
    }

    fn enter(&mut self, kind: ScopeKind) -> usize {
        self.out.scopes.push(Scope { kind, parent: Some(self.scope), makes: Vec::new(), globals: Vec::new(), open: false });
        std::mem::replace(&mut self.scope, self.out.scopes.len() - 1)
    }

    // ------------------------------------------------------------------ statements

    fn file(&mut self) -> Read<()> {
        while *self.t() != T::End {
            if *self.t() == T::Line {
                self.n += 1;
                continue;
            }
            self.statement()?;
        }
        Ok(())
    }

    fn statement(&mut self) -> Read<()> {
        let at = self.at();
        match self.t().clone() {
            T::Key("if") => {
                self.n += 1;
                self.test()?;
                self.block("if")?;
                loop {
                    if self.take("elif") {
                        self.test()?;
                        self.block("elif")?;
                    } else if self.is("else") && *self.after() == T::Key("if") {
                        return self.fail("In Python this is one word: `elif`.");
                    } else if self.take("else") {
                        return self.block("else");
                    } else {
                        return Ok(());
                    }
                }
            }
            T::Key("while") => {
                self.n += 1;
                self.test()?;
                self.in_loop(|p| p.block("while"))?;
                if self.take("else") { self.block("else") } else { Ok(()) }
            }
            T::Key("for") => {
                self.n += 1;
                let target = self.targets()?;
                self.set(&target, at)?;
                self.want("in")?;
                self.tests()?;
                self.in_loop(|p| p.block("for"))?;
                if self.take("else") { self.block("else") } else { Ok(()) }
            }
            T::Key("try") => self.try_block(),
            T::Key("def") => self.function(),
            T::Key("class") => {
                self.n += 1;
                let (name, _) = self.name("the name of the class")?;
                self.make(&name);
                self.out.classes.push(name);
                if self.take("(") {
                    while !self.is(")") {
                        self.test()?;
                        if !self.take(",") {
                            break;
                        }
                    }
                    self.want(")")?;
                }
                let before = self.enter(ScopeKind::Class);
                let loops = std::mem::take(&mut self.loops);
                self.block("class")?;
                (self.scope, self.loops) = (before, loops);
                Ok(())
            }
            T::Key(k @ ("else" | "elif" | "except" | "finally")) => {
                let to = if ["except", "finally"].contains(&k) { "`try`" } else { "`if`" };
                self.fail(format!("This `{k}` belongs to no {to}: look at how far the lines above are indented."))
            }
            T::In => self.wrong(""),
            T::Name(w) if ["with", "async", "match"].contains(&w.as_str()) && matches!(self.after(), T::Name(_)) => self.fail(format!("The game's Python 2.1 has no `{w}`.")),
            _ => self.simple(),
        }
    }

    fn in_loop(&mut self, what: impl FnOnce(&mut Self) -> Read<()>) -> Read<()> {
        self.loops += 1;
        let done = what(self);
        self.loops -= 1;
        done
    }

    fn try_block(&mut self) -> Read<()> {
        let start = self.at();
        self.n += 1;
        self.tried += 1;
        let done = self.block("try");
        self.tried -= 1;
        done?;
        if self.take("finally") {
            return self.block("finally");
        }
        if !self.is("except") {
            return self.fail_at(start, "This `try` needs an `except` or a `finally` after it.");
        }
        while self.is("except") {
            self.n += 1;
            if !self.is(":") {
                self.test()?;
                if self.word("as") {
                    return self.fail("The game's Python 2.1 has no `as` here: write a comma, `except Exception, e:`.");
                }
                if self.take(",") {
                    let at = self.at();
                    let target = self.test()?;
                    self.set(&target, at)?;
                }
            }
            self.block("except")?;
        }
        if self.take("else") {
            self.block("else")?;
        }
        if self.is("finally") {
            return self.fail("The game's Python 2.1 cannot have `except` and `finally` in one `try`: put one `try` into another.");
        }
        Ok(())
    }

    fn function(&mut self) -> Read<()> {
        self.n += 1;
        let at = self.at();
        let (name, _) = self.name("the name of the function")?;
        self.make(&name);
        let place = self.out.functions.len();
        self.out.functions.push(Function { name, at, scope: self.scope, least: 0, most: Some(0) });
        self.want("(")?;
        let mut takes = Vec::new();
        let (least, most) = self.parameters(")", &mut takes)?;
        self.want(")")?;
        (self.out.functions[place].least, self.out.functions[place].most) = (least, most);
        let before = self.enter(ScopeKind::Function);
        let loops = std::mem::take(&mut self.loops);
        takes.iter().for_each(|t| self.make(t));
        if self.is("->") {
            return self.wrong("");
        }
        self.block("def")?;
        (self.scope, self.loops) = (before, loops);
        Ok(())
    }

    /// The names go into `takes`; gives how many values are needed and possible.
    fn parameters(&mut self, end: &str, takes: &mut Vec<String>) -> Read<(usize, Option<usize>)> {
        let (mut least, mut most, mut usual) = (0, 0, false);
        while !self.is(end) {
            if self.take("**") {
                takes.push(self.name("a name")?.0);
                return Ok((least, None));
            }
            if self.take("*") {
                takes.push(self.name("a name")?.0);
                if self.take(",") {
                    self.want("**")?;
                    takes.push(self.name("a name")?.0);
                }
                return Ok((least, None));
            }
            let at = self.at();
            if self.take("(") {
                let mut inner = Vec::new();
                self.parameters(")", &mut inner)?;
                self.want(")")?;
                takes.extend(inner);
            } else {
                let (name, _) = self.name("a name")?;
                if takes.contains(&name) {
                    return self.fail_at(at, format!("`{name}` is there twice."));
                }
                takes.push(name);
            }
            if self.is(":") && end == ")" {
                return self.fail("The game's Python 2.1 cannot say what kind of value a name takes.");
            }
            if self.take("=") {
                self.test()?;
                usual = true;
            } else if usual {
                return self.fail_at(at, "After one with a usual value (`=`) all others need one too.");
            } else {
                least += 1;
            }
            most += 1;
            if !self.take(",") {
                break;
            }
        }
        Ok((least, Some(most)))
    }

    /// What stands below a line with `:`, or behind it.
    fn block(&mut self, after: &str) -> Read<()> {
        if !self.is(":") {
            // the line it should be on, not the next
            let missing = matches!(self.t(), T::Line | T::End);
            return if missing { self.fail(format!("At the end of this line a `:` is missing (after `{after}`).")) } else { self.wrong("`:`") };
        }
        let colon = self.at();
        self.n += 1;
        if *self.t() != T::Line {
            return self.simple();
        }
        self.n += 1;
        if *self.t() != T::In {
            if let T::Bad(_) = self.t() {
                return self.wrong("");
            }
            return self.fail_at(colon, format!("Nothing is indented below this `{after}`. If nothing is to happen, write `pass`."));
        }
        self.n += 1;
        while !matches!(self.t(), T::Out | T::End) {
            if *self.t() == T::Line {
                self.n += 1;
                continue;
            }
            self.statement()?;
        }
        self.n += usize::from(*self.t() == T::Out);
        Ok(())
    }

    fn simple(&mut self) -> Read<()> {
        loop {
            self.small()?;
            if !self.take(";") {
                break;
            }
            if *self.t() == T::Line {
                break;
            }
        }
        match self.t() {
            T::Line => self.n += 1,
            T::End => {}
            T::Key(k @ ("if" | "while" | "for" | "def" | "class" | "try")) => {
                let k = *k;
                let modern = ["if", "for"].contains(&k) && self.tokens[..self.n].last().is_some_and(|t| !matches!(t.0, T::Sign(_)));
                let what = if k == "if" && modern { "The game's Python 2.1 has no `a if b else c`: use an `if` of its own.".to_owned() } else { format!("`{k}` needs a line of its own.") };
                return self.fail(what);
            }
            _ => return self.wrong(""),
        }
        Ok(())
    }

    fn small(&mut self) -> Read<()> {
        let at = self.at();
        match self.t().clone() {
            T::Key("pass") => {
                self.n += 1;
                Ok(())
            }
            T::Key(k @ ("break" | "continue")) => {
                if self.loops == 0 {
                    return self.fail(format!("`{k}` only works inside a `for` or `while`."));
                }
                self.n += 1;
                Ok(())
            }
            T::Key("return") => {
                let inside = self.out.scopes[self.scope].kind == ScopeKind::Function;
                if !inside {
                    return self.fail("`return` only works inside a function.");
                }
                self.n += 1;
                if self.ends() { Ok(()) } else { self.tests().map(|_| ()) }
            }
            T::Key("print") => {
                self.n += 1;
                if self.take(">>") {
                    self.test()?;
                    if !self.take(",") {
                        return Ok(());
                    }
                }
                while !self.ends() {
                    self.test()?;
                    if !self.take(",") {
                        break;
                    }
                }
                Ok(())
            }
            T::Key("del") => {
                self.n += 1;
                self.targets().map(|_| ())
            }
            T::Key("raise") => {
                self.n += 1;
                if !self.ends() {
                    self.tests()?;
                }
                if self.is("from") {
                    return self.fail("The game's Python 2.1 has no `raise … from`.");
                }
                Ok(())
            }
            T::Key("assert") => {
                self.n += 1;
                self.tests().map(|_| ())
            }
            T::Key("exec") => {
                self.n += 1;
                self.out.scopes[self.scope].open = true;
                self.binary(0)?;
                if self.take("in") {
                    self.tests()?;
                }
                Ok(())
            }
            T::Key("global") => {
                self.n += 1;
                loop {
                    let (name, _) = self.name("a name")?;
                    self.out.scopes[self.scope].globals.push(name.clone());
                    // another function may give it its first value
                    self.make(&name);
                    if !self.take(",") {
                        return Ok(());
                    }
                }
            }
            T::Key("import") => {
                self.n += 1;
                loop {
                    let module = self.dotted()?;
                    let mut called = module.split('.').next().unwrap_or(&module).to_owned();
                    self.import(&module, None, at);
                    if self.word("as") {
                        self.n += 1;
                        called = self.name("a name")?.0;
                    }
                    self.make(&called);
                    if !self.take(",") {
                        return Ok(());
                    }
                }
            }
            T::Key("from") => self.from(),
            T::Name(w) if ["yield", "nonlocal", "await"].contains(&w.as_str()) && !matches!(self.after(), T::Sign(_) | T::Line) => {
                self.fail(format!("The game's Python 2.1 has no `{w}`."))
            }
            _ => {
                let mut left = self.tests()?;
                let next = self.t().clone();
                match next {
                    T::Sign(s) if SET_SIGNS.contains(&s) => {
                        // it has to be there already, so it stays used
                        if matches!(left, E::Many(_) | E::Call | E::Same | E::Other | E::Text(_) | E::Number(_)) {
                            return self.fail_at(at, format!("What stands before `{s}` cannot take a value."));
                        }
                        self.n += 1;
                        if let E::Name(name, _) = &left {
                            let name = name.clone();
                            self.make(&name);
                        }
                        self.tests().map(|_| ())
                    }
                    T::Sign("=") => {
                        while self.take("=") {
                            let start = self.at();
                            let right = self.tests()?;
                            self.set(&left, at)?;
                            left = right;
                            if !self.is("=") {
                                return Ok(());
                            }
                            let _ = start;
                        }
                        Ok(())
                    }
                    T::Sign(":") if matches!(left, E::Name(..)) => match self.after() {
                        T::Line => self.fail("This `:` has no `if`, `for`, `while` or `def` before it."),
                        _ => self.fail("The game's Python 2.1 cannot say what kind of value a name takes."),
                    },
                    _ => {
                        if matches!(left, E::Same) && self.ends() {
                            self.out.idle.push(at);
                        }
                        Ok(())
                    }
                }
            }
        }
    }

    fn import(&mut self, module: &str, name: Option<&str>, at: usize) {
        self.out.imports.push(Import { module: module.to_owned(), name: name.map(str::to_owned), at, tried: self.tried > 0, scope: self.scope });
    }

    fn dotted(&mut self) -> Read<String> {
        let mut out = self.name("the name of a module")?.0;
        while self.take(".") {
            out = format!("{out}.{}", self.name("a name")?.0);
        }
        Ok(out)
    }

    fn from(&mut self) -> Read<()> {
        let at = self.at();
        self.n += 1;
        if self.is(".") || self.is("...") {
            return self.fail("The game's Python 2.1 cannot begin with a dot here: write the module's name.");
        }
        let module = self.dotted()?;
        self.want("import")?;
        if self.take("*") {
            if self.out.scopes[self.scope].kind == ScopeKind::Function {
                self.out.scopes[self.scope].open = true;
            }
            self.import(&module, Some("*"), at);
            return Ok(());
        }
        if self.is("(") {
            return self.fail("The game's Python 2.1 allows no brackets here.");
        }
        loop {
            let (name, _) = self.name("what to take from the module")?;
            self.import(&module, Some(&name), at);
            if self.word("as") {
                self.n += 1;
                let called = self.name("a name")?.0;
                self.make(&called);
            } else {
                self.make(&name);
            }
            if !self.take(",") {
                return Ok(());
            }
        }
    }

    fn ends(&self) -> bool {
        matches!(self.t(), T::Line | T::End | T::Sign(";"))
    }

    /// What has a value now.
    fn set(&mut self, what: &E, at: usize) -> Read<()> {
        match what {
            E::Name(name, used) => {
                if name == "None" {
                    return self.fail_at(at, "`None` cannot take a value.");
                }
                // it was not used, it was made
                self.out.uses[*used].name.clear();
                self.make(name);
                Ok(())
            }
            E::Member(_, _, member) => {
                if let Some(m) = member {
                    self.out.members[*m].set = true;
                }
                Ok(())
            }
            E::Item => Ok(()),
            E::Many(all) if !all.is_empty() => all.iter().try_for_each(|e| self.set(e, at)),
            E::Call => self.fail_at(at, "A call cannot take a value. To compare, write `==`."),
            _ => self.fail_at(at, "What stands before `=` cannot take a value."),
        }
    }

    // ------------------------------------------------------------------ expressions

    /// One or several, with commas.
    fn tests(&mut self) -> Read<E> {
        let first = self.test()?;
        if !self.is(",") {
            return Ok(first);
        }
        let mut all = vec![first];
        while self.take(",") {
            if self.ends() || matches!(self.t(), T::Sign(")" | "]" | "}" | "=" | ":")) {
                break;
            }
            all.push(self.test()?);
        }
        Ok(E::Many(all))
    }

    /// What a `for` or `del` names: no comparison, as `in` ends it.
    fn targets(&mut self) -> Read<E> {
        let first = self.binary(0)?;
        if !self.is(",") {
            return Ok(first);
        }
        let mut all = vec![first];
        while self.take(",") {
            if self.is("in") || self.ends() {
                break;
            }
            all.push(self.binary(0)?);
        }
        Ok(E::Many(all))
    }

    fn test(&mut self) -> Read<E> {
        if self.take("lambda") {
            let mut takes = Vec::new();
            self.parameters(":", &mut takes)?;
            self.want(":")?;
            let before = self.enter(ScopeKind::Function);
            takes.iter().for_each(|t| self.make(t));
            self.test()?;
            self.scope = before;
            return Ok(E::Other);
        }
        let mut out = self.and()?;
        while self.take("or") {
            self.and()?;
            out = E::Other;
        }
        Ok(out)
    }

    fn and(&mut self) -> Read<E> {
        let mut out = self.not()?;
        while self.take("and") {
            self.not()?;
            out = E::Other;
        }
        Ok(out)
    }

    fn not(&mut self) -> Read<E> {
        if self.take("not") {
            self.not()?;
            return Ok(E::Other);
        }
        let mut out = self.binary(0)?;
        loop {
            match self.t() {
                T::Sign("==") => {
                    self.n += 1;
                    self.binary(0)?;
                    out = E::Same;
                    continue;
                }
                T::Sign("<" | ">" | ">=" | "<=" | "<>" | "!=") | T::Key("in") => self.n += 1,
                T::Key("is") => {
                    self.n += 1;
                    self.take("not");
                }
                T::Key("not") if *self.after() == T::Key("in") => self.n += 2,
                _ => return Ok(out),
            }
            self.binary(0)?;
            out = E::Other;
        }
    }

    fn binary(&mut self, level: usize) -> Read<E> {
        const LEVELS: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];
        let Some(signs) = LEVELS.get(level) else { return self.factor() };
        let mut out = self.binary(level + 1)?;
        while matches!(self.t(), T::Sign(s) if signs.contains(s)) {
            self.n += 1;
            self.binary(level + 1)?;
            out = E::Other;
        }
        Ok(out)
    }

    fn factor(&mut self) -> Read<E> {
        if matches!(self.t(), T::Sign("+" | "-" | "~")) {
            let minus = self.is("-");
            self.n += 1;
            return Ok(match self.factor()? {
                E::Number(n) if minus => E::Number(format!("-{n}")),
                E::Number(n) => E::Number(n),
                _ => E::Other,
            });
        }
        let mut out = self.atom()?;
        loop {
            let at = self.at();
            if self.take("(") {
                self.call(&out, at)?;
                out = E::Call;
            } else if self.take("[") {
                self.subscript()?;
                out = E::Item;
            } else if self.take(".") {
                let (name, at) = self.name("a name after the dot")?;
                let who = match &out {
                    E::Name(who, _) => Some(who.clone()),
                    // the same as `G` alone
                    E::Member(g, Some(main), _) if g == "G" && main == "__main__" => Some(g.clone()),
                    _ => None,
                };
                let member = who.as_ref().map(|who| {
                    self.out.members.push(Member { who: who.clone(), name: name.clone(), at, tried: self.tried > 0, set: false });
                    self.out.members.len() - 1
                });
                out = E::Member(name, who, member);
            } else {
                break;
            }
        }
        if self.take("**") {
            self.factor()?;
            return Ok(E::Other);
        }
        Ok(out)
    }

    fn call(&mut self, what: &E, at: usize) -> Read<()> {
        let (mut values, mut named, mut more) = (Vec::new(), 0, false);
        while !self.is(")") {
            if self.take("**") || self.take("*") {
                more = true;
                self.test()?;
            } else if matches!(self.t(), T::Name(_)) && *self.after() == T::Sign("=") {
                self.n += 2;
                named += 1;
                self.test()?;
            } else {
                let start = self.at();
                if named > 0 || more {
                    return self.fail("Values without a name have to come first.");
                }
                let value = match self.test()? {
                    E::Text(t) => Value::Text(t),
                    E::Number(n) => Value::Number(n),
                    _ => Value::Other,
                };
                if self.is("for") {
                    return self.fail("The game's Python 2.1 needs square brackets around this: `[x for x in y]`.");
                }
                values.push((value, start));
            }
            if !self.take(",") {
                break;
            }
        }
        self.want(")")?;
        let (name, on) = match what {
            E::Name(name, _) => (name.clone(), None),
            E::Member(name, who, _) => (name.clone(), Some(who.clone())),
            _ => return Ok(()),
        };
        self.out.calls.push(Call { name, on, at, scope: self.scope, tried: self.tried > 0, values, named, more });
        Ok(())
    }

    fn subscript(&mut self) -> Read<()> {
        loop {
            if !self.take("...") {
                if !self.is(":") {
                    self.test()?;
                }
                for _ in 0..2 {
                    if self.take(":") && !matches!(self.t(), T::Sign(":" | "]" | ",")) {
                        self.test()?;
                    }
                }
            }
            if !self.take(",") || self.is("]") {
                return self.want("]");
            }
        }
    }

    fn atom(&mut self) -> Read<E> {
        let at = self.at();
        match self.t().clone() {
            T::Name(name) => {
                self.n += 1;
                if let T::Text(_) = self.t() {
                    return self.wrong("something");
                }
                self.out.uses.push(NameUse { name: name.clone(), at, scope: self.scope, tried: self.tried > 0 });
                Ok(E::Name(name, self.out.uses.len() - 1))
            }
            T::Number(n) => {
                self.n += 1;
                Ok(E::Number(n))
            }
            T::Text(first) => {
                self.n += 1;
                let mut all = first;
                while let T::Text(more) = self.t() {
                    all.push_str(more);
                    self.n += 1;
                }
                Ok(E::Text(all))
            }
            T::Sign("(") => {
                self.n += 1;
                if self.take(")") {
                    return Ok(E::Many(Vec::new()));
                }
                let inner = self.tests()?;
                if self.is("for") {
                    return self.fail("The game's Python 2.1 needs square brackets around this: `[x for x in y]`.");
                }
                self.want(")")?;
                Ok(inner)
            }
            T::Sign("[") => {
                self.n += 1;
                if self.take("]") {
                    return Ok(E::Many(Vec::new()));
                }
                // the names of `for` come after they are used
                let inner = self.tests()?;
                let mut several = false;
                while self.is("for") {
                    several = true;
                    let at = self.at();
                    self.n += 1;
                    let target = self.targets()?;
                    self.set(&target, at)?;
                    self.want("in")?;
                    self.test()?;
                    while self.take(",") {
                        self.test()?;
                    }
                    while self.take("if") {
                        self.test()?;
                    }
                }
                self.want("]")?;
                Ok(match inner {
                    E::Many(all) if !several => E::Many(all),
                    one if !several => E::Many(vec![one]),
                    _ => E::Other,
                })
            }
            T::Sign("{") => {
                self.n += 1;
                while !self.is("}") {
                    self.test()?;
                    if matches!(self.t(), T::Sign("," | "}")) {
                        return self.fail("The game's Python 2.1 has no sets. A `{…}` needs pairs: `{\"key\": value}`.");
                    }
                    self.want(":")?;
                    self.test()?;
                    if self.is("for") {
                        return self.fail("The game's Python 2.1 only knows this for lists: `[x for x in y]`.");
                    }
                    if !self.take(",") {
                        break;
                    }
                }
                self.want("}")?;
                Ok(E::Other)
            }
            T::Sign("`") => {
                self.n += 1;
                self.tests()?;
                self.want("`")?;
                Ok(E::Other)
            }
            T::Key(k) if !["in", "is", "and", "or", "for", "if", "else"].contains(&k) => self.fail(format!("`{k}` cannot stand here.")),
            _ => self.wrong("something"),
        }
    }
}

/// How a piece of Python stands where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A whole script.
    File,
    /// Something to do, on one line.
    Line,
    /// Something that is true or not.
    Condition,
}

pub fn read(text: &str, form: Form) -> Script {
    let skip = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut lexer = Lexer { text, at: skip, out: Vec::new(), open: Vec::new() };
    lexer.run(form != Form::File);
    let Lexer { out: tokens, open, .. } = lexer;
    let first = Scope { kind: ScopeKind::Module, parent: None, makes: Vec::new(), globals: Vec::new(), open: false };
    let mut p = Parser { tokens: &tokens, n: 0, text, out: Script { scopes: vec![first], ..Script::default() }, scope: 0, tried: 0, loops: 0 };
    let done = match form {
        Form::File => p.file(),
        Form::Line => p.simple().and_then(|()| if *p.t() == T::End { Ok(()) } else { p.wrong("") }),
        Form::Condition => p.tests().and_then(|_| if matches!(p.t(), T::Line | T::End) { Ok(()) } else { p.wrong("") }),
    };
    let here = p.at();
    let odd = matches!(p.t(), T::Key(_) | T::Sign("=" | ":") | T::Line | T::End | T::Name(_));
    let mut out = p.out;
    if let Err(mistake) = done {
        // a bracket that is never closed swallows the lines after it
        let line = |at: usize| text[..at.min(text.len())].matches('\n').count();
        let swallowed = open.last().filter(|(_, at)| *at < here && (line(*at) < line(here) || here >= text.trim_end().len()) && odd);
        out.mistake = Some(match swallowed {
            Some((c, at)) => Mistake { at: *at, what: format!("This `{c}` is never closed.") },
            None => mistake,
        });
    }
    out.uses.retain(|u| !u.name.is_empty());
    out
}

impl Script {
    /// Whether a scope or the file around it makes a name, as Python 2.1 looks: a function inside a
    /// function does not see the names of the outer one.
    pub fn finds(&self, scope: usize, name: &str) -> bool {
        let has = |s: usize| self.scopes[s].makes.iter().any(|m| m == name);
        has(scope) || has(0)
    }

    /// The function around, whose name this would be in a newer Python.
    pub fn hidden(&self, scope: usize, name: &str) -> bool {
        let mut at = self.scopes[scope].parent;
        while let Some(s) = at.filter(|s| *s != 0) {
            if self.scopes[s].makes.iter().any(|m| m == name) {
                return true;
            }
            at = self.scopes[s].parent;
        }
        false
    }
}

/// The number of the line a place is on, counted from 1, and the line.
pub fn line_at(text: &str, at: usize) -> (usize, &str) {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (text[..start].matches('\n').count() + 1, text[start..end].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(text: &str) -> (usize, String) {
        let m = read(text, Form::File).mistake.unwrap_or_else(|| panic!("nothing wrong: {text}"));
        (line_at(text, m.at).0, m.what)
    }

    #[test]
    fn what_python_2_1_can_read() {
        let good = [
            "",
            "import a, b.c as d\nfrom x.y import z as w, q\nfrom vamputil import *\n",
            "def f(a, (b, c), d=1, *e, **g):\n\tif a: return\n\telif b <> c: pass\n\telse:\n\t\tprint >>a, 'x', \"y\",\n\n# end\n    # note\n\treturn {1: 2, 'a': `b`,}[1:2, ..., ::3]\n",
            "for a, b in [(1, 2), (3, 4)]:\n    x = y = a ** -b\n    x += 1; (p, [q, r]) = 1, [2, 3]\nelse:\n  del x, y[0]\n",
            "try:\n  a()\nexcept (A, B), e: raise A, 'x', c\nexcept: pass\nelse: pass\n",
            "class A(B, C):\n  '''text\nwith lines'''\n  x = lambda a, b=2: a or not b\n  def f(self): global G; exec 'x' in a, b\n",
            "x = [a + b for a in 1, 2 if a for b in c]\nassert x, 'y'\nwhile 1:\n  if x is not None and 3 not in x: break\n  continue\n",
            "x = u'a' r'\\d' 'b'\ny = 0x1F + 017 + 1.5e-3 + 2L + 3j + .5\n",
            "raise A, 'x' % (`a.b`,\n  `c`)\n",
            "x = f(1,\n  2, *a, **b)\nif x == \\\n   3: print\r\n",
            "yield_ = 1\nas_ = 2\nx = with_\nprint (1, 2)\n",
            "if x:\n        a()\n\tb()\n",
            "\u{feff}x = 1",
        ];
        for text in good {
            assert_eq!(read(text, Form::File).mistake, None, "{text}");
        }
        assert_eq!(read(" pc.HasItem(\"a\") and G.x == 1", Form::Condition).mistake, None);
        assert_eq!(read("G.x = 1; pc.GiveItem('a')", Form::Line).mistake, None);
        assert!(read("x = 1", Form::Condition).mistake.unwrap().what.contains("=="));
        assert!(read("a b", Form::Line).mistake.is_some());
        assert!(read("(a", Form::Condition).mistake.unwrap().what.contains("never closed"));
    }

    #[test]
    fn mistakes_are_said_in_plain_words() {
        let cases = [
            ("def f()\n  pass\n", 1, "`:` is missing"),
            ("if x = 1:\n  pass\n", 1, "`==`"),
            ("def f():\npass\n", 1, "indented below this `def`"),
            ("if x:\n    a()\n  b()\n", 3, "any line above"),
            ("a()\n  b()\n", 2, "indented more"),
            ("x = 'abc\n", 1, "not closed"),
            ("x = (1, 2\ndef f():\n  pass\n", 1, "This `(` is never closed"),
            ("a()\nx = f(1))\n", 2, "closes nothing"),
            ("if a:\n  b()\nelse if c:\n  d()\n", 3, "`elif`"),
            ("x = a if b else c\n", 1, "a if b else c"),
            ("try:\n  a()\nexcept A as e:\n  pass\n", 3, "comma"),
            ("try:\n  a()\nexcept: pass\nfinally: pass\n", 4, "one `try` into another"),
            ("x = f'{a}'\n", 1, "`f\"…\"`"),
            ("x = 4 // 2\n", 1, "`//`"),
            ("with open(x) as f:\n  pass\n", 1, "Python 2.1"),
            ("with a as f:\n  pass\n", 1, "no `with`"),
            ("def f():\n  yield 1\n", 2, "no `yield`"),
            ("@a\ndef f(): pass\n", 1, "no `@`"),
            ("def f(a: int): pass\n", 1, "kind of value"),
            ("x = {1, 2}\n", 1, "no sets"),
            ("x = sum(a for a in b)\n", 1, "square brackets"),
            ("from a import (b, c)\n", 1, "no brackets"),
            ("f(1) = 2\n", 1, "To compare"),
            ("x = \u{201c}a\u{201d}\n", 1, "straight"),
            ("else:\n  pass\n", 1, "belongs to no `if`"),
            ("return 1\n", 1, "inside a function"),
            ("break\n", 1, "inside a `for`"),
            ("if !a:\n  pass\n", 1, "`not`"),
            ("x = 1 +\n", 1, "end of this line"),
            ("print 'a' 'b' c\n", 1, "cannot stand here"),
            ("class = 2\n", 1, "word of Python"),
            ("x = 3items\n", 1, "no number"),
        ];
        for (text, line, part) in cases {
            let (at, what) = wrong(text);
            assert!(at == line && what.contains(part), "{text:?} says in line {at}: {what}");
        }
        // whatever is cut off, it says something and does not break
        let long = "class A(B):\n  def f(self, *a):\n    x = [y for y in {1: 'a\\'b'}.keys()]\n    return '''é''' % x\n";
        for end in (0..long.len()).filter(|i| long.is_char_boundary(*i)) {
            read(&long[..end], Form::File);
            read(&long[end..], Form::Line);
        }
    }

    #[test]
    fn names_calls_and_functions() {
        let s = read(
            "from vamputil import *\nFind = __main__.FindEntityByName\ndef go(a, b=1):\n  x = a.Foo('n', 2, c=3)\n  def inner(): return x\n  G.done = go\n  return other(x)\ntry: maybe()\nexcept: pass\n",
            Form::File,
        );
        assert_eq!(s.mistake, None);
        assert_eq!((s.functions[0].least, s.functions[0].most), (1, Some(2)));
        let foo = s.calls.iter().find(|c| c.name == "Foo").unwrap();
        assert_eq!((&foo.on, foo.named, foo.values.len()), (&Some(Some("a".into())), 1, 2));
        assert_eq!(foo.values[0].0, Value::Text("n".into()));
        let inner = s.uses.iter().rfind(|u| u.name == "x" && !s.finds(u.scope, "x")).unwrap();
        assert!(s.hidden(inner.scope, "x"));
        assert!(s.uses.iter().any(|u| u.name == "maybe" && u.tried));
        assert!(s.members.iter().any(|m| m.name == "done" && m.set) && s.members.iter().any(|m| m.name == "FindEntityByName" && !m.set));
        assert_eq!(s.imports[0].name.as_deref(), Some("*"));
        assert_eq!(s.scopes[0].makes, ["Find", "go"]);
    }
}
