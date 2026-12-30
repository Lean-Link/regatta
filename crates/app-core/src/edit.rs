//! Turns what people do in the UI into undoable commands.

use crate::{arg, project_calendar, App, Result};
use chrono::{Datelike, Duration as Span, NaiveDate, NaiveDateTime, NaiveTime};
use core_model::{
    custom,
    project::Properties,
    workrules::{self, WorkEdit},
    Assignment, Calendar, Command, ConstraintType, CostRate, CustomField, CustomValue, Dependency,
    Duration, FieldKey, FieldKind, FieldOwner, Lag, ListItem, Project, Resource, ResourceKind, Split, Task, TaskMode,
    Uid,
};
use scheduler::LevelOptions;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

pub(crate) fn command(app: &mut App, name: &str, args: &Value) -> Result<(String, Command)> {
    let (label, command) = build(app, name, args)?;
    Ok((label, tidy(command)))
}

/// A task that got shorter loses the splits that are now past the end of its work.
fn tidy(command: Command) -> Command {
    match command {
        Command::SetTask { mut task } => {
            task.trim_splits();
            Command::SetTask { task }
        }
        Command::SetTaskWork { mut task, assignments } => {
            task.trim_splits();
            Command::SetTaskWork { task, assignments }
        }
        Command::Batch { commands } => {
            Command::Batch { commands: commands.into_iter().map(tidy).collect() }
        }
        other => other,
    }
}

/// The task to split or join: one with work of its own.
fn splittable(p: &Project, uid: Uid) -> Result<&Task> {
    let index = p.index_of(uid).ok_or("that task does not exist")?;
    if p.is_summary(index) {
        return Err("a summary task is as long as its subtasks and cannot be split".into());
    }
    Ok(&p.tasks[index])
}

