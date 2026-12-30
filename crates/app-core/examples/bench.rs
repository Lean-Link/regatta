//! Times the main operations on a project file.
//! `cargo run --release -p app-core --example bench -- plan.json`

use app_core::App;
use serde_json::json;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("a project file");
    let mut app = App::new(std::env::temp_dir().join("regatta-bench"));
    let time = |name: &str, f: &mut dyn FnMut()| {
        // The best of three leaves out what else the computer was doing.
        let best = (0..3)
            .map(|_| {
                let t = Instant::now();
                f();
                t.elapsed()
            })
            .min()
            .unwrap_or_default();
        println!("{name:26}{:8.1} ms", best.as_secs_f64() * 1000.0);
    };
    app.call("open", &json!({ "path": path })).expect("it opens");
    let mut p = app.project().clone();
    let (first, second) = (p.tasks[0].uid, p.tasks[1].uid);
    println!("{} tasks, {} assignments", p.tasks.len(), p.assignments.len());
    time("schedule", &mut || drop(scheduler::schedule(&mut p).expect("a schedule")));
    time("overallocations", &mut || drop(scheduler::overallocations(&p).expect("a schedule")));
    time("daily work", &mut || drop(scheduler::daily_work(&p).expect("a schedule")));
    time("resource names", &mut || {
        p.tasks.iter().for_each(|t| drop(p.format_resources(t.uid)));
    });
    time("copy the project", &mut || drop(p.clone()));
    let mut call = |cmd: &str, args: serde_json::Value| {
        time(cmd, &mut || drop(app.call(cmd, &args).expect("it works")));
    };
    call("state", json!({}));
    call("setField", json!({"uid": second, "field": "name", "value": "x"}));
    call("collapse", json!({"on": true, "uids": [first]}));
    call("undo", json!({}));
    call("reports", json!({}));
    call("usage", json!({}));
}
