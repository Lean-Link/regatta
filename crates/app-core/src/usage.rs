//! Timephased work for the usage views and the histogram.

use crate::Result;
use core_model::{Project, Uid};
use scheduler::WorkTime;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) fn usage(p: &Project) -> Result<Value> {
    let days = scheduler::daily_work(p)?;
    let over = scheduler::overallocations(p)?;
    let mut by_assignment: BTreeMap<Uid, Vec<Value>> = BTreeMap::new();
    for d in &days {
        by_assignment.entry(d.assignment).or_default().push(json!([
            d.date,
            d.minutes,
            d.actual_minutes,
            d.cost
        ]));
    }
    let range = days.iter().map(|d| d.date).min().zip(days.iter().map(|d| d.date).max());
    // How much each person could work on each day.
    let mut capacity: BTreeMap<Uid, Vec<Value>> = BTreeMap::new();
    if let Some((from, to)) = range {
        for r in p.resources.iter().filter(|r| r.is_work()) {
            let uid = r.calendar_uid.unwrap_or(p.properties.calendar_uid);
            let Some(time) = WorkTime::new(&p.calendars, uid) else { continue };
            let list = from
                .iter_days()
                .take_while(|d| *d <= to)
                .map(|d| {
                    let m: u32 = time.shifts(d).iter().map(|s| s.end - s.start).sum();
                    json!([d, f64::from(m) * r.max_units])
                })
                .collect();
            capacity.insert(r.uid, list);
        }
    }
    Ok(json!({ "work": by_assignment, "capacity": capacity, "overallocations": over }))
}
