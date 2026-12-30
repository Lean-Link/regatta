//! Links between tasks.

use super::put::{hex, new_id, tenths};
use super::{live, task::Plan, Tables, WriteError};
use crate::container::{u16_at, u32_at};
use crate::package::Row;
use core_model::{Dependency, LagKind, LinkType, Uid};
use std::collections::{HashMap, HashSet};

// The fields are found by place, for the file's own list of them is not in the order of the records: the number of
// the link, the task it comes from, the one it goes to, its kind, its lag (at 14) and the unit of that.
pub const FROM_AT: usize = 4;
pub const TO_AT: usize = 8;
const KIND_AT: usize = 12;
const UNIT_AT: usize = 18;
const LONG: usize = 20;
/// The units of a lag in elapsed percent, which is a fixed length in the plan here.
const GROWS: [u16; 2] = [20, 52];
/// The mark of a link that gives its task the start.
const DRIVES: (usize, u8) = (8, 0x08);

/// The kind, the lag and its unit as they stand in a record.
fn told(l: &Dependency) -> Result<Vec<u8>, WriteError> {
    let kind: u16 = match l.kind {
        LinkType::Ff => 0,
        LinkType::Fs => 1,
        LinkType::Sf => 2,
        LinkType::Ss => 3,
    };
    let (lag, unit) = match l.lag.kind {
        LagKind::Percent => ((l.lag.value.clamp(-1_000_000, 1_000_000) as i32).to_le_bytes().into(), 19),
        kind => (tenths(l.lag.value)?, exchange::units::duration_format(l.lag.unit, kind == LagKind::Elapsed, false)),
    };
    Ok([&kind.to_le_bytes()[..], &lag, &(unit as u16).to_le_bytes()].concat())
}

impl Tables {
    /// Makes the links those of the plan as it is now.
    pub fn link(
        &mut self,
        was: &Plan,
        is: &Plan,
        old: &HashMap<Uid, usize>,
        new: &HashMap<Uid, usize>,
    ) -> Result<Vec<String>, WriteError> {
        let all = |plan: &Plan| -> HashMap<(Uid, Uid), Dependency> {
            let of =
                |t: &core_model::Task| t.predecessors.iter().map(|l| ((l.predecessor, t.uid), *l)).collect::<Vec<_>>();
            plan.project.tasks.iter().flat_map(of).collect()
        };
        let (before, after) = (all(was), all(is));
        let (drove, drives) = (was.driving(), is.driving());
        let ends = |r: &Row| live(r).then(|| u32_at(&r.data, FROM_AT).zip(u32_at(&r.data, TO_AT))).flatten();
        self.links.rows.retain(|r| ends(r).is_none_or(|e| !before.contains_key(&e) || after.contains_key(&e)));
        let mut there = HashSet::new();
        let mut fixed = vec![];
        for r in &mut self.links.rows {
            let Some((ends, now)) = ends(r).and_then(|e| Some((e, after.get(&e)?))) else {
                continue;
            };
            there.insert(ends);
            let length = |p: &Plan, i: usize| p.project.tasks[i].calc.duration;
            let pred = new.get(&ends.0).copied();
            let other_length = old.get(&ends.0).zip(pred).is_some_and(|(a, b)| length(was, *a) != length(is, b));
            // Such a lag grows with the task it follows, and does not in the plan here: it becomes what it is here.
            let grows = other_length && u16_at(&r.data, UNIT_AT).is_some_and(|u| GROWS.contains(&u));
            if before.get(&ends) != Some(now) || grows {
                if grows {
                    fixed.extend(new.get(&ends.1).map(|i| format!("'{}'", is.project.tasks[*i].name)));
                }
                if let Some(d) = r.data.get_mut(KIND_AT..LONG) {
                    d.copy_from_slice(&told(now)?);
                }
            }
            if drove.contains(&ends) != drives.contains(&ends) {
                if let Some(b) = r.entry2.get_mut(DRIVES.0) {
                    *b = *b & !DRIVES.1 | if drives.contains(&ends) { DRIVES.1 } else { 0 };
                }
            }
        }
        let mut number =
            self.links.rows.iter().filter(|r| live(r)).filter_map(|r| u32_at(&r.data, 0)).max().unwrap_or(0);
        for t in &is.project.tasks {
            for l in t.predecessors.iter().filter(|l| !there.contains(&(l.predecessor, t.uid))) {
                number += 1;
                let ends = [number, l.predecessor, t.uid].map(u32::to_le_bytes).concat();
                let data = [ends, told(l)?].concat();
                let data2 = [new_id(), self.guid(l.predecessor)?, self.guid(t.uid)?].concat();
                let mut entry2 = hex("000000000000000007");
                if drives.contains(&(l.predecessor, t.uid)) {
                    entry2[DRIVES.0] |= DRIVES.1;
                }
                self.links.rows.push(Row { entry: hex("0000000000000000dd00"), data, entry2, data2 });
            }
        }
        if fixed.is_empty() {
            return Ok(vec![]);
        }
        Ok(vec![format!(
            "The lag in elapsed percent before {} is now a fixed length of time, as it is in this program.",
            fixed.join(", ")
        )])
    }
}
