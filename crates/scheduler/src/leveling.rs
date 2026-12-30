//! Resource leveling: delays tasks, or stops them for a while, until nobody is booked beyond
//! their maximum units.

use crate::cpm::Calendars;
use crate::{
    assignment_parts, gap_between, schedule, worked_before,
    Overallocation, ScheduleError,
};
use chrono::NaiveDateTime;
use core_model::{ConstraintType, Project, Split, Task, TaskMode, Uid};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashSet;

/// Which task gives way first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LevelOrder {
    /// The one furthest down the list.
    IdOnly,
    /// Latest start; then the task nothing waits for, the less important one, the one with
    /// more slack, the one furthest down. The order Microsoft Project starts with.
    #[default]
    Standard,
    /// Lowest priority first, then as `Standard`.
    PriorityStandard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelOptions {
    pub order: LevelOrder,
    /// Only resolve overallocations that start inside this range.
    pub from: Option<NaiveDateTime>,
    pub to: Option<NaiveDateTime>,
    /// Forget earlier leveling delays first.
    pub clear_first: bool,
    /// Never delay a task past its total slack, so the project end stays put.
    pub within_slack: bool,
    /// Look for overallocations by the minute (0), hour (60), day (1440), week (10080) or month:
    /// too much at once only counts when it is more than the person can do in that period.
    pub tolerance: i64,
    /// A task that is already under way when a clash begins may stop there and go on once the
    /// other task is finished, instead of moving as a whole.
    pub split: bool,
    /// Only these people are leveled: what others have too much of stays as it is.
    pub resources: Option<Vec<Uid>>,
    /// Only these tasks are leveled, among themselves: every other task is left where it is and
    /// its work is not counted, as if it were not there.
    pub tasks: Option<Vec<Uid>>,
    /// On a task with several people, only the one with too much work waits; the others begin
    /// when the task does, and the task ends when the one who waited is done.
    pub assignments: bool,
    /// Tasks that are scheduled by hand may be moved too.
    pub manual: bool,
}

impl LevelOptions {
    /// Whether leveling may touch this task at all.
    fn covers(&self, p: &Project, task: Uid) -> bool {
        self.tasks.as_ref().is_none_or(|t| t.contains(&task))
            && self.resources.as_ref().is_none_or(|r| {
                p.assignments_of(task).any(|a| r.contains(&a.resource_uid))
            })
    }

    /// The overallocations to resolve: everybody's, those of the chosen people, or those the
    /// chosen tasks make among themselves.
    fn clashes(&self, p: &Project) -> Result<Vec<Overallocation>, ScheduleError> {
        let mut all = crate::timephased::clashes(p, self.tasks.as_deref(), self.tolerance)?;
        all.retain(|o| self.resources.as_ref().is_none_or(|r| r.contains(&o.resource)));
        Ok(all)
    }
}

