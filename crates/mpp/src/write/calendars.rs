//! Which calendars there are, what they are called and what days they have, and whose days are their own.
//!
//! A file knows two kinds: base calendars, which have a name, and one for each resource, which builds on a base calendar and
//! has no name. In the plan here a calendar of the second kind can have a name and be shared.

use super::days::{tidy, Days7};
use super::people::{self, calendar};
use super::put::text;
use super::{live, not_yet, Tables, WriteError};
use crate::container::u32_at;
use crate::MppError;
use core_model::{Calendar, Project, Resource, Uid};
use std::collections::{HashMap, HashSet};

/// The longest name that Microsoft Project gives a calendar.
const LONGEST_NAME: usize = 51;

/// Whether a calendar says nothing but that it is as another one is.
fn is_bare(c: &Calendar) -> bool {
    c.base_uid.is_some() && c.week.iter().all(Option::is_none) && c.exceptions.is_empty() && c.work_weeks.is_empty()
}

/// The base calendar that somebody works by, and the calendars between them that say something else: one, in a file.
fn chain<'a>(p: &'a Project, r: &Resource) -> (Uid, Vec<&'a Calendar>) {
    let mut uid = r.calendar_uid.unwrap_or(p.properties.calendar_uid);
    let mut own = vec![];
    // No further than there are calendars, should they go round in a circle.
    for _ in 0..=p.calendars.len() {
        let Some(c) = p.calendar(uid) else { break };
        let Some(base) = c.base_uid else { return (uid, own) };
        if !is_bare(c) {
            own.push(c);
        }
        uid = base;
    }
    (p.properties.calendar_uid, own)
}

/// The base calendar of somebody, and the days that are their own.
pub fn days_of<'a>(p: &'a Project, r: &Resource) -> (Uid, Option<&'a Calendar>) {
    let (base, own) = chain(p, r);
    (base, own.first().copied())
}

/// Puts the calendars in the form that a file has them in: everybody with days of their own has a calendar for them alone.
pub fn plain(p: &mut Project) {
    let mut own = vec![];
    let of: Vec<Option<Uid>> = p
        .resources
        .iter()
        .map(|r| {
            // Only somebody who works has working hours.
            let (base, days) = r.is_work().then(|| days_of(p, r))?;
            let Some(days) = days else { return Some(base) };
            own.push(Calendar { uid: u32::MAX - r.uid, name: r.name.clone(), base_uid: Some(base), ..days.clone() });
            Some(u32::MAX - r.uid)
        })
        .collect();
    p.resources.iter_mut().zip(of).for_each(|(r, uid)| r.calendar_uid = uid);
    p.calendars.retain(|c| c.base_uid.is_none());
    p.calendars.extend(own);
    p.calendars.iter_mut().for_each(tidy);
    p.calendars.sort_by_key(|c| c.uid);
}

/// What the first thing is about the calendars of a plan that a file has no form for.
pub fn unwritable(before: &Project, after: &Project) -> Option<String> {
    let builds = |uid: Uid| after.calendar(uid).filter(|c| c.base_uid.is_some());
    if let Some(c) = builds(after.properties.calendar_uid) {
        return Some(format!("'{}' as the calendar of the plan, for it builds on another one", c.name));
    }
    for t in &after.tasks {
        if let Some(c) = t.calendar_uid.and_then(builds) {
            return Some(format!("'{}' as the calendar of '{}', for it builds on another one", c.name, t.name));
        }
    }
    for r in after.resources.iter().filter(|r| r.is_work()) {
        let days = chain(after, r).1;
        if days.len() > 1 {
            return Some(format!("the calendar of '{}', which builds on '{}', which builds on another one", r.name, days[1].name));
        }
    }
    let mut names = HashSet::new();
    for c in after.calendars.iter().filter(|c| c.base_uid.is_none()) {
        let as_before = before.calendar(c.uid).is_some_and(|b| b.base_uid.is_none() && b.name == c.name);
        let odd = c.name.trim().is_empty() || c.name.contains('\0') || c.name.encode_utf16().count() > LONGEST_NAME;
        if !as_before && odd {
            return Some(format!("the name of the calendar '{}'", c.name));
        }
        if !names.insert(c.name.to_lowercase()) {
            return Some(format!("two calendars with the name '{}'", c.name));
        }
    }
    None
}

