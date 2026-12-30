//! Command pattern: every edit is a [`Command`] whose `apply` returns the exact inverse.

use crate::project::Properties;
use crate::task::{Baseline, Dependency, Split, Task};
use crate::{Assignment, AssignmentBaseline, Calendar, ModelError, Project, Resource, Uid};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

/// The lists a structural command replaced, kept whole so undo is exact.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snapshot {
    pub tasks: Option<Vec<Task>>,
    pub resources: Option<Vec<Resource>>,
    pub assignments: Option<Vec<Assignment>>,
    pub calendars: Option<Vec<Calendar>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Command {
    InsertTasks { index: usize, tasks: Vec<Task> },
    /// Deletes the tasks and everything nested under them.
    DeleteTasks { uids: Vec<Uid> },
    /// Replaces a task with the same uid (its outline level is left alone).
    SetTask { task: Box<Task> },
    /// Puts a task back exactly as it was: what undoes an edit of one task. Nothing is checked,
    /// because an edit may have mended something that `SetTask` would refuse to bring back.
    RestoreTask { task: Box<Task> },
    Indent { uids: Vec<Uid> },
    Outdent { uids: Vec<Uid> },
    /// Moves a task and its subtasks so it lands before the task now at `to`.
    MoveTask { uid: Uid, to: usize },
    SetLink { successor: Uid, link: Dependency },
    RemoveLink { predecessor: Uid, successor: Uid },
    PutResource { resource: Box<Resource> },
    DeleteResource { uid: Uid },
    /// Replaces a task's whole assignment list together with the task (see `workrules`).
    SetTaskWork { task: Box<Task>, assignments: Vec<Assignment> },
    PutCalendar { calendar: Box<Calendar> },
    DeleteCalendar { uid: Uid },
    SetProperties { properties: Box<Properties> },
    /// Copies the current schedule into baseline `number`; all tasks when `uids` is `None`.
    SetBaseline { number: u8, uids: Option<Vec<Uid>> },
    ClearBaseline { number: u8, uids: Option<Vec<Uid>> },
    SetLevelingDelays { delays: Vec<(Uid, i64)> },
    /// Replaces the splits of each task named.
    SetSplits { splits: Vec<(Uid, Vec<Split>)> },
    /// The leveling delay of single assignments, by the assignment's uid.
    SetAssignmentDelays { delays: Vec<(Uid, i64)> },
    Batch { commands: Vec<Command> },
    Restore { snapshot: Box<Snapshot> },
}

fn invalid<T>(message: &str) -> Result<T, ModelError> {
    Err(ModelError::Invalid(message.into()))
}

