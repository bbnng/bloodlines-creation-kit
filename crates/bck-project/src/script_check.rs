//! Finds mistakes in scripts before the game is started: code its Python 2.1 cannot read, names nobody
//! knows, calls with too few or too many values, items, quests and objects that are not there. Looks
//! at script files and at the code in conversations, connections and quests.

use std::collections::{BTreeSet, HashMap, HashSet};

use bck_formats::connection::Connection;
use bck_formats::fgd::Definitions;
use bck_formats::inputs::all_inputs;
use bck_formats::keyvalues::parse;
use bck_formats::python::{Call, Form, Function, Script, ScopeKind, Value, line_at, read};
use bck_formats::script::{List, python_in, read_list};
use bck_formats::text::decode;
use bck_vfs::{VirtualFs, mod_dir};

use crate::assets::parallel;
use crate::catalog::Catalog;
use crate::export::load_dialogue;
use crate::links::SPECIAL_TARGETS;
use crate::replace::lines_of_mod;
use crate::search::{Found, GameText, TextSort, is_mods_own, own_text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ScriptProblemKind {
    /// Python cannot read it: nothing of it runs.
    Unreadable,
    UnknownName,
    /// Too few or too many values.
    WrongCount,
    DoesNothing,
    /// An item, a quest, an object that does not exist.
    NotThere,
    /// Something remembered that nothing ever sets.
    NeverSet,
}

impl ScriptProblemKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unreadable => "Does not run at all",
            Self::UnknownName => "Names nobody knows",
            Self::WrongCount => "Too few or too many values",
            Self::DoesNothing => "Does nothing",
            Self::NotThere => "Not in the game",
            Self::NeverSet => "Asked for, but never set",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptProblem {
    pub path: String,
    /// As the search counts places: the object of a map, the number of a line in a conversation, in
    /// other files where the line starts.
    pub place: usize,
    /// In a script the number of the line.
    pub line: Option<usize>,
    pub kind: ScriptProblemKind,
    pub what: String,
    pub code: String,
    /// The chosen mod brought it.
    pub own: bool,
}

/// What the game gives every script, from the tables in its `vampire.dll` and `engine.dll`.
const GAME: [&str; 17] = [
    "FindPlayer", "FindEntityByName", "FindEntitiesByName", "FindEntitiesByClass", "ScheduleTask", "SquadSeesPlayer", "CreateEntityNoSpawn", "CallEntitySpawn", "ChangeMap",
    "OneOfSet", "IsPCMalk", "G", "ccmd", "cvar", "vampire", "Character", "blse_native",
];
/// What objects and characters can do, from the same tables.
const METHODS: [&str; 38] = [
    "GetOrigin", "GetAngles", "GetCenter", "GetModelName", "GetAngleVectors", "SetOrigin", "SetAngles", "SetModel", "SetName", "GetName", "IsAlive", "React", "SetExpression",
    "SetDisposition", "SetGesture", "HasItem", "GiveItem", "RemoveItem", "AmmoCount", "GiveAmmo", "HasWeaponEquipped", "StartBarter", "WorldMap", "SewerMap", "SetQuest",
    "CurrentMoney", "IsMale", "SeductiveFeed", "SetCamera", "CalcFeat", "DialogDiscipline", "BumpStat", "GetMasqueradeLevel", "GetQuestState", "IsFollowerOf", "ClearAll",
    "IsClan", "entity_input_function",
];
const BUILT_IN: [&str; 109] = [
    "abs", "apply", "buffer", "callable", "chr", "cmp", "coerce", "compile", "complex", "delattr", "dir", "divmod", "eval", "execfile", "filter", "float", "getattr", "globals",
    "hasattr", "hash", "hex", "id", "input", "intern", "int", "isinstance", "issubclass", "len", "list", "locals", "long", "map", "max", "min", "oct", "open", "ord", "pow", "range",
    "raw_input", "reduce", "reload", "repr", "round", "setattr", "slice", "str", "tuple", "type", "unicode", "unichr", "vars", "xrange", "zip", "None", "Ellipsis", "NotImplemented",
    "__debug__", "__import__", "__name__", "__doc__", "__file__", "__builtins__", "__dict__", "ArithmeticError", "AssertionError", "AttributeError", "DeprecationWarning", "EOFError",
    "EnvironmentError", "Exception", "FloatingPointError", "IOError", "ImportError", "IndentationError", "IndexError", "KeyError", "KeyboardInterrupt", "LookupError", "MemoryError",
    "NameError", "NotImplementedError", "OSError", "OverflowError", "RuntimeError", "RuntimeWarning", "StandardError", "SyntaxError", "SyntaxWarning", "SystemError", "SystemExit",
    "TabError", "TypeError", "UnboundLocalError", "UnicodeError", "UserWarning", "ValueError", "Warning", "WindowsError", "ZeroDivisionError", "exit", "quit", "copyright", "credits",
    "license", "__path__", "__module__", "__self__", "_",
];
/// What came into Python after 2.1.
const LATER: [&str; 18] = [
    "enumerate", "sorted", "sum", "set", "frozenset", "dict", "bool", "any", "all", "reversed", "file", "iter", "next", "format", "bytes", "object", "super", "property",
];
/// What texts, lists, dictionaries and files can do.
const VALUE_METHODS: [&str; 72] = [
    "join", "split", "lower", "upper", "islower", "isupper", "isspace", "isdigit", "istitle", "isalpha", "isalnum", "capitalize", "count", "endswith", "find", "index", "lstrip",
    "replace", "rfind", "rindex", "rstrip", "startswith", "strip", "swapcase", "translate", "title", "center", "ljust", "rjust", "encode", "expandtabs", "splitlines", "append",
    "insert", "extend", "pop", "remove", "reverse", "sort", "has_key", "get", "setdefault", "popitem", "keys", "items", "values", "update", "clear", "copy", "readline", "read",
    "write", "fileno", "seek", "truncate", "tell", "readinto", "readlines", "xreadlines", "writelines", "flush", "close", "isatty", "match", "search", "group", "span", "groups",
    "sub", "start", "end", "acquire",
];
const BUILT_IN_MODULES: [&str; 38] = [
    "array", "audioop", "binascii", "cmath", "errno", "gc", "imageop", "math", "md5", "new", "nt", "operator", "regex", "rgbimg", "rotor", "signal", "sha", "strop", "struct", "time",
    "thread", "cStringIO", "cPickle", "pcre", "msvcrt", "_locale", "_codecs", "xreadlines", "_weakref", "marshal", "imp", "__main__", "__builtin__", "sys", "exceptions", "vampire",
    "blse", "blse_native",
];

/// What `from … import *` brings of these.
const STARS: [(&str, &[&str]); 3] = [
    ("struct", &["pack", "unpack", "calcsize", "error"]),
    ("time", &["time", "clock", "sleep", "gmtime", "localtime", "asctime", "ctime", "mktime", "strftime", "timezone", "altzone", "daylight", "tzname"]),
    ("math", &["acos", "asin", "atan", "atan2", "ceil", "cos", "cosh", "exp", "fabs", "floor", "fmod", "frexp", "hypot", "ldexp", "log", "log10", "modf", "pow", "sin", "sinh", "sqrt", "tan", "tanh", "pi", "e"]),
];

/// What another file can take from a script.
#[derive(Debug, Default, Clone)]
struct Module {
    names: HashSet<String>,
    /// Functions by name, with how many values they take.
    functions: HashMap<String, Vec<(usize, Option<usize>)>>,
    classes: HashSet<String>,
    /// It takes over all of these.
    all_of: Vec<String>,
}

impl Module {
    fn of(s: &Script) -> Self {
        let mut out = Self { names: s.scopes[0].makes.iter().cloned().collect(), classes: s.classes.iter().cloned().collect(), ..Self::default() };
        out.names.extend(BUILT_IN.iter().filter(|n| n.starts_with("__")).map(|n| (*n).to_owned()));
        for Function { name, least, most, .. } in s.functions.iter().filter(|f| f.scope == 0) {
            out.functions.entry(name.clone()).or_default().push((*least, *most));
        }
        out.all_of = s.imports.iter().filter(|i| i.name.as_deref() == Some("*")).map(|i| last_part(&i.module).to_owned()).collect();
        out
    }
}

fn last_part(module: &str) -> &str {
    module.rsplit('.').next().unwrap_or(module)
}

/// Python's own library: nobody's to call from a map, and not to be looked through.
fn is_library(path: &str) -> bool {
    path.to_ascii_lowercase().contains("python/lib/")
}

fn is_script(path: &str) -> bool {
    path.len() > 3 && path[path.len() - 3..].eq_ignore_ascii_case(".py")
}

/// Everything scripts can name.
#[derive(Debug, Default, Clone)]
pub struct ScriptWorld {
    modules: HashMap<String, Module>,
    /// The names code in maps and conversations sees.
    main: HashSet<String>,
    main_functions: HashMap<String, Vec<(usize, Option<usize>)>>,
    /// What can be called on something, in lower case.
    methods: HashSet<String>,
    /// The same as it is written, to propose one.
    method_names: BTreeSet<String>,
    items: HashSet<String>,
    quests: HashMap<String, HashSet<String>>,
    /// In lower case.
    objects: HashSet<String>,
    /// Names behind `G.` that get a value somewhere.
    set: HashSet<String>,
}

/// A piece of code and where it stands.
struct Piece {
    path: String,
    place: usize,
    code: String,
    form: Form,
    speaks: bool,
    own: bool,
}

fn script_text(vfs: &VirtualFs, folder: &str, path: &str) -> Option<String> {
    if is_mods_own(path) {
        return own_text(vfs.mounted_root.as_deref()?, folder, path);
    }
    vfs.read(path).ok().map(|b| decode(&b))
}

/// All code outside of script files.
fn pieces(vfs: &VirtualFs, texts: &GameText, own: &HashSet<Found>) -> Vec<Piece> {
    let files: Vec<usize> = (0..texts.files.len()).filter(|i| texts.files[*i].sort != TextSort::Script).collect();
    let found = parallel(&files, |file| {
        let f = &texts.files[*file];
        let mut out = Vec::new();
        let mut add = |place: usize, code: &str, form: Form, own: bool| {
            if !code.trim().is_empty() {
                out.push(Piece { path: f.path.clone(), place, code: code.trim().to_owned(), form, speaks: f.sort == TextSort::Dialogue, own });
            }
        };
        let lines = (0..f.line_count()).map(|line| Found { file: *file, line });
        match f.sort {
            TextSort::Map => {
                for found in lines {
                    let Some((key, value)) = texts.line(found).split_once(": ") else { continue };
                    if !value.contains(',') || !key.starts_with(|c: char| c.is_ascii_uppercase()) {
                        continue;
                    }
                    let Some(c) = Connection::parse(value) else { continue };
                    let (place, own) = (texts.place(found), own.contains(&found));
                    // the game takes every backslash out of a map's values
                    let plain = |code: &str| code.replace('\\', "");
                    read_list(List::EventActions, &plain(&c.script)).iter().for_each(|p| add(place, p.code(), Form::Line, own));
                    add(place, &plain(&c.condition), Form::Condition, own);
                }
            }
            TextSort::Dialogue => {
                let mine: HashSet<(usize, &str)> = lines.filter(|l| own.contains(l)).map(|l| (texts.place(l), texts.line(l))).collect();
                for row in load_dialogue(vfs, &f.path).unwrap_or_default().rows.iter().filter(|r| r.is_there()) {
                    let place = row.id().max(0) as usize;
                    let conditions = if row.is_npc() { Vec::new() } else { python_in(row.condition()) };
                    for code in conditions {
                        add(place, code, Form::Condition, mine.contains(&(place, row.condition())));
                    }
                    for p in &read_list(List::Actions, row.action()) {
                        add(place, p.code(), Form::Line, mine.contains(&(place, row.action())));
                    }
                }
            }
            TextSort::Data if f.path.to_ascii_lowercase().contains("quest") => {
                for found in lines {
                    let line = texts.line(found);
                    if !line.trim_start_matches('"').get(..5).is_some_and(|k| k.eq_ignore_ascii_case("event")) {
                        continue;
                    }
                    let nodes = parse(line).unwrap_or_default();
                    if let Some(code) = nodes.first().and_then(|n| n.as_text()) {
                        read_list(List::QuestActions, &code.replace('\\', "")).iter().for_each(|p| add(texts.place(found), p.code(), Form::Line, own.contains(&found)));
                    }
                }
            }
            _ => {}
        }
        out
    });
    found.into_iter().flatten().collect()
}

/// The code of a text that is run later.
fn later(call: &Call) -> Option<(&str, usize)> {
    match call.values.get(1) {
        Some((Value::Text(code), at)) if ["ScheduleTask", "ST"].contains(&call.name.as_str()) => Some((code, *at)),
        _ => None,
    }
}

/// How many letters have to change, as far as that is few.
fn far(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let new = (before + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            before = std::mem::replace(&mut row[j + 1], new);
        }
    }
    row[b.len()]
}

