//! Earned value: how much was planned, done and spent by the status date.

use crate::cpm::{Calendars, ScheduleError, TaskTime};
use chrono::{Duration as Span, NaiveDateTime};
use core_model::{Project, Task, Uid};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarnedValue {
    pub task: Uid,
    /// Budget at completion (baseline cost).
    pub bac: f64,
    /// Planned value, BCWS.
    pub pv: f64,
    /// Earned value, BCWP.
    pub ev: f64,
    /// Actual cost, ACWP.
    pub ac: f64,
    pub sv: f64,
    pub cv: f64,
    pub spi: f64,
    pub cpi: f64,
    pub eac: f64,
    pub vac: f64,
    pub tcpi: f64,
}

impl EarnedValue {
    pub fn from_parts(task: Uid, bac: f64, pv: f64, ev: f64, ac: f64) -> Self {
        let ratio = |a: f64, b: f64| if b.abs() > 1e-9 { a / b } else { 0.0 };
        let cpi = ratio(ev, ac);
        // Without spending or progress there is no trend, so the rest is expected at budget.
        let eac = if cpi > 0.0 { ac + (bac - ev) / cpi } else { ac + (bac - ev) };
        Self {
            task,
            bac,
            pv,
            ev,
            ac,
            sv: ev - pv,
            cv: ev - ac,
            spi: ratio(ev, pv),
            cpi,
            eac,
            vac: bac - eac,
            tcpi: ratio(bac - ev, bac - ac),
        }
    }
}

/// Planned value of one task at a date, spread evenly over its baseline.
fn planned(t: &Task, time: &TaskTime, at: NaiveDateTime) -> f64 {
    let Some(b) = t.baseline(0) else { return 0.0 };
    if at >= b.finish {
        return b.cost;
    }
    if at <= b.start {
        return 0.0;
    }
    let total = time.between(b.start, b.finish);
    if total <= 0 {
        return 0.0;
    }
    b.cost * time.between(b.start, at) as f64 / total as f64
}

/// One row per task, in task order; summaries add up their subtasks. `status` is the date to
/// measure at.
pub fn earned_value(p: &Project, status: NaiveDateTime) -> Result<Vec<EarnedValue>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    let parents = p.parents();
    let n = p.tasks.len();
    let mut parts = vec![(0.0, 0.0, 0.0, 0.0); n];
    let mut live = vec![true; n];
    for i in 0..n {
        live[i] = p.tasks[i].active && parents[i].is_none_or(|q| live[q]);
    }
    for i in (0..n).rev() {
        let t = &p.tasks[i];
        if !live[i] {
            continue;
        }
        if !p.is_summary(i) {
            let bac = t.baseline(0).map_or(0.0, |b| b.cost);
            let percent = t.physical_percent.unwrap_or(t.percent_complete);
            // Nothing is earned or spent on work that starts after the status date.
            let begun = t.calc.start <= status;
            let ev = if begun { bac * percent / 100.0 } else { 0.0 };
            let ac = if begun { t.calc.actual_cost } else { 0.0 };
            parts[i] = (bac, planned(t, &calendars.task(p, t), status), ev, ac);
        }
        if let Some(q) = parents[i] {
            let (a, b, c, d) = parts[i];
            let up = &mut parts[q];
            *up = (up.0 + a, up.1 + b, up.2 + c, up.3 + d);
        }
    }
    Ok(p.tasks
        .iter()
        .zip(parts)
        .map(|(t, (bac, pv, ev, ac))| EarnedValue::from_parts(t.uid, bac, pv, ev, ac))
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurvePoint {
    pub date: NaiveDateTime,
    pub pv: f64,
    /// Earned and actual stop at the status date.
    pub ev: Option<f64>,
    pub ac: Option<f64>,
}

/// Cumulative planned, earned and actual cost at up to `points` + 1 evenly spaced dates.
pub fn s_curve(
    p: &Project,
    status: NaiveDateTime,
    points: usize,
) -> Result<Vec<CurvePoint>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    let leaves: Vec<usize> =
        (0..p.tasks.len()).filter(|&i| !p.is_summary(i) && p.tasks[i].active).collect();
    let time: Vec<TaskTime> = leaves.iter().map(|&i| calendars.task(p, &p.tasks[i])).collect();
    let dates = |i: &usize| {
        let t = &p.tasks[*i];
        let b = t.baseline(0);
        [
            Some(t.calc.start),
            Some(t.calc.finish),
            b.map(|b| b.start),
            b.map(|b| b.finish),
        ]
    };
    let all: Vec<NaiveDateTime> = leaves.iter().flat_map(dates).flatten().collect();
    let (Some(&from), Some(&to)) = (all.iter().min(), all.iter().max()) else { return Ok(vec![]) };
    let span = (to - from).num_minutes().max(1);
    let steps = points.max(1) as i64;
    let mut out = vec![];
    for k in 0..=steps {
        let date = from + Span::minutes(span * k / steps);
        let pv = leaves.iter().zip(&time).map(|(&i, time)| planned(&p.tasks[i], time, date)).sum();
        let (mut ev, mut ac) = (0.0, 0.0);
        for (&i, time) in leaves.iter().zip(&time) {
            let t = &p.tasks[i];
            // Progress is laid down evenly from the start of the task to where it has got to.
            let done = t.calc.actual_duration;
            if t.percent_complete <= 0.0 || date < t.calc.start {
                continue;
            }
            let share = if done > 0 {
                (time.worked(&t.parts(), date) as f64 / done as f64).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let earned = t.physical_percent.unwrap_or(t.percent_complete) / 100.0;
            ev += share * earned * t.baseline(0).map_or(0.0, |b| b.cost);
            ac += share * t.calc.actual_cost;
        }
        let past = date <= status;
        out.push(CurvePoint { date, pv, ev: past.then_some(ev), ac: past.then_some(ac) });
    }
    Ok(out)
}