fn build(app: &mut App, name: &str, args: &Value) -> Result<(String, Command)> {
    let p = &mut app.project;
    let uids = || arg::<Vec<Uid>>(args, "uids");
    let done = |label: &str, c: Command| Ok((label.to_string(), c));
    match name {
        "setField" => {
            let (uid, field): (Uid, String) = (arg(args, "uid")?, arg(args, "field")?);
            let value = args.get("value").cloned().unwrap_or(Value::Null);
            done("Edit task", set_fields(p, uid, &[(field, value)])?)
        }
        "setFields" => {
            let fields: serde_json::Map<String, Value> = arg(args, "fields")?;
            let fields: Vec<_> = fields.into_iter().collect();
            let mut scratch = p.clone();
            let mut commands = vec![];
            for uid in arg::<Vec<Uid>>(args, "uids")? {
                let c = set_fields(&mut scratch, uid, &fields)?;
                c.clone().apply(&mut scratch)?;
                commands.push(c);
            }
            *p = keep_uids(p, scratch);
            // Fill Down and the like say what they are in the undo list.
            let label: Option<String> = arg(args, "label")?;
            done(label.as_deref().unwrap_or("Edit tasks"), Command::Batch { commands })
        }
        "addTask" => {
            let index = arg::<usize>(args, "index")?.min(p.tasks.len());
            let kind: String = arg::<Option<_>>(args, "kind")?.unwrap_or_default();
            let uid = p.alloc_uid();
            let title: Option<String> = arg(args, "name")?;
            let (title, minutes) = match kind.as_str() {
                "milestone" => (title.unwrap_or("<New Milestone>".into()), 0),
                "summary" => (title.unwrap_or("<New Summary Task>".into()), 480),
                _ => (title.unwrap_or("<New Task>".into()), 480),
            };
            let mut t = Task::new(uid, &title, Duration { minutes, ..Default::default() });
            t.duration.estimated = minutes > 0;
            // A new row joins the row it pushes down, or the one above at the end of the list.
            let near = p.tasks.get(index).or(p.tasks.last());
            t.outline_level = near.map_or(1, |n| n.outline_level);
            if let Some(level) = arg::<Option<u32>>(args, "level")? {
                t.outline_level = level.max(1);
            }
            if p.properties.new_tasks_manual {
                t.mode = TaskMode::Manual;
                t.manual_start = Some(p.properties.start);
            }
            if p.properties.schedule_from_finish {
                t.constraint = ConstraintType::Alap;
            }
            let mut tasks = vec![t];
            if kind == "summary" {
                let mut child = tasks[0].clone();
                child.uid = p.alloc_uid();
                child.name = "<New Task>".into();
                child.outline_level += 1;
                tasks.push(child);
            }
            done("Insert task", Command::InsertTasks { index, tasks })
        }
        "copyTasks" => {
            let index: usize = arg(args, "index")?;
            done("Paste", copy_tasks(p, &uids()?, index)?)
        }
        "deleteTasks" => done("Delete", Command::DeleteTasks { uids: uids()? }),
        "indent" => done("Indent", Command::Indent { uids: uids()? }),
        "outdent" => done("Outdent", Command::Outdent { uids: uids()? }),
        "moveTask" => {
            done("Move task", Command::MoveTask { uid: arg(args, "uid")?, to: arg(args, "to")? })
        }
        "moveTasks" => done("Move tasks", move_tasks(p, &uids()?, arg(args, "index")?)?),
        "collapse" => {
            let on: bool = arg(args, "on")?;
            let chosen: Option<Vec<Uid>> = arg(args, "uids")?;
            let commands = p
                .tasks
                .iter()
                .filter(|t| t.calc.summary && t.collapsed != on)
                .filter(|t| chosen.as_ref().is_none_or(|c| c.contains(&t.uid)))
                .map(|t| set_task(Task { collapsed: on, ..t.clone() }))
                .collect();
            done("Outline", Command::Batch { commands })
        }
        "link" => {
            let uids = uids()?;
            if uids.len() < 2 {
                return Err("select two or more tasks to link".into());
            }
            let commands = uids
                .windows(2)
                .map(|w| Command::SetLink { successor: w[1], link: Dependency::fs(w[0]) })
                .collect();
            done("Link tasks", Command::Batch { commands })
        }
        "unlink" => {
            let uids = uids()?;
            // One task: all its links. Several: the links among them.
            let gone = |a: Uid, b: Uid| match uids.as_slice() {
                [only] => a == *only || b == *only,
                many => many.contains(&a) && many.contains(&b),
            };
            let commands: Vec<Command> = p
                .tasks
                .iter()
                .flat_map(|t| t.predecessors.iter().map(move |d| (d.predecessor, t.uid)))
                .filter(|(a, b)| gone(*a, *b))
                .map(|(predecessor, successor)| Command::RemoveLink { predecessor, successor })
                .collect();
            if commands.is_empty() {
                return Err("those tasks are not linked".into());
            }
            done("Unlink tasks", Command::Batch { commands })
        }
        "setLink" => {
            let lag: Option<String> = arg(args, "lag")?;
            let link = Dependency {
                predecessor: arg(args, "predecessor")?,
                kind: arg::<Option<_>>(args, "kind")?.unwrap_or_default(),
                lag: Lag::parse(lag.as_deref().unwrap_or(""), &p.properties.time)?,
            };
            done("Link", Command::SetLink { successor: arg(args, "successor")?, link })
        }
        "removeLink" => done(
            "Remove link",
            Command::RemoveLink {
                predecessor: arg(args, "predecessor")?,
                successor: arg(args, "successor")?,
            },
        ),
        "markOnTrack" => {
            let status = App::status(p);
            let time = project_calendar(p);
            let mut commands = vec![];
            for i in leaves(p, &uids()?)? {
                let t = &p.tasks[i];
                let total = time.working_duration_between(t.calc.start, t.calc.finish);
                let percent = if status >= t.calc.finish {
                    100.0
                } else if status <= t.calc.start || total <= 0 {
                    0.0
                } else {
                    let spent = time.working_duration_between(t.calc.start, status);
                    (100.0 * spent as f64 / total as f64).round()
                };
                commands.push(set_task(progress(t, percent)));
            }
            done("Mark on track", Command::Batch { commands })
        }
        // The Move menu: the tasks begin so many working days later (or earlier, below zero),
        // as if that start had been typed. Of a task under way only the work that is left moves,
        // and never back past the work that is done. Summaries and finished tasks stay.
        "shiftTasks" => {
            let days: f64 = arg(args, "days")?;
            let minutes = (days * p.properties.time.minutes_per_day as f64).round() as i64;
            if minutes == 0 || !days.is_finite() {
                return Err("say how far to move the tasks".into());
            }
            let time = project_calendar(p);
            let mut scratch = p.clone();
            let mut commands = vec![];
            let later = |from: NaiveDateTime| {
                let to = time.add_working_duration(from, minutes);
                if minutes > 0 { time.next_work(to) } else { to }
            };
            for t in own_tasks(p, &uids()?)? {
                if t.percent_complete >= 100.0 || t.actual_finish.is_some() {
                    continue;
                }
                let c = if t.actual_start.is_some() || t.percent_complete > 0.0 {
                    let days = scheduler::stretches(p, t)?;
                    let worked: i64 = days.iter().filter(|d| d.done).map(|d| d.minutes).sum();
                    let stop = days.iter().filter(|d| d.done).map(|d| d.finish).max();
                    let next = days.iter().find(|d| !d.done).map(|d| d.start);
                    let (Some(stop), Some(next)) = (stop, next) else { continue };
                    let gap = scheduler::gap_between(p, t, stop, later(next).max(stop))?.max(0);
                    let mut splits: Vec<Split> = t.live_splits().filter(|x| x.after != worked).copied().collect();
                    if gap > 0 {
                        splits.push(Split::new(worked, gap));
                        splits.sort_by_key(|x| x.after);
                    }
                    if splits == t.live_splits().copied().collect::<Vec<_>>() {
                        continue;
                    }
                    Command::SetSplits { splits: vec![(t.uid, splits)] }
                } else {
                    let value = json!(later(t.calc.start).format("%Y-%m-%dT%H:%M").to_string());
                    set_field(&mut scratch, t.uid, "start", &value)?
                };
                c.clone().apply(&mut scratch)?;
                commands.push(c);
            }
            if commands.is_empty() {
                return Err("Nothing to move: summary tasks and finished work stay where they are.".into());
            }
            *p = keep_uids(p, scratch);
            done(if minutes > 0 { "Move task forward" } else { "Move task back" }, Command::Batch { commands })
        }
        // The Move menu, by the status date. `incomplete`: work that is not done and lies before
        // the status date goes on at the status date (a task that has not begun starts no earlier
        // than it; one under way is split). `completed`: work that is done but lies after the
        // status date is brought back to end at it, and the work that is left stays where it was.
        "moveToStatus" => {
            let part: String = arg(args, "part")?;
            let status = App::status(p);
            let time = project_calendar(p);
            let mut scratch = p.clone();
            let mut commands = vec![];
            for t in own_tasks(p, &uids()?)? {
                if t.percent_complete >= 100.0 || t.actual_finish.is_some() {
                    continue;
                }
                let days = scheduler::stretches(p, t)?;
                let worked: i64 = days.iter().filter(|d| d.done).map(|d| d.minutes).sum();
                let stop = days.iter().filter(|d| d.done).map(|d| d.finish).max();
                let c = match (part.as_str(), stop) {
                    ("incomplete", None) => {
                        let to = scheduler::next_work(p, t, status)?;
                        if t.calc.start >= to {
                            continue;
                        }
                        // The constraint date is the status date itself.
                        let value = json!(status.format("%Y-%m-%dT%H:%M").to_string());
                        set_field(&mut scratch, t.uid, "start", &value)?
                    }
                    ("incomplete", Some(stop)) => {
                        let next = days.iter().find(|d| !d.done).map(|d| d.start);
                        let resume = scheduler::next_work(p, t, status)?;
                        let gap = scheduler::gap_between(p, t, stop, resume)?;
                        if next.is_none_or(|n| n >= resume) || gap <= 0 {
                            continue;
                        }
                        let mut splits: Vec<Split> = t.live_splits().filter(|x| x.after != worked).copied().collect();
                        splits.push(Split::new(worked, gap));
                        splits.sort_by_key(|x| x.after);
                        Command::SetSplits { splits: vec![(t.uid, splits)] }
                    }
                    ("completed", Some(stop)) if stop > status => {
                        let mut moved = t.clone();
                        let end = time.prev_work(status);
                        moved.actual_start = Some(time.add_working_duration(end, -worked));
                        moved.splits = t.live_splits().filter(|x| x.after != worked).copied().collect();
                        if let Some(next) = days.iter().find(|d| !d.done).map(|d| d.start) {
                            let gap = scheduler::gap_between(p, &moved, end, next)?;
                            if gap > 0 {
                                moved.splits.push(Split::new(worked, gap));
                                moved.splits.sort_by_key(|x| x.after);
                            }
                        }
                        set_task(moved)
                    }
                    ("completed", _) => continue,
                    _ => return Err("part: 'incomplete' or 'completed'".into()),
                };
                c.clone().apply(&mut scratch)?;
                commands.push(c);
            }
            if commands.is_empty() {
                return Err(if part == "completed" {
                    "Nothing to move: no selected task has finished work after the status date.".into()
                } else {
                    "Nothing to move: no selected task has unfinished work before the status date.".into()
                });
            }
            *p = keep_uids(p, scratch);
            let label = if part == "completed" { "Move completed parts to status date" } else { "Move incomplete parts to status date" };
            done(label, Command::Batch { commands })
        }
        "moveProject" => {
            let start = date_value(p, args.get("start").unwrap_or(&Value::Null), Edge::Start)?
                .ok_or("choose a start date")?;
            let days = (start.date() - p.properties.start.date()).num_days();
            let shift = |d: Option<NaiveDateTime>| d.map(|d| d + Span::days(days));
            let mut commands = vec![Command::SetProperties {
                properties: Box::new(Properties {
                    start,
                    finish: shift(p.properties.finish),
                    ..p.properties.clone()
                }),
            }];
            for t in &p.tasks {
                let mut t = t.clone();
                t.constraint_date = shift(t.constraint_date);
                t.deadline = shift(t.deadline);
                t.manual_start = shift(t.manual_start);
                t.manual_finish = shift(t.manual_finish);
                commands.push(set_task(t));
            }
            done("Move project", Command::Batch { commands })
        }

        "setResourceField" => {
            let field: String = arg(args, "field")?;
            let value = args.get("value").cloned().unwrap_or(Value::Null);
            let mut r = match arg::<Option<Uid>>(args, "uid")? {
                Some(uid) => p.resource(uid).ok_or("that resource does not exist")?.clone(),
                None => Resource::new(p.alloc_uid(), "New Resource", ResourceKind::Work),
            };
            set_resource_field(p, &mut r, &field, &value)?;
            done("Edit resource", Command::PutResource { resource: Box::new(r) })
        }
        "putResource" => {
            let mut resource: Box<Resource> = arg(args, "resource")?;
            // Custom fields arrive as they were typed.
            let typed: Option<serde_json::Map<String, Value>> = arg(args, "custom")?;
            for (field, value) in typed.unwrap_or_default() {
                let key: FieldKey = field.parse()?;
                custom::put(&mut resource.custom, key, custom_value(p, FieldOwner::Resource, key, &value, true)?);
            }
            done("Edit resource", Command::PutResource { resource })
        }
        "setCustomFields" => {
            let fields: Vec<FieldChange> = arg(args, "fields")?;
            let mut properties = p.properties.clone();
            let mut commands = vec![];
            // A formula writes its values over what the fields held. Taking the change back has
            // to bring those back, so the holders are kept as they are now.
            // The same goes for a roll-up, which writes over what summary tasks held.
            let formula_of = |p: &Project, c: &FieldChange| {
                let f = p.custom_field(c.owner, c.key);
                (f.and_then(|f| f.formula.clone()), f.and_then(|f| f.rollup))
            };
            let before: Vec<_> = fields.iter().map(|c| formula_of(p, c)).collect();
            for c in &fields {
                let (owner, key) = (c.owner, c.key);
                let old = properties.custom_fields.iter().position(|f| f.owner == owner && f.key == key);
                let mut field = match old {
                    Some(i) => properties.custom_fields.remove(i),
                    None => CustomField::named(owner, key, ""),
                };
                if let Some(name) = &c.name {
                    // No name, or the name it has anyway, takes the plan's own name away.
                    let name = name.trim();
                    field.name = if name == key.label() { String::new() } else { name.to_string() };
                    let same = |other: &str| other.to_lowercase() == name.to_lowercase();
                    let taken = properties.custom_fields.iter().any(|f| f.owner == owner && same(&f.name))
                        || FieldKey::all().any(|k| same(&k.label()));
                    if !field.name.is_empty() && taken {
                        return Err(format!("there is already a field called '{name}'").into());
                    }
                }
                if let Some(formula) = &c.formula {
                    let formula = formula.as_deref().map(str::trim).filter(|f| !f.is_empty());
                    field.formula = formula.map(str::to_string);
                    if formula.is_some() {
                        field.list.clear();
                        field.allow_other = false;
                    }
                }
                if let Some(on) = c.summary_formula {
                    field.summary_formula = on;
                }
                if let Some(how) = &c.rollup {
                    field.rollup = match how.as_str() {
                        "" => None,
                        name => {
                            let how: core_model::Rollup = serde_json::from_value(Value::String(name.into()))
                                .map_err(|_| format!("'{name}' is no way to roll a field up"))?;
                            if owner != FieldOwner::Task || !how.fits(key.kind) {
                                return Err(format!("{} cannot be rolled up to summary tasks that way", key.label()).into());
                            }
                            Some(how)
                        }
                    };
                }
                if let Some(rules) = &c.indicators {
                    if rules.len() > 20 {
                        return Err("a field has at most 20 graphical indicators".into());
                    }
                    field.indicators.clear();
                    for r in rules {
                        if !core_model::INDICATOR_IMAGES.contains(&r.image.as_str()) {
                            return Err(format!("choose a picture for every indicator of {}", key.label()).into());
                        }
                        if r.test.of_text() && key.kind != FieldKind::Text {
                            return Err(format!("only a text can be tested for what it contains, and {} is none", key.label()).into());
                        }
                        let mut values = vec![];
                        for v in r.values.iter().take(r.test.takes()) {
                            let given = !v.is_null() && v.as_str().is_none_or(|s| !s.trim().is_empty());
                            // A nought and a No are values to test against, though a field does not keep them.
                            let nought = match key.kind {
                                FieldKind::Number | FieldKind::Cost => Some(CustomValue::Number(0.0)),
                                FieldKind::Flag => Some(CustomValue::Flag(false)),
                                _ => None,
                            };
                            values.extend(custom_value(p, owner, key, v, false)?.or(nought.filter(|_| given)));
                        }
                        if values.len() != r.test.takes() {
                            return Err(format!("say what value each indicator of {} tests for", key.label()).into());
                        }
                        field.indicators.push(core_model::Indicator { test: r.test, values, image: r.image.clone() });
                    }
                }
                // Summary tasks use the formula or a roll-up, not both: the one given last wins.
                if field.rollup.is_some() && c.rollup.is_some() {
                    field.summary_formula = false;
                } else if field.summary_formula {
                    field.rollup = None;
                }
                if let Some(list) = &c.list {
                    field.list.clear();
                    for item in list {
                        let Some(value) = custom_value(p, owner, key, &item.value, false)? else { continue };
                        if !field.list.iter().any(|i| custom::same(&i.value, &value)) {
                            field.list.push(ListItem { value, description: item.description.trim().to_string() });
                        }
                    }
                    if !field.list.is_empty() {
                        field.formula = None;
                    }
                }
                if let Some(on) = c.allow_other {
                    field.allow_other = on;
                }
                if field.formula.is_none() {
                    field.summary_formula = false;
                }
                if field.list.is_empty() {
                    field.allow_other = false;
                }
                if !field.is_plain() {
                    properties.custom_fields.push(field);
                }
            }
            properties.custom_fields.sort_by_key(|f| (f.owner, f.key));
            // A formula that reads a field by a name that has now changed reads it by the new one.
            let mut scratch = p.clone();
            scratch.properties = properties.clone();
            let renamed: Vec<(FieldOwner, String, String)> = fields
                .iter()
                .map(|c| (c.owner, p.field_name(c.owner, c.key), scratch.field_name(c.owner, c.key), c.key.label()))
                .filter(|(_, old, new, label)| old != new && old != label)
                .map(|(owner, old, new, _)| (owner, old, new))
                .collect();
            for f in &mut properties.custom_fields {
                let Some(formula) = &f.formula else { continue };
                let new_name = |name: &str| {
                    let hit = renamed.iter().find(|(o, old, _)| *o == f.owner && scheduler::formula::same_name(old, name));
                    Some(hit.map_or_else(|| name.to_string(), |(_, _, new)| new.clone()))
                };
                f.formula = scheduler::formula::rename_fields(formula, new_name);
            }
            scratch.properties = properties.clone();
            // Every formula is checked against the fields as they will be: a change to one field
            // can break the formula of another.
            // The fields that were changed first, so that the message names one of them.
            let touched = |f: &&CustomField| fields.iter().any(|c| c.owner == f.owner && c.key == f.key);
            let all = &scratch.properties.custom_fields;
            for f in all.iter().filter(touched).chain(all.iter().filter(|f| !touched(f))) {
                if let Some(formula) = &f.formula {
                    scheduler::formula::check(&scratch, f.owner, f.key, formula)
                        .map_err(|e| format!("the formula of {}: {e}", scratch.field_name(f.owner, f.key)))?;
                }
            }
            for c in &fields {
                let Some(f) = scratch.custom_field(c.owner, c.key) else { continue };
                // A list that now rules values out empties the fields that hold one of them.
                if !f.list.is_empty() && !f.allow_other {
                    match f.owner {
                        FieldOwner::Task => {
                            for t in p.tasks.iter().filter(|t| t.custom.get(&f.key).is_some_and(|v| !f.allows(v))) {
                                let mut t = t.clone();
                                t.custom.remove(&f.key);
                                commands.push(set_task(t));
                            }
                        }
                        FieldOwner::Resource => {
                            for r in p.resources.iter().filter(|r| r.custom.get(&f.key).is_some_and(|v| !f.allows(v))) {
                                let mut r = r.clone();
                                r.custom.remove(&f.key);
                                commands.push(Command::PutResource { resource: Box::new(r) });
                            }
                        }
                    }
                }
            }
            let changed = |owner| {
                fields.iter().zip(&before).any(|(c, old)| c.owner == owner && formula_of(&scratch, c) != *old)
            };
            let mut kept = core_model::command::Snapshot::default();
            if changed(FieldOwner::Task) {
                kept.tasks = Some(p.tasks.clone());
            }
            if changed(FieldOwner::Resource) {
                kept.resources = Some(p.resources.clone());
            }
            if kept.tasks.is_some() || kept.resources.is_some() {
                commands.insert(0, Command::Restore { snapshot: Box::new(kept) });
            }
            commands.push(Command::SetProperties { properties: Box::new(properties) });
            done("Custom fields", if commands.len() == 1 { commands.remove(0) } else { Command::Batch { commands } })
        }
        "deleteResource" => {
            done("Delete resource", Command::DeleteResource { uid: arg(args, "uid")? })
        }
        "assign" => {
            let (task, resource): (Uid, Uid) = (arg(args, "task")?, arg(args, "resource")?);
            let units: f64 = arg::<Option<_>>(args, "units")?.unwrap_or(1.0);
            let a = Assignment::new(p.alloc_uid(), task, resource, units);
            done("Assign resource", work(p, task, WorkEdit::Add(Box::new(a)))?)
        }
        "unassign" => {
            let uid: Uid = arg(args, "uid")?;
            let task = assignment(p, uid)?.task_uid;
            done("Remove assignment", work(p, task, WorkEdit::Remove(uid))?)
        }
        "reassign" => {
            let task: Uid = arg(args, "task")?;
            let (from, to): (Option<Uid>, Option<Uid>) = (arg(args, "from")?, arg(args, "to")?);
            let date = args.get("date").filter(|d| !d.is_null());
            let label = if from == to { "Move task" } else { "Reassign task" };
            // `true`, or the leveling options to make room with.
            let level = match args.get("level") {
                None | Some(Value::Null | Value::Bool(false)) => None,
                Some(Value::Bool(true)) => Some(LevelOptions::default()),
                Some(_) => Some(arg::<LevelOptions>(args, "level")?),
            };
            done(label, reassign(p, task, from, to, date, level)?)
        }
        "setAssignment" => {
            let uid: Uid = arg(args, "uid")?;
            let a = assignment(p, uid)?.clone();
            let value = args.get("value").cloned().unwrap_or(Value::Null);
            let c = match arg::<String>(args, "field")?.as_str() {
                "units" => work(p, a.task_uid, WorkEdit::Units(uid, units(&value)?))?,
                "contour" => {
                    let contour = serde_json::from_value(value).map_err(|_| "no such work contour")?;
                    if contour == a.contour {
                        return Err("Nothing changed.".into());
                    }
                    work(p, a.task_uid, WorkEdit::Contour(uid, contour))?
                }
                "work" => {
                    let minutes = hours(p, &value)?;
                    work(p, a.task_uid, WorkEdit::AssignmentWork(uid, minutes))?
                }
                "overtimeWork" => {
                    let minutes = hours(p, &value)?;
                    if minutes == a.overtime_work {
                        return Err("Nothing changed.".into());
                    }
                    work(p, a.task_uid, WorkEdit::Overtime(uid, minutes))?
                }
                field => {
                    let mut list: Vec<Assignment> = p.assignments_of(a.task_uid).cloned().collect();
                    let slot = list.iter_mut().find(|x| x.uid == uid).ok_or("no assignment")?;
                    match field {
                        "costAmount" => slot.cost_amount = number(&value)?.max(0.0),
                        "rateTable" => slot.rate_table = parse::<u8>(&value)?.min(4),
                        _ => return Err(format!("'{field}' cannot be edited").into()),
                    }
                    let task = p.task(a.task_uid).ok_or("no task")?.clone();
                    Command::SetTaskWork { task: Box::new(task), assignments: list }
                }
            };
            done("Edit assignment", c)
        }

        "newCalendar" => {
            let uid = p.alloc_uid();
            let title: String = arg(args, "name")?;
            let calendar = match arg::<Option<Uid>>(args, "copyOf")? {
                Some(from) => {
                    let c = p.calendar(from).ok_or("that calendar does not exist")?;
                    Calendar { uid, name: title, ..c.clone() }
                }
                None => match arg::<Option<Uid>>(args, "base")? {
                    Some(base) => Calendar::derived(uid, &title, base),
                    None => Calendar { name: title, ..Calendar::standard(uid) },
                },
            };
            done("New calendar", Command::PutCalendar { calendar: Box::new(calendar) })
        }
        "putCalendar" => {
            done("Change working time", Command::PutCalendar { calendar: arg(args, "calendar")? })
        }
        "deleteCalendar" => {
            done("Delete calendar", Command::DeleteCalendar { uid: arg(args, "uid")? })
        }
        "setProperties" => {
            let mut now = json!(p.properties);
            let new: serde_json::Map<String, Value> = arg(args, "properties")?;
            for (k, v) in new {
                let edge = if k == "start" { Edge::Start } else { Edge::Finish };
                now[&k] = match k.as_str() {
                    "start" | "finish" | "statusDate" => json!(date_value(p, &v, edge)?),
                    _ => v,
                };
            }
            let properties: Properties = serde_json::from_value(now)?;
            done("Project information", Command::SetProperties { properties: Box::new(properties) })
        }
        // The Text Styles, Bar Styles, Gridlines and Layout windows: each of `text`, `bars`,
        // `gridlines` and `layout` replaces what is there.
        "setStyles" => {
            let mut styles = p.properties.styles.clone();
            let text: Option<_> = arg(args, "text")?;
            let bars: Option<_> = arg(args, "bars")?;
            let gridlines: Option<_> = arg(args, "gridlines")?;
            let layout: Option<_> = arg(args, "layout")?;
            let label = match (&text, &bars, &gridlines) {
                (Some(_), ..) => "Text styles",
                (_, Some(_), _) => "Bar styles",
                (_, _, Some(_)) => "Gridlines",
                _ => "Layout",
            };
            if let Some(gridlines) = gridlines {
                styles.gridlines = gridlines;
            }
            if let Some(layout) = layout {
                styles.layout = layout;
            }
            if let Some(text) = text {
                styles.text = text;
            }
            if let Some(bars) = bars {
                styles.bars = bars;
            }
            let styles = styles.checked()?;
            if styles == p.properties.styles {
                return Err("Nothing changed.".into());
            }
            let properties = Properties { styles, ..p.properties.clone() };
            done(label, Command::SetProperties { properties: Box::new(properties) })
        }
        // The reports of the user's own: the whole list replaces what is there.
        "setReports" => {
            let reports = core_model::report::checked(arg(args, "reports")?)?;
            if reports == p.properties.reports {
                return Err("Nothing changed.".into());
            }
            let properties = Properties { reports, ..p.properties.clone() };
            done("Reports", Command::SetProperties { properties: Box::new(properties) })
        }
        // The macros recorded in the plan: the whole list replaces what is there.
        "setMacros" => {
            let macros = core_model::macros::checked(arg(args, "macros")?)?;
            if macros == p.properties.macros {
                return Err("Nothing changed.".into());
            }
            let properties = Properties { macros, ..p.properties.clone() };
            done("Macros", Command::SetProperties { properties: Box::new(properties) })
        }
        // The WBS code mask: what every code begins with and how each level counts; none takes it away.
        "setWbsCode" => {
            let code = arg::<Option<core_model::WbsCode>>(args, "code")?.map(core_model::WbsCode::checked).transpose()?;
            if code == p.properties.wbs_code {
                return Err("Nothing changed.".into());
            }
            let properties = Properties { wbs_code: code, ..p.properties.clone() };
            done("Define WBS code", Command::SetProperties { properties: Box::new(properties) })
        }
        // The drawings on the chart: the whole list replaces what is there.
        "setDrawings" => {
            let drawings = core_model::drawing::checked(arg(args, "drawings")?)?;
            // One that is newly fixed to a task needs that task; one whose task has since been
            // deleted stays as it is, to come back when the deleting is undone.
            if drawings.iter().any(|d| !p.properties.drawings.contains(d) && d.task.is_some_and(|uid| p.task(uid).is_none())) {
                return Err("A drawing can only be fixed to a task of this plan.".into());
            }
            if drawings == p.properties.drawings {
                return Err("Nothing changed.".into());
            }
            let label = match drawings.len().cmp(&p.properties.drawings.len()) {
                std::cmp::Ordering::Greater => "Draw",
                std::cmp::Ordering::Less => "Delete drawing",
                std::cmp::Ordering::Equal => "Change drawing",
            };
            let properties = Properties { drawings, ..p.properties.clone() };
            done(label, Command::SetProperties { properties: Box::new(properties) })
        }
        "setBaseline" => done(
            "Set baseline",
            Command::SetBaseline { number: arg(args, "number")?, uids: arg(args, "uids")? },
        ),
        "clearBaseline" => done(
            "Clear baseline",
            Command::ClearBaseline { number: arg(args, "number")?, uids: arg(args, "uids")? },
        ),
        // Work stops at `at` and goes on at `resume`. A day alone means the end of that day for
        // the stop and its beginning for going on.
        "splitTask" => {
            let uid: Uid = arg(args, "uid")?;
            let t = splittable(p, uid)?;
            let none = Value::Null;
            let at = date_value(p, args.get("at").unwrap_or(&none), Edge::Finish)?
                .ok_or("choose the date work stops")?;
            let resume = date_value(p, args.get("resume").unwrap_or(&none), Edge::Start)?
                .ok_or("choose the date work goes on")?;
            let after = scheduler::worked_before(p, t, at)?;
            if after <= 0 {
                return Err(format!("'{}' has not begun by then", t.name).into());
            }
            if after >= t.duration.minutes {
                return Err(format!("'{}' is finished by then", t.name).into());
            }
            // Work stops at that moment, or where the part before it ended.
            let stop = t.parts().iter().map(|x| x.finish).filter(|f| *f <= at).max().unwrap_or(at);
            let stop = if t.parts().iter().any(|x| x.start < at && at < x.finish) { at } else { stop };
            let gap = scheduler::gap_between(p, t, stop, resume)?;
            if gap <= 0 {
                return Err("work has to go on later than it stops".into());
            }
            let mut splits: Vec<Split> = t.live_splits().filter(|s| s.after != after).copied().collect();
            splits.push(Split::new(after, gap));
            splits.sort_by_key(|s| s.after);
            done("Split task", Command::SetSplits { splits: vec![(uid, splits)] })
        }
        // Part `part` (the second part is 1) starts on `date` instead; at or before the end of the
        // part before it, the two become one.
        "moveSplit" => {
            let (uid, part): (Uid, usize) = (arg(args, "uid")?, arg(args, "part")?);
            let t = splittable(p, uid)?;
            let none = Value::Null;
            let date = date_value(p, args.get("date").unwrap_or(&none), Edge::Start)?
                .ok_or("choose a date")?;
            let (parts, mut splits) = (t.parts(), t.live_splits().copied().collect::<Vec<_>>());
            if part == 0 || part >= parts.len() || part > splits.len() {
                return Err("that part does not exist".into());
            }
            let gap = scheduler::gap_between(p, t, parts[part - 1].finish, date)?;
            if gap > 0 {
                splits[part - 1] = Split::new(splits[part - 1].after, gap);
            } else {
                splits.remove(part - 1);
            }
            done("Move part", Command::SetSplits { splits: vec![(uid, splits)] })
        }
        // Takes the break before part `part` away, or every break.
        "joinTask" => {
            let uid: Uid = arg(args, "uid")?;
            let t = splittable(p, uid)?;
            let mut splits: Vec<Split> = t.live_splits().copied().collect();
            match arg::<Option<usize>>(args, "part")? {
                Some(part) if part >= 1 && part <= splits.len() => {
                    splits.remove(part - 1);
                }
                Some(_) => return Err("that part does not exist".into()),
                None => splits.clear(),
            }
            done("Join task", Command::SetSplits { splits: vec![(uid, splits)] })
        }
        _ => Err(format!("unknown command '{name}'").into()),
    }
}

