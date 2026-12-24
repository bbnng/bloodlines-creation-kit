//! A tool's arguments, already checked against its schema.

use glam::Vec3;
use serde_json::{Map, Value, json};

pub struct Args<'a>(pub &'a Map<String, Value>);

impl<'a> Args<'a> {
    pub fn text(&self, key: &str) -> Option<&'a str> {
        self.0.get(key)?.as_str().map(str::trim).filter(|t| !t.is_empty())
    }

    /// As it is, also empty.
    pub fn raw(&self, key: &str) -> Option<&'a str> {
        self.0.get(key)?.as_str()
    }

    pub fn need(&self, key: &str) -> Result<&'a str, String> {
        self.text(key).ok_or_else(|| format!("`{key}` is empty"))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn number(&self, key: &str) -> Option<f32> {
        self.0.get(key)?.as_f64().map(|n| n as f32)
    }

    pub fn whole(&self, key: &str) -> Option<i64> {
        self.0.get(key)?.as_i64()
    }

    /// A count between 1 and `most`.
    pub fn limit(&self, key: &str, usual: usize, most: usize) -> usize {
        self.whole(key).map_or(usual, |n| n.clamp(1, most as i64) as usize)
    }

    pub fn point(&self, key: &str) -> Option<Vec3> {
        let list = self.0.get(key)?.as_array()?;
        let at = |i: usize| list.get(i).and_then(Value::as_f64).map(|n| n as f32);
        Some(Vec3::new(at(0)?, at(1)?, at(2)?))
    }

    pub fn list(&self, key: &str) -> &'a [Value] {
        self.0.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    pub fn objects(&self, key: &str) -> impl Iterator<Item = Args<'a>> {
        self.list(key).iter().filter_map(|v| v.as_object().map(Args))
    }

    /// `{ "key": value }` as pairs of texts: the game's files know nothing else.
    pub fn pairs(&self, key: &str) -> Result<Vec<(String, String)>, String> {
        let Some(map) = self.0.get(key).and_then(Value::as_object) else { return Ok(Vec::new()) };
        let text = |(k, v): (&String, &Value)| {
            let v = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => u8::from(*b).to_string(),
                _ => return Err(format!("{key}.{k} has to be a text or a number")),
            };
            Ok((k.trim().to_owned(), v))
        };
        map.iter().map(text).collect()
    }
}

/// A number with two decimals at most.
pub fn short(n: f32) -> Value {
    let n = (f64::from(n) * 100.0).round() / 100.0;
    if n.fract() == 0.0 { json!(n as i64) } else { json!(n) }
}

pub fn point(p: Vec3) -> Value {
    p.to_array().map(short).to_vec().into()
}

// ------------------------------------------------------------------------- writing schemas

pub fn object(required: &[&str], properties: Value) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

pub fn string(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}

pub fn one_of(values: &[&str], about: &str) -> Value {
    json!({ "type": "string", "enum": values, "description": about })
}

pub fn integer(about: &str) -> Value {
    json!({ "type": "integer", "description": about })
}

pub fn number(about: &str) -> Value {
    json!({ "type": "number", "description": about })
}

pub fn boolean(about: &str) -> Value {
    json!({ "type": "boolean", "description": about })
}

pub fn list_of(items: Value, about: &str) -> Value {
    json!({ "type": "array", "items": items, "minItems": 1, "description": about })
}

pub fn xyz(about: &str) -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": about })
}

/// Free keys with short values.
pub fn values(about: &str) -> Value {
    json!({ "type": "object", "additionalProperties": { "type": ["string", "number", "boolean"] }, "description": about })
}
