//! Entity definitions (`.fgd`): what classes there are, their properties with help and choices,
//! and which inputs and outputs they have. The game's SDK brings them.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassKind {
    /// Stands at a point.
    Point,
    /// Made from map geometry; cannot be placed without it.
    Solid,
    Npc,
    Item,
    /// Only there for other classes to build on.
    Base,
}

/// How a value is best edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueKind {
    Text,
    Number,
    /// `(value, label)`
    Choices(Vec<(String, String)>),
    /// `(bit, label, on by default)`
    Flags(Vec<(u32, String, bool)>),
    /// `red green blue`, 0 to 255, with whatever follows (brightness).
    Color,
    /// The name of another entity in the map.
    Target,
    Model,
    Sound,
    /// A file or name of another sort: `sprite`, `vdialog`, `material`...
    Resource(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub key: String,
    pub label: String,
    pub kind: ValueKind,
    pub default: String,
    pub help: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InOut {
    pub name: String,
    /// The type of its parameter; empty for none.
    pub parameter: String,
    pub help: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    pub name: String,
    pub kind: ClassKind,
    pub help: String,
    /// The model it is shown with if the entity names none.
    pub model: Option<String>,
    pub properties: Vec<Property>,
    pub inputs: Vec<InOut>,
    pub outputs: Vec<InOut>,
}

impl Class {
    pub fn property(&self, key: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.key.eq_ignore_ascii_case(key))
    }

    pub fn output(&self, name: &str) -> Option<&InOut> {
        self.outputs.iter().find(|o| o.name.eq_ignore_ascii_case(name))
    }
}

/// All classes by lower-case name.
#[derive(Debug, Clone, Default)]
pub struct Definitions {
    pub classes: BTreeMap<String, Class>,
}

impl Definitions {
    pub fn get(&self, classname: &str) -> Option<&Class> {
        self.classes.get(&classname.to_ascii_lowercase())
    }

    /// Reads a file; `include` gives the text of the files it names.
    pub fn read(&mut self, text: &str, include: &dyn Fn(&str) -> Option<String>) {
        self.read_nested(text, include, 0);
    }

