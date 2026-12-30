//! Work, cost, progress and variance, rolled up to summaries.

use crate::cpm::{Calendars, ScheduleError};
use crate::graph::Graph;
use chrono::{NaiveDateTime, TimeDelta as Span, Timelike};
use core_model::{resource::Accrual, Part, Project, Resource, ResourceKind, Task, Uid};
use std::collections::{HashMap, HashSet};

/// What an assignment costs.
#[derive(Clone, Copy, Default)]
struct Price {
    all: f64,
    /// How much of it is the charge per use, and how much is for overtime.
    per_use: f64,
    overtime: f64,
}

/// The cost of a work assignment, using the rate in force on each day it runs.
fn work_cost(
    p: &Project,
    calendars: &Calendars,
    a: &core_model::Assignment,
    r: &Resource,
    t: &Task,
) -> Price {
    let table = &r.rate_tables[usize::from(a.rate_table).min(4)];
    let first = r.rate_at(a.rate_table, t.calc.start);
    let regular = (a.work - a.overtime_work).max(0) as f64 / 60.0;
    let overtime = a.overtime_work as f64 / 60.0;
    let per_use = first.per_use * a.units.max(0.0);
    let at_once = Price { all: per_use + regular * first.standard + overtime * first.overtime, per_use, overtime: overtime * first.overtime };
    if table.len() <= 1 {
        return at_once;
    }
    let time = calendars.assignment(p, t, a.resource_uid);
    let parts = calendars.spans(p, t, a);
    let total: i64 = parts.iter().map(|x| time.working_duration_between(x.start, x.finish)).sum();
    if total <= 0 {
        return at_once;
    }
    let (mut cost, mut extra) = (per_use, 0.0);
    for (date, s) in parts.iter().flat_map(|x| time.segments(x.start, x.finish)) {
        // A new rate can begin with the first shift of a day, and not at midnight.
        let rate = r.rate_at(a.rate_table, date.and_time(Default::default()) + Span::minutes(i64::from(s.start)));
        let share = f64::from(s.end - s.start) / total as f64;
        cost += share * (regular * rate.standard + overtime * rate.overtime);
        extra += share * overtime * rate.overtime;
    }
    Price { all: cost, per_use, overtime: extra }
}

fn accrued(total: f64, percent: f64, how: Accrual) -> f64 {
    match how {
        Accrual::Prorated => total * percent / 100.0,
        Accrual::Start if percent > 0.0 => total,
        Accrual::End if percent >= 100.0 => total,
        _ => 0.0,
    }
}

/// What has been spent on an assignment of which so much of the time is over, of 1. The charge per use falls due as soon as work
/// begins; only the rest is spread over the task, that for overtime by the time and the other by the work.
fn spent(cost: Price, r: Option<&Resource>, a: &core_model::Assignment, part: f64) -> f64 {
    let how = r.map_or(Accrual::Prorated, |r| r.accrue_at);
    let done = done(r, a, part);
    match how {
        Accrual::Prorated if done > 0.0 && a.overtime_work > 0 && a.contour != core_model::Contour::Flat => {
            let regular = cost.all - cost.per_use - cost.overtime;
            cost.per_use + regular * a.contour.done(part * 100.0) + cost.overtime * part
        }
        Accrual::Prorated if done > 0.0 => cost.per_use + accrued(cost.all - cost.per_use, done * 100.0, how),
        _ => accrued(cost.all, done * 100.0, how),
    }
}

/// Percent complete as a phase shows it: a whole number that only reaches 100 when every task in
/// it is finished.
fn shown(percent: f64, unfinished: usize) -> f64 {
    if unfinished == 0 {
        100.0
    } else {
        percent.round().min(99.0)
    }
}

/// What each assignment costs.
fn costs(p: &Project, index: &HashMap<Uid, usize>, calendars: &Calendars) -> Vec<Price> {
    p.assignments
        .iter()
        .map(|a| {
            let task = index.get(&a.task_uid).map(|&i| &p.tasks[i]);
            let (Some(r), Some(t)) = (p.resource(a.resource_uid), task) else { return Price::default() };
            match r.kind {
                ResourceKind::Work => work_cost(p, calendars, a, r, t),
                ResourceKind::Material => {
                    let rate = r.rate_at(a.rate_table, t.calc.start);
                    Price { all: a.units * rate.standard + rate.per_use, per_use: rate.per_use, overtime: 0.0 }
                }
                ResourceKind::Cost => Price { all: a.cost_amount, ..Default::default() },
            }
        })
        .collect()
}

