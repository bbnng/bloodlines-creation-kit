//! The protocol's messages, one JSON object per line.
//!
//! Two generations of it are in use. Since 2026-07-28 every request says for itself which version
//! it speaks; before that a client opened with `initialize`. This serves both, told apart by whether
//! a request brings its version along.

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Map, Value, json};

use crate::schema::checked;
use crate::{Ask, Nature, Offer, Reply, Resource, Worker};

const MODERN: &str = "2026-07-28";
/// The older ones, newest first.
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const NOT_JSON: i64 = -32700;
const NOT_A_REQUEST: i64 = -32600;
const NO_SUCH_METHOD: i64 = -32601;
const BAD_ARGUMENTS: i64 = -32602;
const NO_SUCH_VERSION: i64 = -32022;
/// What older versions said for a resource that is not there.
const NO_SUCH_RESOURCE: i64 = -32002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Era {
    Modern,
    Legacy,
}

struct Failure {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl Failure {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }
}

enum Answer {
    Now(Value),
    /// The worker has to do something for it.
    Later(Ask),
}

fn info(offer: &Offer) -> Value {
    json!({ "name": offer.name, "title": offer.title, "version": offer.version })
}

fn capabilities() -> Value {
    json!({ "tools": {}, "resources": {}, "prompts": {} })
}

fn tool_list(offer: &Offer) -> Value {
    let one = |t: &crate::Tool| {
        json!({
            "name": t.name,
            "title": t.title,
            "description": t.about,
            "inputSchema": t.input,
            "annotations": {
                "title": t.title,
                "readOnlyHint": t.nature == Nature::Read,
                "destructiveHint": t.nature == Nature::Outside,
                "openWorldHint": false,
            },
        })
    };
    offer.tools.iter().map(one).collect()
}

fn resource(r: &Resource, address: &str) -> Value {
    json!({ address: r.uri, "name": r.name, "description": r.about, "mimeType": r.mime })
}

fn prompt_list(offer: &Offer) -> Value {
    let one = |p: &crate::Prompt| {
        let arguments: Vec<Value> = p.arguments.iter().map(|(name, about)| json!({ "name": name, "description": about, "required": true })).collect();
        json!({ "name": p.name, "title": p.title, "description": p.about, "arguments": arguments })
    };
    offer.prompts.iter().map(one).collect()
}

fn prompt(offer: &Offer, params: &Value) -> Result<Value, Failure> {
    let name = params["name"].as_str().unwrap_or_default();
    let prompt = offer.prompts.iter().find(|p| p.name == name);
    let prompt = prompt.ok_or_else(|| Failure::new(BAD_ARGUMENTS, format!("There is no prompt `{name}`")))?;
    let mut text = prompt.text.to_owned();
    for (key, _) in prompt.arguments {
        let value = params["arguments"][key].as_str().ok_or_else(|| Failure::new(BAD_ARGUMENTS, format!("`{key}` is missing")))?;
        text = text.replace(&format!("{{{key}}}"), value);
    }
    let message = json!({ "role": "user", "content": { "type": "text", "text": text } });
    Ok(json!({ "description": prompt.about, "messages": [message] }))
}

/// Which generation a request belongs to; fails for a version nobody knows here.
fn era(params: &Value) -> Result<Era, Failure> {
    match params["_meta"][VERSION_KEY].as_str() {
        None => Ok(Era::Legacy),
        Some(MODERN) => Ok(Era::Modern),
        Some(other) => Err(Failure {
            data: Some(json!({ "supported": [MODERN], "requested": other })),
            ..Failure::new(NO_SUCH_VERSION, "Unsupported protocol version")
        }),
    }
}

