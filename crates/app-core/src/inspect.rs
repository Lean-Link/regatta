//! The Task Inspector: why a task is where it is, what is wrong with it, and what can be done.

use crate::{AppError, Result};
use core_model::{Command, ConstraintType, Project, Task, TaskMode, Uid};
use serde_json::{json, Value};

fn task(p: &Project, uid: Uid) -> Result<(usize, &Task)> {
    let i = p.index_of(uid).ok_or_else(|| AppError::Message("that task does not exist".into()))?;
    Ok((i, &p.tasks[i]))
}

/// A task as the pane names it.
fn named(p: &Project, uid: Uid) -> Value {
    match p.task(uid) {
        Some(t) => json!({"task": uid, "id": t.calc.id, "name": t.name}),
        None => json!({"task": uid}),
    }
}

/// Whose working time says when the task can be worked on: the task's own calendar, else the
/// people on it, else the project's calendar.
fn calendars(p: &Project, t: &Task) -> (&'static str, Vec<String>) {
    let name = |uid: Uid| p.calendars.iter().find(|c| c.uid == uid).map(|c| c.name.clone());
    if let Some(own) = t.calendar_uid.and_then(name).filter(|_| t.ignore_resource_calendar) {
        return ("task", vec![own]);
    }
    let people: Vec<String> = p
        .assignments_of(t.uid)
        .filter_map(|a| p.resource(a.resource_uid).filter(|r| r.is_work()).map(|r| r.name.clone()))
        .collect();
    if !people.is_empty() {
        return ("resource", people);
    }
    match t.calendar_uid.and_then(name) {
        Some(own) => ("task", vec![own]),
        None => ("project", name(p.properties.calendar_uid).into_iter().collect()),
    }
}

/// The people on this task who have too much work while it runs.
fn overbooked(p: &Project, uid: Uid) -> Result<Vec<String>> {
    let mut names = vec![];
    for o in scheduler::overallocations(p)? {
        if let Some(r) = p.resource(o.resource).filter(|_| o.tasks.contains(&uid)) {
            if !names.contains(&r.name) {
                names.push(r.name.clone());
            }
        }
    }
    Ok(names)
}

pub(crate) fn inspect(p: &Project, uid: Uid) -> Result<Value> {
    let (i, t) = task(p, uid)?;
    let c = &t.calc;
    let summary = p.is_summary(i);
    let manual = t.mode == TaskMode::Manual;
    let why = scheduler::start_factors(p, uid)?;
    let (mut problems, mut repairs, mut factors) = (vec![], vec![], vec![]);

    // What is wrong.
    let hand = manual && !summary && t.actual_start.is_none();
    let behind = why.allowed.filter(|a| hand && *a != c.start);
    if c.conflict {
        // How much later the links would have it start, in working time.
        let later = why.allowed.filter(|_| manual).and_then(|a| scheduler::gap_between(p, t, c.start, a).ok());
        problems.push(json!({"kind": "links", "allowed": why.allowed, "manual": manual, "later": later}));
    }
    if behind.is_some() {
        repairs.push("respectLinks");
    }
    // A task scheduled by hand that has links can always be handed back to them.
    if hand && (c.conflict || !why.links.is_empty()) {
        repairs.push("autoSchedule");
    }
    if let Some(deadline) = t.deadline.filter(|d| *d < c.finish) {
        problems.push(json!({"kind": "deadline", "deadline": deadline}));
    }
    let people = if summary { vec![] } else { overbooked(p, uid)? };
    if !people.is_empty() {
        problems.push(json!({"kind": "overallocated", "resources": people}));
        if t.actual_start.is_none() {
            repairs.push("reschedule");
        }
        repairs.push("teamPlanner");
    }

    // Where the dates come from, in the order Microsoft Project lists them.
    let link = |l: &core_model::Dependency| {
        let mut v = named(p, l.predecessor);
        v["link"] = json!(l);
        v
    };
    let scheduled = !summary && !manual && t.actual_start.is_none();
    if summary && !(manual && t.manual_start.is_some()) {
        // A summary's own links hold everything under it.
        if !t.predecessors.is_empty() {
            factors.push(json!({"kind": "predecessors", "links": t.predecessors.iter().map(link).collect::<Vec<_>>()}));
        }
        let under = p.subtree(i).skip(1).filter(|&k| !p.is_summary(k) && p.tasks[k].active);
        let first: Vec<Value> =
            under.filter(|&k| p.tasks[k].calc.start == c.start).map(|k| named(p, p.tasks[k].uid)).collect();
        factors.push(json!({"kind": "subtasks", "tasks": first}));
    } else if let Some(date) = t.actual_start {
        factors.push(json!({"kind": "actualStart", "date": date}));
    } else if manual {
        factors.push(json!({"kind": "manual", "date": t.manual_start}));
    }
    if scheduled && (why.constraint || matches!(t.constraint, ConstraintType::Alap | ConstraintType::Mso | ConstraintType::Mfo)) {
        factors.push(json!({"kind": "constraint", "constraint": t.constraint, "date": t.constraint_date}));
    }
    // The links that decide, or would if the task were not set by hand: its own, and those that
    // reach it through a summary above it.
    let counts = |l: &&scheduler::LinkBound| l.driving && (scheduled || hand);
    let own: Vec<Value> = why.links.iter().filter(counts).filter(|l| l.on == uid).map(|l| link(&l.link)).collect();
    if !own.is_empty() {
        factors.push(json!({"kind": "predecessors", "links": own}));
    }
    let moved = why.moved_from.filter(|_| (scheduled && !why.late && t.leveling_delay == 0) || hand);
    if let Some(from) = moved {
        let (source, names) = calendars(p, t);
        factors.push(json!({"kind": "calendar", "from": from, "source": source, "names": names}));
    }
    for l in why.links.iter().filter(counts).filter(|l| l.on != uid) {
        factors.push(json!({"kind": "summary", "summary": named(p, l.on), "link": link(&l.link)}));
    }
    if scheduled {
        for s in &why.summaries {
            factors.push(json!({
                "kind": "summary", "summary": named(p, *s),
                "date": p.task(*s).and_then(|a| if a.mode == TaskMode::Manual { a.manual_start } else { a.constraint_date }),
            }));
        }
        if why.project_start {
            factors.push(json!({"kind": "projectStart", "date": p.properties.start}));
        }
    }
    let waiting: Vec<Value> = p
        .assignments_of(uid)
        .filter(|a| a.leveling_delay > 0)
        .filter_map(|a| Some(json!({"name": p.resource(a.resource_uid)?.name, "delay": a.leveling_delay})))
        .collect();
    if !summary && t.actual_start.is_none() && (t.leveling_delay > 0 || !waiting.is_empty()) {
        factors.push(json!({"kind": "leveling", "delay": t.leveling_delay, "people": waiting}));
    }
    if scheduled && why.late && t.constraint != ConstraintType::Alap {
        factors.push(json!({"kind": "late"}));
    }
    let others: Vec<Value> = why
        .links
        .iter()
        .filter(|l| !counts(l))
        .map(|l| {
            let mut v = link(&l.link);
            if l.on != uid {
                v["on"] = named(p, l.on);
            }
            v
        })
        .collect();
    Ok(json!({
        "uid": uid, "id": c.id, "name": t.name, "summary": summary,
        "mode": t.mode, "start": c.start, "finish": c.finish,
        "problems": problems, "repairs": repairs, "factors": factors, "others": others,
    }))
}