/// What somebody does on a scheduled task, as a file format that writes it down for each of them wants to know.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    /// The working minutes between the two.
    pub minutes: i64,
    /// The stretches of those in their own working time, in which the breaks of the task count too: from when to when, with the
    /// first at 0.
    pub stretches: Vec<(i64, i64)>,
    /// The same by the clock.
    pub parts: Vec<Part>,
    /// How many of those are done, to a tenth of a minute: all that lie before the moment that the task has come to.
    pub done: f64,
    /// Where they stopped, and where they go on.
    pub stop: NaiveDateTime,
    pub resume: NaiveDateTime,
    /// What it has cost so far.
    pub spent: f64,
    /// What the overtime costs, and how much of that is spent.
    pub overtime: [f64; 2],
}

/// How far a task has come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reached {
    /// How many of its minutes are done, to a tenth of one.
    pub minutes: f64,
    pub stop: NaiveDateTime,
    pub resume: NaiveDateTime,
}

/// How far a scheduled task has come that has begun; nothing for a summary and for one that has not.
pub(crate) fn reached(p: &Project, calendars: &Calendars, t: &Task) -> Option<Reached> {
    let c = &t.calc;
    let percent = percent(t);
    if percent <= 0.0 && (c.summary || t.actual_start.is_none()) {
        return None;
    }
    if percent >= 100.0 || !c.summary && t.actual_finish.is_some() {
        return Some(Reached { minutes: c.duration as f64, stop: c.finish, resume: c.finish });
    }
    let tenths = (c.duration as f64 * percent / 10.0).round() as i64;
    if tenths <= 0 || c.finish <= c.start {
        return Some(Reached { minutes: 0.0, stop: c.start, resume: c.start });
    }
    let (time, parts) = (calendars.task(p, t), t.parts());
    let crew = calendars.in_turns(p, t).then(|| calendars.crew(p, t, &time, |a| calendars.spans(p, t, a)));
    let worked = |until: NaiveDateTime| match &crew {
        None => time.worked(&parts, until),
        // The time between the turns of its people, when nobody works, is left out.
        Some(crew) => crew.between(c.start, until),
    };
    // The first moment by which so much is done.
    let when = |minutes: i64| {
        let (mut low, mut high) = (0, (c.finish - c.start).num_minutes());
        while low < high {
            let middle = (low + high) / 2;
            if worked(c.start + Span::minutes(middle)) >= minutes { high = middle } else { low = middle + 1 }
        }
        c.start + Span::minutes(low)
    };
    let next = when(tenths / 10 + 1) - Span::minutes(1);
    let (stop, resume) = match tenths % 10 {
        0 => (when(tenths / 10), next.max(c.start)),
        part => [next + Span::seconds(part * 6); 2].into(),
    };
    // Before a break it goes on at the next moment of work, and the break is part of what is left, as in Microsoft Project.
    let again = time.calendars.iter().map(|c| c.next_work(stop)).min().filter(|_| !t.duration.elapsed).unwrap_or(stop);
    let resume = if again >= stop { resume.min(again) } else { resume };
    Some(Reached { minutes: tenths as f64 / 10.0, stop, resume })
}

/// How far every task has come, in the order of the plan.
pub fn progress(p: &Project) -> Result<Vec<Option<Reached>>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    Ok(p.tasks.iter().map(|t| if t.calc.summary { None } else { reached(p, &calendars, t) }).collect())
}

/// How much of a task is done. The people on a summary go with it, and it goes by the tasks under it.
fn percent(t: &Task) -> f64 {
    match t.calc.summary {
        true if t.calc.percent_complete < 100.0 => 100.0 * t.calc.actual_duration as f64 / t.calc.duration.max(1) as f64,
        true => 100.0,
        false => t.percent_complete,
    }
}

/// Whether an assignment goes with its task from start to end, so that as much of it is done as of the task.
fn along(
    p: &Project,
    calendars: &Calendars,
    t: &Task,
    a: &core_model::Assignment,
    turn: &[Part],
) -> bool {
    let turn = (turn.first().map_or(t.calc.start, |x| x.start), turn.last().map_or(t.calc.finish, |x| x.finish));
    !p.resource(a.resource_uid).is_some_and(Resource::is_work)
        || turn == (t.calc.start, t.calc.finish) && !calendars.task(p, t).apart()
}