fn answer(offer: &Offer, method: &str, params: &Value, era: Era) -> Result<Answer, Failure> {
    // What a client may keep for a while instead of asking again.
    let lasting = |mut result: Value| {
        if era == Era::Modern {
            result["ttlMs"] = json!(300_000);
            result["cacheScope"] = json!("private");
        }
        result
    };
    Ok(Answer::Now(match method {
        "server/discover" => {
            lasting(json!({ "supportedVersions": [MODERN], "capabilities": capabilities(), "instructions": offer.instructions }))
        }
        "initialize" => {
            let wanted = params["protocolVersion"].as_str().unwrap_or_default();
            let version = LEGACY.iter().find(|v| **v == wanted).unwrap_or(&LEGACY[0]);
            json!({ "protocolVersion": version, "capabilities": capabilities(), "serverInfo": info(offer), "instructions": offer.instructions })
        }
        "ping" => json!({}),
        "tools/list" => lasting(json!({ "tools": tool_list(offer) })),
        "resources/list" => lasting(json!({ "resources": offer.resources.iter().map(|r| resource(r, "uri")).collect::<Value>() })),
        "resources/templates/list" => {
            lasting(json!({ "resourceTemplates": offer.templates.iter().map(|r| resource(r, "uriTemplate")).collect::<Value>() }))
        }
        "prompts/list" => lasting(json!({ "prompts": prompt_list(offer) })),
        "prompts/get" => prompt(offer, params)?,
        "resources/read" => {
            let uri = params["uri"].as_str().ok_or_else(|| Failure::new(BAD_ARGUMENTS, "`uri` is missing"))?;
            return Ok(Answer::Later(Ask::Read { uri: uri.to_owned() }));
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let tool = offer.tools.iter().find(|t| t.name == name);
            let tool = tool.ok_or_else(|| Failure::new(BAD_ARGUMENTS, format!("Unknown tool: {name}")))?;
            let given = params["arguments"].as_object().cloned().unwrap_or_default();
            match checked(&tool.input, given) {
                Ok(arguments) => return Ok(Answer::Later(Ask::Call { tool: name.to_owned(), arguments })),
                // An error of the tool, not of the protocol: this way the assistant sees it and can do better.
                Err(problem) => Reply::error(problem).to_json(),
            }
        }
        _ => return Err(Failure::new(NO_SUCH_METHOD, format!("Unknown method: {method}"))),
    }))
}

/// The answer to `resources/read`.
fn contents(offer: &Offer, uri: &str, reply: &Reply, era: Era) -> Result<Value, Failure> {
    if reply.is_error {
        let code = if era == Era::Modern { BAD_ARGUMENTS } else { NO_SUCH_RESOURCE };
        return Err(Failure { data: Some(json!({ "uri": uri })), ..Failure::new(code, reply.plain()) });
    }
    let mime = offer.resources.iter().find(|r| r.uri == uri).map_or("text/plain", |r| r.mime);
    let mut result = json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": reply.plain() }] });
    if era == Era::Modern {
        result["ttlMs"] = json!(0);
        result["cacheScope"] = json!("private");
    }
    Ok(result)
}

