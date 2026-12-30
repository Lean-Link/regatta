//! Resources, their rates, and who works on what.

use super::*;
use core_model::workrules::apply;
use core_model::{Assignment, CostRate, Resource, ResourceKind, Uid};

type OnResource = Box<dyn Fn(&mut Resource)>;

fn at(text: &str) -> NaiveDateTime {
    text.parse().unwrap()
}
fn row(from: Option<&str>, standard: f64, overtime: f64, per_use: f64) -> CostRate {
    CostRate { from: from.map(at), standard, overtime, per_use }
}
/// An edit as the program makes it: work, units and duration follow each other.
pub fn edit(p: &mut Project, task: Uid, edit: WorkEdit) {
    let (task, list) = apply(p, task, edit).unwrap();
    p.assignments.retain(|a| a.task_uid != task.uid);
    p.assignments.extend(list);
    let i = p.index_of(task.uid).unwrap();
    p.tasks[i] = task;
}
pub fn give(p: &mut Project, task: Uid, who: Uid, units: f64) -> Uid {
    let uid = p.alloc_uid();
    edit(p, task, WorkEdit::Add(Box::new(Assignment::new(uid, task, who, units))));
    uid
}
pub const ANA: Uid = 11;
pub const BEN: Uid = 12;
const CONCRETE: Uid = 13;
const TRAVEL: Uid = 14;

/// Four resources of all kinds, and six tasks: Dig (Ana), Pour (Ana for half, Ben, 3 of concrete), Cure (nobody), Drive
/// (travel, 100.00), Alone (Ben), Last (nobody).
pub fn crew(p: &mut Project) {
    for (i, (name, n)) in [("Dig", 3), ("Pour", 4), ("Cure", 5), ("Drive", 2), ("Alone", 2), ("Last", 1)].into_iter().enumerate() {
        let mut t = Task::new(i as u32 + 1, name, days(n));
        t.predecessors.extend((1..3).contains(&i).then(|| Dependency::fs(i as u32)));
        p.tasks.push(t);
    }
    let mut ana = Resource::work(ANA, "Ana", 25.0);
    ana.rate_tables[0][0].overtime = 40.0;
    let mut concrete = Resource::new(CONCRETE, "Concrete", ResourceKind::Material);
    (concrete.material_label, concrete.rate_tables[0][0].standard) = ("m3".into(), 50.0);
    p.resources = vec![ana, Resource::work(BEN, "Ben", 30.0), concrete, Resource::new(TRAVEL, "Travel", ResourceKind::Cost)];
    give(p, 1, ANA, 1.0);
    give(p, 2, ANA, 0.5);
    give(p, 2, BEN, 1.0);
    give(p, 2, CONCRETE, 3.0);
    let travel = give(p, 4, TRAVEL, 1.0);
    p.assignments.iter_mut().find(|a| a.uid == travel).unwrap().cost_amount = 100.0;
    give(p, 5, BEN, 1.0);
}
pub fn with_crew() -> Vec<u8> {
    let first = file("opx-empty");
    let mut after = plan(&first);
    crew(&mut after);
    scheduler::schedule(&mut after).unwrap();
    proven(&first, &after, now()).unwrap().0
}

#[test]
fn everything_a_resource_says_is_written() {
    let filled = written("crew", &file("opx-empty"), crew);
    written("crew-same", &filled, |_| ());
    let rates = |table: usize, rows: Vec<CostRate>| move |r: &mut Resource| r.rate_tables[table].clone_from(&rows);
    let changes: Vec<(&str, OnResource)> = vec![
        ("name", Box::new(|r| r.name = "Somebody with a longer name – 混凝土 😀".into())),
        ("words", Box::new(|r| {
            (r.initials, r.group, r.code, r.email) = ("XY".into(), "Crew".into(), "C-02".into(), "x@example.com".into());
        })),
        ("no-initials", Box::new(|r| r.initials.clear())),
        ("notes", Box::new(|r| r.notes = "First line\nSecond {line} \\ of – 混凝土 😀\n\nLast".into())),
        ("label", Box::new(|r| r.material_label = "bags".into())),
        ("units", Box::new(|r| r.max_units = 2.5)),
        ("no-units", Box::new(|r| r.max_units = 0.0)),
        ("rate", Box::new(rates(0, vec![row(None, 37.5, 55.25, 12.5)]))),
        ("no-rate", Box::new(rates(0, vec![row(None, 0.0, 0.0, 0.0)]))),
        (
            "rate-later",
            Box::new(rates(
                0,
                vec![
                    row(None, 25.0, 40.0, 0.0),
                    row(Some("2026-01-08T00:00:00"), 50.0, 75.0, 20.0),
                    row(Some("2026-03-02T00:00:00"), 60.0, 85.0, 5.0),
                ],
            )),
        ),
        ("rate-b", Box::new(rates(1, vec![row(None, 80.0, 0.0, 0.0)]))),
        ("rate-e", Box::new(rates(4, vec![row(None, 0.0, 90.0, 9.99), row(Some("2026-01-07T00:00:00"), 100.0, 0.0, 0.0)]))),
        ("accrue-start", Box::new(|r| r.accrue_at = Accrual::Start)),
        ("accrue-end", Box::new(|r| r.accrue_at = Accrual::End)),
    ];
    for (name, change) in &changes {
        for (j, who) in [(0, "ana"), (2, "concrete"), (3, "travel")] {
            let out = written(&format!("res-{name}-{who}"), &filled, |p| change(&mut p.resources[j]));
            let before = plan(&filled).resources[j].clone();
            written(&format!("res-back-{name}-{who}"), &out, |p| p.resources[j] = before);
        }
    }
    written("res-many", &filled, |p| {
        for name in ["name", "words", "notes", "units", "rate-later", "rate-b", "rate-e", "accrue-end"] {
            p.resources.iter_mut().for_each(|r| changes.iter().find(|c| c.0 == name).unwrap().1(r));
        }
    });
}