/// `old` with the uid counter of `scratch`, so uids used by prepared commands stay taken.
fn keep_uids(old: &Project, mut scratch: Project) -> Project {
    scratch.properties.clone_from(&old.properties);
    scratch.calendars.clone_from(&old.calendars);
    scratch.tasks.clone_from(&old.tasks);
    scratch.resources.clone_from(&old.resources);
    scratch.assignments.clone_from(&old.assignments);
    scratch
}

fn set_task(t: Task) -> Command {
    Command::SetTask { task: Box::new(t) }
}

fn assignment(p: &Project, uid: Uid) -> Result<&Assignment> {
    Ok(p.assignments.iter().find(|a| a.uid == uid).ok_or("that assignment does not exist")?)
}

fn work(p: &Project, task: Uid, edit: WorkEdit) -> Result<Command> {
    if p.index_of(task).is_some_and(|i| p.is_summary(i)) && !matches!(edit, WorkEdit::Remove(_)) {
        return Err("assign resources to the subtasks, not to the summary task".into());
    }
    let (task, assignments) = workrules::apply(p, task, edit)?;
    Ok(Command::SetTaskWork { task: Box::new(task), assignments })
}

/// What dragging a task in the Team Planner does: it goes from one person (or from nobody) to
/// another (or to nobody), and to a new start when a date comes with it.
fn reassign(
    p: &mut Project,
    task: Uid,
    from: Option<Uid>,
    to: Option<Uid>,
    date: Option<&Value>,
    level: Option<LevelOptions>,
) -> Result<Command> {
    let index = p.index_of(task).ok_or("that task does not exist")?;
    if p.is_summary(index) {
        return Err("assign resources to the subtasks, not to the summary task".into());
    }
    let held = |p: &Project, who: Uid| p.assignments_of(task).find(|a| a.resource_uid == who).cloned();
    let mut scratch = p.clone();
    let mut commands = vec![];
    if from != to {
        if let Some(who) = to {
            let r = p.resource(who).ok_or("that resource does not exist")?;
            if !r.is_work() {
                return Err("only people and equipment do tasks; materials and costs are assigned in the task's information".into());
            }
            if held(p, who).is_some() {
                return Err(format!("{} is already assigned to this task", r.name).into());
            }
        }
        let old = match from {
            Some(who) => Some(held(p, who).ok_or("that assignment does not exist")?),
            None => None,
        };
        let c = match (old, to) {
            (Some(a), None) => work(p, task, WorkEdit::Remove(a.uid))?,
            (None, Some(who)) => {
                let a = Assignment::new(scratch.alloc_uid(), task, who, 1.0);
                work(p, task, WorkEdit::Add(Box::new(a)))?
            }
            // The work, the units and the length of the task stay; only who does it changes.
            (Some(a), Some(who)) => {
                let mut list: Vec<Assignment> = p.assignments_of(task).cloned().collect();
                for slot in list.iter_mut().filter(|x| x.uid == a.uid) {
                    slot.resource_uid = who;
                }
                Command::SetTaskWork { task: Box::new(p.tasks[index].clone()), assignments: list }
            }
            (None, None) => unreachable!("from and to differ"),
        };
        c.clone().apply(&mut scratch)?;
        commands.push(c);
    }
    if let Some(date) = date {
        let c = set_field(&mut scratch, task, "start", date)?;
        c.clone().apply(&mut scratch)?;
        commands.push(c);
    }
    // Asked to keep people free of too much work: the whole plan is leveled afresh after the
    // move, as Microsoft Project does it, so the task that begins later waits, moved or not.
    if let (Some(asked), false) = (level, commands.is_empty()) {
        let options = LevelOptions {
            resources: None,
            tasks: None,
            clear_first: true,
            from: None,
            to: None,
            ..asked
        };
        let made = scheduler::level(&scratch, &options)?;
        if !made.delays.is_empty() {
            commands.push(Command::SetLevelingDelays { delays: made.delays });
        }
        if !made.splits.is_empty() {
            commands.push(Command::SetSplits { splits: made.splits });
        }
        if !made.assignment_delays.is_empty() {
            commands.push(Command::SetAssignmentDelays { delays: made.assignment_delays });
        }
    }
    *p = keep_uids(p, scratch);
    match commands.len() {
        0 => Err("the task is already there".into()),
        1 => Ok(commands.remove(0)),
        _ => Ok(Command::Batch { commands }),
    }
}