/// How much of the time of an assignment from `start` to `finish` is done, where it stopped and where it goes on, when its
/// task has come so far. Whatever falls before the moment that the task has come to is done, so that people with other days,
/// or less to do, are not all equally far.
fn come_to(
    p: &Project,
    calendars: &Calendars,
    t: &Task,
    a: &core_model::Assignment,
    turn: &[Part],
    far: Option<Reached>,
) -> (f64, NaiveDateTime, NaiveDateTime) {
    let (start, finish) = (turn.first().map_or(t.calc.start, |x| x.start), turn.last().map_or(t.calc.finish, |x| x.finish));
    let Some(far) = far else { return (0.0, start, start) };
    if percent(t) >= 100.0 || !t.calc.summary && t.actual_finish.is_some() {
        return (1.0, finish, finish);
    }
    if far.minutes <= 0.0 {
        return (0.0, start, start);
    }
    if along(p, calendars, t, a, turn) {
        return (far.minutes / t.calc.duration.max(1) as f64, far.stop, far.resume);
    }
    let own = calendars.assignment(p, t, a.resource_uid);
    let room = |start, finish| calendars.room_of(p, t, a, &Part { start, finish });
    let all = turn.iter().map(|x| room(x.start, x.finish)).sum::<i64>().max(1) as f64;
    let whole = far.stop.with_second(0).unwrap_or(far.stop);
    let seconds = f64::from(far.stop.second());
    let at_work = room(whole, whole + Span::minutes(1)) > 0;
    let until = |x: &Part| room(x.start, whole.min(x.finish));
    let before = turn.iter().filter(|x| x.start < whole).map(until).sum::<i64>() as f64
        + if at_work && whole >= start { seconds / 60.0 } else { 0.0 };
    match before / all {
        x if x >= 1.0 => (1.0, finish, finish),
        x if x <= 0.0 => (0.0, start, start),
        x if at_work && far.stop == far.resume => (x, far.stop, far.resume),
        x => (x, own.prev_work(whole), own.next_work(whole)),
    }
}

/// How much of each assignment of a task is done, of 1.
pub(crate) fn parts_done(p: &Project, calendars: &Calendars, t: &Task, a: &core_model::Assignment, far: Option<Reached>) -> f64 {
    // Most tasks have not begun or are over.
    if far.is_none() || t.calc.summary || t.percent_complete <= 0.0 || t.percent_complete >= 100.0 {
        return percent(t) / 100.0;
    }
    // When nobody has work until its end, a file said more about its people than there is place for here, such as somebody who
    // begins later. Then it is not known who has done what.
    let mut people = calendars.assignments(p, t.uid).filter(|a| p.resource(a.resource_uid).is_some_and(Resource::is_work));
    if !people.any(|a| calendars.own_turn(p, t, a).0.last().is_some_and(|x| x.finish >= t.calc.finish)) {
        return t.percent_complete / 100.0;
    }
    let turn = calendars.own_turn(p, t, a).0;
    if along(p, calendars, t, a, &turn) { t.percent_complete / 100.0 } else { come_to(p, calendars, t, a, &turn, far).0 }
}

/// The turn of every assignment, in the order of the plan.
pub fn turns(p: &Project) -> Result<Vec<Turn>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    let index: HashMap<Uid, usize> = p.tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).collect();
    let costs = costs(p, &index, &calendars);
    let far: Vec<Option<Reached>> = p.tasks.iter().map(|t| reached(p, &calendars, t)).collect();
    let turn = |(a, cost): (&core_model::Assignment, &Price)| {
        let i = *index.get(&a.task_uid).ok_or(ScheduleError::UnknownTask(a.task_uid))?;
        let t = &p.tasks[i];
        let (parts, minutes) = calendars.own_turn(p, t, a);
        let (part_done, stop, resume) = come_to(p, &calendars, t, a, &parts, far[i]);
        let r = p.resource(a.resource_uid);
        let spent = spent(*cost, r, a, part_done);
        let overtime = [cost.overtime, accrued(cost.overtime, part_done * 100.0, r.map_or(Accrual::Prorated, |r| r.accrue_at))];
        let room = |x: &Part| calendars.room_of(p, t, a, x);
        let stretches = along_time(&parts, minutes, room);
        let (start, finish) = (parts.first().map_or(t.calc.start, |x| x.start), parts.last().map_or(t.calc.finish, |x| x.finish));
        Ok(Turn { start, finish, minutes, stretches, parts, done: minutes as f64 * part_done, stop, resume, spent, overtime })
    };
    p.assignments.iter().zip(&costs).map(turn).collect()
}

