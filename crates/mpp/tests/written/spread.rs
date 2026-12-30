//! Work that is not one even stretch: breaks, work contours, overtime, and people who begin later than their task.

use super::people::{edit, give, with_crew, ANA, BEN};
use super::progress::{done, refused};
use super::*;
use core_model::{Contour, Split, TaskType, Uid};
use scheduler::{clear_leveling, level, LevelOptions};

/// The tasks of `crew`, by place: Dig (Ana), Pour (Ana for half, Ben, concrete), Cure (nobody), Drive (travel), Alone (Ben).
const DIG: usize = 0;
const POUR: usize = 1;
const CURE: usize = 2;
const DRIVE: usize = 3;
const ALONE: usize = 4;

/// Breaks after so many minutes of work, each so many long.
fn cut(p: &mut Project, i: usize, breaks: &[(i64, i64)]) {
    let splits = breaks.iter().map(|(after, gap)| Split::new(*after, *gap)).collect();
    Command::SetSplits { splits: vec![(p.tasks[i].uid, splits)] }.apply(p).unwrap();
}
fn of(p: &Project, i: usize, who: Uid) -> Uid {
    p.assignments.iter().find(|a| a.task_uid == p.tasks[i].uid && a.resource_uid == who).unwrap().uid
}
fn work_of(p: &mut Project, i: usize, who: Uid) -> &mut core_model::Assignment {
    let uid = of(p, i, who);
    p.assignments.iter_mut().find(|a| a.uid == uid).unwrap()
}
fn shape(p: &mut Project, i: usize, who: Uid, contour: Contour) {
    let uid = of(p, i, who);
    edit(p, p.tasks[i].uid, WorkEdit::Contour(uid, contour));
}
fn overtime(p: &mut Project, i: usize, who: Uid, minutes: i64) {
    let uid = of(p, i, who);
    edit(p, p.tasks[i].uid, WorkEdit::Overtime(uid, minutes));
}
fn longer(p: &mut Project, i: usize, minutes: i64) {
    edit(p, p.tasks[i].uid, WorkEdit::Duration(minutes));
}

/// One break and two, at the end of a day and in the middle of it, moved, made longer, and taken out again; on a task of
/// one person, several, nobody, and only a cost.
#[test]
fn breaks_are_written() {
    let filled = with_crew();
    let kinds: [(&str, &[(i64, i64)]); 4] =
        [("one", &[(480, 960)]), ("hours", &[(200, 100)]), ("two", &[(240, 480), (600, 960)]), ("days", &[(480, 4800)])];
    for (i, who) in [(DIG, "one"), (POUR, "several"), (CURE, "nobody"), (DRIVE, "cost"), (ALONE, "alone")] {
        for (kind, breaks) in kinds {
            let out = written(&format!("cut-{who}-{kind}"), &filled, |p| cut(p, i, breaks));
            assert_eq!(plan(&out).tasks[i].splits.len(), breaks.len(), "{who} {kind}");
            written(&format!("cut-{who}-{kind}-gone"), &out, |p| cut(p, i, &[]));
            if kind == "two" {
                written(&format!("cut-{who}-moved"), &out, |p| cut(p, i, &[(360, 480), (720, 480)]));
                written(&format!("cut-{who}-later"), &out, |p| p.tasks[i].constraint_date = {
                    p.tasks[i].constraint = ConstraintType::Snet;
                    Some("2026-01-21T08:00:00".parse().unwrap())
                });
                written(&format!("cut-{who}-longer"), &out, |p| longer(p, i, 2880));
            }
        }
    }
}