/// Checks what a leveling is limited to and gives the name of the step.
pub(crate) fn level_scope(p: &Project, options: &LevelOptions) -> Result<&'static str> {
    if let Some(people) = &options.resources {
        for who in people {
            if !p.resource(*who).ok_or("that resource does not exist")?.is_work() {
                return Err("only people and equipment can have too much work".into());
            }
        }
    }
    if let Some(tasks) = &options.tasks {
        for uid in tasks {
            p.index_of(*uid).ok_or("that task does not exist")?;
        }
        if tasks.len() < 2 {
            return Err("select two or more tasks: Level Selection levels them among themselves".into());
        }
    }
    Ok(match (&options.tasks, &options.resources) {
        (Some(_), _) => "Level selection",
        (None, Some(_)) => "Level resource",
        (None, None) => "Level resources",
    })
}

/// The tasks named and every task under them.
pub(crate) fn with_subtasks(p: &Project, uids: &[Uid]) -> Result<Vec<Uid>> {
    let mut out = vec![];
    for uid in uids {
        let i = p.index_of(*uid).ok_or("that task does not exist")?;
        let level = p.tasks[i].outline_level;
        out.push(*uid);
        out.extend(p.tasks[i + 1..].iter().take_while(|t| t.outline_level > level).map(|t| t.uid));
    }
    Ok(out)
}

