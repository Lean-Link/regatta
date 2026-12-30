//! Damaged files give an error or a plan, never a crash, a hang or runaway memory. The first half of the
//! copies is damaged anywhere in the file, the other half inside the plan's own tables, which are a small
//! part of it. What does open must also survive the scheduler, as it has to in the program.

#[path = "common/damage.rs"]
mod damage;

use damage::{damaged, PEAK};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

/// Opens so many damaged copies of each plan; gives how many still opened.
fn open(plans: &[&str], copies: u64) -> u64 {
    // A few at a time.
    let some = |n: usize| plans.iter().skip(n).step_by(4).copied().collect::<Vec<_>>();
    let opened = std::thread::scope(|scope| {
        let started: Vec<_> = (0..4).map(some).map(|plans| scope.spawn(move || open_some(&plans, copies))).collect();
        started.into_iter().map(|t| t.join().unwrap()).sum()
    });
    println!("peak memory {} MB", PEAK.load(Relaxed) >> 20);
    assert!(PEAK.load(Relaxed) < 400 << 20, "{} MB", PEAK.load(Relaxed) >> 20);
    opened
}

fn open_some(plans: &[&str], copies: u64) -> u64 {
    let mut opened = 0;
    for plan in plans {
        let path = format!("{}/../../testdata/mpp/opx-{plan}.mpp", env!("CARGO_MANIFEST_DIR"));
        let good = std::fs::read(path).unwrap();
        for number in 0..copies {
            let bytes = damaged(&good, number);
            let clock = Instant::now();
            // So that a hang or a crash says which copy it was; shown only when the test fails.
            println!("{plan} {number}");
            match mpp::from_mpp(&bytes) {
                Ok(mut found) => {
                    opened += 1;
                    let original = mpp::Original::new(bytes.clone());
                    let _ = scheduler::schedule(&mut found.project);
                    // Nor does writing a change into it do any harm.
                    let p = &mut found.project;
                    let write = |p: &core_model::Project| {
                        let _ = mpp::write::changed(&original, p, chrono::NaiveDateTime::default());
                    };
                    if let Some(t) = p.tasks.first_mut() {
                        (t.name, t.notes) = ("Another name, longer than the one before".into(), "Words".into());
                    }
                    write(p);
                    // Every calendar gets another day off and other hours, and there is one more.
                    let mut changed = p.clone();
                    let day = chrono::NaiveDate::from_ymd_opt(2027, 3, 2).unwrap();
                    for c in &mut changed.calendars {
                        c.exceptions.push(core_model::CalendarException::holiday("Added", day, day));
                        c.week[0] = Some(vec![core_model::Shift::hours(9, 12)]);
                    }
                    let uid = changed.alloc_uid();
                    changed.calendars.push(core_model::Calendar { name: "Added".into(), ..core_model::Calendar::standard(uid) });
                    write(&changed);
                    // Every task gets further or is as good as new, and a baseline is saved and another one cleared.
                    let mut changed = p.clone();
                    for (i, t) in changed.tasks.iter_mut().enumerate().filter(|(_, t)| !t.calc.summary) {
                        t.percent_complete = [0.0, 45.0, 100.0][i % 3];
                        t.actual_start = (i % 3 > 0).then_some(t.calc.start);
                        t.actual_finish = (i % 3 == 2).then_some(t.calc.finish);
                    }
                    write(&changed);
                    use core_model::Command;
                    let mut changed = p.clone();
                    let _ = Command::SetBaseline { number: 0, uids: None }.apply(&mut changed);
                    let _ = Command::ClearBaseline { number: 1, uids: None }.apply(&mut changed);
                    write(&changed);
                    // Every task gets a break or waits, and everybody's work another form.
                    let mut changed = p.clone();
                    for (i, t) in changed.tasks.iter_mut().enumerate().filter(|(_, t)| !t.calc.summary && t.duration.minutes > 60) {
                        match i % 3 {
                            0 => t.splits = vec![core_model::Split::new(t.duration.minutes / 2, 480)],
                            1 => t.leveling_delay = 1440,
                            _ => t.splits.clear(),
                        }
                    }
                    for (i, a) in changed.assignments.iter_mut().enumerate() {
                        match i % 4 {
                            0 => a.contour = core_model::Contour::ALL[i % 8],
                            1 => a.overtime_work = a.work / 4,
                            2 => a.delay = 200,
                            _ => a.leveling_delay = 480,
                        }
                    }
                    write(&changed);
                    // Every setting.
                    let mut changed = p.clone();
                    let s = &mut changed.properties;
                    (s.title, s.author, s.manager, s.company) = ("计划".into(), "A".into(), "B".into(), "C".into());
                    (s.currency_symbol, s.new_tasks_manual, s.time.minutes_per_day) = ("€".into(), !s.new_tasks_manual, 450);
                    s.start += chrono::TimeDelta::days(7);
                    let level = core_model::WbsLevel { sequence: "upper".into(), length: 0, separator: "-".into() };
                    s.wbs_code = Some(core_model::WbsCode { prefix: "N-".into(), levels: vec![level] });
                    write(&changed);
                    // A task deleted, one added and all others in another order.
                    let length = p.tasks.last().map(|t| t.duration);
                    if let Some(length) = length {
                        p.tasks.pop();
                        p.drop_dangling();
                        let uid = p.alloc_uid();
                        p.tasks.insert(0, core_model::Task::new(uid, "Added", length));
                        p.tasks.iter_mut().for_each(|t| t.outline_level = 1);
                        write(p);
                    }
                }
                Err(e) => assert!(!e.to_string().contains("contradicts itself"), "{plan} {number}: the reader panicked"),
            }
            assert!(clock.elapsed() < Duration::from_secs(20), "{plan} {number}: {:?}", clock.elapsed());
        }
    }
    opened
}

#[test]
fn damaged_files_are_errors_or_plans() {
    let opened = open(&["house", "blank-rows", "contours", "repeating", "custom-listed", "indicators", "linked-two", "worn-house", "which-exception", "days-of-people", "progress", "baselines-all", "work-mix", "split-people", "different-days"], 41);
    // Most of these small changes leave something to open, so the tables behind the container are tried too.
    assert!(opened > 70, "{opened}");
}

/// `cargo test --release -p mpp --test damaged -- --ignored --nocapture`, before a release.
#[test]
#[ignore = "takes minutes"]
fn many_damaged_files_are_errors_or_plans() {
    let plans = [
        "house", "blank-rows", "contours", "repeating", "custom-named", "progress", "notes", "settings", "own-calendars", "rates",
        "custom-listed", "custom-formulas", "indicators", "linked-two", "master-two", "availability-two", "wbs-levels", "left-out",
        "worn-house", "worn-contours", "which-exception", "days-of-people", "different-days", "baselines-all", "work-mix",
        "split-people", "overtime", "leveled", "split", "by-day",
    ];
    println!("opened {}", open(&plans, 1000));
}
