//! What `write` puts in a file, read back. That Microsoft Project takes it too is shown by
//! opening the files there that this test leaves in `MPP_OUT`.

#[path = "../common/mod.rs"]
mod common;
mod calendars;
mod custom;
mod people;
mod progress;
mod rounds;
mod settings;
mod spread;

use std::collections::BTreeMap;
use chrono::NaiveDateTime;
use core_model::{
    resource::Accrual, Command, ConstraintType, Dependency, Duration, Lag, LagKind, LinkType, Project, Task, TaskMode, TaskType,
    TimeUnit,
};
use core_model::workrules::WorkEdit;
use mpp::save::{proven, SaveError};
use mpp::write::WriteError;

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../testdata/mpp/{name}.mpp", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn plan(bytes: &[u8]) -> Project {
    let mut p = mpp::from_mpp(bytes).unwrap().project;
    scheduler::schedule(&mut p).unwrap();
    p
}
type OnTask = Box<dyn Fn(&mut Task)>;
type OnPlan<'a> = &'a (dyn Fn(&mut Project) + Sync);

fn now() -> NaiveDateTime {
    "2026-01-02T09:30:00".parse().unwrap()
}
fn days(n: i64) -> Duration {
    Duration { minutes: n * 480, elapsed: false, unit: TimeUnit::Day, estimated: false }
}
/// A plan as data, without what says nothing about it: the number the next new thing gets, and the dates a task
/// would have if it were scheduled by hand, which reading fills in for every task.
fn bare(p: &Project) -> serde_json::Value {
    let mut p = p.clone();
    for t in p.tasks.iter_mut().filter(|t| t.mode == TaskMode::Auto) {
        (t.manual_start, t.manual_finish) = (None, None);
    }
    // One that is scheduled by hand has both, wherever it stands.
    for t in p.tasks.iter_mut().filter(|t| t.mode == TaskMode::Manual) {
        (t.manual_start, t.manual_finish) = (Some(t.calc.start), Some(t.calc.finish));
        t.duration.minutes = t.calc.duration;
    }
    // A mask of nothing but a prefix counts like this.
    if let Some(mask) = p.properties.wbs_code.as_mut().filter(|m| m.levels.is_empty()) {
        mask.levels.push(core_model::WbsLevel { sequence: "numbers".into(), length: 0, separator: ".".into() });
    }
    // From its finish, when a plan starts is worked out.
    if p.properties.schedule_from_finish {
        p.properties.start = NaiveDateTime::default();
    } else {
        p.properties.finish = None;
    }
    // One that has ended lasts as long as its dates say.
    for t in p.tasks.iter_mut().filter(|t| t.percent_complete >= 100.0) {
        t.duration.minutes = t.calc.duration;
    }
    // A summary is as long as what is under it, whatever it was before.
    for i in (0..p.tasks.len()).filter(|i| p.is_summary(*i)).collect::<Vec<_>>() {
        let t = &mut p.tasks[i];
        (t.duration, t.task_type, t.effort_driven, t.milestone) = (days(0), TaskType::default(), false, false);
        t.percent_complete = 0.0;
        (t.actual_start, t.actual_finish) = (None, None);
    }
    // In a file everybody has a calendar of their own without a name, which mostly says that it is as another one is.
    let nothing = |c: &core_model::Calendar| c.week.iter().all(Option::is_none) && c.exceptions.is_empty() && c.work_weeks.is_empty();
    let all = std::mem::take(&mut p.calendars);
    let find = |uid| all.iter().find(|c| c.uid == uid).unwrap();
    for r in &mut p.resources {
        let mut c = find(r.calendar_uid.unwrap_or(p.properties.calendar_uid));
        while c.base_uid.is_some() && nothing(c) {
            c = find(c.base_uid.unwrap());
        }
        r.calendar_uid = (r.kind == core_model::ResourceKind::Work).then_some(c.uid);
        if r.calendar_uid.is_some() && c.base_uid.is_some() {
            r.calendar_uid = Some(1_000_000 + r.uid);
            p.calendars.push(core_model::Calendar { uid: 1_000_000 + r.uid, name: r.name.clone(), ..c.clone() });
        }
    }
    p.calendars.extend(all.iter().filter(|c| c.base_uid.is_none()).cloned());
    p.calendars.sort_by_key(|c| c.uid);
    // The order says nothing: which one counts is a matter of its kind.
    for c in &mut p.calendars {
        c.exceptions.sort_by_key(|x| (x.from, x.to, x.name.clone()));
        c.work_weeks.sort_by_key(|w| w.from);
    }
    p.assignments.sort_by_key(|a| a.uid);
    for a in &mut p.assignments {
        if p.resources.iter().any(|r| r.uid == a.resource_uid && r.kind == core_model::ResourceKind::Cost) {
            a.units = 1.0;
        }
    }
    // One with nothing but costs is read from an XML as the usual kind of task.
    for t in &mut p.tasks {
        let mut kinds = p.assignments.iter().filter(|a| a.task_uid == t.uid).map(|a| {
            p.resources.iter().find(|r| r.uid == a.resource_uid).map(|r| r.kind)
        });
        if kinds.clone().next().is_some() && kinds.all(|k| k == Some(core_model::ResourceKind::Cost)) {
            t.task_type = TaskType::default();
        }
    }
    // A list that takes other values too has every one that is used.
    for f in p.properties.custom_fields.iter_mut().filter(|f| f.allow_other) {
        let of_tasks = p.tasks.iter().filter(|_| f.owner == core_model::FieldOwner::Task).filter_map(|t| t.custom.get(&f.key));
        let of_people = p.resources.iter().filter(|_| f.owner == core_model::FieldOwner::Resource).filter_map(|r| r.custom.get(&f.key));
        for v in of_tasks.chain(of_people) {
            if !f.list.iter().any(|i| core_model::custom::same(&i.value, v)) {
                f.list.push(core_model::ListItem { value: v.clone(), description: String::new() });
            }
        }
    }
    // A formula may come back in other words: with a field by the number it has, and a date put together from its parts.
    // Microsoft Project takes the spaces out, but for those in texts and names.
    let close = |text: String| {
        let (mut quoted, mut named) = (false, false);
        let mut keep = |c: char| {
            match c {
                '"' => quoted = !quoted,
                '[' | ']' if !quoted => named = c == '[',
                _ => {}
            }
            c != ' ' || quoted || named
        };
        text.chars().filter(|c| keep(*c)).collect::<String>()
    };
    let words = |f: &core_model::CustomField| exchange::custom::formula_for_file(&p, f.owner, f.formula.as_deref()?);
    let formulas: Vec<_> = p.properties.custom_fields.iter().map(|f| words(f).or(f.formula.clone()).map(close)).collect();
    p.properties.custom_fields.iter_mut().zip(formulas).for_each(|(f, words)| f.formula = words);
    let mut out = common::as_json(&p);
    out.as_object_mut().unwrap().remove("nextUid");
    out
}
/// Writes the change, leaves the file for Microsoft Project when asked to, and shows that it holds the plan.
fn written(name: &str, original: &[u8], change: impl FnOnce(&mut Project)) -> Vec<u8> {
    let mut after = plan(original);
    change(&mut after);
    scheduler::schedule(&mut after).unwrap();
    let (out, notes) = proven(original, &after, now()).unwrap_or_else(|e| panic!("{name}: {e}"));
    println!("{name}: {notes:?}");
    shown(name, &out, &after, &plan(original), &mpp::from_mpp(original).unwrap().stated);
    out
}
/// Leaves a file for Microsoft Project when asked to, and shows that it holds the plan. It was made of one with `before`,
/// in which the dates `first` stood.
fn shown(name: &str, out: &[u8], after: &Project, before: &Project, first: &[mpp::Stated]) {
    static PLANS: std::sync::Mutex<BTreeMap<String, Project>> = std::sync::Mutex::new(BTreeMap::new());
    let earlier = PLANS.lock().unwrap().insert(name.into(), after.clone());
    assert!(earlier.is_none_or(|p| p == *after), "two tests write other plans to a file called {name}");
    if let Ok(folder) = std::env::var("MPP_OUT") {
        std::fs::write(format!("{folder}/opx-w-{name}.mpp"), out).unwrap();
        std::fs::write(format!("{folder}/opx-w-{name}.json"), serde_json::to_vec(after).unwrap()).unwrap();
    }
    // The dates in the file are the plan's. Those of a task that did not change are the ones that stood there,
    // also where Microsoft Project comes to another date than this program.
    for s in mpp::from_mpp(out).unwrap().stated {
        let c = &after.task(s.uid).unwrap().calc;
        let kept = before.task(s.uid).is_some_and(|t| (t.calc.start, t.calc.finish) == (c.start, c.finish))
            && first.contains(&s);
        // Microsoft Project puts the end of a task that ends when another starts at that moment, not the evening before.
        let t = after.task(s.uid).unwrap();
        let next = scheduler::next_work(after, t, c.finish).unwrap();
        let kept = kept
            || s.start == Some(c.start)
                && t.predecessors.iter().any(|l| l.kind == LinkType::Sf)
                && s.finish.is_some_and(|f| c.finish < f && f <= next);
        assert!(
            kept || (s.start, s.finish) == (Some(c.start), Some(c.finish)),
            "{name}: {s:?}, not {} to {}",
            c.start,
            c.finish
        );
    }
    let mut differ = vec![];
    common::differences(name, &bare(&plan(out)), &bare(after), &mut differ);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
fn five(p: &mut Project) {
    for (i, (name, n)) in [("Dig", 2), ("Pour", 3), ("Cure", 5), ("Build", 4), ("Roof", 2)].into_iter().enumerate() {
        let mut t = Task::new(i as u32 + 1, name, days(n));
        t.predecessors.extend((i > 0).then(|| Dependency::fs(i as u32)));
        p.tasks.push(t);
    }
}

#[test]
fn changes_come_back_from_the_file() {
    let filled = written("five", &file("opx-empty"), five);
    written("same", &filled, |_| ());
    written("name", &filled, |p| {
        p.tasks[1].name = "Pour the whole foundation in one go, and cover it – 混凝土 😀".into()
    });
    written("short", &filled, |p| p.tasks[1].name = "P".into());
    let longer = written("duration", &filled, |p| p.tasks[2].duration = days(8));
    written("shorter", &longer, |p| p.tasks[2].duration = days(5));
    let added = written("added", &filled, |p| p.tasks.push(Task::new(6, "Paint", days(3))));
    written("deleted", &added, |p| {
        p.tasks.remove(4);
    });
    // In the middle: the tasks behind it get other rows, and links are redrawn.
    let middle = written("middle", &filled, |p| {
        let mut t = Task::new(6, "Inspect", days(1));
        t.predecessors = vec![Dependency::fs(2)];
        p.tasks.insert(2, t);
        p.tasks[3].predecessors = vec![Dependency::fs(6)];
    });
    written("gone", &middle, |p| {
        p.tasks.remove(1);
        p.tasks[1].predecessors.clear();
    });
}

/// One thing changed in the plan of five tasks, for everything a task and a link can say.
#[test]
fn everything_a_task_says_is_written() {
    let first = file("opx-empty");
    let mut after = plan(&first);
    five(&mut after);
    after.tasks.push(Task::new(6, "Alone", days(2)));
    scheduler::schedule(&mut after).unwrap();
    let filled = proven(&first, &after, now()).unwrap().0;
    let at = |text: &str| -> NaiveDateTime { text.parse().unwrap() };
    let when = |kind: ConstraintType, date: Option<&str>| {
        let date = date.map(at);
        move |t: &mut Task| (t.constraint, t.constraint_date) = (kind, date)
    };
    use ConstraintType::*;
    let length = |minutes, unit, elapsed, estimated| {
        move |t: &mut Task| t.duration = Duration { minutes, elapsed, unit, estimated }
    };
    let changes: Vec<(&str, OnTask)> = vec![
        ("minutes", Box::new(length(45, TimeUnit::Minute, false, false))),
        ("hours", Box::new(length(20 * 60, TimeUnit::Hour, false, false))),
        ("weeks", Box::new(length(4800, TimeUnit::Week, false, false))),
        ("months", Box::new(length(9600, TimeUnit::Month, false, false))),
        ("elapsed", Box::new(length(3 * 1440, TimeUnit::Day, true, false))),
        ("estimated", Box::new(length(960, TimeUnit::Day, false, true))),
        ("zero", Box::new(length(0, TimeUnit::Day, false, false))),
        ("milestone", Box::new(|t| t.milestone = true)),
        ("fixed-duration", Box::new(|t| t.task_type = TaskType::FixedDuration)),
        ("fixed-work", Box::new(|t| (t.task_type, t.effort_driven) = (TaskType::FixedWork, true))),
        ("effort", Box::new(|t| t.effort_driven = !t.effort_driven)),
        ("priority", Box::new(|t| t.priority = 1000)),
        ("alap", Box::new(when(Alap, None))),
        ("mso", Box::new(when(Mso, Some("2026-03-04T08:00:00")))),
        ("mfo", Box::new(when(Mfo, Some("2026-03-04T17:00:00")))),
        ("snet", Box::new(when(Snet, Some("2026-03-04T08:00:00")))),
        ("snlt", Box::new(when(Snlt, Some("2026-03-04T08:00:00")))),
        ("fnet", Box::new(when(Fnet, Some("2026-03-04T17:00:00")))),
        ("fnlt", Box::new(when(Fnlt, Some("2026-03-04T17:00:00")))),
        ("deadline", Box::new(move |t| t.deadline = Some(at("2026-01-07T17:00:00")))),
        ("ignores", Box::new(|t| t.ignore_resource_calendar = true)),
        ("inactive", Box::new(|t| t.active = false)),
        ("delay", Box::new(|t| t.leveling_delay = 2 * 1440)),
        ("manual", Box::new(|t| t.mode = TaskMode::Manual)),
        (
            "manual-at",
            Box::new(move |t| {
                (t.mode, t.manual_start, t.manual_finish) = (TaskMode::Manual, Some(at("2026-03-04T08:00:00")), None)
            }),
        ),
        ("cost", Box::new(|t| t.fixed_cost = 1234.56)),
        ("cost-start", Box::new(|t| (t.fixed_cost, t.fixed_cost_accrual) = (250.0, Accrual::Start))),
        ("cost-end", Box::new(|t| (t.fixed_cost, t.fixed_cost_accrual) = (250.0, Accrual::End))),
        ("wbs", Box::new(|t| t.wbs = Some("A-7".into()))),
        ("notes", Box::new(|t| t.notes = "First line\nSecond {line} \\ of – 混凝土 😀\n\nLast".into())),
        ("link", Box::new(|t| t.hyperlink = "https://example.com/plan?a=1&b=é".into())),
    ];
    // Of a task in a row of others, and of one that stands alone. And put back again.
    for (name, change) in &changes {
        for (i, place) in [(1, "in"), (5, "alone")] {
            let out = written(&format!("task-{name}-{place}"), &filled, |p| change(&mut p.tasks[i]));
            let before = plan(&filled).tasks[i].clone();
            written(&format!("back-{name}-{place}"), &out, |p| p.tasks[i] = before);
        }
    }
    // All that can stand together, at once.
    written("task-many", &filled, |p| {
        for name in [
            "weeks",
            "fixed-work",
            "priority",
            "snet",
            "deadline",
            "ignores",
            "delay",
            "cost-end",
            "wbs",
            "notes",
            "link",
        ] {
            changes.iter().find(|c| c.0 == name).unwrap().1(&mut p.tasks[1]);
        }
    });

    let lags = [
        ("none", Lag::NONE),
        ("days", Lag::working(960)),
        ("lead", Lag::working(-480)),
        ("hours", Lag { value: 180, kind: LagKind::Working, unit: TimeUnit::Hour }),
        ("weeks", Lag { value: 2400, kind: LagKind::Working, unit: TimeUnit::Week }),
        ("elapsed", Lag::elapsed(3 * 1440)),
        ("percent", Lag::percent(50)),
        ("percent-lead", Lag::percent(-25)),
    ];
    for kind in [LinkType::Fs, LinkType::Ss, LinkType::Ff, LinkType::Sf] {
        for (name, lag) in lags {
            // A link that was there is changed, and a new one added, with nothing else to hold the task back.
            let out = written(&format!("link-{kind:?}-{name}"), &filled, |p| {
                p.tasks[1].predecessors = vec![Dependency::new(1, kind, lag)];
                p.tasks[5].predecessors = vec![Dependency::new(3, kind, lag)];
            });
            written(&format!("unlink-{kind:?}-{name}"), &out, |p| p.tasks[5].predecessors.clear());
        }
    }
    written("link-two", &filled, |p| {
        p.tasks[4].predecessors.push(Dependency::new(6, LinkType::Ss, Lag::working(9600)))
    });
}

/// A calendar of its own, taken from one task and given to another and to a new one.
#[test]
fn a_task_gets_another_calendar() {
    let original = file("opx-own-calendars");
    let round = plan(&original).tasks.iter().position(|t| t.name == "Round the clock").unwrap();
    written("calendar-moved", &original, |p| {
        let calendar = p.tasks[round].calendar_uid.take();
        for elapsed in [false, true] {
            let mut t = Task::new(p.alloc_uid(), "Also round the clock", Duration { elapsed, ..days(4) });
            (t.calendar_uid, t.ignore_resource_calendar) = (calendar, true);
            p.tasks.push(t);
        }
    });
}

/// A plan of five thousand tasks is no work for long.
#[test]
fn a_large_plan_is_written_quickly() {
    let original = file("opx-empty");
    let mut p = plan(&original);
    for uid in 1..=5000 {
        let mut t = Task::new(uid, "One of many", days(1 + i64::from(uid % 7)));
        t.outline_level = if uid % 10 == 1 { 1 } else { 2 };
        t.predecessors.extend((uid % 10 > 2).then(|| Dependency::fs(uid - 1)));
        p.tasks.push(t);
    }
    p.resources = (1..=60).map(|n| core_model::Resource::work(6000 + n, "Somebody", 20.0)).collect();
    for i in (0..p.tasks.len()).filter(|i| !p.is_summary(*i)).collect::<Vec<_>>() {
        let (task, work) = (p.tasks[i].uid, p.tasks[i].duration.minutes);
        let a = core_model::Assignment::new(10_000 + task, task, 6001 + task % 60, 1.0);
        p.assignments.push(core_model::Assignment { work, ..a });
    }
    scheduler::schedule(&mut p).unwrap();
    let from = std::time::Instant::now();
    let filled = proven(&original, &p, now()).unwrap().0;
    let first = from.elapsed();
    people::edit(&mut p, 2, WorkEdit::Duration(20 * 480));
    p.tasks.remove(4995);
    p.drop_dangling();
    let out = proven(&filled, &p, now()).unwrap().0;
    let both = from.elapsed();
    plan(&out);
    let open = from.elapsed() - both;
    println!("5,000 tasks: {first:?} new, {:?} changed, {open:?} opened, {} bytes", both - first, out.len());
    // Without the speed of a release build, only that it ends.
    assert!(cfg!(debug_assertions) || from.elapsed().as_secs() < 20);
}

/// Tasks that all start with the plan, and one that waits for all of them. The file has room for five in its lists of such
/// tasks, and Microsoft Project crashed on more.
#[test]
fn many_tasks_start_and_drive_at_once() {
    for count in [5, 6, 40] {
        written(&format!("many-{count}"), &file("opx-empty"), |p| {
            p.tasks.extend((1..=count).map(|uid| Task::new(uid, "At once", days(2))));
            let mut last = Task::new(count + 1, "After all of them", days(1));
            last.predecessors = (1..=count).map(Dependency::fs).collect();
            p.tasks.push(last);
            let mut phase = Task::new(count + 2, "Phase", days(1));
            phase.predecessors = vec![Dependency::fs(count + 1)];
            p.tasks.push(phase);
            p.tasks.extend(
                (1..=count).map(|n| Task { outline_level: 2, ..Task::new(count + 2 + n, "Under it", days(1)) }),
            );
        });
    }
}

/// What an `.mpp` has no place for, or holds in another way, is said and never left out in silence.
#[test]
fn what_is_left_out_is_said() {
    let notes = |name: &str, change: &dyn Fn(&mut Project)| {
        let original = file(name);
        let mut p = plan(&original);
        change(&mut p);
        proven(&original, &p, now()).unwrap().1
    };
    assert!(notes("opx-lags", &|p| p.tasks[0].name = "Another name".into()).is_empty());
    let longer = notes("opx-lags", &|p| p.tasks[0].duration.minutes += 480);
    assert_eq!(longer.len(), 1, "{longer:?}");
    assert!(longer[0].contains("elapsed percent before 'Elapsed percent'"), "{longer:?}");
    let looks = notes("opx-lags", &|p| {
        p.tasks[0].bar_color = Some("#ff0000".into());
        p.tasks[1].timeline = true;
    });
    assert!(looks.len() == 1 && looks[0].contains("2 tasks are not kept"), "{looks:?}");
}

/// Summaries scheduled by hand have dates of their own, whatever is under them.
#[test]
fn a_summary_scheduled_by_hand_is_written() {
    let there = file("opx-manual-summary");
    let task = |p: &Project, name: &str| p.tasks.iter().position(|t| t.name == name).unwrap();
    written("by-hand-moved", &there, |p| {
        let i = task(p, "Longer");
        (p.tasks[i].manual_start, p.tasks[i].manual_finish) = (Some("2026-01-20T08:00:00".parse().unwrap()), None);
    });
    written("by-hand-under", &there, |p| {
        let i = task(p, "Longer one");
        p.tasks[i].duration = days(20);
        let i = task(p, "Beside");
        p.tasks.remove(i);
        let i = task(p, "Outer");
        let uid = p.alloc_uid();
        let mut new = Task::new(uid, "New under it", days(3));
        new.outline_level = 2;
        p.tasks.insert(i + 1, new);
    });
    written("by-hand-turned", &there, |p| {
        let i = task(p, "Around");
        let c = &p.tasks[i].calc;
        let dates = (Some(c.start), Some(c.finish));
        (p.tasks[i].mode, p.tasks[i].manual_start, p.tasks[i].manual_finish) = (TaskMode::Manual, dates.0, dates.1);
        let i = task(p, "Shorter");
        p.tasks[i].mode = TaskMode::Auto;
    });
    written("by-hand-done", &there, |p| {
        for (name, percent) in [("Shorter one", 50.0), ("Before one", 100.0)] {
            let i = task(p, name);
            let t = &mut p.tasks[i];
            (t.percent_complete, t.actual_start) = (percent, Some(t.calc.start));
            t.actual_finish = (percent == 100.0).then_some(t.calc.finish);
        }
    });
}

/// People on a summary itself work for as long as it lasts, so a change under it changes what they do.
#[test]
fn the_people_on_a_summary_go_along_with_it() {
    let there = file("opx-summary-work");
    let task = |p: &Project, name: &str| p.tasks.iter().position(|t| t.name == name).unwrap();
    let work = |file: &[u8], name: &str| plan(file).tasks[task(&plan(file), name)].calc.work;
    assert_eq!(work(&there, "Phase"), 64 * 60);
    let longer = written("summary-longer", &there, |p| {
        for (name, long) in [("Pour", 4), ("Later", 4)] {
            let i = task(p, name);
            p.tasks[i].duration = days(long);
        }
    });
    // Seven days of the one on it, and the three of the one who digs.
    assert_eq!(work(&longer, "Phase"), (56 + 24) * 60);
    written("summary-done", &there, |p| {
        for name in ["Half", "Dig", "Empty"] {
            let i = task(p, name);
            let t = &mut p.tasks[i];
            (t.percent_complete, t.actual_start, t.actual_finish) = (100.0, Some(t.calc.start), Some(t.calc.finish));
        }
    });
    written("summary-moved", &there, |p| {
        let i = task(p, "Dig");
        (p.tasks[i].constraint, p.tasks[i].constraint_date) = (ConstraintType::Snet, Some("2026-01-07T08:00:00".parse().unwrap()));
    });
    let off = written("summary-off", &there, |p| {
        let of = [task(p, "Phase"), task(p, "Begun")].map(|i| p.tasks[i].uid);
        p.assignments.retain(|a| !of.contains(&a.task_uid));
    });
    assert_eq!(work(&off, "Phase"), 24 * 60);
}

/// Moving, indenting and deleting, in the plan of five tasks.
#[test]
fn tasks_are_moved_and_indented() {
    let filled = written("shape-0", &file("opx-empty"), five);
    let deeper = |p: &mut Project, rows: &[usize]| rows.iter().for_each(|i| p.tasks[*i].outline_level += 1);
    let in_two = written("shape-indent", &filled, |p| {
        p.tasks[1].predecessors.clear();
        p.tasks[2].predecessors = vec![Dependency::fs(2)];
        deeper(p, &[1, 2]);
    });
    let three = written("shape-deeper", &in_two, |p| {
        p.tasks[2].predecessors.clear();
        deeper(p, &[2]);
        p.tasks[4].outline_level = 2;
        p.tasks[4].predecessors.clear();
    });
    written("shape-flat", &three, |p| p.tasks.iter_mut().for_each(|t| t.outline_level = 1));
    written("shape-hidden", &three, |p| p.tasks[0].collapsed = true);
    let told = written("shape-summary-says", &three, |p| {
        let t = &mut p.tasks[0];
        (t.fixed_cost, t.priority, t.notes) = (99.5, 700, "All of it".into());
        (t.constraint, t.constraint_date) = (ConstraintType::Snet, Some("2026-02-02T08:00:00".parse().unwrap()));
        t.deadline = Some("2026-02-04T17:00:00".parse().unwrap());
    });
    written("shape-summary-link", &told, |p| {
        p.tasks[3].predecessors = vec![Dependency::new(1, LinkType::Ss, Lag::working(480))];
    });
    written("shape-moved", &filled, |p| {
        let t = p.tasks.remove(0);
        p.tasks.insert(3, t);
    });
    written("shape-branch-gone", &three, |p| {
        p.tasks.drain(0..3);
        p.tasks.iter_mut().for_each(|t| t.predecessors.retain(|l| l.predecessor > 3));
    });
    written("shape-all-gone", &three, |p| p.tasks.clear());
    let wide = written("shape-new-branch", &filled, |p| {
        for (uid, name, level) in
            [(6, "Phase", 1), (7, "Part", 2), (8, "Piece", 3), (9, "Piece two", 3), (10, "Later", 2)]
        {
            let mut t = Task::new(uid, name, days(uid as i64 - 4));
            t.outline_level = level;
            p.tasks.insert(uid as usize - 6, t);
        }
    });
    written("shape-swapped", &wide, |p| p.tasks[1..5].rotate_left(3));
}

/// Empty rows stay where they were, and tasks of other plans too: the rows are all numbered anew.
#[test]
fn rows_that_the_plan_here_does_not_have_stay() {
    for name in ["opx-blank-rows", "opx-linked", "opx-linked-two"] {
        let original = file(name);
        let mut p = plan(&original);
        let uid = p.alloc_uid();
        p.tasks.insert(1, Task::new(uid, "Between", days(1)));
        let out = proven(&original, &p, now());
        let out = out.unwrap_or_else(|e| panic!("{name}: {e}")).0;
        written(&format!("rows-{name}"), &out, |p| p.tasks.last_mut().unwrap().name = "The last one".into());
        // A number that is taken is no number for a new task.
        let taken = (1..uid).find(|u| p.task(*u).is_none()).expect("a row that the plan does not have");
        p.tasks[1].uid = taken;
        assert!(
            matches!(proven(&original, &p, now()), Err(SaveError::Write(WriteError::NotYet(what))) if what.contains("whose number")),
            "{name}"
        );
    }
}

/// A task of another plan has a row in the file, just above the task that waits for it. When that task goes under another
/// one, the row must not come between the two: Microsoft Project then took the other plan's task for the summary, and found
/// links that go round in a circle. The save compares the task above each task in the file itself.
#[test]
fn tasks_go_under_another_with_a_row_of_another_plan_between_them() {
    for (name, plan) in [("linked", "opx-linked"), ("linked-two", "opx-linked-two"), ("part", "opx-part")] {
        for i in 1..3 {
            let under = written(&format!("under-{name}-{i}"), &file(plan), |p| {
                p.tasks.iter_mut().for_each(|t| t.predecessors.clear());
                p.tasks[i].outline_level = 2;
            });
            written(&format!("out-{name}-{i}"), &under, |p| p.tasks[i].outline_level = 1);
        }
    }
}

#[test]
fn what_cannot_be_written_yet_is_refused() {
    let refused = |name: &str, change: &dyn Fn(&mut Project)| {
        let original = file(name);
        let mut after = plan(&original);
        change(&mut after);
        match proven(&original, &after, now()) {
            Err(SaveError::Write(WriteError::NotYet(what))) => what,
            other => panic!("{name}: {:?}", other.map(|b| b.0.len())),
        }
    };
    let house = "opx-house";
    let on = |task: &'static str, change: fn(&mut core_model::Assignment)| {
        move |p: &mut Project| {
            let uid = p.tasks.iter().find(|t| t.name == task).unwrap().uid;
            change(p.assignments.iter_mut().find(|a| a.task_uid == uid).unwrap());
        }
    };
    let says = |what: String, words: &str| assert!(what.contains(words), "{what}");
    says(refused(house, &|p| p.tasks[0].deadline = Some("1970-01-01T08:00:00".parse().unwrap())), "before 1984");
    // What belongs to later steps, and what the plan here does not know in full.
    let half = |task| on(task, |a| (a.units, a.work) = (0.5, 99));
    says(refused("opx-by-day", &half("Uneven")), "in a way of its own");
    says(refused("opx-work-mix", &on("Eats sand", |a| a.units = 9.0)), "in a way of its own");
    says(refused("opx-availability", &|p| p.resources[0].max_units = 9.0), "availability changes");
}