fn message(offer: &Offer, id: &Value, result: Result<Value, Failure>, era: Era) -> Value {
    match result {
        Ok(mut result) => {
            if era == Era::Modern {
                result["resultType"] = json!("complete");
                result["_meta"] = json!({ SERVER_KEY: info(offer) });
            }
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Err(f) => {
            let mut error = json!({ "code": f.code, "message": f.message });
            if let Some(data) = f.data {
                error["data"] = data;
            }
            json!({ "jsonrpc": "2.0", "id": id, "error": error })
        }
    }
}

/// Answers a client until it closes the connection. `worker` is made in the thread that uses it.
pub fn serve(input: impl BufRead, output: impl Write + Send + 'static, offer: Offer, worker: impl FnOnce() -> Box<dyn Worker> + Send + 'static) {
    let offer = Arc::new(offer);
    let output = Arc::new(Mutex::new(output));
    let cancelled: Arc<Mutex<HashSet<String>>> = Arc::default();
    let send = {
        let output = output.clone();
        move |message: Value| {
            let mut out = output.lock().unwrap_or_else(|e| e.into_inner());
            // Fails only when the client is gone, and then the input ends as well.
            let _ = writeln!(out, "{message}").and_then(|()| out.flush());
        }
    };

    let (work, todo) = channel::<(Value, Era, Ask)>();
    let working = {
        let (offer, send, cancelled) = (offer.clone(), send.clone(), cancelled.clone());
        thread::spawn(move || {
            let mut worker = worker();
            for (id, era, ask) in todo {
                let key = id.to_string();
                let stopped = || cancelled.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                if stopped() {
                    continue;
                }
                let uri = match &ask {
                    Ask::Read { uri } => Some(uri.clone()),
                    Ask::Call { .. } => None,
                };
                let reply = worker.work(ask);
                if stopped() {
                    continue;
                }
                let result = match uri {
                    Some(uri) => contents(&offer, &uri, &reply, era),
                    None => Ok(reply.to_json()),
                };
                send(message(&offer, &id, result, era));
            }
        })
    };

    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let requests = match serde_json::from_str::<Value>(line.trim_start_matches('\u{feff}')) {
            Ok(Value::Array(several)) => several, // one of the older versions allowed that
            Ok(one) => vec![one],
            Err(e) => {
                send(message(&offer, &Value::Null, Err(Failure::new(NOT_JSON, e.to_string())), Era::Legacy));
                continue;
            }
        };
        for request in requests {
            let params = request.get("params").cloned().unwrap_or(Value::Object(Map::new()));
            let method = request["method"].as_str();
            let id = request.get("id").filter(|id| id.is_string() || id.is_number());
            let (method, id) = match (method, id) {
                (Some("notifications/cancelled"), None) => {
                    cancelled.lock().unwrap_or_else(|e| e.into_inner()).insert(params["requestId"].to_string());
                    continue;
                }
                (Some(_), None) => continue, // other news are not for us
                (Some(method), Some(id)) => (method, id),
                (None, _) if request.get("result").is_some() || request.get("error").is_some() => continue,
                (None, _) => {
                    send(message(&offer, &Value::Null, Err(Failure::new(NOT_A_REQUEST, "Not a request")), Era::Legacy));
                    continue;
                }
            };
            let (era, result) = match era(&params) {
                Ok(era) => (era, answer(&offer, method, &params, era)),
                Err(f) => (Era::Modern, Err(f)),
            };
            match result {
                Ok(Answer::Now(result)) => send(message(&offer, id, Ok(result), era)),
                Ok(Answer::Later(ask)) => {
                    let _ = work.send((id.clone(), era, ask)); // the worker only ends after this loop
                }
                Err(f) => send(message(&offer, id, Err(f), era)),
            }
        }
    }
    drop(work);
    let _ = working.join(); // what was asked for is still answered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Prompt, Tool};
    use std::sync::mpsc::Sender;

    struct Echo;
    impl Worker for Echo {
        fn work(&mut self, ask: Ask) -> Reply {
            match ask {
                Ask::Call { arguments, .. } => Reply::data(&Value::Object(arguments)),
                Ask::Read { uri } if uri == "x://a" => Reply::text("A"),
                Ask::Read { .. } => Reply::error("not there"),
            }
        }
    }

    struct Out(Sender<Vec<u8>>);
    impl Write for Out {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).unwrap();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn talk(lines: &[Value]) -> Vec<Value> {
        let input = Resource { uri: "x://a", name: "a", about: "", mime: "text/markdown" };
        let offer = Offer {
            name: "test",
            title: "Test",
            version: "1",
            instructions: "Be nice".into(),
            tools: vec![Tool {
                name: "echo",
                title: "Echo",
                about: "Says it again",
                nature: Nature::Read,
                input: json!({ "type": "object", "properties": { "say": { "type": "string" } }, "required": ["say"] }),
            }],
            resources: vec![input],
            templates: Vec::new(),
            prompts: vec![Prompt { name: "greet", title: "", about: "", arguments: &[("who", "")], text: "Say hello to {who}" }],
        };
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let (out, all) = channel();
        serve(text.as_bytes(), Out(out), offer, || Box::new(Echo));
        let bytes: Vec<u8> = all.into_iter().flatten().collect();
        let mut out: Vec<Value> = String::from_utf8(bytes).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        out.sort_by_key(|m| m["id"].as_i64());
        out
    }

    fn ask(id: i64, method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    #[test]
    fn a_client_that_shakes_hands_first() {
        let out = talk(&[
            ask(1, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {} })),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            ask(2, "tools/list", json!({})),
            ask(3, "tools/call", json!({ "name": "echo", "arguments": { "say": "hi" } })),
            ask(4, "tools/call", json!({ "name": "echo", "arguments": {} })),
            ask(5, "tools/call", json!({ "name": "nothing" })),
            ask(6, "resources/read", json!({ "uri": "x://b" })),
            ask(7, "ping", json!({})),
            ask(8, "initialize", json!({ "protocolVersion": "1999-01-01" })),
            ask(9, "prompts/get", json!({ "name": "greet", "arguments": { "who": "Jeanette" } })),
        ]);
        assert_eq!(out.len(), 9);
        assert_eq!((&out[0]["result"]["protocolVersion"], &out[0]["result"]["serverInfo"]["name"]), (&json!("2025-06-18"), &json!("test")));
        assert_eq!(out[1]["result"]["tools"][0]["annotations"]["readOnlyHint"], true);
        assert!(out[1]["result"].get("resultType").is_none());
        assert_eq!(out[2]["result"], json!({ "content": [{ "type": "text", "text": "{\"say\":\"hi\"}" }], "isError": false }));
        assert_eq!((&out[3]["result"]["isError"], &out[3]["result"]["content"][0]["text"]), (&json!(true), &json!("`say` is missing")));
        assert_eq!(out[4]["error"]["code"], -32602);
        assert_eq!(out[5]["error"]["code"], -32002);
        assert_eq!(out[6]["result"], json!({}));
        assert_eq!(out[7]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(out[8]["result"]["messages"][0]["content"]["text"], "Say hello to Jeanette");
    }

    #[test]
    fn a_client_that_says_its_version_every_time() {
        let with = |version: &str, mut params: Value| {
            params["_meta"] = json!({ VERSION_KEY: version, "io.modelcontextprotocol/clientCapabilities": {} });
            params
        };
        let out = talk(&[
            ask(1, "server/discover", with(MODERN, json!({}))),
            ask(2, "tools/list", with(MODERN, json!({}))),
            ask(3, "tools/call", with(MODERN, json!({ "name": "echo", "arguments": { "say": "hi" } }))),
            ask(4, "tools/list", with("2031-01-01", json!({}))),
            ask(5, "resources/read", with(MODERN, json!({ "uri": "x://a" }))),
            ask(6, "resources/read", with(MODERN, json!({ "uri": "x://b" }))),
            ask(7, "nonsense", with(MODERN, json!({}))),
        ]);
        let first = &out[0]["result"];
        assert_eq!((&first["supportedVersions"], &first["resultType"], &first["cacheScope"]), (&json!([MODERN]), &json!("complete"), &json!("private")));
        assert_eq!((&first["_meta"][SERVER_KEY]["name"], &first["instructions"]), (&json!("test"), &json!("Be nice")));
        assert!(out[1]["result"]["ttlMs"].is_number() && out[2]["result"]["resultType"] == "complete");
        assert_eq!(out[3]["error"], json!({ "code": -32022, "message": "Unsupported protocol version", "data": { "supported": [MODERN], "requested": "2031-01-01" } }));
        assert_eq!(out[4]["result"]["contents"], json!([{ "uri": "x://a", "mimeType": "text/markdown", "text": "A" }]));
        assert_eq!((&out[5]["error"]["code"], &out[6]["error"]["code"]), (&json!(-32602), &json!(-32601)));
    }

    #[test]
    fn nonsense_and_cancelled_requests() {
        let out = talk(&[json!("just text"), json!({ "jsonrpc": "2.0", "id": 5, "result": {} }), json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 9 } }), ask(9, "tools/call", json!({ "name": "echo", "arguments": { "say": "x" } })), ask(10, "ping", json!({}))]);
        assert_eq!(out.len(), 2);
        assert_eq!((&out[0]["error"]["code"], &out[0]["id"], &out[1]["id"]), (&json!(-32600), &Value::Null, &json!(10)));
    }
}