/// Puts the parts of `minutes` of work one after the other in working time, with the breaks between them.
fn along_time(parts: &[Part], minutes: i64, room: impl Fn(&Part) -> i64) -> Vec<(i64, i64)> {
    let (mut out, mut at, mut left) = (vec![], 0, minutes);
    for (i, x) in parts.iter().enumerate() {
        if i > 0 {
            at += room(&Part { start: parts[i - 1].finish, finish: x.start });
        }
        // The last one has all that is left.
        let long = if i + 1 == parts.len() { left } else { room(x).min(left) };
        out.push((at, at + long));
        (at, left) = (at + long, left - long);
    }
    out
}

/// A stretch in which a task is worked on, by the clock and in its working time, in which its breaks count too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Busy {
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub from: i64,
    pub to: i64,
}

/// When every task is worked on, in the order of the plan: in one stretch, or in more if it has breaks or nobody works on it
/// between the turns of its people. Of a summary there are none.
pub fn busy(p: &Project) -> Result<Vec<Vec<Busy>>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    let of = |t: &Task| {
        if t.calc.summary {
            return vec![];
        }
        let time = calendars.task(p, t);
        let mut parts = t.parts();
        let crew = calendars.in_turns(p, t).then(|| calendars.crew(p, t, &time, |a| calendars.spans(p, t, a)));
        if let Some(crew) = &crew {
            let mut turns = crew.turns.clone();
            turns.sort_by_key(|x| x.start);
            parts = vec![Part { start: t.calc.start, finish: t.calc.start }];
            for x in turns {
                match parts.last_mut() {
                    Some(last) if time.between(last.finish, x.start) <= 0 => last.finish = last.finish.max(x.finish),
                    _ => parts.push(x),
                }
            }
            // Nobody may be there when it begins.
            parts.retain(|x| x.finish > x.start);
        }
        let room = |x: &Part| match &crew {
            // Of a break between two turns there is no more than its time in the days of the plan.
            Some(crew) if crew.between(x.start, x.finish) > 0 => crew.between(x.start, x.finish),
            _ => time.between(x.start, x.finish).max(0),
        };
        let times = along_time(&parts, t.calc.duration, room);
        parts.iter().zip(times).map(|(x, (from, to))| Busy { start: x.start, finish: x.finish, from, to }).collect()
    };
    Ok(p.tasks.iter().map(of).collect())
}

/// The part of an assignment's work that is done when so much of its time is over, both of 1.
fn done(r: Option<&Resource>, a: &core_model::Assignment, part: f64) -> f64 {
    match r {
        Some(r) if r.is_work() => a.done(part),
        _ => part,
    }
}

/// For each summary that is scheduled by hand, when what is under it begins and ends and the working time between, which need
/// not be its own dates and length.
pub fn under(p: &Project) -> Vec<Option<(NaiveDateTime, NaiveDateTime, i64)>> {
    let mut out = vec![None; p.tasks.len()];
    let (Ok(g), Ok(calendars)) = (Graph::build(p), Calendars::new(p)) else { return out };
    for i in (0..out.len()).filter(|&i| g.keeps_dates(i)) {
        let under = p.subtree(i).skip(1).filter(|&k| g.live[k]).map(|k| &p.tasks[k].calc);
        let under = under.fold(None, |a: Option<(_, _)>, c| {
            Some(a.map_or((c.start, c.finish), |(s, f)| (c.start.min(s), c.finish.max(f))))
        });
        out[i] = under.map(|(s, f)| (s, f, calendars.project.working_duration_between(s, f)));
    }
    out
}

