//! Numbers behind the reports dashboard.

use crate::{App, Result};
use chrono::NaiveDate;
use core_model::Project;
use scheduler::{EarnedValue, ScheduleReport};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) fn reports(p: &Project, report: &ScheduleReport) -> Result<Value> {
    let status = App::status(p);
    let evm = scheduler::earned_value(p, status)?;
    let top = |e: &EarnedValue| {
        p.task(e.task).is_some_and(|t| t.outline_level == 1 && t.active)
    };
    let sum = |f: fn(&EarnedValue) -> f64| evm.iter().filter(|e| top(e)).map(f).sum::<f64>();
    let total = EarnedValue::from_parts(0, sum(|e| e.bac), sum(|e| e.pv), sum(|e| e.ev), sum(|e| e.ac));

    let tops: Vec<_> = p.tasks.iter().filter(|t| t.outline_level == 1 && t.active).collect();
    let add = |f: fn(&core_model::TaskCalc) -> f64| tops.iter().map(|t| f(&t.calc)).sum::<f64>();
    let duration: f64 = add(|c| c.duration as f64);
    let done: f64 = add(|c| c.duration as f64 * c.percent_complete / 100.0);

    // Work left at the end of each day: as scheduled, and as reported up to the status date.
    let mut by_day: BTreeMap<NaiveDate, (f64, f64)> = BTreeMap::new();
    for d in scheduler::daily_work(p)? {
        let slot = by_day.entry(d.date).or_default();
        slot.0 += d.minutes;
        slot.1 += d.actual_minutes;
    }
    let all: f64 = by_day.values().map(|v| v.0).sum();
    let (mut planned, mut actual) = (all, all);
    let burndown: Vec<Value> = by_day
        .iter()
        .map(|(date, (m, a))| {
            planned -= m;
            actual -= a;
            let shown = (*date <= status.date()).then_some(actual / 60.0);
            json!({"date": date, "planned": planned.max(0.0) / 60.0, "actual": shown})
        })
        .collect();

    let mut people: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
    for a in &p.assignments {
        let slot = people.entry(a.resource_uid).or_default();
        slot.0 += a.work as f64 / 60.0;
        slot.1 += a.cost;
    }
    let mut over: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
    for o in scheduler::overallocations(p)? {
        let max = p.resource(o.resource).map_or(1.0, |r| r.max_units);
        let slot = over.entry(o.resource).or_default();
        let hours = (o.finish - o.start).num_minutes() as f64 / 60.0;
        slot.0 += hours * (o.units - max);
        slot.1 = slot.1.max(o.units);
    }
    let name = |uid: &u32| p.resource(*uid).map(|r| r.name.clone()).unwrap_or_default();

    let mut milestones: Vec<_> = p
        .tasks
        .iter()
        .filter(|t| t.active && t.calc.milestone && t.percent_complete < 100.0)
        .collect();
    milestones.sort_by_key(|t| t.calc.finish);
    let late: Vec<_> = p
        .tasks
        .iter()
        .filter(|t| t.active && !t.calc.summary && t.calc.percent_complete < 100.0)
        .filter(|t| t.calc.deadline_missed || t.calc.finish < status || t.calc.finish_variance > 0)
        .collect();

    Ok(json!({
        "status": status,
        "start": report.start,
        "finish": report.finish,
        "percentComplete": if duration > 0.0 { 100.0 * done / duration } else { 0.0 },
        "work": add(|c| c.work as f64) / 60.0,
        "actualWork": add(|c| c.actual_work as f64) / 60.0,
        "cost": add(|c| c.cost),
        "actualCost": add(|c| c.actual_cost),
        "remainingCost": add(|c| c.remaining_cost),
        "hasBaseline": p.tasks.iter().any(|t| t.baseline(0).is_some()),
        "evm": total,
        "evmByTask": evm,
        "curve": scheduler::s_curve(p, status, 60)?,
        "burndown": burndown,
        "costByPhase": tops.iter().map(|t| json!({
            "name": t.name, "cost": t.calc.cost, "actual": t.calc.actual_cost,
            "baseline": t.baseline(0).map(|b| b.cost),
        })).collect::<Vec<_>>(),
        "resources": people.iter().map(|(uid, (work, cost))| json!({
            "uid": uid, "name": name(uid), "work": work, "cost": cost,
        })).collect::<Vec<_>>(),
        "overallocated": over.iter().map(|(uid, (hours, peak))| json!({
            "uid": uid, "name": name(uid), "hours": hours, "peak": peak,
        })).collect::<Vec<_>>(),
        "milestones": milestones.iter().map(|t| json!({
            "uid": t.uid, "name": t.name, "date": t.calc.finish,
            "late": t.calc.deadline_missed || t.calc.finish < status,
        })).collect::<Vec<_>>(),
        "late": late.iter().map(|t| json!({
            "uid": t.uid, "name": t.name, "finish": t.calc.finish,
            "variance": t.calc.finish_variance, "percentComplete": t.calc.percent_complete,
        })).collect::<Vec<_>>(),
    }))
}
