//! Work spread over days, and where people are booked beyond what they have.

use crate::cpm::{Calendars, ScheduleError};
use chrono::{Duration as Span, NaiveDate, NaiveDateTime};
use core_model::{Part, Project, Task, Uid};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Work of one assignment on one day, in minutes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayWork {
    pub assignment: Uid,
    pub task: Uid,
    pub resource: Uid,
    pub date: NaiveDate,
    pub minutes: f64,
    pub actual_minutes: f64,
    pub cost: f64,
}

/// A stretch of time in which a resource is asked for more than its maximum units.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overallocation {
    pub resource: Uid,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    /// Units asked for at the worst moment (1.0 = 100%).
    pub units: f64,
    pub tasks: Vec<Uid>,
    /// Part of the load is work in another plan (see `PoolLink::outside`), which ends then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside_until: Option<NaiveDateTime>,
}

/// Work in other plans stands in the sweep under numbers no task can have, from the top down.
const OUTSIDE: Uid = Uid::MAX / 2;

/// Tasks that count: active, with active parents. With their place in the plan.
fn live_tasks(p: &Project) -> impl Iterator<Item = (usize, &Task)> {
    let parents = p.parents();
    let mut live = vec![true; p.tasks.len()];
    for i in 0..p.tasks.len() {
        live[i] = p.tasks[i].active && parents[i].is_none_or(|q| live[q]);
    }
    p.tasks.iter().enumerate().filter(move |(i, _)| live[*i])
}

/// Those that are no summaries.
fn live_leaves(p: &Project) -> Vec<&Task> {
    live_tasks(p).filter(|(i, _)| !p.is_summary(*i)).map(|(_, t)| t).collect()
}

/// Day-by-day work and cost for every work assignment, on a scheduled project.
pub fn daily_work(p: &Project) -> Result<Vec<DayWork>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    let mut out = vec![];
    for (_, t) in live_tasks(p) {
        let far = crate::rollup::reached(p, &calendars, t);
        for a in calendars.assignments(p, t.uid) {
            let parts = calendars.spans(p, t, a);
            if a.work <= 0 || !p.resource(a.resource_uid).is_some_and(|r| r.is_work()) {
                continue;
            }
            // No work falls in the breaks of a task that is split.
            let mut days: BTreeMap<NaiveDate, f64> = BTreeMap::new();
            for &Part { start, finish } in &parts {
                if t.duration.elapsed {
                    for d in start.date().iter_days().take_while(|d| *d <= finish.date()) {
                        let from = d.and_time(Default::default()).max(start);
                        let to = (d.and_time(Default::default()) + Span::days(1)).min(finish);
                        let m = (to - from).num_minutes();
                        if m > 0 {
                            *days.entry(d).or_default() += m as f64;
                        }
                    }
                } else {
                    let time = calendars.assignment(p, t, a.resource_uid);
                    for (d, s) in time.segments(start, finish) {
                        *days.entry(d).or_default() += f64::from(s.end - s.start);
                    }
                }
            }
            let total: f64 = days.values().sum();
            if total <= 0.0 {
                continue;
            }
            let mut done = a.work as f64 * a.done(crate::rollup::parts_done(p, &calendars, t, a, far));
            // Each day's part of the work: its part of the time, weighed by the work contour.
            let mut at = 0.0;
            for (date, m) in days {
                // Flat is the plain share of the time, to the last digit.
                let part = match a.contour {
                    core_model::Contour::Flat => m / total,
                    c => c.between(at / total, (at + m) / total),
                };
                at += m;
                let minutes = a.work as f64 * part;
                let actual = minutes.min(done);
                done -= actual;
                out.push(DayWork {
                    assignment: a.uid,
                    task: t.uid,
                    resource: a.resource_uid,
                    date,
                    minutes,
                    actual_minutes: actual,
                    cost: a.cost * part,
                });
            }
        }
    }
    Ok(out)
}

