//! Real plans, on copies: opened, saved without a change, changed, saved, and taken through a `.regatta`.
//! `MPP_REAL=<folder> cargo test --release -p app-core --test real -- --ignored --nocapture`
//! With `MPP_OUT=<folder>` the changed copies are left there, with what they should show in Microsoft Project.
//! It tells what became of each file and stops at none. Such plans are never kept in this repository.

use app_core::App;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Instant;

fn plan(a: &App) -> Vec<Value> {
    let cents = |x: f64| (x * 100.0).round() / 100.0;
    let said = |t: &core_model::Task| {
        let mut c = t.calc.clone();
        for x in [&mut c.cost, &mut c.actual_cost, &mut c.fixed_cost, &mut c.cost_variance] {
            *x = cents(*x);
        }
        json!([t.uid, t.name, c])
    };
    a.project().tasks.iter().map(said).collect()
}

/// Saves, and opens what was saved with another program window: both must have the same plan.
fn save(a: &mut App, path: &Path, other: &Path) -> Result<(), String> {
    a.call("save", &json!({"path": path})).map_err(|e| e.to_string())?;
    let mut again = App::new(other.into());
    again.call("open", &json!({"path": path})).map_err(|e| format!("opened again: {e}"))?;
    let (here, there) = (plan(a), plan(&again));
    match here.iter().zip(&there).find(|(a, b)| a != b) {
        Some((a, b)) => Err(format!("another plan: {a} / {b}")),
        None if here.len() != there.len() => Err("another number of tasks".into()),
        None => Ok(()),
    }
}

fn try_one(from: &Path) -> Result<(), String> {
    let d = tempfile::tempdir().unwrap();
    let (file, other) = (d.path().join("Plan.mpp"), d.path().join("other"));
    std::fs::copy(from, &file).unwrap();
    let before = std::fs::read(&file).unwrap();
    let mut a = App::new(d.path().join("data"));
    let clock = Instant::now();
    let view = a.call("open", &json!({"path": file})).map_err(|e| format!("open: {e}"))?;
    let p = a.project();
    println!(
        "  {} tasks, {} links, {} resources, {} assignments, {} custom fields, opened in {:.2} s",
        p.tasks.len(),
        p.tasks.iter().map(|t| t.predecessors.len()).sum::<usize>(),
        p.resources.len(),
        p.assignments.len(),
        p.properties.custom_fields.len(),
        clock.elapsed().as_secs_f64()
    );
    for note in view["notes"].as_array().unwrap() {
        println!("  NOTE {}", note.as_str().unwrap().chars().take(400).collect::<String>());
    }
    a.call("save", &json!({})).map_err(|e| format!("save without a change: {e}"))?;
    if std::fs::read(&file).unwrap() != before {
        return Err("the file was changed without a change".into());
    }
    let mut wrong = vec![];
    // One change at a time, so that one that cannot be saved does not hide the others.
    let leaves: Vec<_> = a.project().tasks.iter().filter(|t| !t.calc.summary && t.active).collect();
    // Another one is deleted, so that the file at the end has all the changes in it.
    let gone = leaves.last().map_or(0, |t| t.uid);
    let leaf = leaves.iter().filter(|t| t.uid != gone).min_by_key(|t| (t.percent_complete as u32, t.predecessors.is_empty())).map_or(0, |t| t.uid);
    let end = a.project().tasks.len();
    for (what, cmd, args) in [
        ("another name", "setField", json!({"uid": leaf, "field": "name", "value": "Changed here"})),
        ("a note", "setField", json!({"uid": leaf, "field": "notes", "value": "Written here"})),
        ("another length", "setField", json!({"uid": leaf, "field": "duration", "value": "9d"})),
        ("half done", "setField", json!({"uid": leaf, "field": "percentComplete", "value": 50})),
        ("a new task", "addTask", json!({"index": end, "name": "Added here", "level": 1})),
        ("a task deleted", "deleteTasks", json!({"uids": [gone]})),
        ("a baseline", "setBaseline", json!({"number": 0, "uids": null})),
    ] {
        let done = a.call(cmd, &args).map_err(|e| format!("the change: {e}")).and_then(|_| {
            let clock = Instant::now();
            save(&mut a, &file, &other).inspect(|()| println!("  {what}: saved and opened again in {:.2} s", clock.elapsed().as_secs_f64()))
        });
        if let Err(e) = done {
            wrong.push(format!("{what}: {e}"));
            a = App::new(d.path().join("data"));
            a.call("open", &json!({"path": file})).map_err(|e| e.to_string())?;
        }
    }
    if let Err(e) = save(&mut a, &d.path().join("Plan.regatta"), &other).and_then(|()| save(&mut a, &d.path().join("Out.mpp"), &other)) {
        wrong.push(format!("through a .regatta: {e}"));
    }
    if let Ok(folder) = std::env::var("MPP_OUT") {
        let name = from.file_stem().unwrap().to_string_lossy();
        std::fs::copy(d.path().join("Out.mpp"), format!("{folder}/opx-real-{name}.mpp")).map_err(|e| e.to_string())?;
        // What Microsoft Project should show for it.
        std::fs::write(format!("{folder}/opx-real-{name}.json"), json!(plan(&a)).to_string()).map_err(|e| e.to_string())?;
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong.join("\n    ")) }
}

#[test]
#[ignore = "needs real plans, in the folder MPP_REAL"]
fn real_plans_are_opened_changed_and_saved() {
    let folder = std::env::var("MPP_REAL").unwrap();
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("mpp")));
    files.sort();
    let mut failed = 0;
    for file in &files {
        println!("{}", file.file_name().unwrap().to_string_lossy());
        let done = std::panic::catch_unwind(|| try_one(file)).unwrap_or_else(|_| Err("CRASH".into()));
        if let Err(e) = done {
            failed += 1;
            println!("  WRONG\n    {e}");
        }
    }
    println!("{} plans, {failed} with something wrong", files.len());
    assert!(failed == 0 && !files.is_empty());
}