/// How long the summaries are, and how much of each is done: every task under it counts by its length.
fn come_along(p: &mut Project, g: &Graph, calendars: &Calendars) {
    #[derive(Clone, Copy, Default)]
    struct Way {
        leaf: i64,
        done: f64,
        unfinished: usize,
        points: usize,
        points_done: f64,
    }
    let mut ways = vec![Way::default(); p.tasks.len()];
    // Children come after their parent, so walking backwards adds each one up exactly once.
    for i in (0..p.tasks.len()).rev() {
        let t = &mut p.tasks[i];
        let c = &mut t.calc;
        if g.summary[i] {
            let w = ways[i];
            c.duration = calendars.project.working_duration_between(c.start, c.finish);
            let exact = match w {
                w if w.leaf > 0 => 100.0 * w.done / w.leaf as f64,
                w if w.points > 0 => w.points_done / w.points as f64,
                _ => 0.0,
            };
            c.actual_duration = (c.duration as f64 * exact / 100.0).round() as i64;
            c.remaining_duration = c.duration - c.actual_duration;
            c.percent_complete = if w.points > 0 { shown(exact, w.unfinished) } else { 0.0 };
        } else {
            let done = (c.duration as f64 * t.percent_complete / 100.0).round();
            let unfinished = usize::from(t.percent_complete < 100.0);
            ways[i] = Way { leaf: c.duration, done, unfinished, points: 1, points_done: t.percent_complete };
        }
        if let (Some(q), true) = (g.parents[i], g.live[i]) {
            let (w, up) = (ways[i], &mut ways[q]);
            up.leaf += w.leaf;
            up.done += w.done;
            up.unfinished += w.unfinished;
            up.points += w.points;
            up.points_done += w.points_done;
        }
    }
}

/// People on a summary itself work at their units for as long as it lasts, so its tasks decide how much that is.
fn staff_summaries(p: &mut Project, index: &HashMap<Uid, usize>, calendars: &Calendars) {
    for k in 0..p.assignments.len() {
        let a = &p.assignments[k];
        let Some(t) = index.get(&a.task_uid).map(|&i| &p.tasks[i]).filter(|t| t.calc.summary) else { continue };
        let plain = a.contour == core_model::Contour::Flat && a.overtime_work == 0;
        if plain && p.resource(a.resource_uid).is_some_and(Resource::is_work) {
            let time = calendars.assignment(p, t, a.resource_uid).working_duration_between(t.calc.start, t.calc.finish);
            p.assignments[k].work = (time as f64 * a.units).round() as i64;
        }
    }
}