/// With `only`, the work of every other task is left out, as if those tasks were not there.
/// The hour, day, week (from Sunday) or month that holds `t`, for a basis given in minutes.
fn period(t: NaiveDateTime, basis: i64) -> (NaiveDateTime, NaiveDateTime) {
    use chrono::{Datelike, Timelike};
    let day = t.date().and_time(Default::default());
    match basis {
        ..=60 => {
            let from = day + Span::hours(i64::from(t.hour()));
            (from, from + Span::hours(1))
        }
        61..=1440 => (day, day + Span::days(1)),
        1441..=10080 => {
            let from = day - Span::days(i64::from(t.weekday().num_days_from_sunday()));
            (from, from + Span::days(7))
        }
        _ => {
            let from = day - Span::days(i64::from(t.day0()));
            let (y, m) = if from.month() == 12 { (from.year() + 1, 1) } else { (from.year(), from.month() + 1) };
            (from, chrono::NaiveDate::from_ymd_opt(y, m, 1).map_or(from + Span::days(31), |d| d.and_time(Default::default())))
        }
    }
}

/// With a `basis` (60 = hour by hour, 1440 = day by day, and so on; 0 = every minute counts),
/// a stretch with too much at once only counts when the person is asked for more work in that
/// hour, day, week or month than they can do in it, as in Microsoft Project: two half days of
/// work that overlap for an hour are no overallocation day by day.
fn sweep(p: &Project, calendars: &Calendars, only: Option<&[Uid]>, basis: i64) -> Vec<Overallocation> {
    // Per resource: +units when a stretch of work begins, -units when it ends.
    let mut events: HashMap<Uid, Vec<(NaiveDateTime, f64, Uid)>> = HashMap::new();
    for t in live_leaves(p).into_iter().filter(|t| only.is_none_or(|o| o.contains(&t.uid))) {
        let (start, finish) = (t.calc.start, t.calc.finish);
        if finish <= start || t.percent_complete >= 100.0 {
            continue;
        }
        for a in calendars.assignments(p, t.uid) {
            if a.units <= 0.0 || !p.resource(a.resource_uid).is_some_and(|r| r.is_work()) {
                continue;
            }
            let list = events.entry(a.resource_uid).or_default();
            // The stretches of working time, in order; a work contour asks for less than the
            // units in most of them.
            let mut stretches: Vec<(NaiveDateTime, f64)> = vec![];
            for Part { start, finish } in calendars.spans(p, t, a) {
                if t.duration.elapsed {
                    stretches.push((start, (finish - start).num_minutes() as f64));
                    continue;
                }
                for (d, s) in calendars.assignment(p, t, a.resource_uid).segments(start, finish) {
                    let day = d.and_time(Default::default());
                    stretches.push((day + Span::minutes(i64::from(s.start)), f64::from(s.end - s.start)));
                }
            }
            let total: f64 = stretches.iter().map(|s| s.1).sum();
            let mut at = 0.0;
            for (start, len) in stretches {
                for (from, to, part) in a.contour.pieces(total, at, len) {
                    list.push((start + Span::minutes(from.round() as i64), a.units * part, t.uid));
                    list.push((start + Span::minutes(to.round() as i64), -a.units * part, t.uid));
                }
                at += len;
            }
        }
    }
    // What the other plans that share these resources ask of them. It only counts toward the
    // whole plan: a selection is looked at as if nothing else were there.
    let outside = p.properties.pool.as_ref().map_or(&[][..], |l| &l.outside[..]);
    if only.is_none() {
        for (i, o) in outside.iter().enumerate().filter(|(_, o)| o.units > 0.0 && o.finish > o.start) {
            let list = events.entry(o.resource).or_default();
            list.push((o.start, o.units, Uid::MAX - i as Uid));
            list.push((o.finish, -o.units, Uid::MAX - i as Uid));
        }
    }
    let mut out = vec![];
    for r in p.resources.iter().filter(|r| r.is_work()) {
        let Some(mut list) = events.remove(&r.uid) else { continue };
        list.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let first = out.len();
        let mut running: BTreeMap<Uid, f64> = BTreeMap::new();
        let mut k = 0;
        while k < list.len() {
            let now = list[k].0;
            while k < list.len() && list[k].0 == now {
                *running.entry(list[k].2).or_default() += list[k].1;
                k += 1;
            }
            running.retain(|_, u| *u > 1e-9);
            let load: f64 = running.values().sum();
            let Some(next) = list.get(k).map(|e| e.0) else { break };
            if load <= r.max_units + 1e-6 {
                continue;
            }
            let tasks: Vec<Uid> = running.keys().copied().filter(|u| *u < OUTSIDE).collect();
            // Too much work in other plans alone is theirs to sort out.
            if tasks.is_empty() {
                continue;
            }
            let outside_until = running
                .keys()
                .filter(|u| **u >= OUTSIDE)
                .filter_map(|u| outside.get((Uid::MAX - u) as usize))
                .map(|o| o.finish)
                .min();
            match out.last_mut() {
                Some(Overallocation { resource, finish, units, tasks: same, .. })
                    if *resource == r.uid && *finish == now && *same == tasks =>
                {
                    *finish = next;
                    *units = units.max(load);
                }
                _ => out.push(Overallocation {
                    resource: r.uid,
                    start: now,
                    finish: next,
                    units: load,
                    tasks,
                    outside_until,
                }),
            }
        }
        if basis > 0 {
            // Work asked for between two moments: the load between each pair of events.
            let asked = |from: NaiveDateTime, to: NaiveDateTime| {
                let (mut load, mut sum) = (0.0, 0.0);
                for w in 0..list.len() {
                    load += list[w].1;
                    let (a, b) = (list[w].0.max(from), list.get(w + 1).map_or(list[w].0, |e| e.0).min(to));
                    if b > a {
                        sum += load * (b - a).num_minutes() as f64;
                    }
                }
                sum
            };
            let time = calendars.person(p, r.uid);
            let too_much = |o: &Overallocation| {
                let mut at = o.start;
                while at < o.finish {
                    let (from, to) = period(at, basis);
                    let can = time.working_duration_between(from, to) as f64 * r.max_units;
                    if asked(from, to) > can + 0.5 {
                        return true;
                    }
                    at = to;
                }
                false
            };
            let kept: Vec<Overallocation> = out.drain(first..).filter(too_much).collect();
            out.extend(kept);
        }
    }
    out.sort_by_key(|o| (o.start, o.resource));
    out
}