/// The non-summary tasks among `uids` and under them.
fn leaves(p: &Project, uids: &[Uid]) -> Result<Vec<usize>> {
    let mut out = vec![];
    for uid in uids {
        let i = p.index_of(*uid).ok_or("that task does not exist")?;
        out.extend(p.subtree(i).filter(|k| !p.is_summary(*k)));
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// Moves the chosen rows, with what is under them, in front of the row at `index`.
fn move_tasks(p: &Project, uids: &[Uid], index: usize) -> Result<Command> {
    let mut rows = vec![];
    for uid in uids {
        rows.push(p.index_of(*uid).ok_or("that task does not exist")?);
    }
    rows.sort_unstable();
    let mut blocks: Vec<std::ops::Range<usize>> = vec![];
    for r in rows {
        if blocks.last().is_none_or(|b| r >= b.end) {
            blocks.push(p.subtree(r));
        }
    }
    // The first row from `index` on that stays put marks the place.
    let anchor = (index..p.tasks.len())
        .find(|i| !blocks.iter().any(|b| b.contains(i)))
        .map(|i| p.tasks[i].uid);
    let mut scratch = p.clone();
    let mut commands = vec![];
    for b in blocks {
        let uid = p.tasks[b.start].uid;
        let to = anchor.and_then(|a| scratch.index_of(a)).unwrap_or(scratch.tasks.len());
        let from = scratch.index_of(uid).ok_or("that task does not exist")?;
        if scratch.subtree(from).end == to {
            continue;
        }
        let c = Command::MoveTask { uid, to };
        c.clone().apply(&mut scratch)?;
        commands.push(c);
    }
    if commands.is_empty() {
        return Err("the tasks are already there".into());
    }
    Ok(Command::Batch { commands })
}

fn copy_tasks(p: &mut Project, uids: &[Uid], index: usize) -> Result<Command> {
    let mut rows = vec![];
    for uid in uids {
        rows.extend(p.subtree(p.index_of(*uid).ok_or("that task does not exist")?));
    }
    rows.sort_unstable();
    rows.dedup();
    let Some(top) = rows.iter().map(|&i| p.tasks[i].outline_level).min() else {
        return Err("nothing to copy".into());
    };
    let index = index.min(p.tasks.len());
    let level = p.tasks.get(index).or(p.tasks.last()).map_or(1, |t| t.outline_level);
    let fresh: Vec<(Uid, Uid)> =
        rows.iter().map(|&i| (p.tasks[i].uid, p.alloc_uid())).collect();
    let new = |old: Uid| fresh.iter().find(|(a, _)| *a == old).map(|(_, b)| *b);
    let mut tasks = vec![];
    let mut work = vec![];
    for (&i, (old, uid)) in rows.iter().zip(&fresh) {
        let mut t = p.tasks[i].clone();
        t.uid = *uid;
        t.outline_level = t.outline_level - top + level;
        t.baselines.clear();
        // Links inside the copied block come along; links to other tasks do not.
        t.predecessors.retain_mut(|d| match new(d.predecessor) {
            Some(n) => {
                d.predecessor = n;
                true
            }
            None => false,
        });
        let own: Vec<Assignment> = p.assignments_of(*old).cloned().collect();
        let list: Vec<Assignment> = own
            .into_iter()
            .map(|a| Assignment { uid: p.alloc_uid(), task_uid: *uid, baselines: vec![], ..a })
            .collect();
        if !list.is_empty() {
            work.push(Command::SetTaskWork { task: Box::new(t.clone()), assignments: list });
        }
        tasks.push(t);
    }
    let mut commands = vec![Command::InsertTasks { index, tasks }];
    commands.extend(work);
    Ok(Command::Batch { commands })
}

/// Sets % complete together with the actual dates it implies.
fn progress(t: &Task, percent: f64) -> Task {
    let mut t = t.clone();
    t.percent_complete = percent;
    if percent <= 0.0 {
        t.actual_start = None;
        t.actual_finish = None;
    } else {
        t.actual_start.get_or_insert(t.calc.start);
        t.actual_finish = (percent >= 100.0).then_some(t.actual_finish.unwrap_or(t.calc.finish));
    }
    t
}

/// The selected tasks that are not summaries, in list order: the Move menu leaves a summary alone.
fn own_tasks<'a>(p: &'a Project, uids: &[Uid]) -> Result<Vec<&'a Task>> {
    for uid in uids {
        p.task(*uid).ok_or_else(|| format!("no task {uid}"))?;
    }
    Ok(p.tasks.iter().filter(|t| uids.contains(&t.uid) && !t.calc.summary && t.uid != 0).collect())
}