pub(crate) fn summarize(p: &mut Project, g: &Graph, calendars: &Calendars) {
    let index: HashMap<Uid, usize> =
        p.tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).collect();
    come_along(p, g, calendars);
    staff_summaries(p, &index, calendars);
    let costs = costs(p, &index, calendars);
    for (a, cost) in p.assignments.iter_mut().zip(&costs) {
        a.cost = cost.all;
    }

    let n = p.tasks.len();
    // Leaves first.
    // Work, cost, cost spent, and work done: with a work contour the work done follows the contour.
    let mut totals = vec![(0i64, 0.0f64, 0.0f64, 0.0f64); n];
    let far: Vec<_> = p.tasks.iter().map(|t| reached(p, calendars, t)).collect();
    for (a, cost) in p.assignments.iter().zip(&costs) {
        let (Some(&i), Some(r)) = (index.get(&a.task_uid), p.resource(a.resource_uid)) else {
            continue;
        };
        let part = parts_done(p, calendars, &p.tasks[i], a, far[i]);
        let done = done(Some(r), a, part);
        if r.is_work() {
            totals[i].0 += a.work;
            totals[i].3 += a.work as f64 * done;
        }
        totals[i].1 += a.cost;
        totals[i].2 += spent(*cost, Some(r), a, part);
    }
    for i in (0..n).filter(|&i| !g.summary[i]) {
        let t = &mut p.tasks[i];
        let percent = t.percent_complete;
        let c = &mut t.calc;
        c.percent_complete = percent;
        c.actual_duration = (c.duration as f64 * percent / 100.0).round() as i64;
        c.remaining_duration = c.duration - c.actual_duration;
        c.work = totals[i].0 + t.unassigned_work;
        c.actual_work = (totals[i].3 + t.unassigned_work as f64 * percent / 100.0).round() as i64;
        c.remaining_work = c.work - c.actual_work;
        c.percent_work_complete = if c.work > 0 { 100.0 * c.actual_work as f64 / c.work as f64 } else { percent };
        c.fixed_cost = t.fixed_cost;
        c.cost = totals[i].1 + t.fixed_cost;
        c.actual_cost = totals[i].2 + accrued(t.fixed_cost, percent, t.fixed_cost_accrual);
        c.remaining_cost = c.cost - c.actual_cost;
    }

    // Children come after their parent, so walking backwards adds each one up exactly once.
    #[derive(Clone, Copy, Default)]
    struct Sum {
        work: i64,
        actual_work: i64,
        cost: f64,
        actual_cost: f64,
        free: Option<i64>,
        late_start: Option<NaiveDateTime>,
        late_finish: Option<NaiveDateTime>,
        begun: bool,
    }
    let mut sums = vec![Sum::default(); n];
    let limit = p.properties.critical_slack_limit;
    let followed: HashSet<Uid> =
        p.tasks.iter().flat_map(|t| t.predecessors.iter().map(|d| d.predecessor)).collect();
    for i in (0..n).rev() {
        let fixed = p.tasks[i].fixed_cost;
        let accrual = p.tasks[i].fixed_cost_accrual;
        let deadline = p.tasks[i].deadline;
        let uid = p.tasks[i].uid;
        let begun = p.tasks[i].actual_start.is_some() || p.tasks[i].percent_complete > 0.0;
        let c = &mut p.tasks[i].calc;
        if g.summary[i] {
            let s = &mut sums[i];
            // What people do on the summary itself comes on top of the tasks under it.
            s.work += totals[i].0;
            s.actual_work += totals[i].3.round() as i64;
            s.cost += totals[i].1 + fixed;
            s.actual_cost += totals[i].2 + accrued(fixed, c.percent_complete, accrual);
            c.fixed_cost = fixed;
            (c.work, c.actual_work) = (s.work, s.actual_work);
            c.remaining_work = c.work - c.actual_work;
            (c.cost, c.actual_cost) = (s.cost, s.actual_cost);
            c.remaining_cost = c.cost - c.actual_cost;
            c.percent_work_complete = if c.work > 0 {
                100.0 * c.actual_work as f64 / c.work as f64
            } else {
                c.percent_complete
            };
            c.late_start = s.late_start.unwrap_or(c.late_start);
            c.late_finish = s.late_finish.unwrap_or(c.late_finish);
            // A phase is judged by its own dates. Once begun, only its finish can still slip.
            let finished = c.percent_complete >= 100.0;
            let room = calendars.project.working_duration_between(c.finish, c.late_finish);
            let begun = s.begun;
            c.total_slack = if finished {
                0
            } else if begun {
                room
            } else {
                room.min(calendars.project.working_duration_between(c.start, c.late_start))
            };
            // With nothing waiting on the phase itself, it can slip as far as the project allows.
            c.free_slack = if followed.contains(&uid) { s.free.unwrap_or(0) } else { c.total_slack };
            c.critical = !finished && s.free.is_some() && c.total_slack <= limit;
            c.deadline_missed = deadline.is_some_and(|x| c.finish > x);
        } else {
            let finished = c.percent_complete >= 100.0;
            sums[i] = Sum {
                work: c.work,
                actual_work: c.actual_work,
                cost: c.cost,
                actual_cost: c.actual_cost,
                free: (!finished).then_some(c.free_slack),
                late_start: Some(c.late_start),
                late_finish: Some(c.late_finish),
                begun,
            };
        }
        if let (Some(q), true) = (g.parents[i], g.live[i]) {
            let s = sums[i];
            let up = &mut sums[q];
            let least = |a: Option<i64>, b: Option<i64>| match (a, b) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            up.work += s.work;
            up.actual_work += s.actual_work;
            up.cost += s.cost;
            up.actual_cost += s.actual_cost;
            up.free = least(up.free, s.free);
            up.late_start = match (up.late_start, s.late_start) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            up.late_finish = match (up.late_finish, s.late_finish) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            up.begun |= s.begun;
        }
    }

    for t in &mut p.tasks {
        let b = t.baseline(0).copied();
        let c = &mut t.calc;
        let project = &calendars.project;
        (c.start_variance, c.finish_variance, c.duration_variance) = (0, 0, 0);
        (c.work_variance, c.cost_variance) = (0, 0.0);
        if let Some(b) = b {
            c.start_variance = project.working_duration_between(b.start, c.start);
            c.finish_variance = project.working_duration_between(b.finish, c.finish);
            c.duration_variance = c.duration - b.duration;
            c.work_variance = c.work - b.work;
            c.cost_variance = c.cost - b.cost;
        }
    }
}
