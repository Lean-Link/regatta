//! `Work = Duration x Units`: which of the three gives way when one changes.
//!
//! | Task type      | duration edited | work edited      | units edited     |
//! |----------------|-----------------|------------------|------------------|
//! | Fixed Units    | work changes    | duration changes | duration changes |
//! | Fixed Duration | work changes    | units change     | work changes     |
//! | Fixed Work     | units change    | duration changes | duration changes |
//!
//! With a work contour an assignment works at its units only at the peak: over the whole of its
//! time it gets `Contour::share` of that done, so `Work = Duration x Units x share`. A new
//! contour is like new units: the duration gives way, or the work on a fixed-duration task.

use crate::{Assignment, Contour, ModelError, Project, Task, TaskType, Uid};

#[derive(Debug, Clone, PartialEq)]
pub enum WorkEdit {
    /// New duration in minutes.
    Duration(i64),
    /// New total work in minutes.
    Work(i64),
    AssignmentWork(Uid, i64),
    Units(Uid, f64),
    Contour(Uid, Contour),
    /// The part of an assignment's work that is done outside working time, in minutes.
    Overtime(Uid, i64),
    Add(Box<Assignment>),
    Remove(Uid),
}

fn scaled(value: i64, by: f64) -> i64 {
    (value as f64 * by).round() as i64
}

/// The duration needed by the slowest assignment.
fn driving_duration(list: &[Assignment], work_uids: &[Uid]) -> Option<i64> {
    list.iter()
        .filter(|a| work_uids.contains(&a.uid) && a.units > 0.0)
        .map(|a| scaled(regular(a), 1.0 / a.pace()))
        .max()
}

/// The work that fills working time: all of it but the overtime, which is done outside it.
fn regular(a: &Assignment) -> i64 {
    (a.work - a.overtime_work).max(0)
}