/// Says which calendars, or names of them, a file has no place for. `own` are those of somebody in the file as it was.
pub fn notes(before: &Project, after: &Project, own: &HashSet<Uid>) -> Vec<String> {
    let mut out = vec![];
    for c in after.calendars.iter().filter(|c| c.base_uid.is_some()) {
        if own.contains(&c.uid) && before.calendar(c.uid).is_none_or(|b| b.name == c.name) {
            continue;
        }
        let whose: Vec<&Resource> = after.resources.iter().filter(|r| r.is_work() && chain(after, r).1.iter().any(|x| x.uid == c.uid)).collect();
        if whose.iter().any(|r| r.name == c.name) && whose.len() == 1 {
            continue;
        }
        let names: Vec<String> = whose.iter().map(|r| format!("'{}'", r.name)).collect();
        if let Some((last, others)) = names.split_last() {
            let (list, copies) = match others {
                [] => (last.clone(), ""),
                _ => (format!("{} and {last}", others.join(", ")), ", a copy for each"),
            };
            out.push(format!(
                "An .mpp file has no name for the calendar '{}': it is kept as the working time of {list}{copies}.",
                c.name
            ));
        // One that says nothing is no loss.
        } else if !own.contains(&c.uid) && !is_bare(c) {
            out.push(format!(
                "The calendar '{}' is not kept in an .mpp file: it builds on another one, and nobody works by it.",
                c.name
            ));
        }
    }
    let usual = |c: &&Calendar| c.base_uid.is_none() && c.name.eq_ignore_ascii_case("Standard");
    let gone = before.calendars.iter().find(usual).filter(|c| after.calendar(c.uid).is_none());
    if gone.is_some() && !after.calendars.iter().any(|c| usual(&c)) {
        out.push("Microsoft Project cannot do without a calendar called 'Standard': it adds one again when it opens the file.".into());
    }
    out
}

impl Tables {
    /// Where the records of the base calendars stand, or of those of the resources, by their number.
    fn calendar_rows(&self, base: bool) -> HashMap<Uid, usize> {
        let rows = self.calendars.rows.iter().enumerate().filter(|(_, r)| live(r));
        let rows = rows.filter(|(_, r)| u32_at(&r.data, calendar::OWNER_AT).is_some_and(|o| (o == u32::MAX) == base));
        rows.filter_map(|(i, r)| Some((u32_at(&r.data, calendar::UID_AT)?, i))).collect()
    }

    /// The calendars that belong to somebody, by number.
    pub fn own_calendars(&self) -> HashSet<Uid> {
        self.calendar_rows(false).into_keys().collect()
    }

    /// A number that no calendar has, in the file or in the plan.
    pub fn next_calendar(&self, plan: &Project) -> Uid {
        let used = self.calendars.rows.iter().filter(|r| live(r)).filter_map(|r| u32_at(&r.data, calendar::UID_AT));
        used.chain(plan.calendars.iter().map(|c| c.uid)).max().unwrap_or(0) + 1
    }

    /// Gives the calendar in `row` the days of `days`; without any, it is as its base is.
    fn set_days(&mut self, row: usize, days: Option<&Calendar>, base: bool) -> Result<(), WriteError> {
        let uid = u32_at(&self.calendars.rows[row].data, calendar::UID_AT).unwrap_or(0);
        let there = self.calendars.get(uid, calendar::DAYS).map(Days7::read).transpose()?;
        let bare = Calendar { base_uid: (!base).then_some(0), ..Calendar::derived(uid, "", 0) };
        let mut now = Calendar { base_uid: bare.base_uid, ..days.unwrap_or(&bare).clone() };
        tidy(&mut now);
        let mut file = there.clone().unwrap_or_else(Days7::new);
        let mut was = now.clone();
        file.say(&mut was, &self.usual_week);
        if was == now {
            return Ok(());
        }
        let bytes = if is_bare(&now) {
            None
        } else {
            let all = self.calendars.values.iter().filter(|v| v.field == calendar::DAYS);
            let mut last = 0;
            for v in all {
                last = Days7::read(&v.data)?.last_id().max(last);
            }
            file.become_those_of(&now, &mut last, &self.usual_week)?;
            Some(file.bytes())
        };
        let mark = &mut self.calendars.rows[row].entry[calendar::MARKS_AT];
        *mark = *mark & !calendar::HAS_DAYS | if bytes.is_some() { calendar::HAS_DAYS } else { 0 };
        match bytes {
            Some(bytes) => self.calendars.set(uid, calendar::DAYS, bytes),
            None => self.calendars.unset(uid, calendar::DAYS),
        }
        Ok(())
    }