    fn read_nested(&mut self, text: &str, include: &dyn Fn(&str) -> Option<String>, depth: usize) {
        let tokens = tokens(text);
        let mut p = Parser { tokens: &tokens, at: 0 };
        while let Some(t) = p.next() {
            let Token::Word(word) = t else { continue };
            match word.to_ascii_lowercase().as_str() {
                "@include" => {
                    if let Some(Token::Text(file)) = p.next()
                        && depth < 8
                        && let Some(text) = include(file)
                    {
                        self.read_nested(&text, include, depth + 1);
                    }
                }
                "@mapsize" => {
                    p.arguments();
                }
                word if word.starts_with('@') => {
                    let kind = match word {
                        "@baseclass" => ClassKind::Base,
                        "@solidclass" => ClassKind::Solid,
                        "@npcclass" => ClassKind::Npc,
                        "@itemclass" => ClassKind::Item,
                        _ => ClassKind::Point,
                    };
                    if let Some(class) = p.class(kind, self) {
                        self.classes.insert(class.name.to_ascii_lowercase(), class);
                    }
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Mark(char),
}

fn tokens(src: &str) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut chars = src.chars().peekable();
    let mut join = false; // after `"a" +`
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                while chars.next_if(|c| *c != '\n').is_some() {}
            }
            '"' => {
                let mut text = String::new();
                while let Some(c) = chars.next_if(|c| *c != '"') {
                    if c == '\\' && chars.next_if_eq(&'n').is_some() {
                        text.push('\n');
                    } else if c != '\r' {
                        text.push(c);
                    }
                }
                chars.next();
                match out.last_mut() {
                    Some(Token::Text(before)) if join => before.push_str(&text),
                    _ => out.push(Token::Text(text)),
                }
                join = false;
            }
            '+' if matches!(out.last(), Some(Token::Text(_))) => join = true,
            '(' | ')' | '[' | ']' | '=' | ':' | ',' => out.push(Token::Mark(c)),
            c if c.is_whitespace() => {}
            c => {
                let mut word = String::from(c);
                while let Some(c) = chars.next_if(|c| !c.is_whitespace() && !"()[]=:,\"".contains(*c)) {
                    word.push(c);
                }
                out.push(Token::Word(word));
            }
        }
    }
    out
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<&'a Token> {
        self.at += 1;
        self.tokens.get(self.at - 1)
    }

    fn eat(&mut self, mark: char) -> bool {
        let hit = self.peek() == Some(&Token::Mark(mark));
        self.at += usize::from(hit);
        hit
    }

    fn text(&mut self) -> Option<String> {
        match self.peek()? {
            Token::Text(t) | Token::Word(t) => {
                self.at += 1;
                Some(t.clone())
            }
            Token::Mark(_) => None,
        }
    }

    /// `( a, b )`, if there is one.
    fn arguments(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if self.eat('(') {
            while let Some(t) = self.next().filter(|t| **t != Token::Mark(')')) {
                if let Token::Text(t) | Token::Word(t) = t {
                    out.push(t.clone());
                }
            }
        }
        out
    }

    fn class(&mut self, kind: ClassKind, known: &Definitions) -> Option<Class> {
        let mut out = Class {
            name: String::new(),
            kind,
            help: String::new(),
            model: None,
            properties: Vec::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
        };
        while !self.eat('=') {
            let Some(Token::Word(word)) = self.next() else { return None };
            let arguments = self.arguments();
            match word.to_ascii_lowercase().as_str() {
                "base" => {
                    for base in arguments.iter().filter_map(|b| known.get(b)) {
                        out.model = out.model.or_else(|| base.model.clone());
                        base.properties.iter().for_each(|p| set(&mut out.properties, p.clone(), |p| &p.key));
                        base.inputs.iter().for_each(|i| set(&mut out.inputs, i.clone(), |i| &i.name));
                        base.outputs.iter().for_each(|o| set(&mut out.outputs, o.clone(), |o| &o.name));
                    }
                }
                "studio" | "studioprop" => out.model = arguments.into_iter().next().or(out.model),
                _ => {}
            }
        }
        out.name = self.text()?;
        if self.eat(':') {
            out.help = self.text().unwrap_or_default();
        }
        if !self.eat('[') {
            return Some(out);
        }
        while !self.eat(']') {
            let Some(Token::Word(word)) = self.next() else {
                if self.at >= self.tokens.len() {
                    break;
                }
                continue;
            };
            let direction = word.to_ascii_lowercase();
            let is_io = matches!(direction.as_str(), "input" | "output") && self.peek() != Some(&Token::Mark('('));
            if is_io {
                let Some(name) = self.text() else { continue };
                let parameter = self.arguments().into_iter().next().unwrap_or_default().to_ascii_lowercase();
                let help = if self.eat(':') { self.text().unwrap_or_default() } else { String::new() };
                let parameter = if parameter == "void" { String::new() } else { parameter };
                let list = if direction == "input" { &mut out.inputs } else { &mut out.outputs };
                set(list, InOut { name, parameter, help }, |i| &i.name);
            } else if self.peek() == Some(&Token::Mark('('))
                && let Some(property) = self.property(word)
            {
                set(&mut out.properties, property, |p| &p.key);
            }
        }
        Some(out)
    }

    fn property(&mut self, key: &str) -> Option<Property> {
        let kind = self.arguments().into_iter().next().unwrap_or_default().to_ascii_lowercase();
        while let Some(Token::Word(w)) = self.peek() {
            if !w.eq_ignore_ascii_case("readonly") && !w.eq_ignore_ascii_case("report") {
                break;
            }
            self.at += 1;
        }
        let mut parts = [String::new(), String::new(), String::new()]; // label, default, help
        for part in &mut parts {
            if !self.eat(':') {
                break;
            }
            *part = self.text().unwrap_or_default();
        }
        let list = if self.eat('=') { self.choices() } else { Vec::new() };
        if key.to_ascii_lowercase().starts_with("sep_") {
            return None; // a line drawn in Hammer's dialog
        }
        let [label, default, help] = parts;
        let pairs = || list.iter().map(|(v, l, _)| (v.clone(), l.clone())).collect();
        let kind = match kind.as_str() {
            "flags" => ValueKind::Flags(
                list.iter().filter_map(|(v, l, on)| Some((v.parse().ok()?, l.clone(), on == "1"))).collect(),
            ),
            _ if !list.is_empty() => ValueKind::Choices(pairs()),
            "integer" | "float" | "angle" | "radius" => ValueKind::Number,
            "color255" => ValueKind::Color,
            "target_destination" | "target_source" | "target_name_or_class" | "filterclass" => ValueKind::Target,
            "studio" => ValueKind::Model,
            "sound" => ValueKind::Sound,
            "sprite" | "material" | "decal" | "scene" => ValueKind::Resource(kind),
            other if other.starts_with('v') && !matches!(other, "vecline" | "vector") => ValueKind::Resource(kind),
            _ => ValueKind::Text,
        };
        let label = if label.is_empty() { key.to_owned() } else { label };
        Some(Property { key: key.to_owned(), label, kind, default, help })
    }

    /// `[ value : "label" : default ... ]`
    fn choices(&mut self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        if !self.eat('[') {
            return out;
        }
        while !self.eat(']') {
            let Some(value) = self.text() else {
                if self.next().is_none() {
                    break;
                }
                continue;
            };
            let mut rest = [String::new(), String::new()];
            for part in &mut rest {
                if self.eat(':') {
                    *part = self.text().unwrap_or_default();
                }
            }
            let [label, on] = rest;
            out.push((value, label, on));
        }
        out
    }
}

