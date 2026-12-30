//! What is done on tasks, when it was done, and what was planned at first: the baselines.

use super::people::{crew, edit, give, with_crew, ANA, BEN};
use super::*;

fn at(text: &str) -> NaiveDateTime {
    text.parse().unwrap()
}
/// A percentage typed in the program, with the actual dates that follow from it.
pub fn done(p: &mut Project, i: usize, percent: f64) {
    let t = &mut p.tasks[i];
    t.percent_complete = percent;
    if percent <= 0.0 {
        (t.actual_start, t.actual_finish) = (None, None);
    } else {
        t.actual_start.get_or_insert(t.calc.start);
        t.actual_finish = (percent >= 100.0).then_some(t.actual_finish.unwrap_or(t.calc.finish));
    }
}
fn baseline(p: &mut Project, number: u8, uids: Option<Vec<u32>>) {
    Command::SetBaseline { number, uids }.apply(p).unwrap();
}
fn no_baseline(p: &mut Project, number: u8, uids: Option<Vec<u32>>) {
    Command::ClearBaseline { number, uids }.apply(p).unwrap();
}
pub fn refused(original: &[u8], change: impl FnOnce(&mut Project)) -> String {
    let mut after = plan(original);
    change(&mut after);
    scheduler::schedule(&mut after).unwrap();
    match proven(original, &after, now()) {
        Err(SaveError::Write(WriteError::NotYet(what))) => what,
        other => panic!("{:?}", other.map(|b| b.0.len())),
    }
}
/// Four tasks in a phase (Dig by Ana, Set by nobody, Hold for two elapsed days, Ready: a milestone), Loose by hand, After.
/// Hold ends on a working day: when it ends in a weekend, Microsoft Project leaves the milestone there, and this program puts
/// it on the Monday (see PARITY.md).
fn phase(p: &mut Project) {
    let all = [("Phase", 1, 1), ("Dig", 2, 1), ("Set", 2, 2), ("Hold", 2, 2), ("Ready", 2, 0), ("Loose", 1, 2), ("After", 1, 2)];
    for (i, (name, level, n)) in all.into_iter().enumerate() {
        let mut t = Task::new(i as u32 + 1, name, days(n));
        t.outline_level = level;
        t.predecessors.extend((2..5).contains(&i).then(|| Dependency::fs(i as u32)));
        p.tasks.push(t);
    }
    p.tasks[3].duration = Duration { minutes: 2 * 1440, elapsed: true, ..days(2) };
    p.tasks[5].mode = TaskMode::Manual;
    p.tasks[6].predecessors = vec![Dependency::fs(5)];
    p.resources = vec![core_model::Resource::work(ANA, "Ana", 25.0)];
    give(p, 2, ANA, 1.0);
}

/// Of a task with one person, several, nobody and only a cost; and back to nothing.
#[test]
fn a_percentage_is_written() {
    let filled = with_crew();
    for (i, who) in [(0, "one"), (1, "several"), (2, "nobody"), (3, "cost"), (4, "alone")] {
        for percent in [1.0, 25.0, 33.0, 50.0, 99.0, 100.0] {
            let out = written(&format!("done-{who}-{percent}"), &filled, |p| done(p, i, percent));
            let before = plan(&filled).tasks[i].clone();
            written(&format!("done-back-{who}-{percent}"), &out, |p| p.tasks[i] = before);
        }
        // From one percentage to the next.
        let some = written(&format!("done-some-{who}"), &filled, |p| done(p, i, 40.0));
        written(&format!("done-more-{who}"), &some, |p| done(p, i, 75.0));
        let all = written(&format!("done-all-{who}"), &some, |p| done(p, i, 100.0));
        written(&format!("done-less-{who}"), &all, |p| done(p, i, 20.0));
    }
    written("done-everything", &filled, |p| (0..p.tasks.len()).for_each(|i| done(p, i, 100.0)));
}

/// A phase, a milestone, elapsed days and a task scheduled by hand.
#[test]
fn progress_of_all_kinds_of_tasks_is_written() {
    let first = file("opx-empty");
    let filled = written("phase", &first, phase);
    for (i, name) in [(1, "dig"), (2, "set"), (3, "hold"), (5, "loose"), (6, "after")] {
        let some = written(&format!("phase-{name}"), &filled, |p| done(p, i, 30.0));
        written(&format!("phase-{name}-all"), &some, |p| done(p, i, 100.0));
    }
    written("phase-ready", &filled, |p| done(p, 4, 100.0));
    let all = written("phase-all", &filled, |p| (1..5).for_each(|i| done(p, i, 100.0)));
    written("phase-opened", &all, |p| done(p, 4, 0.0));
    written("phase-none", &all, |p| (1..5).for_each(|i| done(p, i, 0.0)));
    // A new task, that has begun when it comes into the file.
    written("phase-new", &filled, |p| {
        let mut t = Task::new(50, "Begun", days(4));
        (t.outline_level, t.percent_complete, t.actual_start) = (2, 50.0, Some(p.properties.start));
        p.tasks.insert(2, t);
    });
}