    /// Makes the base calendars those of the plan. `ids` has one for each of them.
    pub fn arrange(&mut self, before: &Project, after: &Project, ids: &HashMap<Uid, [u8; 16]>) -> Result<(), WriteError> {
        let wanted: Vec<&Calendar> = after.calendars.iter().filter(|c| c.base_uid.is_none()).collect();
        let there: HashSet<Uid> = wanted.iter().map(|c| c.uid).collect();
        let gone: HashSet<Uid> = self.calendar_rows(true).into_keys().filter(|u| !there.contains(u)).collect();
        if !gone.is_empty() {
            let goes = |r: &crate::package::Row| {
                live(r)
                    && u32_at(&r.data, calendar::OWNER_AT) == Some(u32::MAX)
                    && u32_at(&r.data, calendar::UID_AT).is_some_and(|u| gone.contains(&u))
            };
            self.calendars.rows.retain(|r| !goes(r));
            self.calendars.take_out(|v| gone.contains(&v.uid));
        }
        // The number of somebody's own calendar is seen by nobody. If it is wanted here, that gets another.
        for (uid, row) in self.calendar_rows(false).into_iter().filter(|(uid, _)| there.contains(uid)) {
            let free = self.next_calendar(after);
            self.calendars.rows[row].data[calendar::UID_AT..calendar::UID_AT + 4].copy_from_slice(&free.to_le_bytes());
            self.calendars.renumber(uid, free);
            let owner = u32_at(&self.calendars.rows[row].data, calendar::OWNER_AT);
            if let Some(i) = owner.and_then(|o| self.person.get(&o).copied()) {
                self.resource.put(&mut self.resources.rows[i], people::field::CALENDAR, &free.to_le_bytes())?;
            }
        }
        for c in wanted {
            let row = match self.calendar_rows(true).get(&c.uid) {
                Some(row) => *row,
                None => {
                    let id = ids.get(&c.uid).ok_or_else(|| MppError::Damaged(format!("calendar {} has no id", c.uid)))?;
                    self.calendars.rows.push(people::new_base_calendar(c.uid, *id));
                    self.calendars.set(c.uid, calendar::NAME, text(&c.name));
                    self.calendars.rows.len() - 1
                }
            };
            if before.calendar(c.uid).is_some_and(|b| b.name != c.name) {
                self.calendars.set(c.uid, calendar::NAME, text(&c.name));
            }
            self.set_days(row, Some(c), true)?;
        }
        Ok(())
    }

    /// Gives somebody their base calendar and the days of their own.
    pub fn give_days(
        &mut self,
        r: &Resource,
        (base, id): (Uid, Option<[u8; 16]>),
        days: Option<&Calendar>,
    ) -> Result<(), WriteError> {
        let theirs = |row: &crate::package::Row| live(row) && u32_at(&row.data, calendar::OWNER_AT) == Some(r.uid);
        let Some(row) = self.calendars.rows.iter().position(theirs) else {
            return not_yet(format!("the days of '{}', who has no calendar in this file", r.name));
        };
        self.rebase(row, base, id);
        if r.is_work() {
            self.set_days(row, days, false)?;
        }
        Ok(())
    }

    /// Puts the calendar in `row` on another base calendar, if that has an id.
    fn rebase(&mut self, row: usize, base: Uid, id: Option<[u8; 16]>) {
        let (Some(id), row) = (id, &mut self.calendars.rows[row]) else { return };
        if u32_at(&row.data, calendar::BASE_AT) == Some(base) {
            return;
        }
        row.data[calendar::BASE_AT..calendar::BASE_AT + 4].copy_from_slice(&base.to_le_bytes());
        if let Some(there) = row.data2.get_mut(calendar::BASE_ID_AT..calendar::BASE_ID_AT + 16) {
            there.copy_from_slice(&id);
        }
    }

    /// Puts whatever still builds on a calendar that is gone on that of the plan.
    pub fn adopt(&mut self, plan: Uid, ids: &HashMap<Uid, [u8; 16]>) {
        let there = self.calendar_rows(true);
        for row in self.calendar_rows(false).into_values() {
            if u32_at(&self.calendars.rows[row].data, calendar::BASE_AT).is_some_and(|b| !there.contains_key(&b)) {
                self.rebase(row, plan, ids.get(&plan).copied());
            }
        }
    }
}
