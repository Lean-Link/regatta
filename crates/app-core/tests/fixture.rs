//! Keeps `ui/tests/fixture.json` true: the answers of the backend that the tests of the
//! interface run on. When an answer changes shape, this test fails until the file is written
//! again with `UPDATE_FIXTURE=1 cargo test -p app-core --test fixture`.

use app_core::App;
use core_model::Uid;
use serde_json::{json, Value};
use std::path::Path;

/// A small plan with one of everything the views draw: summaries, links, progress, a split
/// task, a milestone, three people (one with too much at once), a material and unassigned tasks.
fn answers() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new(dir.path().join("data"));
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    let names = [
        ("Design", 1),
        ("Sketches", 2),
        ("Review sketches", 2),
        ("Build", 1),
        ("Frame", 2),
        ("Wiring", 2),
        ("Paint", 2),
        ("Inspect", 1),
        ("Handover", 1),
        ("Order parts", 1),
        ("Write manual", 1),
        ("Train users", 1),
    ];
    for (i, (name, level)) in names.iter().enumerate() {
        a.call("addTask", &json!({"index": i, "name": name, "level": level})).unwrap();
    }
    let uid = |a: &App, name: &str| -> Uid {
        a.project().tasks.iter().find(|t| t.name == name).unwrap().uid
    };
    let fields: [(&str, &str, Value); 23] = [
        ("Sketches", "duration", json!("3d")),
        ("Review sketches", "duration", json!("2d")),
        ("Review sketches", "predecessors", json!("2")),
        ("Frame", "duration", json!("5d")),
        ("Frame", "predecessors", json!("3")),
        ("Wiring", "duration", json!("4d")),
        ("Wiring", "predecessors", json!("3")),
        ("Paint", "duration", json!("3d")),
        ("Paint", "predecessors", json!("5")),
        ("Inspect", "predecessors", json!("7")),
        ("Handover", "duration", json!("0d")),
        ("Handover", "predecessors", json!("8")),
        ("Order parts", "duration", json!("2d")),
        ("Write manual", "duration", json!("6d")),
        ("Train users", "duration", json!("2d")),
        ("Train users", "predecessors", json!("8")),
        ("Sketches", "resourceNames", json!("Ann")),
        ("Review sketches", "resourceNames", json!("Ann,Bob")),
        ("Frame", "resourceNames", json!("Bob")),
        ("Wiring", "resourceNames", json!("Bob")),
        ("Paint", "resourceNames", json!("Carla,Primer[3]")),
        ("Inspect", "resourceNames", json!("Ann")),
        ("Sketches", "percentComplete", json!(60)),
    ];
    for (name, field, value) in fields {
        let args = json!({"uid": uid(&a, name), "field": field, "value": value});
        a.call("setField", &args).unwrap();
    }
    let primer = a.project().resources.iter().find(|r| r.name == "Primer").unwrap().uid;
    a.call("setResourceField", &json!({"uid": primer, "field": "kind", "value": "material"}))
        .unwrap();
    let manual = uid(&a, "Write manual");
    a.call("splitTask", &json!({"uid": manual, "at": "2026-01-07", "resume": "2026-01-12"}))
        .unwrap();
    a.call("setField", &json!({"uid": manual, "field": "resourceNames", "value": "Carla"}))
        .unwrap();
    // Without a status date the answers would carry today's date and change every day.
    a.call("setProperties", &json!({"properties": {"statusDate": "2026-01-09"}})).unwrap();
    json!({
        "team": a.call("team", &json!({})).unwrap(),
        "usage": a.call("usage", &json!({})).unwrap(),
        "state": a.call("state", &json!({})).unwrap(),
    })
}

#[test]
fn the_interface_fixture_is_what_the_backend_answers() {
    let fresh = answers();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/tests/fixture.json");
    if std::env::var_os("UPDATE_FIXTURE").is_some() {
        let text = serde_json::to_string_pretty(&fresh).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
    }
    let stored = std::fs::read_to_string(&path).expect("ui/tests/fixture.json is missing");
    let stored: Value = serde_json::from_str(&stored).unwrap();
    assert!(
        stored == fresh,
        "ui/tests/fixture.json no longer matches the backend: write it again with \
         UPDATE_FIXTURE=1 cargo test -p app-core --test fixture, then run the interface tests"
    );
}