#[test]
fn resources_come_go_and_move() {
    let filled = with_crew();
    let new = |p: &mut Project, at: usize, name: &str, kind| {
        let uid = p.alloc_uid();
        p.resources.insert(at, Resource::new(uid, name, kind));
        uid
    };
    use ResourceKind::*;
    for (name, kind) in [("work", Work), ("material", Material), ("cost", Cost)] {
        let more = written(&format!("res-new-{name}"), &filled, |p| {
            new(p, 4, "Cleo", kind);
        });
        written(&format!("res-gone-{name}"), &more, |p| {
            p.resources.pop();
        });
        // Nobody is assigned to it, so it can become something else.
        for (other, into) in [("work", Work), ("material", Material), ("cost", Cost)] {
            if kind != into {
                written(&format!("res-{name}-to-{other}"), &more, |p| p.resources[4].kind = into);
            }
        }
        written(&format!("res-new-{name}-assigned"), &filled, |p| {
            let uid = new(p, 1, "Cleo", kind);
            p.resources[1].rate_tables[0][0].standard = 12.0;
            let a = give(p, 6, uid, 2.0);
            if kind == Cost {
                p.assignments.iter_mut().find(|x| x.uid == a).unwrap().cost_amount = 333.33;
            }
        });
    }
    written("res-moved", &filled, |p| p.resources.rotate_left(1));
    for (j, who) in ["ana", "ben", "concrete", "travel"].into_iter().enumerate() {
        written(&format!("res-delete-{who}"), &filled, |p| {
            p.resources.remove(j);
            p.drop_dangling();
        });
    }
    let none = written("res-delete-all", &filled, |p| {
        p.resources.clear();
        p.drop_dangling();
    });
    written("res-new-again", &none, |p| {
        let uid = new(p, 0, "Cleo", Work);
        give(p, 1, uid, 1.0);
    });
}

/// Whose days somebody works: those of another calendar, or of the plan.
#[test]
fn somebody_gets_the_days_of_another_calendar() {
    let original = file("opx-own-calendars");
    let ben = |p: &Project| p.resources.iter().position(|r| r.name == "Ben").unwrap();
    let night = plan(&original).calendars.iter().find(|c| c.name == "24 Hours").unwrap().uid;
    let round = written("days-of-another", &original, |p| {
        let ben = ben(p);
        p.resources[ben].calendar_uid = Some(night);
    });
    written("days-of-the-plan", &round, |p| {
        let ben = ben(p);
        p.resources[ben].calendar_uid = None;
    });
    written("days-of-a-new-one", &original, |p| {
        let uid = p.alloc_uid();
        let mut r = Resource::work(uid, "Cleo", 10.0);
        r.calendar_uid = Some(night);
        p.resources.push(r);
        let task = p.tasks.iter().find(|t| t.name == "Round the clock").unwrap().uid;
        give(p, task, uid, 1.0);
    });
    // Ana has days off of her own, which go when she does, or when she works as others do.
    written("days-gone", &original, |p| {
        p.resources.retain(|r| r.name != "Ana");
        p.drop_dangling();
    });
    written("days-no-more", &original, |p| {
        p.resources.iter_mut().find(|r| r.name == "Ana").unwrap().calendar_uid = Some(night);
    });
}