/// How far it has come before a break, up to it, after it, and when all is done; also when the breaks come afterwards.
#[test]
fn progress_of_work_with_breaks_is_written() {
    let filled = with_crew();
    for (i, who) in [(DIG, "one"), (POUR, "several"), (CURE, "nobody"), (DRIVE, "cost"), (ALONE, "alone")] {
        let half = plan(&filled).tasks[i].duration.minutes / 2;
        let broken = written(&format!("cut-begin-{who}"), &filled, |p| cut(p, i, &[(half, 960)]));
        for percent in [10.0, 50.0, 75.0, 100.0] {
            let out = written(&format!("cut-done-{who}-{percent}"), &broken, |p| done(p, i, percent));
            written(&format!("cut-undone-{who}-{percent}"), &out, |p| done(p, i, 0.0));
        }
        let begun = written(&format!("cut-begun-{who}"), &filled, |p| done(p, i, 20.0));
        written(&format!("cut-on-the-way-{who}"), &begun, |p| cut(p, i, &[(half, 480)]));
    }
}

/// A task whose length is fixed, or goes by the clock, counts its breaks in it in a file.
#[test]
fn breaks_count_in_a_fixed_length() {
    let filled = with_crew();
    for (i, who) in [(ALONE, "alone"), (CURE, "nobody"), (POUR, "several")] {
        for (kind, elapsed) in [("fixed", false), ("clock", true)] {
            let name = |what: &str| format!("cut-{kind}-{who}{what}");
            let out = written(&name(""), &filled, |p| {
                p.tasks[i].task_type = TaskType::FixedDuration;
                if elapsed {
                    p.tasks[i].duration.elapsed = true;
                    longer(p, i, 2880);
                }
                cut(p, i, &[(480, 960)]);
            });
            assert_eq!(plan(&out).tasks[i].duration.minutes, plan(&filled).tasks[i].duration.minutes.max(if elapsed { 2880 } else { 0 }));
            for percent in [20.0, 70.0, 100.0] {
                written(&name(&format!("-{percent}")), &out, |p| done(p, i, percent));
            }
            written(&name("-gone"), &out, |p| cut(p, i, &[]));
        }
    }
}

/// People come and go on a task with breaks, and some have less to do than others.
#[test]
fn people_on_a_task_with_breaks_are_written() {
    let broken = written("cut-people", &with_crew(), |p| {
        cut(p, POUR, &[(480, 960)]);
        cut(p, CURE, &[(480, 960)]);
    });
    written("cut-people-one-more", &broken, |p| _ = give(p, p.tasks[CURE].uid, BEN, 1.0));
    written("cut-people-one-less", &broken, |p| edit(p, 2, WorkEdit::Remove(of(p, POUR, ANA))));
    written("cut-people-units", &broken, |p| edit(p, 2, WorkEdit::Units(of(p, POUR, BEN), 0.5)));
    let uneven = written("cut-people-less-to-do", &broken, |p| edit(p, 2, WorkEdit::AssignmentWork(of(p, POUR, BEN), 240)));
    written("cut-people-less-to-do-60", &uneven, |p| done(p, POUR, 60.0));
    written("cut-people-base", &uneven, |p| Command::SetBaseline { number: 0, uids: None }.apply(p).map(|_| ()).unwrap());
    written("cut-people-gone", &broken, |p| {
        p.resources.retain(|r| r.uid != BEN);
        p.drop_dangling();
    });
}

/// Every contour, alone and with others, with progress, a break and a baseline; and even again.
#[test]
fn work_contours_are_written() {
    let filled = with_crew();
    for (n, contour) in Contour::ALL.into_iter().enumerate().skip(1) {
        let name = |what: &str| format!("shape-{n}{what}");
        let out = written(&name(""), &filled, |p| shape(p, ALONE, BEN, contour));
        assert_eq!(work_of(&mut plan(&out), ALONE, BEN).contour, contour);
        for percent in [5.0, 40.0, 100.0] {
            written(&name(&format!("-{percent}")), &out, |p| done(p, ALONE, percent));
        }
        written(&name("-even"), &out, |p| shape(p, ALONE, BEN, Contour::Flat));
        written(&name("-longer"), &out, |p| longer(p, ALONE, 4800));
        written(&name("-base"), &out, |p| Command::SetBaseline { number: 1, uids: None }.apply(p).map(|_| ()).unwrap());
        written(&name("-several"), &filled, |p| shape(p, POUR, BEN, contour));
        let cut_too = written(&name("-cut"), &out, |p| cut(p, ALONE, &[(480, 960)]));
        assert_eq!(work_of(&mut plan(&cut_too), ALONE, BEN).contour, contour);
        written(&name("-cut-40"), &cut_too, |p| done(p, ALONE, 40.0));
        written(&name("-cut-base"), &cut_too, |p| Command::SetBaseline { number: 0, uids: None }.apply(p).map(|_| ()).unwrap());
    }
}

