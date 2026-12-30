//! Which resources there are, whose days they work, and who works on what.

use super::calendars;
use super::people::{self, beside, calendar, field};
use super::put::{self, fits, new_id, Half, Put};
use super::task::{work, Plan};
use super::{is_blank, is_plain, live, not_yet, Tables, WriteError};
use crate::container::{f64_at, u32_at};
use crate::{rtf, MppError};
use chrono::NaiveDateTime;
use core_model::{Assignment, Contour, Project, Resource, ResourceKind, TaskMode, TaskType, Uid};
use std::collections::{HashMap, HashSet};

/// Puts the people of a plan in the form that a file has them in, so that two plans can be compared.
pub fn plain(p: &mut Project) {
    calendars::plain(p);
    // Hundredths of an amount, with many more digits behind them than anybody sees.
    let round = super::money;
    for r in &mut p.resources {
        r.notes = r.notes.replace("\r\n", "\n").trim_end().to_owned();
        r.max_units = round(r.max_units);
        r.rate_tables.iter_mut().flatten().for_each(|x| x.per_use = round(x.per_use));
    }
    let kinds: HashMap<Uid, ResourceKind> = p.resources.iter().map(|r| (r.uid, r.kind)).collect();
    for a in &mut p.assignments {
        let kind = kinds.get(&a.resource_uid).copied().unwrap_or_default();
        a.cost = 0.0;
        a.units = if kind == ResourceKind::Cost { 1.0 } else { round(a.units) };
        a.cost_amount = if kind == ResourceKind::Cost { round(a.cost_amount) } else { 0.0 };
        a.baselines.iter_mut().for_each(|b| b.cost = round(b.cost));
        if kind != ResourceKind::Work {
            a.baselines.iter_mut().for_each(|b| b.work = 0);
            (a.work, a.overtime_work, a.leveling_delay, a.delay, a.contour) = (0, 0, 0, 0, Contour::Flat);
        }
    }
    p.assignments.sort_by_key(|a| a.uid);
}

/// What the first thing is about the people of a plan that cannot be written yet.
pub fn unwritable(before: &Project, after: &Project) -> Option<String> {
    let known: HashMap<Uid, &Resource> = before.resources.iter().map(|r| (r.uid, r)).collect();
    for r in &after.resources {
        let was = known.get(&r.uid);
        let busy = |p: &Project| p.assignments.iter().any(|a| a.resource_uid == r.uid);
        if was.is_some_and(|w| w.kind != r.kind) && (busy(before) || busy(after)) {
            return Some(format!("another type for '{}', who is assigned to tasks", r.name));
        }
        // Microsoft Project has room for 25 rates in a table, by the date they begin.
        let odd = |rows: &Vec<core_model::CostRate>| {
            rows.is_empty()
                || rows.len() > 25
                || rows[0].from.is_some()
                || rows[1..].iter().any(|x| x.from.is_none_or(|d| !fits(d)))
                || rows[1..].windows(2).any(|x| x[0].from >= x[1].from)
        };
        if was.is_none_or(|w| w.rate_tables != r.rate_tables) && r.rate_tables.iter().any(odd) {
            return Some(format!("the rates of '{}'", r.name));
        }
    }
    for a in &after.assignments {
        let (Some(t), Some(r)) = (after.task(a.task_uid), after.resource(a.resource_uid)) else {
            return Some("somebody who is not in the plan".into());
        };
        if !(a.units.is_finite() && a.units >= 0.0 && a.cost_amount.is_finite()) {
            return Some(format!("the units of '{}' on '{}'", r.name, t.name));
        }
    }
    None
}

impl Tables {
    fn person_id(&self, uid: Uid) -> Result<(usize, [u8; 16]), WriteError> {
        let odd = || MppError::Damaged(format!("resource {uid} has no record"));
        let row = *self.person.get(&uid).ok_or_else(odd)?;
        Ok((row, *self.resources.rows[row].data2.first_chunk().ok_or_else(odd)?))
    }

