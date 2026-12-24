//! Checks a tool's arguments against its schema, so the tools can rely on them and an assistant
//! learns what it got wrong.

use serde_json::{Map, Value};

fn fits(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    }
}

fn check(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let name = if at.is_empty() { "the arguments" } else { at };
    let kinds: Vec<&str> = match &schema["type"] {
        Value::String(s) => vec![s],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !kinds.is_empty() && !kinds.iter().any(|k| fits(k, value)) {
        return Err(format!("{name} has to be: {}", kinds.join(" or ")));
    }
    if let Some(allowed) = schema["enum"].as_array().filter(|a| !a.contains(value)) {
        let allowed: Vec<String> = allowed.iter().map(Value::to_string).collect();
        return Err(format!("{name} has to be one of {}", allowed.join(", ")));
    }
    if let Some(list) = value.as_array() {
        let (least, most) = (schema["minItems"].as_u64().unwrap_or(0), schema["maxItems"].as_u64().unwrap_or(u64::MAX));
        if !(least..=most).contains(&(list.len() as u64)) {
            return Err(match least == most {
                true => format!("{name} needs {least} entries"),
                false => format!("{name} needs at least {least} entries"),
            });
        }
        for (i, item) in list.iter().enumerate() {
            check(&schema["items"], item, &format!("{at}[{i}]"))?;
        }
    }
    let (Some(object), Some(known)) = (value.as_object(), schema["properties"].as_object()) else { return Ok(()) };
    let inside = |key: &str| if at.is_empty() { format!("`{key}`") } else { format!("{at}.{key}") };
    for (key, value) in object {
        match known.get(key) {
            Some(schema) => check(schema, value, &inside(key))?,
            None => {
                let known: Vec<&str> = known.keys().map(String::as_str).collect();
                return Err(format!("There is no argument {}. Known: {}", inside(key), known.join(", ")));
            }
        }
    }
    let needed = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    match needed.into_iter().find(|n| !object.contains_key(*n)) {
        Some(missing) => Err(format!("{} is missing", inside(missing))),
        None => Ok(()),
    }
}

/// Takes out arguments that are `null`, which some assistants send for "not given", and checks the rest.
pub fn checked(schema: &Value, mut arguments: Map<String, Value>) -> Result<Map<String, Value>, String> {
    arguments.retain(|_, v| !v.is_null());
    let all = Value::Object(arguments);
    check(schema, &all, "")?;
    match all {
        Value::Object(arguments) => Ok(arguments),
        _ => Ok(Map::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn says_what_is_wrong() {
        let schema = json!({ "type": "object", "required": ["name"], "properties": {
            "name": { "type": "string" },
            "at": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "how": { "enum": ["a", "b"] },
            "list": { "type": "array", "items": { "type": "object", "required": ["id"], "properties": { "id": { "type": "integer" } } } },
        } });
        let say = |v: Value| match checked(&schema, v.as_object().unwrap().clone()) {
            Ok(_) => String::new(),
            Err(e) => e,
        };
        assert_eq!(say(json!({ "name": "x", "at": [1, 2.5, 3], "how": null, "list": [{ "id": 1 }] })), "");
        assert_eq!(say(json!({})), "`name` is missing");
        assert_eq!(say(json!({ "name": 1 })), "`name` has to be: string");
        assert_eq!(say(json!({ "name": "x", "at": [1] })), "`at` needs 3 entries");
        assert_eq!(say(json!({ "name": "x", "how": "c" })), "`how` has to be one of \"a\", \"b\"");
        assert_eq!(say(json!({ "name": "x", "list": [{}] })), "`list`[0].id is missing");
        assert_eq!(say(json!({ "nam": "x" })), "There is no argument `nam`. Known: at, how, list, name");
    }
}