/// The overallocated stretches leveling looks at: of all tasks or of `only` these, on a basis
/// of minutes (0), hours (60), days (1440), weeks (10080) or months.
pub(crate) fn clashes(p: &Project, only: Option<&[Uid]>, basis: i64) -> Result<Vec<Overallocation>, ScheduleError> {
    Ok(sweep(p, &Calendars::new(p)?, only, basis))
}

/// The stretches in which the person of assignment `a` works on the scheduled task `t`: the
/// task's own, or their own turn when leveling made them begin after the others.
pub fn assignment_parts(p: &Project, t: &Task, a: &core_model::Assignment) -> Result<Vec<Part>, ScheduleError> {
    Ok(Calendars::new(p)?.spans(p, t, a))
}

/// Every overallocated stretch, earliest first, on a scheduled project.
pub fn overallocations(p: &Project) -> Result<Vec<Overallocation>, ScheduleError> {
    Ok(sweep(p, &Calendars::new(p)?, None, 0))
}

/// The stretches in which these tasks alone, without any other, ask too much of somebody.
pub fn overallocations_among(p: &Project, tasks: &[Uid]) -> Result<Vec<Overallocation>, ScheduleError> {
    Ok(sweep(p, &Calendars::new(p)?, Some(tasks), 0))
}

pub(crate) fn overallocated_tasks(p: &Project, calendars: &Calendars) -> HashSet<Uid> {
    sweep(p, calendars, None, 0).into_iter().flat_map(|o| o.tasks).collect()
}