    /// Makes the resources those of the plan as it is now, with their calendars.
    pub fn staff(
        &mut self,
        (was, is): (&Plan, &Plan),
        ids: &HashMap<Uid, [u8; 16]>,
        now: NaiveDateTime,
    ) -> Result<Vec<String>, WriteError> {
        let (before, after) = (was.project, is.project);
        let mut notes = vec![];
        let old: HashMap<Uid, usize> = before.resources.iter().enumerate().map(|(j, r)| (r.uid, j)).collect();
        let still: HashSet<Uid> = after.resources.iter().map(|r| r.uid).collect();
        let gone: HashSet<Uid> = old.keys().copied().filter(|u| !still.contains(u)).collect();
        if !gone.is_empty() {
            let of = |b: &[u8], at| u32_at(b, at).is_some_and(|u| gone.contains(&u));
            self.resources.rows.retain(|r| !(live(r) && of(&r.data, 4)));
            self.resources.take_out(|v| gone.contains(&v.uid));
            let theirs = |r: &crate::package::Row| live(r) && of(&r.data, calendar::OWNER_AT);
            let calendars: HashSet<u32> =
                self.calendars.rows.iter().filter(|r| theirs(r)).filter_map(|r| u32_at(&r.data, calendar::UID_AT)).collect();
            self.calendars.rows.retain(|r| !theirs(r));
            self.calendars.take_out(|v| calendars.contains(&v.uid));
            self.drop_work(|r| of(&r.data, 8));
            self.find();
        }
        for (j, r) in after.resources.iter().enumerate() {
            let from = old.get(&r.uid).copied();
            let (base, days) = calendars::days_of(after, r);
            let id = ids.get(&base).copied();
            if from.is_none() {
                let taken = |row: &crate::package::Row| {
                    live(row) && u32_at(&row.data, 4) == Some(r.uid) || is_blank(row) && u32_at(&row.data, 0) == Some(r.uid)
                };
                if self.resources.rows.iter().any(taken) {
                    return not_yet(format!("'{}', whose number is that of an empty row in this file", r.name));
                }
                self.hire(r.uid, (base, id.unwrap_or_default()), after, now)?;
            }
            // Of a material too, whose calendar means nothing.
            let earlier = from.map(|j| &before.resources[j]);
            if earlier.is_none_or(|e| r.is_work() || calendars::days_of(before, e).0 != base) {
                self.give_days(r, (base, id), days)?;
            }
            let row = self.person_id(r.uid)?.0;
            if earlier.is_some_and(|e| e.max_units != r.max_units)
                && self.resources.get(r.uid, beside::AVAILABILITY).is_some()
            {
                return not_yet(format!("other maximum units for '{}', whose availability changes over time", r.name));
            }
            let units = self.rate_units(row);
            let said = from.map(|j| was.resource(j, units));
            put::apply(said.as_deref(), &is.resource(j, units), &mut self.resources, &self.resource, row, r.uid)?;
            if earlier.map_or("", |e| &e.notes) != r.notes {
                if self.resources.get(r.uid, beside::NOTES).is_some_and(rtf::formatted) {
                    notes.push(format!(
                        "The formatting of the notes of '{}' is gone: this program writes notes as plain words.",
                        r.name
                    ));
                }
                put::apply(None, &is.resource_notes(j), &mut self.resources, &self.resource, row, r.uid)?;
            }
        }
        let order = |p: &Project| p.resources.iter().map(|r| r.uid).collect::<Vec<_>>();
        if order(before) != order(after) {
            self.order_people(&order(after))?;
        }
        self.adopt(after.properties.calendar_uid, ids);
        Ok(notes)
    }

    fn hire(&mut self, uid: Uid, base: (Uid, [u8; 16]), plan: &Project, now: NaiveDateTime) -> Result<(), WriteError> {
        let id = new_id();
        let own = self.next_calendar(plan);
        self.calendars.rows.push(people::new_calendar(own, (uid, id), base));
        let mut row = people::new_resource();
        let f = &self.resource;
        f.put(&mut row, field::UID, &uid.to_le_bytes())?;
        f.put(&mut row, field::CALENDAR, &own.to_le_bytes())?;
        for g in field::GUID {
            f.put(&mut row, g, &id)?;
        }
        self.resources.rows.push(row);
        self.person.insert(uid, self.resources.rows.len() - 1);
        people::usual(now).into_iter().for_each(|(field, value)| self.resources.set(uid, field, value));
        Ok(())
    }

    /// Gives every resource its number and its place in the order. Empty rows stay under the one they were under.
    fn order_people(&mut self, order: &[Uid]) -> Result<(), WriteError> {
        let f = &self.resource;
        let mut rows: Vec<(f64, usize, Option<Uid>)> = vec![];
        for (i, r) in self.resources.rows.iter_mut().enumerate() {
            if is_blank(r) {
                rows.push((f64_at(&r.data, 8).unwrap_or(f64::MAX), i, None));
            } else if live(r) {
                let uid = u32_at(&r.data, 4).filter(|u| *u != 0);
                let place = f64_at(f.bytes(r, field::ORDER, 8)?, 0).filter(|p| *p > 0.0).unwrap_or(f64::MAX);
                rows.extend(uid.map(|uid| (place, i, Some(uid))));
            }
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut last, mut under, mut at) = (None, HashMap::<_, Vec<usize>>::new(), HashMap::new());
        for (_, i, uid) in rows {
            match uid {
                Some(uid) => {
                    at.insert(uid, i);
                    last = Some(uid);
                }
                None => under.entry(last).or_default().push(i),
            }
        }
        let mut sheet = under.remove(&None).unwrap_or_default();
        for uid in order {
            sheet.extend(at.get(uid));
            sheet.extend(under.remove(&Some(*uid)).unwrap_or_default());
        }
        sheet.extend(under.into_values().flatten());
        for (n, i) in (1u32..).zip(sheet) {
            let row = &mut self.resources.rows[i];
            let place = f64::from(n) + 1.0;
            if is_blank(row) {
                row.data[4..8].copy_from_slice(&n.to_le_bytes());
                row.data[8..16].copy_from_slice(&place.to_le_bytes());
            } else {
                self.resource.put(row, field::ID, &n.to_le_bytes())?;
                self.resource.put(row, field::ORDER, &place.to_le_bytes())?;
            }
        }
        Ok(())
    }