impl Command {
    /// Applies the command and returns the command that undoes it. On error nothing changed.
    pub fn apply(self, p: &mut Project) -> Result<Command, ModelError> {
        match self {
            Command::InsertTasks { index, mut tasks } => {
                if tasks.is_empty() {
                    return invalid("nothing to insert");
                }
                let index = index.min(p.tasks.len());
                let mut seen: HashSet<Uid> = p.tasks.iter().map(|t| t.uid).collect();
                for t in &tasks {
                    if !seen.insert(t.uid) {
                        return invalid("a task with that uid already exists");
                    }
                    p.validate_task(t)?;
                }
                // Undoing an insert needs the outline as it was: inserting can turn neighbours
                // into children, but never edits them unless levels had to be clamped.
                let before = p.tasks.clone();
                let assignments = p.assignments.clone();
                for t in &mut tasks {
                    t.predecessors.retain(|d| seen.contains(&d.predecessor));
                }
                p.tasks.splice(index..index, tasks);
                p.normalize_outline();
                drop_impossible_links(p);
                Ok(restore_tasks(before, assignments))
            }
            Command::DeleteTasks { uids } => {
                let mut doomed = HashSet::new();
                for uid in &uids {
                    let i = p.index_of(*uid).ok_or(ModelError::NoTask(*uid))?;
                    doomed.extend(p.tasks[p.subtree(i)].iter().map(|t| t.uid));
                }
                if doomed.is_empty() {
                    return invalid("nothing to delete");
                }
                let inverse = restore_tasks(p.tasks.clone(), p.assignments.clone());
                p.tasks.retain(|t| !doomed.contains(&t.uid));
                p.normalize_outline();
                p.drop_dangling();
                Ok(inverse)
            }
            Command::SetTask { mut task } => {
                p.validate_task(&task)?;
                for d in &task.predecessors {
                    p.check_link(d.predecessor, task.uid)?;
                }
                let uid = task.uid;
                let slot = p.task_mut(uid).ok_or(ModelError::NoTask(uid))?;
                task.outline_level = slot.outline_level;
                let old = std::mem::replace(slot, *task);
                Ok(Command::RestoreTask { task: Box::new(old) })
            }
            Command::RestoreTask { task } => {
                let slot = p.task_mut(task.uid).ok_or(ModelError::NoTask(task.uid))?;
                let old = std::mem::replace(slot, *task);
                Ok(Command::RestoreTask { task: Box::new(old) })
            }
            Command::Indent { uids } => shift_outline(p, &uids, true),
            Command::Outdent { uids } => shift_outline(p, &uids, false),
            Command::MoveTask { uid, to } => {
                let from = p.index_of(uid).ok_or(ModelError::NoTask(uid))?;
                let range = p.subtree(from);
                let to = to.min(p.tasks.len());
                if range.contains(&to) || to == range.end {
                    return invalid("the task is already there");
                }
                let inverse = restore_tasks(p.tasks.clone(), p.assignments.clone());
                let mut block: Vec<Task> = p.tasks.drain(range.clone()).collect();
                let at = if to > from { to - block.len() } else { to };
                // Take the level of the row it lands on, so it becomes a sibling there.
                let wanted = p
                    .tasks
                    .get(at)
                    .map_or(1, |t| t.outline_level)
                    .min(if at == 0 { 1 } else { u32::MAX });
                let root = block[0].outline_level;
                for t in &mut block {
                    t.outline_level = t.outline_level - root + wanted;
                }
                p.tasks.splice(at..at, block);
                p.normalize_outline();
                drop_impossible_links(p);
                Ok(inverse)
            }
            Command::SetLink { successor, link } => {
                p.check_link(link.predecessor, successor)?;
                let t = p.task_mut(successor).ok_or(ModelError::NoTask(successor))?;
                let old = t.clone();
                match t.predecessors.iter_mut().find(|d| d.predecessor == link.predecessor) {
                    Some(slot) => *slot = link,
                    None => t.predecessors.push(link),
                }
                Ok(Command::RestoreTask { task: Box::new(old) })
            }
            Command::RemoveLink { predecessor, successor } => {
                let t = p.task_mut(successor).ok_or(ModelError::NoTask(successor))?;
                if !t.predecessors.iter().any(|d| d.predecessor == predecessor) {
                    return invalid("those tasks are not linked");
                }
                let old = t.clone();
                t.predecessors.retain(|d| d.predecessor != predecessor);
                Ok(Command::RestoreTask { task: Box::new(old) })
            }
            Command::PutResource { resource } => {
                if !(resource.max_units.is_finite() && resource.max_units >= 0.0) {
                    return invalid("max units must be zero or more");
                }
                if resource.rate_tables.iter().flatten().any(|r| {
                    [r.standard, r.overtime, r.per_use].iter().any(|v| !v.is_finite() || *v < 0.0)
                }) {
                    return invalid("rates must be zero or more");
                }
                if let Some(c) = resource.calendar_uid {
                    p.calendar(c).ok_or(ModelError::NoCalendar(c))?;
                }
                if let Some(key) = crate::custom::misfit(&resource.custom) {
                    return invalid(&format!("that value does not fit {}", key.label()));
                }
                let resource = *resource;
                match p.resources.iter_mut().find(|r| r.uid == resource.uid) {
                    Some(slot) => {
                        let old = std::mem::replace(slot, resource);
                        Ok(Command::PutResource { resource: Box::new(old) })
                    }
                    None => {
                        let before = p.resources.clone();
                        p.resources.push(resource);
                        Ok(Command::Restore {
                            snapshot: Box::new(Snapshot {
                                resources: Some(before),
                                ..Default::default()
                            }),
                        })
                    }
                }
            }
            Command::DeleteResource { uid } => {
                p.resource(uid).ok_or(ModelError::NoResource(uid))?;
                let snapshot = Snapshot {
                    resources: Some(p.resources.clone()),
                    assignments: Some(p.assignments.clone()),
                    ..Default::default()
                };
                p.resources.retain(|r| r.uid != uid);
                p.drop_dangling();
                Ok(Command::Restore { snapshot: Box::new(snapshot) })
            }
            Command::SetTaskWork { task, assignments } => {
                let uid = task.uid;
                if assignments.iter().any(|a| a.task_uid != uid) {
                    return invalid("an assignment belongs to another task");
                }
                for a in &assignments {
                    p.resource(a.resource_uid).ok_or(ModelError::NoResource(a.resource_uid))?;
                }
                let inverse = Command::Batch {
                    commands: vec![
                        Command::RestoreTask {
                            task: Box::new(p.task(uid).ok_or(ModelError::NoTask(uid))?.clone()),
                        },
                        Command::Restore {
                            snapshot: Box::new(Snapshot {
                                assignments: Some(p.assignments.clone()),
                                ..Default::default()
                            }),
                        },
                    ],
                };
                Command::SetTask { task }.apply(p)?;
                p.assignments.retain(|a| a.task_uid != uid);
                p.assignments.extend(assignments);
                Ok(inverse)
            }
            Command::PutCalendar { calendar } => {
                let mut calendar = *calendar;
                for day in calendar.week.iter_mut().flatten() {
                    *day = Calendar::normalize_shifts(day);
                }
                for w in &mut calendar.work_weeks {
                    if w.to < w.from {
                        return invalid("a work week ends before it starts");
                    }
                    for day in w.week.iter_mut().flatten() {
                        *day = Calendar::normalize_shifts(day);
                    }
                }
                for x in &mut calendar.exceptions {
                    if x.to < x.from {
                        return invalid("a calendar exception ends before it starts");
                    }
                    x.shifts = Calendar::normalize_shifts(&x.shifts);
                }
                // Follow the chain of bases to refuse loops.
                let mut next = calendar.base_uid;
                let mut hops = 0;
                while let Some(b) = next {
                    hops += 1;
                    if b == calendar.uid || hops > p.calendars.len() {
                        return invalid("a calendar cannot be based on itself");
                    }
                    next = p.calendar(b).ok_or(ModelError::NoCalendar(b))?.base_uid;
                }
                let inverse = restore_calendars(p);
                match p.calendars.iter_mut().find(|c| c.uid == calendar.uid) {
                    Some(slot) => *slot = calendar,
                    None => p.calendars.push(calendar),
                }
                Ok(inverse)
            }
            Command::DeleteCalendar { uid } => {
                p.calendar(uid).ok_or(ModelError::NoCalendar(uid))?;
                let used = p.properties.calendar_uid == uid
                    || p.calendars.iter().any(|c| c.base_uid == Some(uid))
                    || p.tasks.iter().any(|t| t.calendar_uid == Some(uid))
                    || p.resources.iter().any(|r| r.calendar_uid == Some(uid));
                if used {
                    return invalid("that calendar is in use");
                }
                let inverse = restore_calendars(p);
                p.calendars.retain(|c| c.uid != uid);
                Ok(inverse)
            }
            Command::SetProperties { properties } => {
                p.calendar(properties.calendar_uid)
                    .ok_or(ModelError::NoCalendar(properties.calendar_uid))?;
                if properties.schedule_from_finish && properties.finish.is_none() {
                    return invalid("scheduling from the finish needs a finish date");
                }
                let t = properties.time;
                if t.minutes_per_day <= 0 || t.minutes_per_week <= 0 || t.days_per_month <= 0 {
                    return invalid("hours per day, week and days per month must be positive");
                }
                let old = std::mem::replace(&mut p.properties, *properties);
                Ok(Command::SetProperties { properties: Box::new(old) })
            }
            Command::SetBaseline { number, uids } => {
                if number > 10 {
                    return invalid("baselines are numbered 0 to 10");
                }
                let chosen = |uid: Uid| uids.as_ref().is_none_or(|u| u.contains(&uid));
                let inverse = restore_tasks(p.tasks.clone(), p.assignments.clone());
                for t in p.tasks.iter_mut().filter(|t| chosen(t.uid)) {
                    t.baselines.retain(|b| b.number != number);
                    t.baselines.push(Baseline {
                        number,
                        start: t.calc.start,
                        finish: t.calc.finish,
                        duration: t.calc.duration,
                        work: t.calc.work,
                        cost: t.calc.cost,
                    });
                    t.baselines.sort_by_key(|b| b.number);
                }
                for a in p.assignments.iter_mut().filter(|a| chosen(a.task_uid)) {
                    let Some(t) = p.tasks.iter().find(|t| t.uid == a.task_uid) else { continue };
                    a.baselines.retain(|b| b.number != number);
                    a.baselines.push(AssignmentBaseline {
                        number,
                        work: a.work,
                        cost: a.cost,
                        start: t.calc.start,
                        finish: t.calc.finish,
                    });
                    a.baselines.sort_by_key(|b| b.number);
                }
                Ok(inverse)
            }
            Command::ClearBaseline { number, uids } => {
                let chosen = |uid: Uid| uids.as_ref().is_none_or(|u| u.contains(&uid));
                let inverse = restore_tasks(p.tasks.clone(), p.assignments.clone());
                for t in p.tasks.iter_mut().filter(|t| chosen(t.uid)) {
                    t.baselines.retain(|b| b.number != number);
                }
                for a in p.assignments.iter_mut().filter(|a| chosen(a.task_uid)) {
                    a.baselines.retain(|b| b.number != number);
                }
                Ok(inverse)
            }
            Command::SetLevelingDelays { delays } => {
                let mut old = Vec::with_capacity(delays.len());
                for (uid, _) in &delays {
                    let t = p.task(*uid).ok_or(ModelError::NoTask(*uid))?;
                    old.push((*uid, t.leveling_delay));
                }
                for (uid, delay) in delays {
                    if let Some(t) = p.task_mut(uid) {
                        t.leveling_delay = delay.max(0);
                    }
                }
                Ok(Command::SetLevelingDelays { delays: old })
            }
            Command::SetAssignmentDelays { delays } => {
                let mut old = Vec::with_capacity(delays.len());
                for (uid, _) in &delays {
                    let a = p.assignments.iter().find(|a| a.uid == *uid).ok_or(ModelError::NoAssignment(*uid))?;
                    old.push((*uid, a.leveling_delay));
                }
                for (uid, delay) in delays {
                    if let Some(a) = p.assignments.iter_mut().find(|a| a.uid == uid) {
                        a.leveling_delay = delay.max(0);
                    }
                }
                Ok(Command::SetAssignmentDelays { delays: old })
            }
            Command::SetSplits { splits } => {
                let mut old = Vec::with_capacity(splits.len());
                for (uid, new) in &splits {
                    let t = p.task(*uid).ok_or(ModelError::NoTask(*uid))?;
                    Project::check_splits(&t.name, new)?;
                    old.push((*uid, t.splits.clone()));
                }
                for (uid, new) in splits {
                    if let Some(t) = p.task_mut(uid) {
                        t.splits = new;
                    }
                }
                Ok(Command::SetSplits { splits: old })
            }
            Command::Batch { commands } => {
                let mut inverses = Vec::with_capacity(commands.len());
                for c in commands {
                    match c.apply(p) {
                        Ok(inverse) => inverses.push(inverse),
                        Err(e) => {
                            for inverse in inverses.into_iter().rev() {
                                inverse.apply(p)?;
                            }
                            return Err(e);
                        }
                    }
                }
                inverses.reverse();
                Ok(Command::Batch { commands: inverses })
            }
            Command::Restore { snapshot } => {
                fn swap<T>(slot: &mut Vec<T>, new: Option<Vec<T>>) -> Option<Vec<T>> {
                    new.map(|n| std::mem::replace(slot, n))
                }
                let s = *snapshot;
                Ok(Command::Restore {
                    snapshot: Box::new(Snapshot {
                        tasks: swap(&mut p.tasks, s.tasks),
                        resources: swap(&mut p.resources, s.resources),
                        assignments: swap(&mut p.assignments, s.assignments),
                        calendars: swap(&mut p.calendars, s.calendars),
                    }),
                })
            }
        }
    }
}