fn test_plans() -> Vec<(String, Vec<u8>)> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp");
    let files = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path());
    let mut out: Vec<_> = files
        .filter(|f| f.extension().is_some_and(|e| e == "mpp"))
        .map(|f| (f.file_stem().unwrap().to_string_lossy()[4..].to_owned(), std::fs::read(&f).unwrap()))
        .collect();
    out.sort();
    out
}

/// Every test plan written without a change, and with one change after the other. A plan with more in it says no to
/// some of these, and never writes half of one.
#[test]
fn every_test_plan_takes_a_change_or_refuses_it() {
    /// A task that has no progress and nothing under it.
    fn free(t: &Task) -> bool {
        !t.calc.summary && t.active && t.percent_complete == 0.0 && t.actual_start.is_none()
    }
    /// The place of one that has no people either.
    fn plain(p: &Project, from: usize) -> Option<usize> {
        let bare = |t: &Task| free(t) && !p.assignments.iter().any(|a| a.task_uid == t.uid);
        (from..p.tasks.len()).find(|i| bare(&p.tasks[*i]))
    }
    /// The last work that has not begun.
    fn at_work(p: &Project) -> Option<usize> {
        let work = |a: &core_model::Assignment| a.work > 0 && p.resource(a.resource_uid).is_some_and(|r| r.is_work());
        p.assignments.iter().rposition(|a| work(a) && p.task(a.task_uid).is_some_and(free))
    }
    fn add(p: &mut Project, at: usize) {
        let uid = p.alloc_uid();
        let mut t = Task::new(uid, "Added here", days(3));
        t.outline_level = p.tasks.get(at).map_or(1, |t| t.outline_level);
        t.predecessors.extend(p.tasks.iter().find(|t| !t.calc.summary && t.active).map(|t| Dependency::fs(t.uid)));
        p.tasks.insert(at, t);
    }
    let changes: [(&str, OnPlan); 32] = [
        ("name", &|p| {
            p.tasks
                .iter_mut()
                .rev()
                .take(1)
                .for_each(|t| t.name = format!("{} – with a much longer name than it had before", t.name))
        }),
        ("duration", &|p| plain(p, 0).into_iter().for_each(|i| p.tasks[i].duration.minutes += 960)),
        ("words", &|p| {
            p.tasks
                .iter_mut()
                .for_each(|t| (t.notes, t.hyperlink) = (format!("About {}", t.name), "https://example.com".into()))
        }),
        ("settings", &|p| {
            for t in &mut p.tasks {
                (t.priority, t.deadline) = (600, Some("2026-06-01T17:00:00".parse().unwrap()));
            }
        }),
        ("added", &|p| add(p, p.tasks.len())),
        ("between", &|p| add(p, 1.min(p.tasks.len()))),
        ("deleted", &|p| {
            if let Some(i) = plain(p, 2) {
                let uid = p.tasks.remove(i).uid;
                p.tasks.iter_mut().for_each(|t| t.predecessors.retain(|l| l.predecessor != uid));
            }
        }),
        ("indented", &|p| {
            // Under the task before it, when nothing links the two.
            for i in 1..p.tasks.len() {
                let (a, b) = (&p.tasks[i - 1], &p.tasks[i]);
                if plain(p, i) == Some(i)
                    && plain(p, i - 1) == Some(i - 1)
                    && a.outline_level == b.outline_level
                    && b.predecessors.is_empty()
                {
                    p.tasks[i].outline_level += 1;
                    break;
                }
            }
        }),
        ("people", &|p| {
            for r in &mut p.resources {
                r.name.push_str(" the Second");
                r.rate_tables[0].iter_mut().for_each(|x| x.standard += 1.5);
            }
        }),
        ("staffed", &|p| {
            // The first task with somebody on it that is not done yet takes longer.
            let busy = |t: &&Task| free(t) && p.assignments.iter().any(|a| a.task_uid == t.uid);
            let Some(uid) = p.tasks.iter().find(busy).map(|t| t.uid) else { return };
            people::edit(p, uid, WorkEdit::Duration(p.task(uid).unwrap().duration.minutes + 480));
        }),
        ("hired", &|p| {
            let new = p.alloc_uid();
            p.resources.insert(0, core_model::Resource::work(new, "Hired", 20.0));
            let Some(i) = plain(p, 0) else { return };
            people::give(p, p.tasks[i].uid, new, 1.0);
        }),
        ("fired", &|p| {
            if p.resources.len() > 1 {
                p.resources.remove(1);
                p.drop_dangling();
            }
        }),
        ("lag", &|p| {
            if let Some(i) =
                (0..p.tasks.len()).find(|i| plain(p, *i) == Some(*i) && !p.tasks[*i].predecessors.is_empty())
            {
                p.tasks[i].predecessors[0].lag = Lag::working(480);
            }
        }),
        ("a holiday", &|p| {
            // Of the plan's calendar, on a day on which nothing else is.
            let uid = p.properties.calendar_uid;
            let c = p.calendars.iter_mut().find(|c| c.uid == uid).unwrap();
            let start = p.properties.start.date();
            let day = start.iter_days().skip(1).find(|d| !c.exceptions.iter().any(|x| x.applies(*d))).unwrap();
            c.exceptions.push(core_model::CalendarException::holiday("Added", day, day));
        }),
        ("other hours", &|p| {
            let c = p.calendars.iter_mut().find(|c| c.base_uid.is_none()).unwrap();
            c.week[1] = Some(vec![core_model::Shift::hours(8, 12), core_model::Shift::hours(14, 17)]);
        }),
        ("a new calendar", &|p| {
            let uid = p.alloc_uid();
            p.calendars.push(core_model::Calendar { uid, name: "Added calendar".into(), ..core_model::Calendar::night_shift(0) });
            plain(p, 0).into_iter().for_each(|i| p.tasks[i].calendar_uid = Some(uid));
        }),
        ("another name", &|p| {
            let uid = p.properties.calendar_uid;
            p.calendars.iter_mut().find(|c| c.uid == uid).unwrap().name = "The usual days of this plan".into();
        }),
        ("a baseline", &|p| {
            Command::SetBaseline { number: 0, uids: None }.apply(p).unwrap();
        }),
        ("begun", &|p| {
            // The first task that can begin, with people or without.
            if let Some(i) = (0..p.tasks.len()).find(|i| free(&p.tasks[*i])) {
                progress::done(p, i, 40.0);
            }
        }),
        ("further", &|p| {
            // What has begun is complete, and the next task begins.
            let begun = |t: &Task| !t.calc.summary && t.percent_complete > 0.0 && t.percent_complete < 100.0;
            (0..p.tasks.len()).filter(|i| begun(&p.tasks[*i])).collect::<Vec<_>>().into_iter().for_each(|i| progress::done(p, i, 100.0));
            if let Some(i) = (0..p.tasks.len()).find(|i| free(&p.tasks[*i])) {
                progress::done(p, i, 25.0);
            }
        }),
        ("another baseline", &|p| {
            Command::SetBaseline { number: 3, uids: None }.apply(p).unwrap();
            Command::ClearBaseline { number: 0, uids: None }.apply(p).unwrap();
        }),
        ("days of one's own", &|p| {
            let (uid, base) = (p.alloc_uid(), p.properties.calendar_uid);
            let Some(r) = p.resources.iter_mut().rev().find(|r| r.is_work()) else { return };
            let mut c = core_model::Calendar::derived(uid, &r.name, base);
            c.week[2] = Some(vec![core_model::Shift::hours(9, 12)]);
            r.calendar_uid = Some(uid);
            p.calendars.push(c);
        }),
        ("custom values", &|p| {
            use core_model::CustomValue::{Flag, Number, Text};
            let known = p.properties.custom_fields.clone();
            let formula = |k| known.iter().any(|f| f.key == k && (f.formula.is_some() || f.rollup.is_some() || !f.list.is_empty()));
            let values = [("text7", Text("Added here".into())), ("number9", Number(12.5)), ("flag1", Flag(true)), ("cost10", Number(8.25))];
            for (k, v) in values.map(|(k, v)| (k.parse().unwrap(), v)).into_iter().filter(|(k, _)| !formula(*k)) {
                p.tasks.iter_mut().for_each(|t| _ = t.custom.insert(k, v.clone()));
                p.resources.iter_mut().for_each(|r| _ = r.custom.insert(k, v.clone()));
            }
        }),
        ("a custom field", &|p| {
            use core_model::{CustomField, CustomValue::Text, FieldOwner, ListItem};
            let mut f = CustomField::named(FieldOwner::Task, "text29".parse().unwrap(), "Chosen here");
            f.list = ["This", "That"].map(|t| ListItem { value: Text(t.into()), description: String::new() }).into();
            let mut n = CustomField::named(FieldOwner::Task, "number20".parse().unwrap(), "");
            n.formula = Some("[Duration]/[Work]".into());
            p.properties.custom_fields.extend([f, n]);
            p.properties.custom_fields.sort_by_key(|f| (f.owner, f.key));
        }),
        ("a break", &|p| {
            let whole = |t: &Task| free(t) && t.duration.minutes > 60 && !p.assignments_of(t.uid).any(|a| a.wait() > 0);
            if let Some(i) = p.tasks.iter().rposition(whole) {
                p.tasks[i].splits = vec![core_model::Split::new(p.tasks[i].duration.minutes / 2, 480)];
            }
        }),
        ("a contour", &|p| {
            if let Some(a) = at_work(p) {
                let (task, uid) = (p.assignments[a].task_uid, p.assignments[a].uid);
                people::edit(p, task, WorkEdit::Contour(uid, core_model::Contour::ALL[1 + a % 7]));
            }
        }),
        ("overtime", &|p| {
            if let Some(a) = at_work(p) {
                let (task, uid, quarter) = (p.assignments[a].task_uid, p.assignments[a].uid, p.assignments[a].work / 4);
                people::edit(p, task, WorkEdit::Overtime(uid, quarter));
            }
        }),
        ("somebody later", &|p| {
            if let Some(a) = at_work(p).filter(|a| p.task(p.assignments[*a].task_uid).unwrap().splits.is_empty()) {
                p.assignments[a].delay = 480;
            }
        }),
        ("about it", &|p| {
            let s = &mut p.properties;
            (s.title, s.author) = (format!("{} – 二", s.title), "Some Body".into());
            (s.manager, s.company) = ("Mary Boss".into(), "Acme & Söhne".into());
        }),
        ("options", &|p| {
            let s = &mut p.properties;
            s.time = core_model::TimeSettings { minutes_per_day: 420, minutes_per_week: 2100, days_per_month: 21 };
            (s.currency_symbol, s.critical_slack_limit) = ("£".into(), 2 * 420);
            (s.new_tasks_manual, s.status_date) = (!s.new_tasks_manual, Some("2026-01-21T17:00:00".parse().unwrap()));
        }),
        ("another start", &|p| {
            let s = &mut p.properties;
            let later = |d: NaiveDateTime| d + chrono::TimeDelta::days(14);
            (s.start, s.finish) = (later(s.start), s.finish.map(later));
        }),
        ("a mask", &|p| {
            let level = |sequence: &str, separator: &str| core_model::WbsLevel { sequence: sequence.into(), length: 0, separator: separator.into() };
            let levels = vec![level("upper", "-"), level("numbers", ".")];
            p.properties.wbs_code = Some(core_model::WbsCode { prefix: "N-".into(), levels });
            p.tasks.iter_mut().for_each(|t| t.wbs = None);
        }),
    ];
    let one = |(name, original): (String, Vec<u8>)| {
        let mut done = [0; 32];
        // Written at all: the records of all tasks are put together anew.
        written(&format!("a-{name}"), &original, |_| ());
        let mut now_in = original;
        let mut last = plan(&now_in);
        for (i, (what, change)) in changes.iter().enumerate() {
            let mut after = last.clone();
            change(&mut after);
            if scheduler::schedule(&mut after).is_err() || bare(&after) == bare(&last) {
                continue;
            }
            match proven(&now_in, &after, now()) {
                Ok((out, _)) => (now_in, last, done[i]) = (out, after, 1),
                Err(SaveError::Write(WriteError::NotYet(why))) => println!("{what} {name}: {why}"),
                Err(e) => panic!("{name}, {what}: {e}"),
            }
        }
        written(&format!("b-{name}"), &now_in, |_| ());
        done
    };
    let plans = test_plans();
    let count = plans.len();
    // A few at a time.
    let one = &one;
    let done = std::thread::scope(|scope| {
        let part = |n: usize| plans.iter().skip(n).step_by(4).cloned().collect::<Vec<_>>();
        let started: Vec<_> = (0..4)
            .map(|n| (part(n), scope))
            .map(|(plans, scope)| scope.spawn(move || plans.into_iter().map(one).collect::<Vec<_>>()))
            .collect();
        started
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .fold([0; 32], |sum, d| std::array::from_fn(|i| sum[i] + d[i]))
    });
    println!("{count} plans: {:?}", changes.iter().map(|c| c.0).zip(done).collect::<Vec<_>>());
    let least = [55, 25, 55, 55, 35, 35, 15, 15, 30, 20, 55, 25, 5, 30, 30, 50, 60, 1, 1, 1, 1, 20, 65, 60, 50, 10, 10, 8, 60, 60, 50, 40];
    assert!(done.iter().zip(least).all(|(d, l)| *d >= l), "{done:?}");
}