    /// Takes away the work that nobody does any more, and the records of nobody where somebody works now.
    pub fn dismiss(&mut self, was: &Plan, is: &Plan) -> Result<(), WriteError> {
        let same = |a: &Assignment, b: &Assignment| (a.uid, a.task_uid, a.resource_uid) == (b.uid, b.task_uid, b.resource_uid);
        let now: HashMap<Uid, &Assignment> = is.project.assignments.iter().map(|a| (a.uid, a)).collect();
        let mut gone = HashSet::new();
        for a in &was.project.assignments {
            if now.get(&a.uid).is_some_and(|b| same(a, b)) {
                continue;
            }
            if let (Some(t), Some(before)) = (is.task_of(a), was.task_of(a)) {
                if !is_plain(before) && !before.calc.summary {
                    return not_yet(format!("taking somebody off '{}', {}", t.name, why(before)));
                }
            }
            gone.insert(a.uid);
        }
        let nobody: HashSet<u32> = self
            .nobody
            .iter()
            .filter(|(task, _)| is.staffed.contains(task))
            .filter_map(|(_, i)| u32_at(&self.work.rows[*i].data, 0))
            .collect();
        if gone.is_empty() && nobody.is_empty() {
            return Ok(());
        }
        self.drop_work(|r| u32_at(&r.data, 0).is_some_and(|u| gone.contains(&u) || nobody.contains(&u)));
        self.find();
        Ok(())
    }

    /// Writes who does what.
    pub fn employ(&mut self, was: &Plan, is: &Plan, now: NaiveDateTime) -> Result<(), WriteError> {
        let old: HashMap<Uid, usize> = was.project.assignments.iter().enumerate().map(|(k, a)| (a.uid, k)).collect();
        for (k, a) in is.project.assignments.iter().enumerate() {
            let (Some(t), Some(r)) = (is.task_of(a), is.person_of(a)) else { continue };
            let Some(says) = is.assignment(k) else { continue };
            let from = old.get(&a.uid).copied().filter(|_| self.does.contains_key(&a.uid));
            let said = from.and_then(|k| was.assignment(k));
            // Nobody new comes on a summary, but its people go along with it.
            let whole = is_plain(t) || t.calc.summary && from.is_some();
            // Microsoft Project ends such a task at once, or starts it at the end of the day before. The plan here does not.
            let idle = r.is_work() && a.work == 0 && t.calc.duration > 0;
            if idle && said.as_ref().is_none_or(|s| s.work != says.work) {
                return not_yet(format!("'{}' on '{}' without any work", r.name, t.name));
            }
            let Some(said) = said else {
                if !whole {
                    return not_yet(format!("somebody new on '{}', {}", t.name, why(t)));
                }
                let row = self.assign(a, now)?;
                for puts in [&says.work, &says.cost, &says.marks] {
                    put::apply(None, puts, &mut self.work, &self.assignment, row, a.uid)?;
                }
                continue;
            };
            let row = self.does[&a.uid];
            if said.work != says.work {
                let who = format!("'{}' on '{}'", r.name, t.name);
                if !whole {
                    return not_yet(format!("other dates, units or work for {who}, {}", why(t)));
                }
                self.understood(row, a.uid, &said.work, &says.work, &who)?;
            }
            for (said, says) in [(&said.work, &says.work), (&said.cost, &says.cost), (&said.marks, &says.marks)] {
                put::apply(Some(said), says, &mut self.work, &self.assignment, row, a.uid)?;
                put::all_dates(Some(said), says, &work::DATES, &mut self.work, &self.assignment, row)?;
            }
        }
        // Microsoft Project ends a task when the last of its people has nothing left to do. Here it can go on after that, when
        // the one with the most to do was taken off.
        for t in is.project.tasks.iter().filter(|t| t.task_type != TaskType::FixedDuration && t.mode == TaskMode::Auto) {
            let ends = |plan: &Plan| {
                let own = plan.project.assignments.iter().zip(&plan.turns).filter(|(a, _)| a.task_uid == t.uid);
                own.filter(|(a, _)| plan.person_of(a).is_some_and(Resource::is_work)).map(|(_, turn)| turn.finish).max()
            };
            let Some(last) = ends(is).filter(|last| t.active && t.actual_finish.is_none() && *last < t.calc.finish) else { continue };
            if was.project.task(t.uid).is_none_or(|w| w.calc.finish != t.calc.finish || ends(was) != Some(last)) {
                return not_yet(format!("the length of '{}', which goes on after the last of its people is done", t.name));
            }
        }
        Ok(())
    }

