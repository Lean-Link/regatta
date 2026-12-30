//! Serves the built UI with the real backend on localhost, for checking it in a browser.
//! `cargo run -p app-core --example serve -- <ui/dist> <port>`

use app_core::Plans;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use tiny_http::{Header, Method, Response, Server};

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().unwrap_or_else(|| "ui/dist".into()));
    let port = args.next().and_then(|p| p.parse().ok()).unwrap_or(4599u16);
    let mut plans = Plans::new(std::env::temp_dir().join("regatta-serve"));
    let server = Server::http(("127.0.0.1", port)).expect("the port is free");
    println!("http://127.0.0.1:{port}");
    for mut request in server.incoming_requests() {
        let header = |k: &str, v: &str| Header::from_bytes(k, v).expect("a valid header");
        if *request.method() == Method::Post {
            // Other sites cannot send this header without permission, so they cannot call us.
            let ours = request.headers().iter().any(|h| h.field.equiv("X-Regatta"));
            let mut body = String::new();
            let read = request.as_reader().take(64 << 20).read_to_string(&mut body);
            let call: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let (status, text) = if !ours || read.is_err() {
                (403, "\"refused\"".to_string())
            } else {
                let plan = call["plan"].as_u64().unwrap_or(1) as u32;
                match plans.call(plan, call["cmd"].as_str().unwrap_or(""), &call["args"]) {
                    Ok(v) => (200, v.to_string()),
                    Err(e) => (400, serde_json::Value::from(e.to_string()).to_string()),
                }
            };
            let r = Response::from_string(text).with_status_code(status);
            let _ = request.respond(r.with_header(header("Content-Type", "application/json")));
            continue;
        }
        let url = request.url().split('?').next().unwrap_or("/").trim_start_matches('/').to_string();
        let file = Path::new(if url.is_empty() { "index.html" } else { &url });
        let safe = file.components().all(|c| matches!(c, Component::Normal(_)));
        let kind = match file.extension().and_then(|e| e.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript",
            Some("css") => "text/css",
            Some("svg") => "image/svg+xml",
            _ => "application/octet-stream",
        };
        let _ = match std::fs::read(root.join(file)) {
            Ok(bytes) if safe => request
                .respond(Response::from_data(bytes).with_header(header("Content-Type", kind))),
            _ => request.respond(Response::from_string("not found").with_status_code(404)),
        };
    }
}