#[test]
fn actual_dates_are_written() {
    let filled = with_crew();
    // Tasks that no link holds: with somebody, and with nobody.
    for (i, who) in [(4, "alone"), (5, "nobody")] {
        let on = |name: &str, percent: f64, start: Option<&str>, finish: Option<&str>| {
            let (start, finish) = (start.map(at), finish.map(at));
            let out = written(&format!("dates-{name}-{who}"), &filled, |p| {
                let t = &mut p.tasks[i];
                (t.percent_complete, t.actual_start, t.actual_finish) = (percent, start, finish);
            });
            let before = plan(&filled).tasks[i].clone();
            written(&format!("dates-back-{name}-{who}"), &out, |p| p.tasks[i] = before);
        };
        on("began", 0.0, Some("2026-01-05T08:00:00"), None);
        on("began-later", 0.0, Some("2026-01-08T08:00:00"), None);
        on("began-midday", 50.0, Some("2026-01-08T13:00:00"), None);
        on("ended-later", 100.0, Some("2026-01-05T08:00:00"), Some("2026-01-09T17:00:00"));
        on("ended-sooner", 100.0, Some("2026-01-05T08:00:00"), Some("2026-01-05T12:00:00"));
        on("ended-elsewhere", 100.0, Some("2026-01-12T08:00:00"), Some("2026-01-14T17:00:00"));
    }
}

/// Two days later everybody starts work an hour later, and the day on which a task began is a day off: it began when it did.
#[test]
fn what_has_begun_stays_where_it_is() {
    let filled = with_crew();
    let begun = written("stays", &filled, |p| {
        done(p, 0, 50.0);
        done(p, 4, 100.0);
        done(p, 5, 50.0);
    });
    written("stays-later-hours", &begun, |p| {
        let c = p.calendars.iter_mut().find(|c| c.base_uid.is_none()).unwrap();
        c.week.iter_mut().flatten().filter(|d| !d.is_empty()).for_each(|d| d[0] = core_model::Shift::hours(9, 12));
    });
    written("stays-day-off", &begun, |p| {
        let day = p.properties.start.date();
        let uid = p.properties.calendar_uid;
        let c = p.calendars.iter_mut().find(|c| c.uid == uid).unwrap();
        c.exceptions.push(core_model::CalendarException::holiday("Closed", day, day));
    });
    // One that is to be done as late as possible.
    let late = |p: &mut Project| p.tasks[5].constraint = ConstraintType::Alap;
    written("late-begun", &filled, |p| {
        late(p);
        scheduler::schedule(p).unwrap();
        done(p, 5, 50.0);
    });
}

/// A task that has begun is still a task: it gets longer, other people, a cost, another place.
#[test]
fn a_task_that_has_begun_changes() {
    let filled = with_crew();
    let begun = written("begun", &filled, |p| {
        done(p, 0, 50.0);
        done(p, 4, 25.0);
        done(p, 5, 50.0);
    });
    written("begun-same", &begun, |_| ());
    written("begun-longer", &begun, |p| {
        edit(p, 1, WorkEdit::Duration(5 * 480));
        edit(p, 6, WorkEdit::Duration(3 * 480));
    });
    written("begun-shorter", &begun, |p| edit(p, 1, WorkEdit::Duration(2 * 480)));
    written("begun-cost", &begun, |p| p.tasks[0].fixed_cost = 1234.56);
    written("begun-rate", &begun, |p| p.resources[0].rate_tables[0][0].standard = 80.0);
    written("begun-words", &begun, |p| p.tasks[0].notes = "Half of it is done".into());
    written("begun-moved", &begun, |p| p.tasks.rotate_left(1));
    written("begun-deleted", &begun, |p| {
        p.tasks.remove(4);
        p.drop_dangling();
    });
    // Other people on it, on one that had somebody and on one that had nobody.
    written("begun-hired", &begun, |p| {
        give(p, 1, BEN, 1.0);
        give(p, 6, ANA, 0.5);
    });
    written("begun-fired", &begun, |p| p.assignments.retain(|a| a.task_uid != 1));
    written("begun-inactive-other", &begun, |p| p.tasks[2].active = false);
    written("begun-holds", &begun, |p| p.tasks[1].predecessors = vec![Dependency::new(1, LinkType::Fs, Lag::working(480))]);
}

/// Microsoft Project keeps whole percentages. Here a third is a third until it is written, and then the user is told.
#[test]
fn a_percentage_is_rounded_and_said_so() {
    let original = with_crew();
    let mut after = plan(&original);
    done(&mut after, 4, 100.0 / 3.0);
    scheduler::schedule(&mut after).unwrap();
    let (out, notes) = proven(&original, &after, now()).unwrap();
    assert!(notes.iter().any(|n| n.contains("rounded to a whole percentage")), "{notes:?}");
    assert_eq!(plan(&out).tasks[4].percent_complete, 33.0);
    // Never to nothing, and never to all of it.
    for (typed, kept) in [(0.2, 1.0), (99.8, 99.0)] {
        done(&mut after, 4, typed);
        scheduler::schedule(&mut after).unwrap();
        assert_eq!(plan(&proven(&original, &after, now()).unwrap().0).tasks[4].percent_complete, kept);
    }
}