/// What Microsoft Project made of the files in `MPP_OUT`, saved beside them with `-msp` after the name: the plan in its XML
/// must be the plan that was written, and its dates the ones written.
#[test]
#[ignore = "needs the files that Microsoft Project saved"]
fn microsoft_project_has_the_same_plan() {
    // An inactive task has no dates that count here, and passes no link on.
    const OTHER_DATES: [&str; 5] =
        ["opx-w-b-inactive", "opx-w-n-inactive", "opx-w-task-inactive-in", "opx-w-staffed-inactive-pour", "opx-w-begun-inactive-other"];
    /// Its XML leaves out what means nothing for a kind of resource, and says nothing of initials that were cleared.
    fn told(p: &Project) -> Project {
        use core_model::ResourceKind::*;
        let mut p = p.clone();
        for r in &mut p.resources {
            if r.kind != Work {
                (r.max_units, r.email) = (1.0, String::new());
                r.rate_tables.iter_mut().flatten().for_each(|x| x.overtime = 0.0);
            }
            if r.kind != Material {
                r.material_label.clear();
            }
            if r.kind == Cost {
                r.rate_tables = core_model::Resource::new(0, "", Cost).rate_tables;
            }
            if r.initials.is_empty() {
                r.initials = r.name.chars().take(1).collect();
            }
        }
        p
    }
    /// What its XML says of custom fields. Pictures, and lists of dates and durations, are only in its `.mpp`; a formula of
    /// a yes or no looks there as if it were switched off, and a number has fewer digits.
    fn in_xml(p: &Project) -> Project {
        use core_model::FieldKind::*;
        let mut p = p.clone();
        // Of work that is done it has the days, without the name of the contour.
        let over: Vec<_> = p.tasks.iter().filter(|t| t.percent_complete >= 100.0).map(|t| t.uid).collect();
        p.assignments.iter_mut().filter(|a| over.contains(&a.task_uid)).for_each(|a| a.contour = core_model::Contour::Flat);
        let mut gone = vec![];
        for f in &mut p.properties.custom_fields {
            f.indicators.clear();
            if matches!(f.key.kind, Date | Start | Finish | Duration) && !f.list.is_empty() {
                (f.list, f.allow_other) = (vec![], false);
                gone.push((f.owner, f.key));
            }
            if f.key.kind == Flag && f.formula.take().is_some() {
                f.summary_formula = false;
                gone.push((f.owner, f.key));
            }
        }
        p.properties.custom_fields.retain(|f| !f.is_plain());
        let tasks = p.tasks.iter_mut().map(|t| (core_model::FieldOwner::Task, &mut t.custom));
        for (owner, values) in tasks.chain(p.resources.iter_mut().map(|r| (core_model::FieldOwner::Resource, &mut r.custom))) {
            // Those chosen from such a list have their value, and any unit.
            for (key, v) in values.iter_mut().filter(|(k, _)| gone.contains(&(owner, **k))) {
                if let (Duration, core_model::CustomValue::Duration(d)) = (key.kind, v) {
                    d.unit = core_model::TimeUnit::Day;
                }
            }
            values.retain(|k, _| k.kind != Flag || !gone.contains(&(owner, *k)));
            for v in values.values_mut() {
                if let core_model::CustomValue::Number(n) = v {
                    *n = (*n * 100.0).round() / 100.0 + 0.0;
                }
            }
            values.retain(|_, v| !v.is_blank());
        }
        p
    }
    /// Everything about custom fields, and nothing else.
    fn custom_fields(p: &Project) -> serde_json::Value {
        let p = bare(p);
        let of = |list: &str| p[list].as_array().unwrap().iter().map(|x| x["custom"].clone()).collect::<Vec<_>>();
        serde_json::json!({ "fields": p["properties"]["customFields"], "tasks": of("tasks"), "resources": of("resources") })
    }
    let folder = std::env::var("MPP_OUT").unwrap();
    let (mut files, mut wrong, mut slack) = (0, vec![], vec![]);
    for file in std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()) {
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Some(ours) = stem.strip_suffix("-msp").filter(|_| file.extension().is_some_and(|e| e == "xml")) else {
            continue;
        };
        let after: Project = serde_json::from_slice(&std::fs::read(format!("{folder}/{ours}.json")).unwrap()).unwrap();
        let written = mpp::from_mpp(&std::fs::read(format!("{folder}/{ours}.mpp")).unwrap()).unwrap();
        let xml = std::fs::read_to_string(&file).unwrap();
        let theirs = mspdi::from_xml(&xml).unwrap();
        // A date here is a whole minute, there to the tenth of one.
        let minute = |d: Option<chrono::NaiveDateTime>| d.map(|d| d.and_utc().timestamp().div_euclid(60));
        for (a, b) in written.stated.iter().zip(&theirs.stated).filter(|_| !OTHER_DATES.contains(&ours)) {
            assert_eq!(a.uid, b.uid);
            let task = after.task(a.uid).map_or("", |t| &t.name);
            // It puts these on a day without work, because that is the date they were told, and here they are on the working
            // day beside it. And a task that is as late as possible, and has begun, ends there as late as it may.
            const TOLD: [(&str, &str); 4] = [
                ("opx-w-n-constraints", "Finish no earlier"),
                ("opx-w-b-constraints", "Start no later"),
                ("opx-w-b-constraints", "Alap"),
                ("opx-w-b-constraints", "Added here"),
            ];
            if TOLD.contains(&(ours, task)) {
                continue;
            }
            // The night shift before it ends at 8:00, and the link from finish to finish asks for that moment; here the task
            // ends at 17:00, with the last of its own work.
            if (ours, task) == ("opx-w-b-links", "Pack") {
                continue;
            }
            if (minute(a.start), minute(a.finish)) != (minute(b.start), minute(b.finish)) {
                wrong.push(format!("{ours}: dates written of {task}: {:?} {:?}, there {:?} {:?}", a.start, a.finish, b.start, b.finish));
            }
        }
        assert_eq!(written.stated.len(), theirs.stated.len(), "{ours}");
        let mut kept = mpp::from_mpp(&std::fs::read(file.with_extension("mpp")).unwrap()).unwrap().project;
        let mut there = theirs.project;
        // Without a task in it, such a plan ends there at the end of the day.
        if there.properties.schedule_from_finish && there.tasks.is_empty() {
            assert_eq!(there.properties.finish.map(|d| d.date()), after.properties.finish.map(|d| d.date()));
            there.properties.finish = after.properties.finish;
        }
        // Of work with a break its XML lists the days, without the name of the contour, which its `.mpp` has.
        for a in there.assignments.iter_mut().filter(|a| a.contour == core_model::Contour::Flat) {
            a.contour = kept.assignments.iter().find(|k| k.uid == a.uid).map_or(a.contour, |k| k.contour);
        }
        // Of a plan that is told when to end, it puts its phases as late as possible, which says nothing of a phase.
        if there.properties.schedule_from_finish {
            let late = |t: &&mut Task| t.calc.summary && t.constraint == ConstraintType::Alap;
            scheduler::schedule(&mut there).unwrap();
            there.tasks.iter_mut().filter(late).for_each(|t| t.constraint = ConstraintType::Asap);
        }
        // Its XML leaves these out, which are in the `.mpp` that it saved after opening ours.
        let (own, s) = (&kept.properties, &mut there.properties);
        (s.author, s.manager, s.company) = (own.author.clone(), own.manager.clone(), own.company.clone());
        // It looks for a plan that is not where it was beside the file.
        for (t, own) in there.tasks.iter_mut().zip(&after.tasks) {
            if let (Some(a), Some(b)) = (&mut t.subproject, &own.subproject) {
                let name = |p: &str| p.rsplit('\\').next().map(str::to_owned);
                if name(&a.path) == name(&b.path) {
                    a.path.clone_from(&b.path);
                }
            }
        }
        scheduler::schedule(&mut there).unwrap();
        slack.extend(common::other_slack(&after, &xml).into_iter().map(|s| format!("{ours}: {s}")));
        if ours == "opx-w-cal-without-standard" {
            // It adds that one again, and says so in a note here.
            assert!(!after.calendars.iter().any(|c| c.name == "Standard"));
            there.calendars.retain(|c| c.name != "Standard");
        }
        // `opx-w-b-links` is the test plan `opx-links` after changes.
        let mut name = ours.trim_start_matches("opx-w-");
        for how in ["a-", "b-", "rows-opx-", "under-", "out-", "cf-of-", "app-", "way-"] {
            name = name.strip_prefix(how).unwrap_or(name);
        }
        let place = format!("opx-{}: scheduled", name.trim_end_matches(['-', '1', '2']));
        let mut found = vec![];
        common::differences(&place, &bare(&in_xml(&told(&after))), &bare(&in_xml(&told(&there))), &mut found);
        // What it kept of the custom fields itself, in that `.mpp`.
        scheduler::schedule(&mut kept).unwrap();
        common::differences(&format!("opx-{name}: kept"), &custom_fields(&after), &custom_fields(&kept), &mut found);
        wrong.extend(found.into_iter().filter(|f| !common::known(f)).map(|f| format!("{ours}: {f}")));
        files += 1;
    }
    assert!(files > 0 && wrong.is_empty(), "{files} files, {} differences\n{}", wrong.len(), wrong.join("\n"));
    println!("{files} files, no difference");
    println!("{} tasks with another slack\n{}", slack.len(), slack.join("\n"));
}