#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Start,
    Finish,
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    }
}

fn number(v: &Value) -> Result<f64> {
    let t = text(v);
    let clean: String = t.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-')).collect();
    // An amount in brackets is a negative one, as the sheet writes it: ($410.00).
    let bracketed = t.trim().starts_with('(') && t.trim().ends_with(')');
    clean
        .parse::<f64>()
        .ok()
        .map(|n| if bracketed { -n.abs() } else { n })
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("'{t}' is not a number").into())
}

fn percent(v: &Value) -> Result<f64> {
    let n = number(v)?;
    if (0.0..=100.0).contains(&n) {
        Ok(n)
    } else {
        Err("percent complete must be between 0 and 100".into())
    }
}

/// `50%`, `50` and `0.5` typed as a number of people all mean what they look like: a value with a
/// percent sign, or above 10, is a percentage.
fn units(v: &Value) -> Result<f64> {
    let n = number(v)?;
    let n = if text(v).ends_with('%') || n > 10.0 { n / 100.0 } else { n };
    if n < 0.0 {
        return Err("units must be zero or more".into());
    }
    Ok(n)
}

/// Work: a bare number is hours.
fn hours(p: &Project, v: &Value) -> Result<i64> {
    let t = text(v);
    let t = if t.parse::<f64>().is_ok() { format!("{t}h") } else { t };
    Ok(Duration::parse(&t, &p.properties.time)?.minutes)
}

fn parse<T: DeserializeOwned>(v: &Value) -> Result<T> {
    Ok(serde_json::from_value(v.clone())?)
}

/// Reads a typed date: `2026-12-22`, `22-12-26`, `22/12/2026`, each with an optional time and an
/// optional weekday in front. Blank and `NA` mean no date. A date without a time gets the first
/// or last working moment of that day.
fn date_value(p: &Project, v: &Value, edge: Edge) -> Result<Option<NaiveDateTime>> {
    let raw = text(v);
    if raw.is_empty() || raw.eq_ignore_ascii_case("na") {
        return Ok(None);
    }
    let bad = || crate::AppError::Message(format!("'{raw}' is not a date (use 22-12-26)"));
    let t = raw.trim_start_matches(|c: char| c.is_alphabetic() || c == ' ' || c == ',');
    let (day, clock) = match t.split_once(['T', ' ']) {
        Some((d, c)) => (d, Some(c.trim())),
        None => (t, None),
    };
    let parts: Vec<i32> =
        day.split(['-', '/', '.']).map(|x| x.parse().map_err(|_| bad())).collect::<Result<_>>()?;
    let (y, m, d) = match parts[..] {
        [y, m, d] if y > 31 => (y, m, d),
        [d, m, y] => (if y < 100 { 2000 + y } else { y }, m, d),
        [d, m] => (p.properties.start.year(), m, d),
        _ => return Err(bad()),
    };
    if !(1900..=2200).contains(&y) {
        return Err(bad());
    }
    let date = u32::try_from(m)
        .ok()
        .zip(u32::try_from(d).ok())
        .and_then(|(m, d)| NaiveDate::from_ymd_opt(y, m, d))
        .ok_or_else(bad)?;
    let time = match clock {
        Some(c) if !c.is_empty() => Some(
            NaiveTime::parse_from_str(c, "%H:%M")
                .or_else(|_| NaiveTime::parse_from_str(c, "%H:%M:%S"))
                .map_err(|_| bad())?,
        ),
        _ => None,
    };
    Ok(Some(match time {
        Some(t) => date.and_time(t),
        None => {
            let shifts = project_calendar(p).shifts(date);
            let minute = match edge {
                Edge::Start => shifts.first().map_or(480, |s| s.start),
                Edge::Finish => shifts.last().map_or(1020, |s| s.end),
            };
            date.and_time(NaiveTime::MIN) + Span::minutes(i64::from(minute))
        }
    }))
}

/// Reads what was typed into a custom field; nothing typed empties it. Yes and No for a flag, a
/// length such as `3d` for a duration, a date as anywhere else.
/// A formula's field takes nothing typed, and a field with a list only what its list allows
/// (`ruled`: off while the list itself is being written).
fn custom_value(p: &Project, owner: FieldOwner, key: FieldKey, value: &Value, ruled: bool) -> Result<Option<CustomValue>> {
    let field = p.custom_field(owner, key).filter(|_| ruled);
    if field.is_some_and(|f| f.formula.is_some()) {
        return Err(format!("{} is worked out by a formula and cannot be typed in", p.field_name(owner, key)).into());
    }
    let value = typed_value(p, key, value)?;
    if let (Some(f), Some(v)) = (field, &value) {
        // The list's own spelling is kept.
        if let Some(item) = f.list.iter().find(|i| custom::same(&i.value, v)) {
            return Ok(Some(item.value.clone()));
        }
        if !f.allows(v) {
            return Err(format!("{} takes only the values of its list", p.field_name(owner, key)).into());
        }
    }
    Ok(value)
}

fn typed_value(p: &Project, key: FieldKey, value: &Value) -> Result<Option<CustomValue>> {
    let typed = text(value);
    if typed.is_empty() {
        return Ok(None);
    }
    let date = |edge| date_value(p, value, edge).map(|d| d.map(CustomValue::Date));
    Ok(Some(match key.kind {
        FieldKind::Text => CustomValue::Text(typed),
        FieldKind::Number | FieldKind::Cost => CustomValue::Number(number(value)?),
        FieldKind::Flag => CustomValue::Flag(match typed.to_lowercase().as_str() {
            "yes" | "y" | "true" | "1" => true,
            "no" | "n" | "false" | "0" => false,
            _ => return Err(format!("'{typed}' is not Yes or No").into()),
        }),
        FieldKind::Duration => {
            let length = Duration::parse(&typed, &p.properties.time)?;
            if length.minutes < 0 {
                return Err("a duration cannot be negative".into());
            }
            CustomValue::Duration(length)
        }
        FieldKind::Date | FieldKind::Start => return date(Edge::Start),
        FieldKind::Finish => return date(Edge::Finish),
    }))
}