fn restore_tasks(tasks: Vec<Task>, assignments: Vec<Assignment>) -> Command {
    Command::Restore {
        snapshot: Box::new(Snapshot {
            tasks: Some(tasks),
            assignments: Some(assignments),
            ..Default::default()
        }),
    }
}

fn restore_calendars(p: &Project) -> Command {
    Command::Restore {
        snapshot: Box::new(Snapshot {
            calendars: Some(p.calendars.clone()),
            ..Default::default()
        }),
    }
}

fn shift_outline(p: &mut Project, uids: &[Uid], deeper: bool) -> Result<Command, ModelError> {
    let mut roots = vec![];
    for uid in uids {
        roots.push(p.index_of(*uid).ok_or(ModelError::NoTask(*uid))?);
    }
    roots.sort_unstable();
    let before = p.tasks.clone();
    let mut done_to = 0;
    let mut changed = false;
    for i in roots {
        // A selected child moves with its selected parent.
        if i < done_to {
            continue;
        }
        let range = p.subtree(i);
        done_to = range.end;
        let level = p.tasks[i].outline_level;
        let allowed = if deeper {
            i > 0 && level <= p.tasks[i - 1].outline_level
        } else {
            level > 1
        };
        if !allowed {
            continue;
        }
        changed = true;
        for t in &mut p.tasks[range] {
            t.outline_level = if deeper { t.outline_level + 1 } else { t.outline_level - 1 };
        }
    }
    if !changed {
        return invalid(if deeper {
            "the task cannot be indented further"
        } else {
            "the task is already at the top level"
        });
    }
    drop_impossible_links(p);
    Ok(restore_tasks(before, p.assignments.clone()))
}