/// A contour with a break that ends in the middle of a day, and with overtime.
#[test]
fn contours_with_odd_breaks_are_written() {
    let filled = with_crew();
    for (n, contour) in Contour::ALL.into_iter().enumerate().skip(1) {
        let name = |what: &str| format!("odd-{n}{what}");
        let out = written(&name("-cut"), &filled, |p| {
            shape(p, ALONE, BEN, contour);
            cut(p, ALONE, &[(480, 540)]);
        });
        written(&name("-cut-over"), &out, |p| overtime(p, ALONE, BEN, 240));
        written(&name("-over"), &filled, |p| {
            overtime(p, ALONE, BEN, 240);
            shape(p, ALONE, BEN, contour);
        });
    }
}

/// The plan starts another day, with everything in it that depends on the day.
#[test]
fn a_plan_that_starts_later_is_written() {
    type Change = (&'static str, fn(&mut Project));
    let changes: [Change; 7] = [
        ("plain", |_| ()),
        ("cut", |p| cut(p, ALONE, &[(480, 960)])),
        ("shape", |p| shape(p, ALONE, BEN, Contour::ALL[4])),
        ("shape-cut", |p| {
            shape(p, ALONE, BEN, Contour::ALL[4]);
            cut(p, ALONE, &[(480, 960)]);
        }),
        ("over", |p| overtime(p, POUR, BEN, 240)),
        ("later", |p| work_of(p, POUR, BEN).delay = 480),
        ("base", |p| _ = Command::SetBaseline { number: 0, uids: None }.apply(p).unwrap()),
    ];
    let filled = with_crew();
    for (name, change) in changes {
        let out = written(&format!("starts-{name}"), &filled, change);
        for days in [1, 14, -3] {
            written(&format!("starts-{name}-{days}"), &out, |p| p.properties.start += chrono::TimeDelta::days(days));
        }
    }
}

/// Overtime and what it costs, with progress, a contour and a break; all of the work, and none any more.
#[test]
fn overtime_is_written() {
    let filled = with_crew();
    for (i, who, name) in [(DIG, ANA, "rate"), (POUR, BEN, "several"), (ALONE, BEN, "alone")] {
        let out = written(&format!("over-{name}"), &filled, |p| overtime(p, i, who, 240));
        assert_eq!(work_of(&mut plan(&out), i, who).overtime_work, 240);
        for percent in [30.0, 100.0] {
            let some = written(&format!("over-{name}-{percent}"), &out, |p| done(p, i, percent));
            written(&format!("over-{name}-{percent}-back"), &some, |p| done(p, i, 0.0));
        }
        written(&format!("over-{name}-gone"), &out, |p| overtime(p, i, who, 0));
        written(&format!("over-{name}-more"), &out, |p| overtime(p, i, who, 480));
        let bell = written(&format!("over-{name}-bell"), &out, |p| shape(p, i, who, Contour::Bell));
        written(&format!("over-{name}-bell-40"), &bell, |p| done(p, i, 40.0));
        written(&format!("over-{name}-bell-base"), &bell, |p| Command::SetBaseline { number: 0, uids: None }.apply(p).map(|_| ()).unwrap());
        written(&format!("over-{name}-cut"), &out, |p| cut(p, i, &[(120, 960)]));
    }
    written("over-fixed", &filled, |p| {
        p.tasks[ALONE].task_type = TaskType::FixedDuration;
        overtime(p, ALONE, BEN, 480);
    });
}

/// A task that leveling moved, people that it made wait, and those with a delay of their own; with progress, contours and
/// overtime; and without any of it again.
#[test]
fn delays_are_written() {
    let filled = with_crew();
    let moved = written("late-task", &filled, |p| p.tasks[ALONE].leveling_delay = 1440);
    written("late-task-20", &moved, |p| done(p, ALONE, 20.0));
    written("late-task-gone", &moved, |p| p.tasks[ALONE].leveling_delay = 0);
    written("late-task-cut", &moved, |p| cut(p, ALONE, &[(480, 960)]));
    let wait = |leveled: bool, minutes: i64| {
        move |p: &mut Project| {
            let a = work_of(p, POUR, BEN);
            if leveled { a.leveling_delay = minutes } else { a.delay = minutes }
        }
    };
    for (kind, leveled) in [("leveled", true), ("typed", false)] {
        for (long, minutes) in [("hours", 200), ("days", 960), ("gap", 4800)] {
            let name = |what: &str| format!("late-{kind}-{long}{what}");
            let out = written(&name(""), &filled, wait(leveled, minutes));
            assert_eq!(work_of(&mut plan(&out), POUR, BEN).wait(), minutes);
            for percent in [30.0, 60.0, 100.0] {
                written(&name(&format!("-{percent}")), &out, |p| done(p, POUR, percent));
            }
            written(&name("-gone"), &out, wait(leveled, 0));
            written(&name("-base"), &out, |p| Command::SetBaseline { number: 0, uids: None }.apply(p).map(|_| ()).unwrap());
        }
        written(&format!("late-{kind}-bell"), &filled, |p| {
            shape(p, POUR, BEN, Contour::Bell);
            wait(leveled, 480)(p);
        });
        written(&format!("late-{kind}-over"), &filled, |p| {
            overtime(p, POUR, BEN, 240);
            wait(leveled, 480)(p);
        });
        written(&format!("late-{kind}-less"), &filled, |p| {
            edit(p, 2, WorkEdit::AssignmentWork(of(p, POUR, BEN), 240));
            wait(leveled, 480)(p);
        });
        written(&format!("late-{kind}-alone"), &filled, |p| {
            let a = work_of(p, ALONE, BEN);
            if leveled { a.leveling_delay = 480 } else { a.delay = 480 }
        });
    }
    written("late-both", &filled, |p| (work_of(p, POUR, BEN).delay, work_of(p, POUR, BEN).leveling_delay) = (480, 480));
}

/// Leveling as the program does it, with breaks and without; clearing it leaves what was typed.
#[test]
fn a_leveled_plan_is_written() {
    let first = file("opx-empty");
    let crowded = written("level-before", &first, |p| {
        p.resources = vec![core_model::Resource::work(ANA, "Ana", 25.0), core_model::Resource::work(BEN, "Ben", 30.0)];
        for (i, n) in [6, 2, 3, 4].into_iter().enumerate() {
            let mut t = Task::new(i as u32 + 1, &format!("Job {}", i + 1), days(n));
            t.priority = if i == 1 { 900 } else { 500 };
            p.tasks.push(t);
        }
        p.tasks[1].constraint = ConstraintType::Snet;
        p.tasks[1].constraint_date = Some(p.properties.start + chrono::TimeDelta::days(2));
        [1, 2, 3].into_iter().for_each(|t| _ = give(p, t, ANA, 1.0));
        [3, 4].into_iter().for_each(|t| _ = give(p, t, BEN, 1.0));
        work_of(p, 3, BEN).delay = 480;
    });
    for (name, split, own) in [("moved", false, false), ("split", true, false), ("own", true, true)] {
        let options = LevelOptions { split, assignments: own, clear_first: true, ..LevelOptions::default() };
        let out = written(&format!("level-{name}"), &crowded, |p| {
            let made = level(p, &options).unwrap();
            Command::SetLevelingDelays { delays: made.delays }.apply(p).unwrap();
            Command::SetSplits { splits: made.splits }.apply(p).unwrap();
        });
        let there = plan(&out);
        assert!(there.tasks.iter().any(|t| t.leveling_delay > 0 || !t.splits.is_empty()) || there.assignments.iter().any(|a| a.leveling_delay > 0));
        assert!(there.tasks.iter().flat_map(|t| &t.splits).all(|s| s.leveled), "{name}: who made the break is kept");
        let cleared = written(&format!("level-{name}-cleared"), &out, |p| {
            Command::SetLevelingDelays { delays: clear_leveling(p, None) }.apply(p).unwrap();
            let splits = p.tasks.iter().map(|t| (t.uid, t.splits.iter().copied().filter(|s| !s.leveled).collect())).collect();
            Command::SetSplits { splits }.apply(p).unwrap();
        });
        assert_eq!(bare(&plan(&cleared)), bare(&plan(&crowded)), "{name}");
        assert_eq!(work_of(&mut plan(&cleared), 3, BEN).delay, 480);
    }
}

/// Work with a form of its own in plans that Microsoft Project saved.
#[test]
fn work_in_plans_of_microsoft_project_changes() {
    let task = |p: &Project, name: &str| p.tasks.iter().position(|t| t.name == name).unwrap_or_else(|| panic!("no task {name}"));
    for (name, on) in [
        ("opx-contours", "Bell"),
        ("opx-overtime", "Rush"),
        ("opx-split-people", "Job"),
        ("opx-work-mix", "Bell in two parts"),
        ("opx-work-mix", "Ben later"),
        ("opx-units-of-people", "Late"),
    ] {
        let original = file(name);
        let word = on.replace(' ', "-").to_lowercase();
        written(&format!("own-{word}-75"), &original, |p| done(p, task(p, on), 75.0));
        written(&format!("own-{word}-longer"), &original, |p| {
            let i = task(p, on);
            longer(p, i, p.tasks[i].duration.minutes + 480);
        });
        written(&format!("own-{word}-later"), &original, |p| {
            let i = task(p, on);
            if p.tasks[i].actual_start.is_none() {
                p.tasks[i].constraint = ConstraintType::Snet;
                p.tasks[i].constraint_date = Some(p.tasks[i].calc.start + chrono::TimeDelta::days(7));
            }
        });
    }
}

#[test]
fn a_break_beside_somebody_who_waits_is_refused() {
    let what = refused(&with_crew(), |p| {
        cut(p, POUR, &[(480, 960)]);
        work_of(p, POUR, BEN).delay = 480;
    });
    assert!(what.contains("breaks while somebody on it begins later"), "{what}");
}

/// Microsoft Project takes such a delay away on opening, and the task then starts at another time.
#[test]
fn a_delay_in_a_plan_from_its_finish_is_refused() {
    // Somebody on its first task who begins with it is no problem.
    let original = written("back-staffed", &file("opx-backwards"), |p| {
        p.resources.push(core_model::Resource::work(ANA, "Ana", 25.0));
        let i = p.tasks.iter().position(|t| !t.calc.summary && t.duration.minutes > 480).unwrap();
        give(p, p.tasks[i].uid, ANA, 1.0);
    });
    let k = 0;
    for leveled in [false, true] {
        let what = refused(&original, |p| {
            let a = &mut p.assignments[k];
            if leveled { a.leveling_delay = 480 } else { a.delay = 480 }
        });
        assert!(what.contains("in a plan that is scheduled from its finish"), "{what}");
    }
    let what = refused(&original, |p| p.tasks.iter_mut().rev().take(1).for_each(|t| t.leveling_delay = 1440));
    assert!(what.contains("in a plan that is scheduled from its finish"), "{what}");
}