#[test]
fn who_does_what_is_written() {
    let filled = with_crew();
    let of = |p: &Project, task: Uid, who: Uid| {
        p.assignments.iter().find(|a| (a.task_uid, a.resource_uid) == (task, who)).unwrap().uid
    };
    let (dig, half) = (of(&plan(&filled), 1, ANA), of(&plan(&filled), 2, ANA));
    let sand = of(&plan(&filled), 2, CONCRETE);
    let mut changes: Vec<(String, Uid, WorkEdit)> = vec![
        ("half".into(), 1, WorkEdit::Units(dig, 0.5)),
        ("twice".into(), 1, WorkEdit::Units(dig, 2.0)),
        ("third".into(), 2, WorkEdit::Units(half, 1.0 / 3.0)),
        ("work".into(), 1, WorkEdit::AssignmentWork(dig, 1000)),
        ("work-less".into(), 2, WorkEdit::AssignmentWork(half, 100)),
        ("all-work".into(), 2, WorkEdit::Work(6000)),
        ("longer".into(), 1, WorkEdit::Duration(5 * 480)),
        ("shorter".into(), 2, WorkEdit::Duration(100)),
        ("no-length".into(), 1, WorkEdit::Duration(0)),
        ("cost-longer".into(), 4, WorkEdit::Duration(6 * 480)),
        ("quantity".into(), 2, WorkEdit::Units(sand, 7.25)),
        ("taken-off".into(), 1, WorkEdit::Remove(dig)),
        ("one-less".into(), 2, WorkEdit::Remove(half)),
        ("no-sand".into(), 2, WorkEdit::Remove(sand)),
    ];
    for (name, task, who, units) in [
        ("ben-too", 1, BEN, 0.25),
        ("nobody-before", 3, ANA, 1.0),
        ("sand-only", 3, CONCRETE, 2.0),
        ("travel-only", 3, TRAVEL, 1.0),
        ("sand-too", 1, CONCRETE, 0.5),
    ] {
        let new = Assignment::new(99, task, who, units);
        changes.push((name.into(), task, WorkEdit::Add(Box::new(new))));
    }
    for kind in [TaskType::FixedUnits, TaskType::FixedDuration, TaskType::FixedWork] {
        for (name, task, what) in &changes {
            let first = plan(&filled);
            let name = format!("{name}-{kind:?}");
            let out = written(&format!("who-{name}"), &filled, |p| {
                for t in &mut p.tasks {
                    (t.task_type, t.effort_driven) = (kind, kind == TaskType::FixedWork);
                }
                edit(p, *task, what.clone());
            });
            // And back to how it was, which makes or takes away the opposite.
            written(&format!("who-back-{name}"), &out, |p| {
                (p.tasks, p.assignments) = (first.tasks.clone(), first.assignments.clone());
            });
        }
    }
    // Somebody without any work changes the dates in Microsoft Project, and not here.
    for (task, what) in [(1, WorkEdit::Units(dig, 0.0)), (2, WorkEdit::AssignmentWork(half, 0))] {
        let mut after = plan(&filled);
        edit(&mut after, task, what);
        let refused = proven(&filled, &after, now());
        assert!(
            matches!(&refused, Err(SaveError::Write(WriteError::NotYet(what))) if what.contains("without any work")),
            "{refused:?}"
        );
    }
    let on = |p: &mut Project, task, who, change: &dyn Fn(&mut Assignment)| {
        let uid = of(p, task, who);
        change(p.assignments.iter_mut().find(|a| a.uid == uid).unwrap());
    };
    written("who-amount", &filled, |p| on(p, 4, TRAVEL, &|a| a.cost_amount = 1234.56));
    let free = written("who-no-amount", &filled, |p| on(p, 4, TRAVEL, &|a| a.cost_amount = 0.0));
    written("who-amount-again", &free, |p| on(p, 4, TRAVEL, &|a| a.cost_amount = 0.01));
    written("who-table", &filled, |p| {
        p.resources[0].rate_tables[2] = vec![row(None, 99.0, 0.0, 7.0)];
        on(p, 1, ANA, &|a| a.rate_table = 2);
    });
    // The same number, on another task or by another person.
    written("who-swapped", &filled, |p| on(p, 1, ANA, &|a| a.resource_uid = BEN));
    written("who-other-task", &filled, |p| on(p, 5, BEN, &|a| a.task_uid = 6));
    // Rates that change while somebody works.
    written("who-rate-changes", &filled, |p| {
        for r in &mut p.resources[..3] {
            r.rate_tables[0] = vec![row(None, 25.0, 40.0, 3.0), row(Some("2026-01-07T00:00:00"), 50.0, 75.0, 20.0)];
        }
    });
}