/// Replaces the entry with the same name, or adds one.
fn set<T>(list: &mut Vec<T>, new: T, name: impl Fn(&T) -> &String) {
    match list.iter_mut().find(|old| name(old).eq_ignore_ascii_case(name(&new))) {
        Some(old) => *old = new,
        None => list.push(new),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"
        @BaseClass = Named [ targetname(target_source) : "Name" : : "What others " +
            "call it."  input Kill(void) : "Removes it." ]
        @BaseClass base(Named) color(1 2 3) = Lamp
        [
            spawnflags(flags) = [ 1: "Starts off" : 1   2 : "Flickers" : 0 ]
            sep_x(string) readonly : "-----"
            _light(color255) : "Color" : "255 255 255 200"
        ]"#;
    const MAIN: &str = r#"
        @mapsize(-16384, 16384)
        @include "base.fgd"
        // @PointClass = not_there []
        @PointClass base( Lamp, Unknown ) studio("models/lamp.mdl") = light_lamp :
            "A lamp.\nIt shines."
        [
            style(Choices) : "Style" : 0 = [ 0 : "Normal"  -1 : "Off" ]
            speed(float) readonly : "Speed" : -1.5 : "How fast"
            input(string) : "A property with an odd name"
            output OnBroken(void) : "It broke."
        ]
        @ItemClass base(Named) = item_g_x : "x" []
        @SolidClass = func_x : "y" []"#;

    #[test]
    fn classes_have_what_their_bases_have() {
        let mut defs = Definitions::default();
        defs.read(MAIN, &|f| (f == "base.fgd").then(|| BASE.to_owned()));
        let lamp = defs.get("Light_Lamp").unwrap();
        assert_eq!((lamp.kind, lamp.help.as_str()), (ClassKind::Point, "A lamp.\nIt shines."));
        assert_eq!(lamp.model.as_deref(), Some("models/lamp.mdl"));
        let keys: Vec<&str> = lamp.properties.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["targetname", "spawnflags", "_light", "style", "speed", "input"]);
        assert_eq!(lamp.property("targetname").unwrap().help, "What others call it.");
        let flags = vec![(1, "Starts off".to_owned(), true), (2, "Flickers".to_owned(), false)];
        assert_eq!(lamp.property("spawnflags").unwrap().kind, ValueKind::Flags(flags));
        let style = vec![("0".to_owned(), "Normal".to_owned()), ("-1".to_owned(), "Off".to_owned())];
        assert_eq!(lamp.property("style").unwrap().kind, ValueKind::Choices(style));
        let speed = lamp.property("speed").unwrap();
        assert_eq!((speed.default.as_str(), speed.help.as_str()), ("-1.5", "How fast"));
        assert_eq!((lamp.inputs.len(), lamp.outputs[0].name.as_str()), (1, "OnBroken"));
        assert_eq!((defs.get("item_g_x").unwrap().kind, defs.get("func_x").unwrap().kind), (ClassKind::Item, ClassKind::Solid));
        assert!(defs.get("not_there").is_none());
    }

    /// With `BCK_GAME` set to an install.
    #[test]
    #[ignore = "needs the game"]
    fn real_definitions() {
        let dir = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap()).join("SDKBinaries");
        let read = |f: &str| std::fs::read(dir.join(f)).ok().map(|b| crate::text::decode(&b));
        let mut defs = Definitions::default();
        defs.read(&read("vampire.fgd").unwrap(), &read);
        let shown = defs.classes.values().filter(|c| c.kind != ClassKind::Base).count();
        println!("{shown} classes");
        assert!(shown > 400);
        for (class, key) in [("light_spot", "_cone"), ("npc_VVampire", "model"), ("prop_dynamic", "skin"), ("func_door", "speed")] {
            assert!(defs.get(class).unwrap().property(key).is_some(), "{class} {key}");
        }
        assert!(defs.get("logic_relay").unwrap().output("OnTrigger").is_some());
        assert!(defs.get("npc_VVampire").unwrap().property("model").unwrap().default.ends_with(".mdl"));
    }
}