/// Nesting can make a link join a summary to its own subtask; such links go.
fn drop_impossible_links(p: &mut Project) {
    let broken: Vec<(Uid, Uid)> = p
        .tasks
        .iter()
        .flat_map(|t| t.predecessors.iter().map(move |d| (d.predecessor, t.uid)))
        .filter(|(a, b)| p.check_link(*a, *b).is_err())
        .collect();
    for (a, b) in broken {
        if let Some(t) = p.task_mut(b) {
            t.predecessors.retain(|d| d.predecessor != a);
        }
    }
}

/// Undo and redo stacks.
#[derive(Debug, Default, Clone)]
pub struct History {
    undo: VecDeque<(String, Command)>,
    redo: Vec<(String, Command)>,
}

impl History {
    pub const LIMIT: usize = 200;

    pub fn execute(
        &mut self,
        p: &mut Project,
        label: &str,
        command: Command,
    ) -> Result<(), ModelError> {
        let inverse = command.apply(p)?;
        self.undo.push_back((label.into(), inverse));
        if self.undo.len() > Self::LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
        Ok(())
    }

    /// Undoes the latest step and returns its label, or `None` when there is nothing to undo.
    pub fn undo(&mut self, p: &mut Project) -> Result<Option<String>, ModelError> {
        let Some((label, command)) = self.undo.pop_back() else { return Ok(None) };
        let inverse = command.apply(p)?;
        self.redo.push((label.clone(), inverse));
        Ok(Some(label))
    }

    pub fn redo(&mut self, p: &mut Project) -> Result<Option<String>, ModelError> {
        let Some((label, command)) = self.redo.pop() else { return Ok(None) };
        let inverse = command.apply(p)?;
        self.undo.push_back((label.clone(), inverse));
        Ok(Some(label))
    }

    /// Takes back the latest step without offering it for redo (an edit that turned out invalid).
    pub fn rollback(&mut self, p: &mut Project) -> Result<(), ModelError> {
        if let Some((_, command)) = self.undo.pop_back() {
            command.apply(p)?;
        }
        Ok(())
    }

    /// Makes one step of the latest `count` steps, under a new label: undone and redone together.
    pub fn merge(&mut self, count: usize, label: &str) {
        let count = count.min(self.undo.len());
        if count == 0 {
            return;
        }
        // What undoes them, the latest first.
        let mut commands: Vec<Command> = self.undo.drain(self.undo.len() - count..).map(|(_, c)| c).collect();
        commands.reverse();
        self.undo.push_back((label.into(), Command::Batch { commands }));
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|(l, _)| l.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