/// The name somebody may have meant.
fn like<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let most = (name.chars().count() / 4).clamp(1, 3);
    let near = |n: &'a str| Some((far(name, n), n)).filter(|(d, n)| *d <= most && *d < n.len());
    all.filter(|n| n.len().abs_diff(name.len()) <= most && *n != name).filter_map(near).min().map(|m| m.1)
}

fn meant(like: Option<&str>) -> String {
    like.map_or(String::new(), |l| format!(" Is `{l}` meant?"))
}

impl ScriptWorld {
    /// Reads what there is, with all mods.
    pub fn new(vfs: &VirtualFs, folder: &str, texts: &GameText, defs: &Definitions, catalog: &Catalog) -> Self {
        Self::from(vfs, folder, texts, defs, catalog, &pieces(vfs, texts, &HashSet::new()))
    }

    fn from(vfs: &VirtualFs, folder: &str, texts: &GameText, defs: &Definitions, catalog: &Catalog, pieces: &[Piece]) -> Self {
        let mut out = Self::default();
        let files: Vec<&str> = texts.files.iter().map(|f| f.path.as_str()).filter(|p| is_script(p)).collect();
        let read_file = |path: &&str| Some(((*path).to_owned(), read(&script_text(vfs, folder, path)?, Form::File)));
        let mut scripts: Vec<(String, Script)> = parallel(&files, read_file).into_iter().flatten().collect();
        scripts.extend(parallel(pieces, |p| (String::new(), read(&p.code, p.form))));

        out.main.extend(GAME.iter().map(|n| (*n).to_owned()));
        out.method_names.extend(METHODS.iter().chain(&VALUE_METHODS).map(|n| (*n).to_owned()));
        let inputs = defs.classes.values().flat_map(|c| &c.inputs).map(|i| i.name.clone());
        out.method_names.extend(inputs.chain(all_inputs().map(str::to_owned)));
        let mut inner = Vec::new();
        for (path, s) in &scripts {
            let own: Vec<Script> = s.calls.iter().filter_map(|c| Some(read(later(c)?.0, Form::Line))).collect();
            inner.extend(own);
            if path.is_empty() {
                out.main.extend(s.scopes[0].makes.iter().cloned());
                continue;
            }
            let module = Module::of(s);
            let stem = path.rsplit('/').next().unwrap_or(path);
            let stem = &stem[..stem.len() - 3];
            if !is_library(path) {
                out.main.extend(module.names.iter().cloned());
                module.functions.iter().for_each(|(n, f)| out.main_functions.entry(n.clone()).or_default().extend(f));
                module.classes.iter().for_each(|c| drop(out.main_functions.remove(c)));
            }
            out.method_names.extend(s.functions.iter().map(|f| f.name.clone()));
            let name = if is_mods_own(path) { format!("blsemod_{stem}") } else { stem.to_owned() };
            out.modules.insert(name, module);
        }
        for s in scripts.iter().map(|s| &s.1).chain(&inner) {
            out.main.extend(s.members.iter().filter(|m| m.set && m.who == "__main__").map(|m| m.name.clone()));
            out.method_names.extend(s.members.iter().filter(|m| m.set && m.who != "G").map(|m| m.name.clone()));
            out.set.extend(s.members.iter().filter(|m| m.set && m.who == "G").map(|m| m.name.clone()));
            for c in s.calls.iter().filter(|c| c.name == "SetName") {
                if let Some((Value::Text(name), _)) = c.values.first() {
                    out.objects.insert(name.to_ascii_lowercase());
                }
            }
        }
        out.methods = out.method_names.iter().map(|m| m.to_ascii_lowercase()).collect();
        out.items = catalog.items.iter().map(|i| i.value.to_ascii_lowercase()).chain(defs.classes.keys().cloned()).chain(["weapon_physcannon".to_owned()]).collect();
        out.quests = catalog.quests.iter().map(|q| (q.title.to_ascii_lowercase(), q.stages.iter().map(|s| s.value.clone()).collect())).collect();
        for (file, f) in texts.files.iter().enumerate().filter(|(_, f)| f.sort == TextSort::Map) {
            let lines = (0..f.line_count()).map(|line| texts.line(Found { file, line }));
            out.objects.extend(lines.filter_map(|l| l.strip_prefix("targetname: ")).map(str::to_ascii_lowercase));
        }
        out
    }