impl Default for LevelOptions {
    fn default() -> Self {
        Self {
            order: LevelOrder::default(),
            from: None,
            to: None,
            clear_first: true,
            within_slack: false,
            tolerance: 0,
            split: true,
            resources: None,
            tasks: None,
            assignments: true,
            manual: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelResult {
    /// New leveling delay of every task whose delay changed.
    pub delays: Vec<(Uid, i64)>,
    /// The new splits of every task whose splits changed.
    pub splits: Vec<(Uid, Vec<Split>)>,
    /// New leveling delay of every assignment whose delay changed, by the assignment's uid.
    pub assignment_delays: Vec<(Uid, i64)>,
    /// What could not be resolved.
    pub unresolved: Vec<Overallocation>,
}

/// The total slack of every task before leveling moved anything.
type Slack = std::collections::HashMap<Uid, (i64, i64)>;

fn movable(t: &Task, options: &LevelOptions) -> bool {
    t.priority < 1000
        && (t.mode == TaskMode::Auto || options.manual)
        && t.actual_start.is_none()
        && t.percent_complete == 0.0
        && !matches!(t.constraint, ConstraintType::Mso | ConstraintType::Mfo | ConstraintType::Alap)
}

/// Whether the work a task has left may be stopped for a while.
fn splittable(t: &Task) -> bool {
    t.priority < 1000
        && t.mode == TaskMode::Auto
        && t.percent_complete < 100.0
        && t.actual_finish.is_none()
        && !matches!(t.constraint, ConstraintType::Mfo | ConstraintType::Alap)
}

/// The splits of `t` with a break of `gap` after `after` minutes of its work, or nothing when
/// leveling may not put one there: inside work that is done, or onto a split the person made.
fn with_break(t: &Task, after: i64, gap: i64) -> Option<Vec<Split>> {
    let done = (t.duration.minutes as f64 * t.percent_complete / 100.0).round() as i64;
    if gap <= 0 || after <= 0 || after < done || after >= t.duration.minutes {
        return None;
    }
    let mut splits = t.splits.clone();
    match splits.iter_mut().find(|s| s.after == after) {
        Some(s) if s.leveled => s.gap += gap,
        Some(_) => return None,
        None => {
            splits.push(Split { after, gap, leveled: true });
            splits.sort_by_key(|s| s.after);
        }
    }
    Some(splits)
}

/// Works out the delays without changing `project`; apply them with
/// `Command::SetLevelingDelays`.
pub fn level(project: &Project, options: &LevelOptions) -> Result<LevelResult, ScheduleError> {
    let mut p = project.clone();
    if options.clear_first {
        // Leveling a part of the plan forgets only what was done to that part before.
        let covered: Vec<Uid> =
            p.tasks.iter().map(|t| t.uid).filter(|u| options.covers(project, *u)).collect();
        for t in p.tasks.iter_mut().filter(|t| covered.contains(&t.uid)) {
            t.leveling_delay = 0;
            t.splits.retain(|s| !s.leveled);
        }
        for a in p.assignments.iter_mut().filter(|a| covered.contains(&a.task_uid)) {
            a.leveling_delay = 0;
        }
    }
    schedule(&mut p)?;
    // The slack that decides who waits is the slack each task had before anything was moved.
    let slack: Slack = p.tasks.iter().map(|t| (t.uid, (t.calc.free_slack, t.calc.total_slack))).collect();
    let mut hopeless: HashSet<(Uid, Vec<Uid>)> = HashSet::new();
    // Each step moves one task strictly later, past another; the cap only guards against
    // pathological inputs.
    for _ in 0..(p.tasks.len() * 40).max(200) {
        let next = options.clashes(&p)?.into_iter().find(|o| {
            options.from.is_none_or(|f| o.finish > f)
                && options.to.is_none_or(|t| o.start < t)
                && !hopeless.contains(&(o.resource, o.tasks.clone()))
        });
        let Some(clash) = next else { break };
        if !resolve(&mut p, &clash, options, &slack)? {
            hopeless.insert((clash.resource, clash.tasks));
        }
    }
    let delays = p
        .tasks
        .iter()
        .zip(&project.tasks)
        .filter(|(new, old)| new.leveling_delay != old.leveling_delay)
        .map(|(new, _)| (new.uid, new.leveling_delay))
        .collect();
    let splits = p
        .tasks
        .iter()
        .zip(&project.tasks)
        .filter(|(new, old)| new.splits != old.splits)
        .map(|(new, _)| (new.uid, new.splits.clone()))
        .collect();
    let assignment_delays = p
        .assignments
        .iter()
        .filter(|new| {
            let old = project.assignments.iter().find(|a| a.uid == new.uid);
            old.is_some_and(|old| old.leveling_delay != new.leveling_delay)
        })
        .map(|a| (a.uid, a.leveling_delay))
        .collect();
    Ok(LevelResult { delays, splits, assignment_delays, unresolved: options.clashes(&p)? })
}

/// Delays the least important task in the clash until another one is finished. With splitting
/// allowed, a task that began before the clash stops where the clash begins instead.
fn resolve(
    p: &mut Project,
    clash: &Overallocation,
    options: &LevelOptions,
    slack: &Slack,
) -> Result<bool, ScheduleError> {
    let mut tasks: Vec<&Task> = clash.tasks.iter().filter_map(|u| p.task(*u)).collect();
    // When the person of the clash begins on each task: later than the task where leveling
    // made them wait.
    // Whether the person of the clash can wait on each task without the task ending later:
    // somebody else on it is busy with it for longer anyway.
    let mut room: std::collections::HashMap<Uid, bool> = std::collections::HashMap::new();
    for t in &tasks {
        let own = p.assignments_of(t.uid).find(|a| a.resource_uid == clash.resource);
        let ends = match own {
            Some(a) => assignment_parts(p, t, a)?.last().map(|x| x.finish),
            None => None,
        };
        room.insert(t.uid, options.assignments && ends.is_some_and(|e| e < t.calc.finish));
    }
    // The tasks that lead another task of the same person which begins together with them (a
    // link from start to start, or from finish to finish between tasks of one length): the
    // follower would begin when they do, had leveling not made it wait. Such a task stays, and
    // its follower and the others wait.
    // A wait counts from where the follower would begin without it to the moment it waits for,
    // which is the end of the working time before its start now.
    let minutes = chrono::Duration::minutes;
    let calendars = Calendars::new(p)?;
    let unleveled = |s: &Task| match s.leveling_delay {
        0 => s.calc.start,
        wait => calendars.project.prev_work(s.calc.start - minutes(1)) - minutes(wait),
    };
    let leads: HashSet<Uid> = p
        .tasks
        .iter()
        .filter(|s| p.assignments_of(s.uid).any(|a| a.resource_uid == clash.resource && a.units > 0.0))
        .flat_map(|s| s.predecessors.iter().map(move |d| (s, d.predecessor)))
        .filter(|(s, lead)| {
            p.task(*lead).is_some_and(|t| unleveled(s) <= t.calc.start)
        })
        .map(|(_, lead)| lead)
        .collect();
    // The task that begins later waits for the one that is under way, whoever began it. Between
    // tasks that begin together these decide, in this order: a task that leads none of the
    // person's other tasks waits; a task that no other task waits for (it has free slack); the
    // less important task; the task with more total slack; a person who can wait without their
    // task ending later, because somebody else is busy with it for longer; the task lower in
    // the list. Slack is what it was before leveling moved anything. Seen in Microsoft Project
    // on 2026-12-24 on 32 small plans.
    let standard = |t: &Task| {
        let (free, total) = slack.get(&t.uid).copied().unwrap_or((t.calc.free_slack, t.calc.total_slack));
        let key = (leads.contains(&t.uid), free <= 0, t.priority, Reverse(total), Reverse(room[&t.uid]), Reverse(t.calc.id));
        (Reverse(t.calc.start), key)
    };
    match options.order {
        LevelOrder::IdOnly => tasks.sort_by_key(|t| Reverse(t.calc.id)),
        LevelOrder::Standard => tasks.sort_by_key(|t| standard(t)),
        LevelOrder::PriorityStandard => tasks.sort_by_key(|t| (t.priority, standard(t))),
    }
    // A task scheduled by hand gives way only when no other task can.
    tasks.sort_by_key(|t| t.mode == TaskMode::Manual);
    // When a single person may not wait on a task, the task with more people stays and the
    // others wait, a task scheduled by hand too: of tasks that begin together. Seen in
    // Microsoft Project on 2026-12-24 on ten plans with that option off, in its Standard order.
    if !options.assignments {
        let people = |t: &Task| {
            let works = |r: Uid| p.resource(r).is_some_and(|r| r.is_work());
            p.assignments_of(t.uid).filter(|a| a.units > 0.0 && works(a.resource_uid)).count()
        };
        match options.order {
            LevelOrder::IdOnly => {}
            LevelOrder::Standard => tasks.sort_by_key(|t| (Reverse(t.calc.start), people(t))),
            LevelOrder::PriorityStandard => tasks.sort_by_key(|t| (t.priority, Reverse(t.calc.start), people(t))),
        }
    }
    // A task whose people already begin at different times is not stopped as well.
    let staggered: HashSet<Uid> =
        p.assignments.iter().filter(|a| a.wait() > 0).map(|a| a.task_uid).collect();
    let may_split = |t: &Task| {
        options.split && splittable(t) && t.calc.start < clash.start && !staggered.contains(&t.uid)
    };
    let candidates: Vec<Uid> = tasks
        .iter()
        .filter(|t| options.covers(p, t.uid) && (movable(t, options) || may_split(t)))
        .map(|t| t.uid)
        .collect();
    for uid in candidates {
        let Some(t) = p.task(uid) else { continue };
        let start = t.calc.start;
        let (old, slack) = (t.leveling_delay, t.calc.total_slack);
        let finish = p.tasks.iter().map(|t| t.calc.finish).max();
        if may_split(t) {
            // Work in another plan cannot give way: it is waited for like a task that stays.
            let free = frees(p, clash, uid)?.into_iter().filter(|f| *f > clash.start).min();
            let new = match free {
                Some(free) => {
                    let after = worked_before(p, t, clash.start)?;
                    with_break(t, after, gap_between(p, t, clash.start, free)?)
                }
                None => None,
            };
            if let Some(new) = new {
                let (before, end) = (t.splits.clone(), t.calc.finish);
                if let Some(t) = p.task_mut(uid) {
                    t.splits = new;
                }
                schedule(p)?;
                let later = p.task(uid).is_some_and(|t| t.calc.finish > end);
                let slipped = p.tasks.iter().map(|t| t.calc.finish).max() > finish;
                if later && !(options.within_slack && (slipped || slack <= 0)) {
                    return Ok(true);
                }
                if let Some(t) = p.task_mut(uid) {
                    t.splits = before;
                }
                schedule(p)?;
            }
        }
        // Otherwise the task waits, if it may: only the person with too much work when others
        // are on it too, else all of it.
        if !p.task(uid).is_some_and(|t| movable(t, options)) {
            continue;
        }
        if options.assignments && wait_alone(p, uid, clash, options)? {
            return Ok(true);
        }
        let Some(target) = frees(p, clash, uid)?.into_iter().filter(|f| *f > start).min() else {
            continue;
        };
        // A delay counts from where the task would start without one. A task that has waited
        // before may have been carried over a night or a weekend since, so that moment is
        // asked for instead of worked back from where the task is now.
        let base = if old == 0 {
            start
        } else {
            if let Some(t) = p.task_mut(uid) {
                t.leveling_delay = 0;
            }
            schedule(p)?;
            p.task(uid).map_or(start, |t| t.calc.start)
        };
        let delay = (target - base).num_minutes();
        if let Some(t) = p.task_mut(uid) {
            t.leveling_delay = delay;
        }
        schedule(p)?;
        let moved = p.task(uid).is_some_and(|t| t.calc.start > start);
        let slipped = p.tasks.iter().map(|t| t.calc.finish).max() > finish;
        if moved && !(options.within_slack && (slipped || slack <= 0)) {
            return Ok(true);
        }
        if let Some(t) = p.task_mut(uid) {
            t.leveling_delay = old;
        }
        schedule(p)?;
    }
    Ok(false)
}

/// The moments at which the person of the clash is done with each of its other tasks than `uid`,
/// and with their work in another plan. On a task where people begin at different times that is
/// the end of their own turn, not of the task.
fn frees(p: &Project, clash: &Overallocation, uid: Uid) -> Result<Vec<NaiveDateTime>, ScheduleError> {
    let mut out: Vec<NaiveDateTime> = clash.outside_until.into_iter().collect();
    for t in clash.tasks.iter().filter(|u| **u != uid).filter_map(|u| p.task(*u)) {
        let own = p.assignments_of(t.uid).find(|a| a.resource_uid == clash.resource);
        let turn = match own {
            Some(a) => assignment_parts(p, t, a)?.last().map(|x| x.finish),
            None => None,
        };
        out.push(turn.unwrap_or(t.calc.finish));
    }
    Ok(out)
}

/// Makes only the person with too much work wait on task `uid`, until another task of the clash
/// is finished. Only on a task that is worked in one piece, by that person and at least one
/// other, and that sets its own dates.
fn wait_alone(
    p: &mut Project,
    uid: Uid,
    clash: &Overallocation,
    options: &LevelOptions,
) -> Result<bool, ScheduleError> {
    let Some(t) = p.task(uid) else { return Ok(false) };
    let people = |p: &Project| {
        p.assignments_of(uid).filter(|a| p.resource(a.resource_uid).is_some_and(|r| r.is_work())).count()
    };
    let Some(a) = p.assignments_of(uid).find(|a| a.resource_uid == clash.resource && a.units > 0.0) else {
        return Ok(false);
    };
    if t.mode != TaskMode::Auto || t.live_splits().next().is_some() || people(p) < 2 {
        return Ok(false);
    }
    let (id, old, slack) = (a.uid, a.leveling_delay, t.calc.total_slack);
    let begins = |p: &Project| -> Result<Option<NaiveDateTime>, ScheduleError> {
        let (Some(t), Some(a)) = (p.task(uid), p.assignments.iter().find(|a| a.uid == id)) else {
            return Ok(None);
        };
        Ok(assignment_parts(p, t, a)?.first().map(|x| x.start))
    };
    let Some(before) = begins(p)? else { return Ok(false) };
    let Some(target) = frees(p, clash, uid)?.into_iter().filter(|f| *f > before).min() else {
        return Ok(false);
    };
    let finish = p.tasks.iter().map(|t| t.calc.finish).max();
    // The wait is counted in the person's working time, from the task's start.
    let delay = if t.duration.elapsed {
        (target - t.calc.start).num_minutes()
    } else {
        let own = Calendars::new(p)?.assignment(p, t, clash.resource);
        own.working_duration_between(own.next_work(t.calc.start), target)
    };
    let (task_delay, all) = (t.leveling_delay, delays_of(p, uid));
    let set = |p: &mut Project, delay: i64| {
        if let Some(a) = p.assignments.iter_mut().find(|a| a.uid == id) {
            a.leveling_delay = delay;
        }
    };
    set(p, delay);
    schedule(p)?;
    let moved = begins(p)?.is_some_and(|now| now > before);
    let slipped = p.tasks.iter().map(|t| t.calc.finish).max() > finish;
    if moved && !(options.within_slack && (slipped || slack <= 0)) {
        settle(p, uid)?;
        let slipped = p.tasks.iter().map(|t| t.calc.finish).max() > finish;
        if !(options.within_slack && slipped) {
            return Ok(true);
        }
    }
    // Back to how it was, whatever was tried.
    for (id, delay) in all {
        if let Some(a) = p.assignments.iter_mut().find(|a| a.uid == id) {
            a.leveling_delay = delay;
        }
    }
    if let Some(t) = p.task_mut(uid) {
        t.leveling_delay = task_delay;
    }
    set(p, old);
    schedule(p)?;
    Ok(false)
}

/// The wait of every person on a task, by the assignment's uid.
fn delays_of(p: &Project, uid: Uid) -> Vec<(Uid, i64)> {
    p.assignments_of(uid).map(|a| (a.uid, a.leveling_delay)).collect()
}

/// When everybody on a task waits, the task itself begins later, with the first of them, and
/// each person waits only for what is left: that is how Microsoft Project writes it.
fn settle(p: &mut Project, uid: Uid) -> Result<(), ScheduleError> {
    let Some(t) = p.task(uid) else { return Ok(()) };
    let work = |p: &Project, a: &core_model::Assignment| p.resource(a.resource_uid).is_some_and(|r| r.is_work());
    if p.assignments_of(uid).any(|a| work(p, a) && a.leveling_delay == 0) {
        return Ok(());
    }
    let mut turns = vec![];
    for a in p.assignments_of(uid).filter(|a| work(p, a)) {
        if let Some(first) = assignment_parts(p, t, a)?.first() {
            turns.push((a.uid, a.resource_uid, first.start));
        }
    }
    let Some(earliest) = turns.iter().map(|x| x.2).min() else { return Ok(()) };
    let (elapsed, old) = (t.duration.elapsed, t.leveling_delay);
    // Where the task would begin with no wait of its own.
    let base = if old == 0 {
        t.calc.start
    } else {
        if let Some(t) = p.task_mut(uid) {
            t.leveling_delay = 0;
        }
        schedule(p)?;
        p.task(uid).map_or(earliest, |t| t.calc.start)
    };
    let Some(t) = p.task(uid) else { return Ok(()) };
    let calendars = Calendars::new(p)?;
    let waits: Vec<(Uid, i64)> = turns
        .iter()
        .map(|(id, who, begin)| {
            let left = if elapsed {
                (*begin - earliest).num_minutes()
            } else {
                let own = calendars.assignment(p, t, *who);
                own.working_duration_between(own.next_work(earliest), *begin)
            };
            (*id, left.max(0))
        })
        .collect();
    if let Some(t) = p.task_mut(uid) {
        t.leveling_delay = (earliest - base).num_minutes().max(0);
    }
    for (id, wait) in waits {
        if let Some(a) = p.assignments.iter_mut().find(|a| a.uid == id) {
            a.leveling_delay = wait;
        }
    }
    schedule(p)?;
    Ok(())
}

/// Whether leveling is cleared for this task: for all of them without a choice.
fn chosen(only: Option<&[Uid]>, task: Uid) -> bool {
    only.is_none_or(|o| o.contains(&task))
}

/// The splits each task is left with when those that leveling made are taken away; with `only`,
/// just for those tasks.
pub fn clear_leveled_splits(p: &Project, only: Option<&[Uid]>) -> Vec<(Uid, Vec<Split>)> {
    p.tasks
        .iter()
        .filter(|t| chosen(only, t.uid) && t.splits.iter().any(|s| s.leveled))
        .map(|t| (t.uid, t.splits.iter().filter(|s| !s.leveled).copied().collect()))
        .collect()
}

/// The delays that undo all leveling; with `only`, just that of those tasks.
pub fn clear_leveling(p: &Project, only: Option<&[Uid]>) -> Vec<(Uid, i64)> {
    p.tasks.iter().filter(|t| chosen(only, t.uid) && t.leveling_delay != 0).map(|t| (t.uid, 0)).collect()
}

/// The same for the people leveling made wait by themselves, by the assignment's uid.
pub fn clear_assignment_delays(p: &Project, only: Option<&[Uid]>) -> Vec<(Uid, i64)> {
    p.assignments
        .iter()
        .filter(|a| chosen(only, a.task_uid) && a.leveling_delay != 0)
        .map(|a| (a.uid, 0))
        .collect()
}