/// Applies field edits one after another to one task and returns them as one command.
fn set_fields(p: &mut Project, uid: Uid, fields: &[(String, Value)]) -> Result<Command> {
    let mut scratch = p.clone();
    let mut commands = vec![];
    for (field, value) in fields {
        let c = set_field(&mut scratch, uid, field, value)?;
        c.clone().apply(&mut scratch)?;
        commands.push(c);
    }
    *p = keep_uids(p, scratch);
    Ok(if commands.len() == 1 { commands.remove(0) } else { Command::Batch { commands } })
}

fn set_field(p: &mut Project, uid: Uid, field: &str, value: &Value) -> Result<Command> {
    let index = p.index_of(uid).ok_or("that task does not exist")?;
    let summary = p.is_summary(index);
    // A summary scheduled by hand has dates and a length of its own.
    let by_hand = summary && p.tasks[index].mode == TaskMode::Manual;
    let mut t = p.tasks[index].clone();
    let calculated = || -> Result<Command> {
        Err("this is calculated from the subtasks and cannot be typed in".into())
    };
    if let Ok(key) = field.parse::<FieldKey>() {
        custom::put(&mut t.custom, key, custom_value(p, FieldOwner::Task, key, value, true)?);
        return Ok(set_task(t));
    }
    // The format of one cell: "format:<column>" with the parts of a text style that change (the rest stays), or
    // nothing to clear it.
    if let Some(column) = field.strip_prefix("format:") {
        if column.is_empty() || column.len() > 40 {
            return Err("name the column whose cell is to be formatted".into());
        }
        let mut now = serde_json::to_value(t.formats.get(column).cloned().unwrap_or_default())?;
        match (now.as_object_mut(), value.as_object()) {
            _ if value.is_null() => now = json!({}),
            (Some(now), Some(change)) => now.extend(change.clone()),
            _ => return Err("a cell format says what changes, such as {\"bold\": true}".into()),
        }
        let style: core_model::TextStyle = serde_json::from_value(now)?;
        style.check()?;
        if style == Default::default() {
            t.formats.remove(column);
        } else {
            t.formats.insert(column.to_string(), style);
        }
        return Ok(set_task(t));
    }
    match field {
        "name" => t.name = text(value),
        "notes" => t.notes = value.as_str().unwrap_or_default().to_string(),
        "hyperlink" => t.hyperlink = text(value),
        "wbs" => t.wbs = Some(text(value)).filter(|w| !w.is_empty()),
        "barColor" => {
            t.bar_color = Some(text(value)).filter(|c| {
                c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
            })
        }
        "milestone" => t.milestone = parse(value)?,
        "active" => t.active = parse(value)?,
        "timeline" => t.timeline = parse(value)?,
        "effortDriven" => t.effort_driven = parse(value)?,
        "taskType" => t.task_type = parse(value)?,
        "ignoreResourceCalendar" => t.ignore_resource_calendar = parse(value)?,
        "calendar" => t.calendar_uid = parse(value)?,
        "estimated" => t.duration.estimated = parse(value)?,
        "priority" => t.priority = number(value)?.clamp(0.0, 1000.0) as u32,
        "fixedCost" | "cost" => {
            let n = number(value)?;
            // Typing a total cost sets the fixed cost that makes it so.
            let others = if field == "cost" { t.calc.cost - t.fixed_cost } else { 0.0 };
            t.fixed_cost = n - others;
        }
        "fixedCostAccrual" => t.fixed_cost_accrual = parse(value)?,
        "levelingDelay" => {
            let raw = text(value);
            let d = Duration::parse(&raw, &p.properties.time)?;
            t.leveling_delay =
                if d.elapsed { d.minutes } else { d.minutes * 1440 / p.properties.time.minutes_per_day };
        }
        "physicalPercent" => {
            let blank = text(value).is_empty();
            t.physical_percent = if blank { None } else { Some(percent(value)?) };
        }
        "duration" => {
            if summary && !by_hand {
                return calculated();
            }
            let d = Duration::parse(&text(value), &p.properties.time)?;
            if summary {
                t.duration = d;
                t.manual_finish = None;
                return Ok(set_task(t));
            }
            let (mut t, list) = workrules::apply(p, uid, WorkEdit::Duration(d.minutes))?;
            t.duration = d;
            if t.manual_start.is_some() {
                t.manual_finish = None;
            }
            if t.actual_finish.is_some() {
                // The finish moves with the new length.
                t.actual_finish = None;
                t.percent_complete = t.percent_complete.min(99.0);
            }
            return Ok(Command::SetTaskWork { task: Box::new(t), assignments: list });
        }
        "work" => {
            if summary {
                return calculated();
            }
            return work(p, uid, WorkEdit::Work(hours(p, value)?));
        }
        "start" => {
            let date = date_value(p, value, Edge::Start)?;
            if t.mode == TaskMode::Manual {
                if by_hand {
                    // It stays as long as it is.
                    t.duration.minutes = t.calc.duration;
                }
                t.manual_start = date;
                t.manual_finish = None;
            } else {
                t.constraint = if date.is_some() { ConstraintType::Snet } else { ConstraintType::Asap };
                t.constraint_date = date;
            }
        }
        "finish" => {
            let date = date_value(p, value, Edge::Finish)?;
            if summary && !by_hand {
                return calculated();
            } else if t.mode == TaskMode::Manual {
                let start = t.manual_start.unwrap_or(t.calc.start);
                if date.is_some_and(|d| d < start) {
                    return Err("the finish is before the start".into());
                }
                t.manual_start = Some(start);
                t.manual_finish = date;
                if let Some(d) = date {
                    // The breaks of a split task are not part of its length.
                    let breaks: i64 = t.live_splits().map(|s| s.gap).sum();
                    let span = project_calendar(p).working_duration_between(start, d);
                    t.duration.minutes = (span - breaks).max(0);
                }
            } else {
                t.constraint = if date.is_some() { ConstraintType::Fnet } else { ConstraintType::Asap };
                t.constraint_date = date;
            }
        }
        // Dragging the right edge of a bar: the start stays and the length changes.
        "stretchTo" => {
            let date = date_value(p, value, Edge::Finish)?.ok_or("choose a date")?;
            let time = project_calendar(p);
            let between = |a: NaiveDateTime, b: NaiveDateTime| {
                if t.duration.elapsed {
                    (b - a).num_minutes()
                } else {
                    time.working_duration_between(a, b)
                }
            };
            // The work in the parts before the date, and the last of them runs up to it.
            let mut parts = t.parts();
            parts.retain(|x| x.start < date);
            let minutes = match parts.split_last() {
                Some((last, before)) => {
                    before.iter().map(|x| between(x.start, x.finish)).sum::<i64>() + between(last.start, date)
                }
                None => 0,
            };
            let unit = t.duration.unit;
            let d = Duration { minutes: minutes.max(0), unit, ..t.duration };
            let (mut t, list) = workrules::apply(p, uid, WorkEdit::Duration(d.minutes))?;
            t.duration = Duration { estimated: false, ..d };
            t.manual_finish = None;
            return Ok(Command::SetTaskWork { task: Box::new(t), assignments: list });
        }
        "constraint" => {
            t.constraint = parse(value)?;
            if !t.constraint.needs_date() {
                t.constraint_date = None;
            } else if t.constraint_date.is_none() {
                let finish = matches!(
                    t.constraint,
                    ConstraintType::Mfo | ConstraintType::Fnet | ConstraintType::Fnlt
                );
                t.constraint_date = Some(if finish { t.calc.finish } else { t.calc.start });
            }
        }
        "constraintDate" => {
            let finish =
                matches!(t.constraint, ConstraintType::Mfo | ConstraintType::Fnet | ConstraintType::Fnlt);
            t.constraint_date =
                date_value(p, value, if finish { Edge::Finish } else { Edge::Start })?;
            if t.constraint_date.is_none() {
                t.constraint = ConstraintType::Asap;
            } else if !t.constraint.needs_date() {
                t.constraint = ConstraintType::Snet;
            }
        }
        "deadline" => t.deadline = date_value(p, value, Edge::Finish)?,
        "mode" => {
            t.mode = parse(value)?;
            if t.mode == TaskMode::Manual {
                // It keeps the dates it has now.
                t.manual_start = Some(t.calc.start);
                t.manual_finish = Some(t.calc.finish);
            }
        }
        "percentComplete" => {
            let n = percent(value)?;
            if !summary {
                return Ok(set_task(progress(&t, n)));
            }
            let commands =
                leaves(p, &[uid])?.into_iter().map(|i| set_task(progress(&p.tasks[i], n))).collect();
            return Ok(Command::Batch { commands });
        }
        "actualStart" => {
            t.actual_start = date_value(p, value, Edge::Start)?;
            if t.actual_start.is_none() {
                t.actual_finish = None;
                t.percent_complete = 0.0;
            }
        }
        "actualFinish" => {
            t.actual_finish = date_value(p, value, Edge::Finish)?;
            if let Some(f) = t.actual_finish {
                let start = *t.actual_start.get_or_insert(t.calc.start.min(f));
                if f < start {
                    return Err("the actual finish is before the actual start".into());
                }
                t.percent_complete = 100.0;
            } else {
                t.percent_complete = t.percent_complete.min(99.0);
            }
        }
        "predecessors" => t.predecessors = p.parse_predecessors(&text(value))?,
        "resourceNames" => return set_resources(p, uid, &text(value)),
        _ => return Err(format!("'{field}' cannot be edited").into()),
    }
    if summary && matches!(field, "actualStart" | "actualFinish") {
        return calculated();
    }
    Ok(set_task(t))
}