/// Tasks with people move, change their settings, and go.
#[test]
fn tasks_with_people_change() {
    let filled = with_crew();
    let on = |name: &str, change: &dyn Fn(&mut Task)| {
        for (i, place) in [(1, "pour"), (3, "drive"), (4, "alone")] {
            let out = written(&format!("staffed-{name}-{place}"), &filled, |p| change(&mut p.tasks[i]));
            let before = plan(&filled).tasks[i].clone();
            written(&format!("staffed-back-{name}-{place}"), &out, |p| p.tasks[i] = before);
        }
    };
    on("later", &|t| (t.constraint, t.constraint_date) = (ConstraintType::Snet, Some(at("2026-03-04T10:00:00"))));
    on("alap", &|t| t.constraint = ConstraintType::Alap);
    on("manual", &|t| t.mode = TaskMode::Manual);
    on("inactive", &|t| t.active = false);
    on("delay", &|t| t.leveling_delay = 2 * 1440);
    on("cost", &|t| t.fixed_cost = 1234.56);
    written("staffed-moved", &filled, |p| p.tasks.rotate_left(2));
    written("staffed-indented", &filled, |p| {
        p.tasks[5].predecessors.clear();
        p.tasks.swap(3, 5);
        p.tasks[4].outline_level = 2;
        p.tasks[5].outline_level = 2;
    });
    for i in 0..5 {
        written(&format!("staffed-gone-{i}"), &filled, |p| {
            p.tasks.remove(i);
            p.drop_dangling();
        });
    }
    written("staffed-all-gone", &filled, |p| {
        p.tasks.clear();
        p.drop_dangling();
    });
    written("staffed-new", &filled, |p| {
        let uid = p.alloc_uid();
        p.tasks.insert(1, Task::new(uid, "New", days(2)));
        give(p, uid, BEN, 1.0);
        give(p, uid, CONCRETE, 4.0);
    });
    // From its finish.
    let back = plan(&file("opx-backwards"));
    assert!(back.properties.schedule_from_finish);
    written("staffed-backwards", &file("opx-backwards"), |p| {
        p.resources.push(Resource::work(900, "Ana", 25.0));
        let i = (0..p.tasks.len()).find(|i| !p.tasks[*i].calc.summary && p.tasks[*i].duration.minutes > 0).unwrap();
        give(p, p.tasks[i].uid, 900, 1.0);
    });
}

/// A task with a calendar of its own, and people with theirs.
#[test]
fn a_task_with_people_gets_a_calendar() {
    let original = file("opx-own-calendars");
    let clock = plan(&original).calendars.iter().find(|c| c.name == "24 Hours").map(|c| c.uid);
    assert!(clock.is_some());
    for who in ["By Ana", "By Ben"] {
        for ignore in [false, true] {
            let change = |t: &mut Task| (t.calendar_uid, t.ignore_resource_calendar) = (clock, ignore);
            let out = written(&format!("clock-{}-{ignore}", who.replace(" ", "-")), &original, |p| {
                p.tasks.iter_mut().filter(|t| t.name == who).for_each(change)
            });
            written(&format!("clock-back-{}-{ignore}", who.replace(" ", "-")), &out, |p| p.tasks = plan(&original).tasks);
        }
    }
}

/// Work that was typed for a task before anybody has it.
#[test]
fn work_that_nobody_has_yet_is_written() {
    let filled = with_crew();
    let typed = written("nobody-typed", &filled, |p| p.tasks[2].unassigned_work = 1200);
    written("nobody-other", &typed, |p| (p.tasks[2].unassigned_work, p.tasks[2].duration) = (90, days(7)));
    written("nobody-none", &typed, |p| p.tasks[2].unassigned_work = 0);
    written("nobody-given", &typed, |p| {
        p.tasks[2].unassigned_work = 0;
        give(p, 3, ANA, 1.0);
    });
}

/// The number of an assignment can be one that the file uses for the work of nobody, which the plan here does not see.
#[test]
fn a_new_number_that_nobody_has_is_free() {
    let filled = with_crew();
    for uid in 1..40 {
        let mut p = plan(&filled);
        if p.assignments.iter().any(|a| a.uid == uid) {
            continue;
        }
        p.assignments.push(Assignment { work: 480, ..Assignment::new(uid, 6, BEN, 1.0) });
        scheduler::schedule(&mut p).unwrap();
        let out = proven(&filled, &p, now()).unwrap_or_else(|e| panic!("{uid}: {e}")).0;
        assert_eq!(plan(&out).assignments.len(), p.assignments.len());
    }
}