    /// Refuses to change a record that says something else than this program would have written there. The plan here does not have
    /// all that a file has: uneven work that was typed day by day, a material that is used by the hour or starts later than the
    /// task, or breaks in the work of somebody who does.
    pub fn understood(&mut self, row: usize, uid: Uid, said: &[Put], says: &[Put], who: &str) -> Result<(), WriteError> {
        let list = |puts: &[Put], field| {
            puts.iter().find_map(|p| match p {
                Put::Beside(f, value) if *f == field => value.clone(),
                _ => None,
            })
        };
        let there = [work::LEFT, work::DONE].map(|f| self.work.get(uid, f).map(<[u8]>::to_vec));
        let own = [work::LEFT, work::DONE].map(|f| list(said, f));
        // How far the work has come goes by a whole percentage here. As long as it is spread in the same way, other numbers
        // are the same work.
        let same = people::same_line(there.each_ref().map(Option::as_deref), own.each_ref().map(Option::as_deref));
        let come = |p: &Put| {
            let field = matches!(p, Put::Field(f, _) if *f == work::ACTUAL_WORK || *f == work::WORK[2]);
            field
                || matches!(p, Put::Beside(f, _) if [&[work::LEFT, work::DONE, work::OVERTIME_DONE][..], &work::OVERTIME[1..], &work::OVERTIME_COST].concat().contains(f))
                || matches!(p, Put::Mark(Half::First, 10 | 14, ..))
        };
        let date = |p: &Put| matches!(p, Put::Field(f, _) if work::DATES.contains(f));
        // The units always count, for how much of a material is used can go by the time, and so do the delays.
        let always = |p: &Put| matches!(p, Put::Field(work::UNITS | work::DELAY | work::LEVELING_DELAY, _));
        for (old, new) in said.iter().zip(says) {
            let ends = matches!(old, Put::Field(f, _) if work::ENDS.contains(f));
            let counts = always(old) || old != new && if date(old) { ends } else { !(same && come(old)) };
            if counts && !old.stands(&mut self.work, &self.assignment, row, uid)? {
                return not_yet(format!("other dates, units or work for {who}, whose work is spread in a way of its own"));
            }
        }
        Ok(())
    }

    fn assign(&mut self, a: &Assignment, now: NaiveDateTime) -> Result<usize, WriteError> {
        // The number of a record that holds the work of nobody is seen by nobody. If it is wanted here, that gets another.
        if self.does.contains_key(&a.uid) {
            return not_yet("somebody new, whose number is that of work on a task of another plan in this file");
        }
        self.last_work = self.last_work.max(a.uid);
        if let Some(i) = self.holders.remove(&a.uid) {
            let free = self.next_work();
            self.assignment.put(&mut self.work.rows[i], work::UID, &free.to_le_bytes())?;
            self.work.renumber(a.uid, free);
            self.holders.insert(free, i);
        }
        let mut row = people::new_work();
        let (task, person) = (self.guid(a.task_uid)?, self.person_id(a.resource_uid)?.1);
        let f = &self.assignment;
        f.put(&mut row, work::UID, &a.uid.to_le_bytes())?;
        f.put(&mut row, work::TASK, &a.task_uid.to_le_bytes())?;
        f.put(&mut row, work::RESOURCE, &a.resource_uid.to_le_bytes())?;
        f.put(&mut row, work::GUID, &new_id())?;
        f.put(&mut row, work::TASK_GUID, &task)?;
        f.put(&mut row, work::RESOURCE_GUID, &person)?;
        self.work.rows.push(row);
        people::usual_of_work(now).into_iter().for_each(|(field, value)| self.work.set(a.uid, field, value));
        self.does.insert(a.uid, self.work.rows.len() - 1);
        Ok(self.work.rows.len() - 1)
    }
}

/// Why the work on a task cannot be changed yet.
fn why(t: &core_model::Task) -> &'static str {
    match t.calc.summary {
        true => "a summary task",
        false => "which stands for another plan",
    }
}