/// `Ana,Ben[50%],Paint[3 l]`: assigns, unassigns and changes units to match, adding people who
/// are not on the resource sheet yet.
fn set_resources(p: &mut Project, task: Uid, list: &str) -> Result<Command> {
    let mut wanted: Vec<(String, Option<String>)> = vec![];
    for part in list.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        let (name, amount) = match part.split_once('[') {
            Some((n, a)) => (n.trim(), Some(a.trim_end_matches(']').trim().to_string())),
            None => (part, None),
        };
        if name.is_empty() {
            return Err(format!("'{part}' has no resource name").into());
        }
        if !wanted.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            wanted.push((name.to_string(), amount));
        }
    }
    let mut scratch = p.clone();
    let mut commands = vec![];
    let mut keep = vec![];
    for (name, amount) in wanted {
        let found = scratch.resources.iter().find(|r| r.name.to_lowercase() == name.to_lowercase());
        let r = match found {
            Some(r) => r.clone(),
            None => {
                let r = Resource::new(scratch.alloc_uid(), &name, ResourceKind::Work);
                let c = Command::PutResource { resource: Box::new(r.clone()) };
                c.clone().apply(&mut scratch)?;
                commands.push(c);
                r
            }
        };
        keep.push(r.uid);
        let amount = amount.map(Value::String);
        let count = match (&amount, r.kind) {
            (None, _) | (_, ResourceKind::Cost) => 1.0,
            (Some(v), ResourceKind::Work) => units(v)?,
            (Some(v), ResourceKind::Material) => number(v)?.max(0.0),
        };
        let existing = scratch.assignments_of(task).find(|a| a.resource_uid == r.uid).cloned();
        let edit = match existing {
            Some(a) if amount.is_some() && r.kind == ResourceKind::Cost => {
                let money = number(amount.as_ref().unwrap_or(&Value::Null))?.max(0.0);
                if let Some(x) = scratch.assignments.iter_mut().find(|x| x.uid == a.uid) {
                    x.cost_amount = money;
                }
                continue;
            }
            Some(a) if amount.is_some() && (a.units - count).abs() > 1e-9 => {
                WorkEdit::Units(a.uid, count)
            }
            Some(_) => continue,
            None => {
                let mut a = Assignment::new(scratch.alloc_uid(), task, r.uid, count);
                if let (ResourceKind::Cost, Some(v)) = (r.kind, &amount) {
                    a.cost_amount = number(v)?.max(0.0);
                }
                WorkEdit::Add(Box::new(a))
            }
        };
        work(&scratch, task, edit)?.apply(&mut scratch)?;
    }
    let gone: Vec<Uid> = scratch
        .assignments_of(task)
        .filter(|a| !keep.contains(&a.resource_uid))
        .map(|a| a.uid)
        .collect();
    for uid in gone {
        work(&scratch, task, WorkEdit::Remove(uid))?.apply(&mut scratch)?;
    }
    commands.push(Command::SetTaskWork {
        task: Box::new(scratch.task(task).ok_or("that task does not exist")?.clone()),
        assignments: scratch.assignments_of(task).cloned().collect(),
    });
    *p = keep_uids(p, scratch);
    Ok(Command::Batch { commands })
}

/// `50`, `50/h`, `400/d`: per hour unless a unit follows.
fn rate(p: &Project, v: &Value, work: bool) -> Result<f64> {
    let t = text(v);
    let (amount, unit) = t.split_once('/').unwrap_or((&t, "h"));
    let n = number(&Value::String(amount.into()))?.max(0.0);
    if !work {
        return Ok(n);
    }
    let one = Duration::parse(&format!("1{}", unit.trim()), &p.properties.time)?;
    Ok(n * 60.0 / one.minutes.max(1) as f64)
}

fn set_resource_field(p: &Project, r: &mut Resource, field: &str, value: &Value) -> Result<()> {
    let work = r.is_work();
    if let Ok(key) = field.parse::<FieldKey>() {
        custom::put(&mut r.custom, key, custom_value(p, FieldOwner::Resource, key, value, true)?);
        return Ok(());
    }
    match field {
        "name" => {
            let name = text(value);
            if name.is_empty() || name.contains([',', '[', ']', ';']) {
                return Err("a resource name cannot be empty or contain , ; [ or ]".into());
            }
            let taken = p.resources.iter().any(|o| {
                o.uid != r.uid && o.name.to_lowercase() == name.to_lowercase()
            });
            if taken {
                return Err(format!("there is already a resource called '{name}'").into());
            }
            if r.initials.is_empty() || r.name == "New Resource" {
                r.initials = name.chars().next().map(String::from).unwrap_or_default();
            }
            r.name = name;
        }
        "kind" => r.kind = parse(value)?,
        "initials" => r.initials = text(value),
        "group" => r.group = text(value),
        "code" => r.code = text(value),
        "email" => r.email = text(value),
        "notes" => r.notes = value.as_str().unwrap_or_default().to_string(),
        "materialLabel" => r.material_label = text(value),
        "maxUnits" => r.max_units = units(value)?,
        "calendar" => r.calendar_uid = parse(value)?,
        "accrueAt" => r.accrue_at = parse(value)?,
        "standardRate" | "overtimeRate" | "perUse" => {
            let n = if field == "perUse" { number(value)?.max(0.0) } else { rate(p, value, work)? };
            if r.rate_tables[0].is_empty() {
                r.rate_tables[0].push(CostRate::default());
            }
            let row = &mut r.rate_tables[0][0];
            match field {
                "standardRate" => row.standard = n,
                "overtimeRate" => row.overtime = n,
                _ => row.per_use = n,
            }
        }
        _ => return Err(format!("'{field}' cannot be edited").into()),
    }
    Ok(())
}

/// What `setCustomFields` is told about one field; what is left out stays as it is.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct FieldChange {
    owner: FieldOwner,
    key: FieldKey,
    name: Option<String>,
    /// `null` or an empty text takes the formula away.
    #[serde(default, deserialize_with = "given")]
    formula: Option<Option<String>>,
    summary_formula: Option<bool>,
    /// How summary tasks get their value, such as `sum`; an empty text takes the roll-up away.
    rollup: Option<String>,
    /// The graphical indicators, in the order they are tried; an empty list takes them away.
    indicators: Option<Vec<IndicatorChange>>,
    list: Option<Vec<ListChange>>,
    allow_other: Option<bool>,
}

#[derive(serde::Deserialize)]
struct IndicatorChange {
    test: core_model::IndicatorTest,
    /// As typed.
    #[serde(default)]
    values: Vec<Value>,
    image: String,
}

#[derive(serde::Deserialize)]
struct ListChange {
    /// As typed.
    value: Value,
    #[serde(default)]
    description: String,
}

/// Tells a field that is there and null from one that is left out.
fn given<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<String>>, D::Error> {
    <Option<String> as serde::Deserialize>::deserialize(d).map(Some)
}