/// The house has a phase that is under way, with people on it.
#[test]
fn a_plan_under_way_changes() {
    let house = file("opx-house");
    let begun = |p: &Project| p.tasks.iter().position(|t| t.percent_complete > 0.0 && !t.calc.summary).unwrap();
    written("house-further", &house, |p| done(p, begun(p), 77.0));
    written("house-complete", &house, |p| done(p, begun(p), 100.0));
    written("house-not-begun", &house, |p| done(p, begun(p), 0.0));
    written("house-nobody", &house, |p| {
        let uid = p.tasks[begun(p)].uid;
        p.assignments.retain(|a| a.task_uid != uid);
    });
}

#[test]
fn the_physical_percentage_is_written() {
    let filled = with_crew();
    let some = written("physical", &filled, |p| p.tasks[0].physical_percent = Some(35.0));
    written("physical-more", &some, |p| p.tasks[0].physical_percent = Some(80.0));
    written("physical-begun", &some, |p| done(p, 0, 50.0));
}

/// All eleven, of the plan and of single tasks, saved, saved again and cleared.
#[test]
fn baselines_are_written() {
    let filled = with_crew();
    for number in 0..=10 {
        let out = written(&format!("base-{number}"), &filled, |p| baseline(p, number, None));
        written(&format!("base-gone-{number}"), &out, |p| no_baseline(p, number, None));
    }
    let all = written("base-all", &filled, |p| (0..=10).for_each(|n| baseline(p, n, None)));
    written("base-same", &all, |_| ());
    written("base-gone-all", &all, |p| (0..=10).for_each(|n| no_baseline(p, n, None)));
    written("base-one", &filled, |p| baseline(p, 0, Some(vec![1])));
    written("base-gone-one", &all, |p| no_baseline(p, 4, Some(vec![2])));
    // The plan goes on, the baseline stays; and then it is saved again.
    let later = written("base-later", &all, |p| {
        edit(p, 1, WorkEdit::Duration(6 * 480));
        p.tasks[4].fixed_cost = 75.0;
    });
    written("base-again", &later, |p| {
        baseline(p, 0, None);
        baseline(p, 7, Some(vec![1, 5]));
    });
    written("base-new-task", &all, |p| {
        p.tasks.push(Task::new(60, "Not planned", days(2)));
        give(p, 60, BEN, 1.0);
    });
    written("base-fewer", &all, |p| {
        p.tasks.remove(1);
        p.resources.remove(1);
        p.drop_dangling();
    });
    // Of a plan with a phase, and of one that is under way.
    let first = file("opx-empty");
    written("base-phase", &first, |p| {
        phase(p);
        scheduler::schedule(p).unwrap();
        baseline(p, 0, None);
        baseline(p, 2, None);
    });
    written("base-begun", &filled, |p| {
        done(p, 0, 50.0);
        done(p, 4, 100.0);
        scheduler::schedule(p).unwrap();
        baseline(p, 0, None);
    });
    written("base-crew", &first, |p| {
        crew(p);
        scheduler::schedule(p).unwrap();
        baseline(p, 10, None);
    });
}

/// What Microsoft Project does not make, or what comes in a later step: said by name, and nothing is written.
#[test]
fn progress_that_cannot_be_written_is_refused() {
    let filled = with_crew();
    let says = |what: String, words: &str| assert!(what.contains(words), "{what}");
    says(
        refused(&filled, |p| {
            done(p, 5, 50.0);
            p.tasks[5].active = false;
        }),
        "which is inactive",
    );
    says(
        refused(&filled, |p| {
            done(p, 5, 50.0);
            p.tasks[5].actual_finish = Some(at("2026-01-06T17:00:00"));
        }),
        "without being complete",
    );
    says(
        refused(&file("opx-backwards"), |p| {
            let i = p.tasks.iter().position(|t| !t.calc.summary && t.percent_complete == 0.0).unwrap();
            done(p, i, 50.0);
        }),
        "scheduled from its finish",
    );
    // Ana has four days to do and Ben one. Without Ana the task is still four days long here.
    let shared = proven(&filled, &{
        let mut p = plan(&filled);
        give(&mut p, 5, ANA, 1.0);
        let ben = p.assignments.iter().find(|a| (a.task_uid, a.resource_uid) == (5, BEN)).unwrap().uid;
        edit(&mut p, 5, WorkEdit::AssignmentWork(ben, 240));
        scheduler::schedule(&mut p).unwrap();
        p
    }, now()).unwrap().0;
    says(refused(&shared, |p| p.assignments.retain(|a| (a.task_uid, a.resource_uid) != (5, ANA))), "after the last of its people");
    let uneven = refused(&file("opx-by-day"), |p| {
        let i = p.tasks.iter().position(|t| t.name == "Uneven").unwrap();
        done(p, i, 75.0);
    });
    says(uneven, "in a way of its own");
}