    /// Whether a module has a name. `None`: nobody can say.
    fn has(&self, module: &str, name: &str) -> Option<bool> {
        self.has_beside(module, name, &mut HashSet::new())
    }

    /// `seen`: modules may take from each other in a circle.
    fn has_beside<'a>(&'a self, module: &'a str, name: &str, seen: &mut HashSet<&'a str>) -> Option<bool> {
        if module == "__main__" {
            // a conversation puts the two there while it lasts
            return Some(self.main.contains(name) || ["pc", "npc"].contains(&name));
        }
        if let Some((_, names)) = STARS.iter().find(|s| s.0 == module) {
            return Some(names.contains(&name));
        }
        let m = self.modules.get(module)?;
        if m.names.contains(name) {
            return Some(true);
        }
        let mut unsure = false;
        for more in &m.all_of {
            if !seen.insert(more) {
                continue;
            }
            match self.has_beside(more, name, seen) {
                Some(true) => return Some(true),
                Some(false) => {}
                None => unsure = true,
            }
        }
        (!unsure).then_some(false)
    }

    fn functions_of(&self, module: &str, name: &str) -> Option<&Vec<(usize, Option<usize>)>> {
        if module == "__main__" { self.main_functions.get(name).filter(|_| !GAME.contains(&name)) } else { self.modules.get(module)?.functions.get(name) }
    }

    /// Everything wrong with a piece of code: where in it, what sort, and why. `speaks`: in a
    /// conversation, with `pc` and `npc`.
    fn look(&self, s: &Script, form: Form, speaks: bool) -> Vec<(usize, ScriptProblemKind, String)> {
        use ScriptProblemKind as K;
        if let Some(m) = &s.mistake {
            return vec![(m.at, K::Unreadable, m.what.clone())];
        }
        let mut out = Vec::new();
        let in_main = form != Form::File;
        let stars: Vec<&str> = s.imports.iter().filter(|i| i.name.as_deref() == Some("*")).map(|i| last_part(&i.module)).collect();
        let open = stars.iter().any(|m| self.has(m, "").is_none());
        let new_scopes = s.imports.iter().any(|i| i.module == "__future__");
        let given = |name: &str| BUILT_IN.contains(&name) || (speaks && ["pc", "npc"].contains(&name));
        let outside = |name: &str| given(name) || (in_main && self.main.contains(name)) || stars.iter().any(|m| self.has(m, name) == Some(true));

        for i in s.imports.iter().filter(|i| !i.tried) {
            let module = last_part(&i.module);
            let known = self.modules.contains_key(module) || BUILT_IN_MODULES.contains(&module) || module.starts_with("blsemod_") || module == "__future__";
            if !known {
                let why = match module {
                    "os" | "re" | "json" | "math2" | "copy" | "datetime" | "threading" | "subprocess" | "traceback" | "StringIO" | "itertools" | "functools" | "collections" => {
                        " The game only brings a few of Python's: math, random, string, time, types, sys."
                    }
                    _ => "",
                };
                out.push((i.at, K::UnknownName, format!("There is no module `{module}`.{why}{}", meant(like(module, self.modules.keys().map(String::as_str))))));
            } else if let Some(name) = i.name.as_deref().filter(|n| *n != "*" && self.has(module, n) == Some(false)) {
                out.push((i.at, K::UnknownName, format!("`{module}` has no `{name}`.")));
            }
        }

        let mut told = HashSet::new();
        for u in s.uses.iter().filter(|u| !u.tried) {
            let name = u.name.as_str();
            let scope = &s.scopes[u.scope];
            // these are missing for sure, wherever other names may come from
            let later = ["True", "False"].contains(&name) || LATER.contains(&name);
            if s.finds(u.scope, name) || outside(name) || ((open || scope.open) && !later) || !told.insert((name, u.scope)) {
                continue;
            }
            let what = if s.hidden(u.scope, name) {
                if new_scopes || s.scopes[u.scope].kind != ScopeKind::Function {
                    continue;
                }
                format!("In the game's Python 2.1 a function inside another does not see its names. Hand `{name}` over: `{name}={name}` in the brackets of the inner one.")
            } else if ["True", "False"].contains(&name) {
                format!("The game's Python 2.1 has no `{name}`: write {}.", u8::from(name == "True"))
            } else if LATER.contains(&name) {
                format!("`{name}` came into Python later: the game's 2.1 does not have it.")
            } else if !in_main && self.main.contains(name) && (GAME.contains(&name) || !self.modules.contains_key(name)) {
                format!("`{name}` is not known in this file. Write `__main__.{name}`, with `import __main__` at the top.")
            } else if !in_main && (BUILT_IN_MODULES.contains(&name) || self.modules.contains_key(name)) {
                format!("`import {name}` is missing at the top.")
            } else {
                let mut near: Vec<&str> = s.scopes[u.scope].makes.iter().chain(&s.scopes[0].makes).map(String::as_str).chain(BUILT_IN).collect();
                if in_main {
                    near.extend(self.main.iter().map(String::as_str));
                }
                stars.iter().filter_map(|m| self.modules.get(*m)).for_each(|m| near.extend(m.names.iter().map(String::as_str)));
                format!("Nothing is called `{name}` here.{}", meant(like(name, near.into_iter())))
            };
            out.push((u.at, K::UnknownName, what));
        }

        for m in s.members.iter().filter(|m| !m.set && !m.tried) {
            let module = s.imports.iter().any(|i| i.name.is_none() && last_part(&i.module) == m.who) || m.who == "__main__";
            if m.who == "G" {
                if !self.set.contains(&m.name) && !m.name.starts_with("__") && !["keys", "ClearAll", "has_key"].contains(&m.name.as_str()) {
                    let near = like(&m.name, self.set.iter().map(String::as_str));
                    out.push((m.at, K::NeverSet, format!("Nothing ever sets `G.{}`, so it is always 0.{}", m.name, meant(near.map(|n| format!("G.{n}")).as_deref()))));
                }
            } else if module && self.has(&m.who, &m.name) == Some(false) {
                let near = match m.who.as_str() {
                    "__main__" => like(&m.name, self.main.iter().map(String::as_str)),
                    who => self.modules.get(who).and_then(|x| like(&m.name, x.names.iter().map(String::as_str))),
                };
                out.push((m.at, K::UnknownName, format!("`{}` has no `{}`.{}", m.who, m.name, meant(near))));
            }
        }

        if form != Form::Condition {
            out.extend(s.idle.iter().map(|at| (*at, K::DoesNothing, "This only compares. To give a value, write one `=`.".to_owned())));
        }
        for c in &s.calls {
            self.look_at_call(s, c, in_main, &stars, &mut out);
        }
        out
    }

    fn look_at_call(&self, s: &Script, c: &Call, in_main: bool, stars: &[&str], out: &mut Vec<(usize, ScriptProblemKind, String)>) {
        use ScriptProblemKind as K;
        let name = c.name.as_str();
        // on what it is called, if that is a file
        let module = match &c.on {
            Some(Some(who)) if who == "__main__" || s.imports.iter().any(|i| i.name.is_none() && last_part(&i.module) == who) => Some(who.as_str()),
            _ => None,
        };
        let own: Vec<(usize, Option<usize>)> = s.functions.iter().filter(|f| f.scope == 0 && f.name == name).map(|f| (f.least, f.most)).collect();
        let takes = match &c.on {
            None if s.scopes[c.scope].kind != ScopeKind::Module && s.scopes[c.scope].makes.iter().any(|m| m == name) => None,
            None if !own.is_empty() => Some(&own),
            None if s.scopes[0].makes.iter().any(|m| m == name) => None,
            None if in_main => self.functions_of("__main__", name),
            None => stars.iter().find_map(|m| self.functions_of(m, name)),
            Some(_) => module.and_then(|m| self.functions_of(m, name)),
        };
        if let Some(takes) = takes.filter(|t| !c.more && !t.is_empty()) {
            let n = c.values.len() + c.named;
            if !takes.iter().any(|(least, most)| n >= *least && most.is_none_or(|m| n <= m)) {
                let (least, most) = takes[0];
                let wants = match most {
                    Some(0) => "nothing".to_owned(),
                    Some(m) if m == least => least.to_string(),
                    Some(m) => format!("{least} to {m}"),
                    None => format!("at least {least}"),
                };
                let gets = if n == 0 { "nothing".to_owned() } else { n.to_string() };
                out.push((c.at, K::WrongCount, format!("`{name}` takes {wants} in its brackets, here it gets {gets}.")));
            }
        }
        if let Some(who) = &c.on
            && module.is_none()
            && !c.tried
            && !self.methods.contains(&name.to_ascii_lowercase())
            && !who.as_deref().is_some_and(|w| w.starts_with("blse") || w == "G" || s.classes.iter().any(|c| c == w))
        {
            out.push((c.at, K::UnknownName, format!("Nothing in the game can do `{name}`.{}", meant(like(name, self.method_names.iter().map(String::as_str))))));
        }

        let text = |i: usize| match c.values.get(i) {
            Some((Value::Text(t), at)) => Some((t.as_str(), *at)),
            _ => None,
        };
        match name {
            "HasItem" | "GiveItem" | "RemoveItem" | "AmmoCount" | "GiveAmmo" | "HasWeaponEquipped" => {
                if let Some((item, at)) = text(0).filter(|t| !self.items.contains(&t.0.to_ascii_lowercase())) {
                    out.push((at, K::NotThere, format!("There is no item `{item}`.{}", meant(like(item, self.items.iter().map(String::as_str))))));
                }
            }
            "SetQuest" | "GetQuestState" => {
                let Some((title, at)) = text(0) else { return };
                match self.quests.get(&title.to_ascii_lowercase()) {
                    None => out.push((at, K::NotThere, format!("There is no quest `{title}`.{}", meant(like(title, self.quests.keys().map(String::as_str)))))),
                    Some(stages) => {
                        if let Some((Value::Number(n), at)) = c.values.get(1).filter(|_| name == "SetQuest")
                            && n != "0"
                            && !stages.contains(n)
                        {
                            out.push((*at, K::NotThere, format!("The quest `{title}` has no stage {n}.")));
                        }
                    }
                }
            }
            "FindEntityByName" | "FindEntitiesByName" | "Find" | "FindList" => {
                let there = |n: &str| {
                    let n = n.to_ascii_lowercase();
                    match n.split_once('*') {
                        Some((start, _)) => self.objects.iter().any(|o| o.starts_with(start)),
                        None => self.objects.contains(&n) || n.starts_with('!') || SPECIAL_TARGETS.iter().any(|t| t.eq_ignore_ascii_case(&n)),
                    }
                };
                if let Some((object, at)) = text(0).filter(|t| !t.0.is_empty() && !there(t.0)) {
                    out.push((at, K::NotThere, format!("No map has an object with the name `{object}`.{}", meant(like(object, self.objects.iter().map(String::as_str))))));
                }
            }
            _ => {}
        }
        if let Some((code, at)) = later(c) {
            let inner = read(code, Form::Line);
            out.extend(self.look(&inner, Form::Line, false).into_iter().map(|(_, kind, what)| (at, kind, what)));
        }
    }

    /// The mistakes in the text of a script file. Without knowing the game (`default()`) only what
    /// Python cannot read.
    pub fn check_file(&self, path: &str, text: &str) -> Vec<ScriptProblem> {
        let s = read(text, Form::File);
        let found = if self.main.is_empty() { s.mistake.iter().map(|m| (m.at, ScriptProblemKind::Unreadable, m.what.clone())).collect() } else { self.look(&s, Form::File, false) };
        let mut out: Vec<ScriptProblem> = Vec::new();
        for (at, kind, what) in found {
            let (line, code) = line_at(text, at);
            let place = text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
            let new = ScriptProblem { path: path.to_owned(), place, line: Some(line), kind, what, code: code.to_owned(), own: false };
            if !out.contains(&new) {
                out.push(new);
            }
        }
        out.sort_by_key(|p| p.place);
        out
    }

    /// The same, with what a mod brought marked: what is not in the text `before` it.
    pub fn check_own(&self, path: &str, text: &str, before: Option<&str>) -> Vec<ScriptProblem> {
        let mut out = self.check_file(path, text);
        let mut before = before.map(|b| self.check_file(path, b)).unwrap_or_default();
        for p in &mut out {
            match before.iter().position(|b| b.what == p.what && b.code == p.code) {
                Some(at) => drop(before.swap_remove(at)),
                None => p.own = true,
            }
        }
        out
    }
}