/// Respect Links: each manually scheduled task among these goes to where its links put it, in
/// the order of the list, so that one that follows another moves after it.
pub(crate) fn respect_links(p: &Project, uids: &[Uid]) -> Result<Command> {
    let mut wanted = crate::edit::with_subtasks(p, uids)?;
    wanted.sort_by_key(|u| p.index_of(*u));
    let mut scratch = p.clone();
    let mut commands = vec![];
    for uid in wanted {
        let (i, t) = task(&scratch, uid)?;
        if scratch.is_summary(i) || t.mode != TaskMode::Manual || t.actual_start.is_some() {
            continue;
        }
        let Some(allowed) = scheduler::start_factors(&scratch, uid)?.allowed else { continue };
        if allowed == t.calc.start {
            continue;
        }
        // It keeps its length: the finish follows from the new start.
        let mut moved = t.clone();
        moved.manual_start = Some(allowed);
        moved.manual_finish = None;
        moved.leveling_delay = 0;
        let command = Command::SetTask { task: Box::new(moved) };
        command.clone().apply(&mut scratch)?;
        scheduler::schedule(&mut scratch)?;
        commands.push(command);
    }
    if commands.is_empty() {
        return Err(AppError::Message(
            "Nothing to move: Respect Links is for manually scheduled tasks that are not where their predecessors put them.".into(),
        ));
    }
    Ok(Command::Batch { commands })
}

/// Reschedule to Available Date: the task waits until the people on it are free of the other
/// work that clashes with it. The delay is a leveling delay, so Clear Leveling takes it back.
pub(crate) fn reschedule(p: &Project, uid: Uid) -> Result<Command> {
    let (i, t) = task(p, uid)?;
    if p.is_summary(i) || t.actual_start.is_some() {
        return Err(AppError::Message("Only a task that has not started can be moved to a free date.".into()));
    }
    let mut scratch = p.clone();
    let old = t.leveling_delay;
    // Each round passes one clash; a plan has only so many.
    for _ in 0..500 {
        let clashes = scheduler::overallocations(&scratch)?;
        let Some(clash) = clashes.iter().find(|o| o.tasks.contains(&uid)) else {
            if scratch.tasks[i].leveling_delay == old {
                break;
            }
            // The wait as it reads best: from where the task would be without it to where it
            // now begins, so two days and not a day and a night.
            let begins = scratch.tasks[i].calc.start;
            scratch.tasks[i].leveling_delay = 0;
            scheduler::schedule(&mut scratch)?;
            let delay = (begins - scratch.tasks[i].calc.start).num_minutes().max(1);
            return Ok(Command::SetLevelingDelays { delays: vec![(uid, delay)] });
        };
        let now = &scratch.tasks[i];
        // Past the end of the clash, or past the other work that makes it.
        let others = clash.tasks.iter().filter(|u| **u != uid).filter_map(|u| scratch.task(*u));
        let free = others.map(|o| o.calc.finish).chain(clash.outside_until).max().unwrap_or(clash.finish);
        let step = (free.max(clash.finish) - now.calc.start).num_minutes().max(1);
        let before = now.calc.start;
        scratch.tasks[i].leveling_delay += step;
        scheduler::schedule(&mut scratch)?;
        if scratch.tasks[i].calc.start <= before {
            break;
        }
    }
    Err(AppError::Message("No free date was found for this task.".into()))
}
