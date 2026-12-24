//! The Model Context Protocol: how AI assistants use the editor. This crate knows the protocol and
//! nothing of the editor.
//!
//! An assistant starts the program with `--mcp` and talks to it over its standard input and output
//! ([`serve`]). That process passes the work on to the editor's window if one is open ([`link`]).

pub mod link;
mod schema;
mod server;

use serde_json::{Map, Value, json};

pub use server::serve;

/// What a tool does to things, for the assistant's program to decide what to ask its user about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nature {
    /// Only looks.
    Read,
    /// Changes something that can be taken back.
    Change,
    /// Writes files or starts programs.
    Outside,
}

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub nature: Nature,
    /// The JSON Schema of its arguments.
    pub input: Value,
}

/// Something to read by its address.
pub struct Resource {
    pub uri: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub mime: &'static str,
}

/// A task the user can pick, with `{name}` for each argument.
pub struct Prompt {
    pub name: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// `(name, what it is)`; all are needed.
    pub arguments: &'static [(&'static str, &'static str)],
    pub text: &'static str,
}

/// Everything a server tells about itself.
pub struct Offer {
    pub name: &'static str,
    pub title: &'static str,
    pub version: &'static str,
    /// What an assistant should know before it starts.
    pub instructions: String,
    pub tools: Vec<Tool>,
    pub resources: Vec<Resource>,
    /// The same with `{path}` in the address.
    pub templates: Vec<Resource>,
    pub prompts: Vec<Prompt>,
}

/// What comes back from a tool: text and pictures.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reply {
    pub content: Vec<Value>,
    pub is_error: bool,
}

impl Reply {
    pub fn text(text: impl Into<String>) -> Self {
        Self { content: vec![json!({ "type": "text", "text": text.into() })], is_error: false }
    }

    /// Facts, in the short form of JSON.
    pub fn data(value: &Value) -> Self {
        Self::text(value.to_string())
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self { is_error: true, ..Self::text(text) }
    }

    pub fn with_png(mut self, png: &[u8]) -> Self {
        self.content.push(json!({ "type": "image", "data": base64(png), "mimeType": "image/png" }));
        self
    }

    /// The text of it, for resources.
    pub fn plain(&self) -> String {
        let texts = self.content.iter().filter_map(|c| c["text"].as_str());
        texts.collect::<Vec<_>>().join("\n")
    }

    fn to_json(&self) -> Value {
        json!({ "content": self.content, "isError": self.is_error })
    }

    fn from_json(value: &Value) -> Option<Self> {
        Some(Self { content: value["content"].as_array()?.clone(), is_error: value["isError"] == true })
    }
}

/// Something to do for an assistant.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Call { tool: String, arguments: Map<String, Value> },
    /// The text behind an address.
    Read { uri: String },
}

/// Does the work. It lives in a thread of its own, one thing after the other.
pub trait Worker {
    fn work(&mut self, ask: Ask) -> Reply;
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | u32::from(part.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            let letter = LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char;
            out.push(if i <= part.len() { letter } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_as_everyone_writes_it() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
        assert_eq!(base64(&[255, 254, 253]), "//79");
    }
}