/// Every mistake in the game's scripts as the mods leave them. Those of the mod in `folder` are marked
/// as its own.
pub fn check_scripts(vfs: &VirtualFs, folder: &str, texts: &GameText, defs: &Definitions, catalog: &Catalog) -> (Vec<ScriptProblem>, ScriptWorld) {
    let own = lines_of_mod(vfs, folder, texts);
    let pieces = pieces(vfs, texts, &own);
    let world = ScriptWorld::from(vfs, folder, texts, defs, catalog, &pieces);
    let own_dir = vfs.mounted_root.as_deref().map(|r| mod_dir(r, folder));
    let own_files: HashSet<&str> = own.iter().map(|f| texts.files[f.file].path.as_str()).collect();
    let files: Vec<&str> = texts.files.iter().map(|f| f.path.as_str()).filter(|p| is_script(p) && !is_library(p)).collect();
    let in_files = parallel(&files, |path| {
        let Some(text) = script_text(vfs, folder, path) else { return Vec::new() };
        if !own_files.contains(path) {
            return world.check_file(path, &text);
        }
        // what was wrong before the mod took the file over is not its fault
        let before = own_dir.as_deref().filter(|d| !is_mods_own(path) && vfs.has_below(path, d)).and_then(|d| vfs.read_below(path, d).ok());
        world.check_own(path, &text, before.map(|b| decode(&b)).as_deref())
    });
    let in_pieces = parallel(&pieces, |p| {
        let found = world.look(&read(&p.code, p.form), p.form, p.speaks);
        let one = |(_, kind, what)| ScriptProblem { path: p.path.clone(), place: p.place, line: None, kind, what, code: p.code.clone(), own: p.own };
        found.into_iter().map(one).collect::<Vec<_>>()
    });
    let mut out: Vec<ScriptProblem> = in_files.into_iter().chain(in_pieces).flatten().collect();
    out.sort_by(|a, b| (a.kind, &a.path, a.place).cmp(&(b.kind, &b.path, b.place)));
    out.dedup();
    (out, world)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_of_a_mod() {
        let root = std::env::temp_dir().join(format!("bck-scripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("Vampire/python/vamputil.py", "import __main__\nold = nobody\ndef IsClan(who, clan):\n  return 1\ndef go(): __main__.G.Seen = 1\n");
        write("Vampire/python/lib/random.py", "def randint(a, b): return a\nbroken = (\n");
        let row = |n: u32, link: &str, condition: &str, action: &str| format!("{{ {n} }}{{ Hello }}{{ Hello }}{{ {link} }}{{ {condition} }}{{ {action} }}{{ }}{{ }}{{ }}{{ }}{{ }}{{ }}{{ }}\r\n");
        write("Vampire/dlg/a/b.dlg", &(row(1, "#", "", "G.Old_Typo == 1") + &row(2, "0", "Persuasion 3 | IsClan(pc)", "")));
        let mod_dir = mod_dir(&root, "m");
        write("Vampire/maps/x.txt", "");
        std::fs::create_dir_all(&mod_dir).unwrap();
        let own = "import __main__, os\nfrom vamputil import *\nold = nobody\n\
            def a(x):\n\tFindPlayer().HasItem('item_none')\n\tdef b(): return x\n\treturn IsClan(x), Gone(), True\n\
            def c():\n\ta()\n\t__main__.ScheduleTask(1, 'IsClan(1, ')\n\tif __main__.G.Sean == 1: x.Frobnicate()\n\tx.SetName('a'); x.FadeToSkin(1); __main__.FindPlayr()\n";
        std::fs::write(mod_dir.join("mod.ini"), "[mod]\nname=m\n").unwrap();
        std::fs::create_dir_all(mod_dir.join("python")).unwrap();
        std::fs::write(mod_dir.join("python/own.py"), own).unwrap();
        std::fs::write(mod_dir.join("python/vamputil.py"), "import __main__\nold = nobody\ndef IsClan(who, clan):\n  return 1\ndef go(): __main__.G.Seen = 1\ndef new() pass\n").unwrap();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let texts = GameText::read(&vfs, "m");
        let check = || check_scripts(&vfs, "m", &texts, &Definitions::default(), &Catalog::default()).0;
        let all = check();
        let broken: Vec<_> = all.iter().filter(|p| p.kind == ScriptProblemKind::Unreadable).collect();
        assert_eq!(broken.iter().map(|p| (p.path.as_str(), p.line, p.own)).collect::<Vec<_>>(), [("python/own.py", Some(10), true), ("python/vamputil.py", Some(6), true)]);

        // with a file that can be read
        std::fs::write(mod_dir.join("python/vamputil.py"), "import __main__\nold = nobody\ndef IsClan(who, clan):\n  return 1\ndef go(): __main__.G.Seen = 1\n").unwrap();
        let all = check();
        let told = |line: usize| all.iter().filter(|p| p.path == "python/own.py" && p.line == Some(line)).map(|p| p.what.as_str()).collect::<Vec<_>>().join(" / ");
        assert!(told(1).contains("no module `os`"), "{all:#?}");
        assert!(told(3).contains("`nobody`"));
        assert!(told(5).contains("Write `__main__.FindPlayer`") && told(5).contains("no item `item_none`"));
        assert!(told(6).contains("`x=x`"));
        assert!(told(7).contains("takes 2") && told(7).contains("`Gone`") && told(7).contains("write 1"));
        assert!(told(9).contains("takes 1 in its brackets, here it gets nothing"));
        assert!(told(11).contains("Is `G.Seen` meant") && told(11).contains("`Frobnicate`") && told(11).contains("Nothing is called `x`"));
        assert!(told(12).contains("Is `FindPlayer` meant") && !told(12).contains("SetName") && !told(12).contains("FadeToSkin"));
        // the game's own mistake stays the game's
        assert!(all.iter().any(|p| p.path == "python/vamputil.py" && !p.own) && !all.iter().any(|p| p.path == "python/vamputil.py" && p.own));
        let talk: Vec<_> = all.iter().filter(|p| p.path == "dlg/a/b.dlg").map(|p| (p.place, p.kind)).collect();
        assert_eq!(talk, [(2, ScriptProblemKind::WrongCount), (1, ScriptProblemKind::DoesNothing), (1, ScriptProblemKind::NeverSet)]);
        assert!(!all.iter().any(|p| p.path.contains("random")));
        // without the game only what cannot be read
        assert!(ScriptWorld::default().check_file("a.py", own).is_empty());
        assert_eq!(ScriptWorld::default().check_file("a.py", "a(\n")[0].line, Some(1));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// `BCK_GAME=... cargo test -p bck-project the_games_scripts -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the game"]
    fn the_games_scripts() {
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let mut defs = Definitions::default();
        let read = |name: &str| std::fs::read(root.join("SDKBinaries").join(name)).ok().map(|b| decode(&b));
        defs.read(&read("vampire.fgd").unwrap(), &read);
        let texts = GameText::read(&vfs, "");
        let catalog = Catalog::read(&vfs);
        let start = std::time::Instant::now();
        let (all, _) = check_scripts(&vfs, "", &texts, &defs, &catalog);
        println!("{} in {:?}", all.len(), start.elapsed());
        for p in &all {
            println!("{:?} | {}:{} | {} | {}", p.kind, p.path, p.line.unwrap_or(p.place), p.what, p.code.chars().take(110).collect::<String>());
        }
    }
}
