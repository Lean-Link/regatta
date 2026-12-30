//! Regatta as a server of the Model Context Protocol (MCP).
//!
//! An assistant opens a plan file, reads it and changes it through the same JSON commands the
//! window uses ([`app_core::App::call`]), without the window. Messages are JSON-RPC, one per line.
//!
//! Two generations of clients are served. Those up to protocol revision 2025-11-25 open with
//! `initialize`. Those of revision 2026-07-28 have no handshake: they ask `server/discover` and
//! say their protocol version with every request.

mod tools;

use app_core::App;
use serde_json::{json, Value};
use std::path::PathBuf;

/// The revision without a handshake.
pub const MODERN: &str = "2026-07-28";
/// The revisions that open with `initialize`, newest first.
pub const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const INSTRUCTIONS: &str = "Regatta plans: tasks with durations, links, resources, costs and \
baselines, scheduled by the critical path method. One plan is in memory at a time. Start with \
open_plan (a .regatta file, a Microsoft Project .mpp file, or Microsoft Project XML) or new_plan, read with plan_summary and \
list_tasks, and change with the other tools. Every change is rescheduled at once and can be \
undone. Nothing is written to disk until save_plan or export_plan, except that leaving a resource pool updates the pool's file. Tasks are named by uid, which \
never changes; the id is the row number, which shifts when rows move, and is what predecessors \
are written with.";

pub struct Server {
    app: App,
}

fn error(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Value {
    let mut e = json!({"code": code, "message": message.into()});
    if let Some(data) = data {
        e["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": e})
}

fn server_info() -> Value {
    json!({"name": "regatta", "title": "Regatta", "version": env!("CARGO_PKG_VERSION")})
}

impl Server {
    /// `data_dir` is only where the application would put a safety copy; this server makes none.
    pub fn new(data_dir: PathBuf) -> Self {
        Self { app: App::new(data_dir) }
    }

    /// One line in, at most one line out. A blank line and a notification get no answer.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        if line.trim().is_empty() {
            return None;
        }
        let answer = match serde_json::from_str::<Value>(line) {
            Ok(message) => self.handle(&message)?,
            Err(e) => error(Value::Null, -32700, format!("not JSON: {e}"), None),
        };
        // Compact JSON has no line break in it, which the transport requires.
        Some(answer.to_string())
    }

    /// Answers one JSON-RPC message.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // An answer to something we never asked, or not a message at all.
            let reply = message.get("result").is_some() || message.get("error").is_some();
            return (!reply).then(|| error(Value::Null, -32600, "not a JSON-RPC request", None));
        };
        // A notification is never answered, whatever it says.
        let id = message.get("id").filter(|id| !id.is_null())?.clone();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let stated = params.pointer("/_meta").and_then(|m| m.get(VERSION_KEY)).and_then(Value::as_str);
        let modern = method != "initialize" && (stated.is_some() || method == "server/discover");
        if let Some(version) = stated.filter(|v| modern && *v != MODERN) {
            let data = json!({"supported": [MODERN], "requested": version});
            return Some(error(id, -32022, "Unsupported protocol version", Some(data)));
        }
        let mut result = match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
                let version = LEGACY.iter().find(|v| **v == asked).unwrap_or(&LEGACY[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": server_info(),
                    "instructions": INSTRUCTIONS,
                })
            }
            "server/discover" => json!({
                "supportedVersions": [MODERN],
                "capabilities": {"tools": {}},
                "instructions": INSTRUCTIONS,
                "ttlMs": 3_600_000,
                "cacheScope": "public",
            }),
            "ping" => json!({}),
            "tools/list" => {
                let mut list = json!({"tools": tools::list()});
                if modern {
                    // The list is the same for everybody and never changes while we run.
                    list["ttlMs"] = json!(3_600_000);
                    list["cacheScope"] = json!("public");
                }
                list
            }
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let none = json!({});
                let args = params.get("arguments").filter(|a| a.is_object()).unwrap_or(&none);
                match tools::call(&mut self.app, name, args) {
                    None => return Some(error(id, -32602, format!("Unknown tool: {name}"), None)),
                    Some(Ok(v)) => json!({"content": [{"type": "text", "text": v.to_string()}], "isError": false}),
                    // What the plan refuses is an answer the assistant can act on, not a fault of
                    // the protocol.
                    Some(Err(e)) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                }
            }
            _ => return Some(error(id, -32601, format!("Method not found: {method}"), None)),
        };
        if modern {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({SERVER_KEY: server_info()});
        }
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}