/// Works out the task and its assignments after `edit`. Nothing in the project changes.
pub fn apply(
    project: &Project,
    task_uid: Uid,
    edit: WorkEdit,
) -> Result<(Task, Vec<Assignment>), ModelError> {
    let mut task = project.task(task_uid).ok_or(ModelError::NoTask(task_uid))?.clone();
    let mut list: Vec<Assignment> = project.assignments_of(task_uid).cloned().collect();
    let is_work = |a: &Assignment| project.resource(a.resource_uid).is_some_and(|r| r.is_work());
    let mut work_uids: Vec<Uid> = list.iter().filter(|a| is_work(a)).map(|a| a.uid).collect();
    let kind = task.task_type;
    let effort = task.effort_driven || kind == TaskType::FixedWork;
    let total = |l: &[Assignment], ids: &[Uid]| -> i64 {
        l.iter().filter(|a| ids.contains(&a.uid)).map(|a| a.work).sum()
    };

    match edit {
        WorkEdit::Duration(minutes) => {
            if minutes < 0 {
                return Err(ModelError::Invalid("a duration cannot be negative".into()));
            }
            let old = task.duration.minutes;
            for a in list.iter_mut().filter(|a| work_uids.contains(&a.uid)) {
                if kind == TaskType::FixedWork && minutes > 0 && a.work > 0 {
                    a.units = regular(a) as f64 / (minutes as f64 * a.contour.share());
                } else if kind == TaskType::FixedDuration {
                    a.work = if old > 0 { scaled(a.work, minutes as f64 / old as f64) } else { scaled(minutes, a.pace()) };
                } else if old > 0 {
                    // Overtime is done outside working time: only the regular work follows the duration.
                    a.work = a.overtime_work.min(a.work) + scaled(regular(a), minutes as f64 / old as f64);
                } else {
                    a.work = a.overtime_work.min(a.work) + scaled(minutes, a.pace());
                }
            }
            task.duration.minutes = minutes;
        }
        WorkEdit::Work(minutes) => {
            if minutes < 0 {
                return Err(ModelError::Invalid("work cannot be negative".into()));
            }
            if work_uids.is_empty() {
                task.unassigned_work = minutes;
                return Ok((task, list));
            }
            let old = total(&list, &work_uids);
            let units: f64 =
                list.iter().filter(|a| work_uids.contains(&a.uid)).map(|a| a.units).sum();
            for a in list.iter_mut().filter(|a| work_uids.contains(&a.uid)) {
                a.work = if old > 0 {
                    scaled(a.work, minutes as f64 / old as f64)
                } else {
                    scaled(minutes, a.units / units.max(f64::EPSILON))
                };
            }
            settle(&mut task, &mut list, &work_uids);
        }
        WorkEdit::AssignmentWork(uid, minutes) => {
            let a = list
                .iter_mut()
                .find(|a| a.uid == uid)
                .ok_or(ModelError::NoAssignment(uid))?;
            if minutes < 0 {
                return Err(ModelError::Invalid("work cannot be negative".into()));
            }
            a.work = minutes;
            settle(&mut task, &mut list, &work_uids);
        }
        WorkEdit::Units(uid, units) => {
            if !units.is_finite() || !(0.0..=1.0e6).contains(&units) {
                return Err(ModelError::Invalid("units must be zero or more".into()));
            }
            let duration = task.duration.minutes;
            let a = list
                .iter_mut()
                .find(|a| a.uid == uid)
                .ok_or(ModelError::NoAssignment(uid))?;
            a.units = units;
            if work_uids.contains(&uid) {
                if kind == TaskType::FixedDuration || units == 0.0 || a.work == 0 {
                    a.work = scaled(duration, a.pace());
                } else if let Some(d) = driving_duration(&list, &work_uids) {
                    task.duration.minutes = d;
                }
            }
        }
        WorkEdit::Contour(uid, contour) => {
            let duration = task.duration.minutes;
            let a = list
                .iter_mut()
                .find(|a| a.uid == uid)
                .ok_or(ModelError::NoAssignment(uid))?;
            if !work_uids.contains(&uid) {
                return Err(ModelError::Invalid("only work has a contour".into()));
            }
            a.contour = contour;
            if kind == TaskType::FixedDuration || a.units == 0.0 || a.work == 0 {
                a.work = scaled(duration, a.pace());
            } else if let Some(d) = driving_duration(&list, &work_uids) {
                task.duration.minutes = d;
            }
        }
        WorkEdit::Overtime(uid, minutes) => {
            if !work_uids.contains(&uid) {
                return Err(ModelError::Invalid("only work has overtime".into()));
            }
            if minutes < 0 {
                return Err(ModelError::Invalid("overtime cannot be negative".into()));
            }
            let a = list.iter_mut().find(|a| a.uid == uid).ok_or(ModelError::NoAssignment(uid))?;
            a.overtime_work = minutes.min(a.work);
            // The total work stays. The task gets shorter, unless it has a fixed duration.
            if kind != TaskType::FixedDuration {
                if let Some(d) = driving_duration(&list, &work_uids) {
                    task.duration.minutes = d;
                }
            }
        }
        WorkEdit::Add(new) => {
            let mut new = *new;
            if list.iter().any(|a| a.resource_uid == new.resource_uid) {
                return Err(ModelError::Invalid("that resource is already assigned".into()));
            }
            let work = is_work(&new);
            if !work {
                list.push(new);
                return Ok((task, list));
            }
            let before = total(&list, &work_uids);
            let first = work_uids.is_empty();
            work_uids.push(new.uid);
            if first && task.unassigned_work > 0 {
                new.work = task.unassigned_work;
                task.unassigned_work = 0;
                list.push(new);
                settle(&mut task, &mut list, &work_uids);
            } else if !first && effort && before > 0 {
                list.push(new);
                spread(&mut list, &work_uids, before);
                settle(&mut task, &mut list, &work_uids);
            } else {
                new.work = scaled(task.duration.minutes, new.pace());
                list.push(new);
            }
        }
        WorkEdit::Remove(uid) => {
            if !list.iter().any(|a| a.uid == uid) {
                return Err(ModelError::NoAssignment(uid));
            }
            let before = total(&list, &work_uids);
            let was_work = work_uids.contains(&uid);
            list.retain(|a| a.uid != uid);
            work_uids.retain(|u| *u != uid);
            if was_work && effort && !work_uids.is_empty() && before > 0 {
                spread(&mut list, &work_uids, before);
                settle(&mut task, &mut list, &work_uids);
            }
        }
    }
    // Overtime is a part of the work, never more than it.
    for a in &mut list {
        a.overtime_work = a.overtime_work.clamp(0, a.work.max(0));
    }
    Ok((task, list))
}

/// Shares `work` out in proportion to units.
fn spread(list: &mut [Assignment], work_uids: &[Uid], work: i64) {
    let units: f64 = list.iter().filter(|a| work_uids.contains(&a.uid)).map(|a| a.units).sum();
    if units <= 0.0 {
        return;
    }
    for a in list.iter_mut().filter(|a| work_uids.contains(&a.uid)) {
        a.work = scaled(work, a.units / units);
    }
}

/// After work changed: fixed-duration tasks adjust units, the others adjust duration.
fn settle(task: &mut Task, list: &mut [Assignment], work_uids: &[Uid]) {
    if task.task_type == TaskType::FixedDuration {
        let d = task.duration.minutes;
        if d > 0 {
            for a in list.iter_mut().filter(|a| work_uids.contains(&a.uid)) {
                a.units = a.work as f64 / (d as f64 * a.contour.share());
            }
        }
    } else if let Some(d) = driving_duration(list, work_uids) {
        task.duration.minutes = d;
    }
}
