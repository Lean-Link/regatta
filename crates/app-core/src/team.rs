//! The Team Planner: each person's tasks side by side along the calendar, and below them the
//! tasks nobody has been given yet.

use crate::Result;
use chrono::{Duration as Span, NaiveDateTime};
use core_model::{Project, Task, Uid};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

pub(crate) fn team(p: &Project) -> Result<Value> {
    let tasks = live_leaves(p);
    let people: Vec<Uid> = p.resources.iter().filter(|r| r.is_work()).map(|r| r.uid).collect();
    let mut over: BTreeMap<Uid, Vec<Value>> = BTreeMap::new();
    for o in scheduler::overallocations(p)? {
        over.entry(o.resource).or_default().push(json!([o.start, o.finish]));
    }
    let outside = p.properties.pool.as_ref().map_or(&[][..], |l| &l.outside[..]);
    let mut taken: HashSet<Uid> = HashSet::new();
    let mut rows = vec![];
    for person in people {
        // With each task, the person's own turn on it where leveling made the people on the
        // task begin at different times.
        let mine: Vec<(&Task, Uid, Option<Turn>)> = tasks
            .iter()
            .filter_map(|t| {
                let a = p.assignments_of(t.uid).find(|a| a.resource_uid == person)?;
                let parts = scheduler::assignment_parts(p, t, a).unwrap_or_default();
                let turn = match (parts.first(), parts.last()) {
                    (Some(first), Some(last)) => Some((first.start, last.finish)),
                    _ => None,
                };
                Some((*t, a.uid, turn.filter(|x| *x != (t.calc.start, t.calc.finish))))
            })
            .collect();
        taken.extend(mine.iter().map(|(t, ..)| t.uid));
        // Work in other plans that share this person takes lines of its own, after the tasks.
        let elsewhere: Vec<_> = outside.iter().filter(|o| o.resource == person).collect();
        let mut spans: Vec<_> = mine
            .iter()
            .map(|(t, _, turn)| turn.map_or_else(|| room(t), |(start, finish)| (start, start, finish)))
            .collect();
        spans.extend(elsewhere.iter().map(|o| (o.start, o.start, o.finish)));
        let (lanes, at) = lanes(&spans);
        let items: Vec<Value> = mine
            .iter()
            .zip(&at)
            .map(|((t, a, turn), lane)| {
                let mut item = json!({ "task": t.uid, "assignment": a, "lane": lane });
                if let Some((start, finish)) = turn {
                    (item["start"], item["finish"]) = (json!(start), json!(finish));
                }
                item
            })
            .collect();
        let mut row = json!({
            "resource": person,
            "lanes": lanes,
            "items": items,
            "over": over.remove(&person).unwrap_or_default(),
        });
        if !elsewhere.is_empty() {
            row["outside"] = elsewhere
                .iter()
                .zip(&at[mine.len()..])
                .map(|(o, lane)| json!({
                    "project": o.project, "task": o.task, "start": o.start, "finish": o.finish,
                    "units": o.units, "lane": lane,
                }))
                .collect();
        }
        rows.push(row);
    }
    let free: Vec<&Task> = tasks.into_iter().filter(|t| !taken.contains(&t.uid)).collect();
    let (count, at) = lanes(&free.iter().map(|t| room(t)).collect::<Vec<_>>());
    let items: Vec<Value> =
        free.iter().zip(at).map(|(t, lane)| json!({ "task": t.uid, "lane": lane })).collect();
    Ok(json!({ "rows": rows, "unassigned": { "lanes": count, "items": items } }))
}

/// The tasks that are worked on: active, under active summaries, and not summaries themselves.
pub(crate) fn live_leaves(p: &Project) -> Vec<&Task> {
    let parents = p.parents();
    let mut live = vec![true; p.tasks.len()];
    for i in 0..p.tasks.len() {
        live[i] = p.tasks[i].active && parents[i].is_none_or(|q| live[q]);
    }
    (0..p.tasks.len()).filter(|i| live[*i] && !p.is_summary(*i)).map(|i| &p.tasks[i]).collect()
}

/// The room a task takes on its line. A milestone has no length but its mark has a width: it
/// keeps a day free on both sides.
fn room(t: &Task) -> Room {
    let c = &t.calc;
    let pad = if c.finish <= c.start { Span::days(1) } else { Span::zero() };
    (c.start, c.start - pad, c.finish + pad)
}

/// From when to when a person works on a task.
type Turn = (NaiveDateTime, NaiveDateTime);

/// When something begins, and from when to when its line is taken.
type Room = (NaiveDateTime, NaiveDateTime, NaiveDateTime);

/// Puts tasks that are under way at the same time on lines of their own: how many lines there
/// are, and the line of each task. A task keeps one line from its start to its finish, breaks
/// included, and the earliest task takes the top line.
fn lanes(spans: &[Room]) -> (usize, Vec<usize>) {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|i| (spans[*i].0, *i));
    let mut ends: Vec<NaiveDateTime> = vec![];
    let mut at = vec![0; spans.len()];
    for i in order {
        let (_, start, finish) = spans[i];
        let lane = ends.iter().position(|e| *e <= start).unwrap_or(ends.len());
        if lane == ends.len() {
            ends.push(finish);
        } else {
            ends[lane] = finish;
        }
        at[i] = lane;
    }
    (ends.len(), at)
}
