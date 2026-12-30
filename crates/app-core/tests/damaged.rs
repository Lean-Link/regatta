//! Damaged files in the hands of a person: opened, changed, saved. The program says what is wrong or goes on, and
//! what was on the disk is never lost. Reading alone is tested in `crates/mpp/tests/damaged.rs`.

#[path = "../../mpp/tests/common/damage.rs"]
mod damage;

use app_core::App;
use damage::{change, damaged, Dice, PEAK};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

const PLANS: [&str; 12] = [
    "house", "contours", "custom-listed", "linked-two", "worn-house", "progress", "baselines-all", "split-people", "recurring",
    "own-calendars", "wbs-levels", "notes",
];

fn test_plan(name: &str) -> std::path::PathBuf {
    format!("{}/../../testdata/mpp/opx-{name}.mpp", env!("CARGO_MANIFEST_DIR")).into()
}

/// What a person does with a plan that opened. Gives the answer of the last save.
fn work_on(a: &mut App, save: &str, args: Value) -> Result<Value, String> {
    let first = a.project().tasks.first().map(|t| t.uid);
    if let Some(uid) = first {
        let _ = a.call("setField", &json!({"uid": uid, "field": "name", "value": "Another name"}));
        let _ = a.call("setField", &json!({"uid": uid, "field": "duration", "value": "3d"}));
    }
    let _ = a.call("addTask", &json!({"index": 0, "name": "Added", "level": 1}));
    let _ = a.call("autosave", &json!({}));
    let _ = a.call("undo", &json!({}));
    a.call(save, &args).map_err(|e| e.to_string())
}

/// Gives how many copies opened, how many of those were saved, and how many files of our own opened.
fn try_all(plan: &str, copies: u64) -> [u64; 3] {
    let good = std::fs::read(test_plan(plan)).unwrap();
    let d = tempfile::tempdir().unwrap();
    let mut a = App::new(d.path().join("data"));
    a.call("open", &json!({"path": test_plan(plan)})).unwrap();
    let whole = a.project().clone();
    let mut count = [0; 3];
    for number in 0..copies {
        // Shown only when the test fails, or ends the program.
        println!("{plan} {number}");
        let clock = Instant::now();
        let bytes = damaged(&good, number);
        let file = d.path().join(format!("{number}.mpp"));
        std::fs::write(&file, &bytes).unwrap();
        let there = |p: &Path| std::fs::read(p).unwrap() == bytes;
        match a.call("open", &json!({"path": file})) {
            Ok(view) => {
                count[0] += 1;
                let warned = view["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("nothing can be saved in it"));
                match work_on(&mut a, "save", json!({})) {
                    Ok(_) => {
                        count[1] += 1;
                        assert!(!warned, "{plan} {number}: saved all the same");
                        // The file as it was is beside it, and the new one opens.
                        assert!(there(&file) || there(&d.path().join(format!("{number} (before Regatta).mpp"))));
                        mpp::from_mpp(&std::fs::read(&file).unwrap()).unwrap();
                    }
                    Err(e) => {
                        println!("not saved: {warned} {e}");
                        assert!(!e.contains("cannot be opened"), "{e}");
                        assert!(there(&file) && !e.is_empty(), "{e}");
                    }
                }
            }
            Err(e) => assert!(there(&file) && !e.to_string().is_empty(), "{e}"),
        }
        // A file of our own keeps the .mpp a plan came from. The plan in it is whole, whatever became of that.
        let own = d.path().join(format!("{number}.regatta"));
        storage::save(&whole, Some(&storage::Origin { bytes, path: None }), &own).unwrap();
        a.call("open", &json!({"path": own})).unwrap();
        assert_eq!(a.project().tasks.len(), whole.tasks.len());
        let _ = work_on(&mut a, "save", json!({"path": d.path().join(format!("{number} out.mpp"))}));
        // And such a file, damaged itself.
        let mut bytes = std::fs::read(&own).unwrap();
        change(&mut bytes, &mut Dice(number));
        std::fs::write(&own, &bytes).unwrap();
        if a.call("open", &json!({"path": own})).is_ok() {
            count[2] += 1;
            let _ = work_on(&mut a, "save", json!({}));
        }
        assert!(clock.elapsed() < Duration::from_secs(60), "{plan} {number}: {:?}", clock.elapsed());
    }
    count
}

fn run(copies: u64) {
    let counts: Vec<_> = std::thread::scope(|s| {
        let some = |n: usize| PLANS.iter().skip(n).step_by(4);
        let started: Vec<_> =
            (0..4).map(|n| s.spawn(move || some(n).map(|p| try_all(p, copies)).collect::<Vec<_>>())).collect();
        started.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let sum = |i: usize| counts.iter().map(|c| c[i]).sum::<u64>();
    let (opened, saved, own) = (sum(0), sum(1), sum(2));
    println!("of {} copies {opened} opened, {saved} of them were saved; {own} damaged .regatta opened", 12 * copies);
    println!("peak memory {} MB", PEAK.load(Relaxed) >> 20);
    assert!(PEAK.load(Relaxed) < 400 << 20);
    // Else nothing beyond the first look at a file is tried.
    assert!(opened > copies && saved > copies / 2, "{opened} opened, {saved} saved");
}

#[test]
fn damaged_files_are_said_or_saved_with_the_old_one_kept() {
    run(8);
}

/// `cargo test --release -p app-core --test damaged -- --ignored --nocapture`, before a release.
#[test]
#[ignore = "takes minutes"]
fn many_damaged_files_are_said_or_saved_with_the_old_one_kept() {
    run(std::env::var("COPIES").map_or(200, |n| n.parse().unwrap()));
}

/// Anything can have the name of a plan: a film, or a disk image. It is refused without being read.
#[test]
fn a_file_far_too_large_is_refused_at_once() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("Film.mpp");
    let mut a = App::new(d.path().join("data"));
    for (begins, says) in [(b"\0\0\0\x20ftyp", "not a Microsoft Project file"), (b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", "has 1200 MB")] {
        std::fs::write(&file, begins).unwrap();
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(1200 << 20).unwrap();
        let e = a.call("open", &json!({"path": file})).unwrap_err().to_string();
        assert!(e.contains(says), "{e}");
    }
    assert!(PEAK.load(Relaxed) < 400 << 20);
}
