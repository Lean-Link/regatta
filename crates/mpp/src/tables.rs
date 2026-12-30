//! What the reader library leaves out, read from the plan's own tables.
//!
//! Where these things stand was found by comparing our own test plans (`testdata/mpp`) with the XML that
//! Microsoft Project saved of the same plans.

use crate::container::{f64_at, properties, records, text, u16_at, u32_at, Container};
use crate::elsewhere::{self, Elsewhere};
use crate::{described, rtf};
use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use core_model::{wbs, Contour, DayHours, WbsCode, WbsLevel};
use exchange::custom::Described;
use std::collections::{HashMap, HashSet};

/// The entries of the plan's own list of properties.
const NAME: u32 = 0x0240_0008;
const CURRENCY: u32 = 0x0240_0010;
const CRITICAL_SLACK: u32 = 0x0240_0014;
const STATUS_DATE: u32 = 0x0240_0045;
const NEW_TASKS_MANUAL: u32 = 0x0240_13c8;
const WBS_MASK: u32 = 0x0240_138b;
const WBS_PREFIX: u32 = 0x0240_13be;
/// Where that list says what the bytes of an assignment's record mean.
const ASSIGNMENT_FIELDS: u32 = 0x0002_0017;

/// Fields kept beside the records, by number.
const HYPERLINK: u16 = 0xd7;
const CONTACT: u16 = 0x70;
const RECURRING: u16 = 0xca;
/// Words in place of a start, a finish and a duration.
pub const WORDS: [u16; 3] = [0x505, 0x506, 0x507];
/// The part of a task's WBS code that is its own, in a plan with a mask for the codes.
pub const WBS_PART: u16 = 0x18d;
/// A whole WBS code that was typed in a plan without a mask.
pub const WBS_TYPED: u16 = 0x10;
/// Of a resource: its hyperlink, and how much of it there is when.
const RESOURCE_HYPERLINK: u16 = 0x88;
const AVAILABILITY: u16 = 0x114;
/// The notes of an assignment.
const NOTES: u16 = 0x47;
const EARNED_VALUE_METHOD: u16 = 0x462;
/// The ten outline codes of a task, and of a resource: every other number from here.
const TASK_CODES: [u16; 10] = [0x1a1, 0x1a3, 0x1a5, 0x1a7, 0x1a9, 0x1ab, 0x1ad, 0x1af, 0x1b1, 0x1b3];
const RESOURCE_CODES: [u16; 10] = [0x117, 0x119, 0x11b, 0x11d, 0x11f, 0x121, 0x123, 0x125, 0x127, 0x129];
const WORK_LEFT: u16 = 49;
const WORK_DONE: u16 = 50;

/// The mark of a task that does not look at its people's calendars, among a record's marks.
const IGNORES_PEOPLE: usize = 77;
/// The mark of a summary task whose subtasks are not shown.
const COLLAPSED: usize = 57;
/// The marks of a cost resource and of a budget resource, among a record's second marks.
const COSTS: usize = 4;
const BUDGET: usize = 6;
/// The marks of a resource's twenty flags.
const FLAGS: [usize; 20] =
    [95, 96, 97, 98, 99, 100, 101, 102, 103, 94, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144];

/// A stretch of work in an assignment: from and to in working minutes since the work began, and how much.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub from: i64,
    pub to: i64,
    pub work: i64,
}

/// An assignment as its record has it, whether or not anybody has been given the work.
pub struct Planned {
    pub uid: i64,
    pub task: i64,
    /// Nobody when below zero.
    pub resource: i64,
    pub work: f64,
    pub start: Option<NaiveDateTime>,
    /// Where the work that is left begins.
    pub resume: Option<NaiveDateTime>,
    /// 1 to 7 for the named work contours, 8 for days that differ, 0 for even work.
    pub contour: usize,
    pub done: Vec<Stretch>,
    pub left: Vec<Stretch>,
    /// The breaks in what is left that leveling made.
    pub waits: Vec<(i64, i64)>,
    /// A material that is used by the hour, the day and so on.
    pub by_time: bool,
    pub notes: bool,
}

/// A hyperlink: its texts by their number. 0 is the name shown, 1 the address, 2 the place in the page, 3 the tip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hyperlink([String; 4]);

impl Hyperlink {
    pub fn address(&self) -> &str {
        &self.0[1]
    }
    /// There is more to it than its address.
    pub fn partial(&self) -> bool {
        !self.0[1].contains(self.0[0].trim()) || self.0[2..].iter().any(|t| !t.trim().is_empty())
    }
}

/// The bytes of a hyperlink to an address. What else the one before had is kept: a name that was not just its
/// address, a place in the page and a tip.
pub fn hyperlink_to(address: &str, before: &[u8]) -> Vec<u8> {
    let Hyperlink([name, old, place, tip]) = hyperlink(before);
    let name = if name.trim().is_empty() || old.contains(name.trim()) { address.to_owned() } else { name };
    let mut texts = vec![];
    for (number, t) in [&name, address, &place, &tip].into_iter().enumerate() {
        let t: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        // An empty text is only its end.
        for head in [t.len() as u32, number as u32, 12] {
            texts.extend(head.to_le_bytes());
        }
        texts.extend(t);
    }
    let whole = texts.len() as u32 + 12;
    [&whole.to_le_bytes()[..], &[0, 0, 1, 0], &4u32.to_le_bytes(), &texts].concat()
}

#[derive(Default)]
pub struct Extras {
    pub name: String,
    /// The hours of a base calendar on days that it does not mention.
    pub usual_week: [Option<DayHours>; 7],
    /// Which may be no sign at all.
    pub currency: Option<String>,
    /// In days.
    pub critical_slack: i64,
    pub status_date: Option<NaiveDateTime>,
    pub new_tasks_manual: bool,
    pub assignments: Vec<Planned>,
    /// Tasks that do not look at their people's calendars.
    pub ignores_people: HashSet<i64>,
    /// Tasks whose earned value goes by the physical % complete.
    pub measured: HashSet<i64>,
    pub hyperlinks: HashMap<i64, Hyperlink>,
    /// Tasks with somebody to ask about them.
    pub contacts: HashSet<i64>,
    pub recurring: HashSet<i64>,
    /// Manually scheduled tasks with words in place of a date or a duration.
    pub words_for_dates: HashSet<i64>,
    pub cost_resources: HashSet<i64>,
    pub budget_resources: HashSet<i64>,
    /// Resources that are there for a while only, or in changing numbers, with the most there is of each.
    pub changing: HashMap<i64, f64>,
    pub resource_hyperlinks: HashSet<i64>,
    /// The flags of each resource, from the first.
    pub resource_flags: HashMap<i64, [bool; 20]>,
    /// The mask that makes the WBS codes, and the part of its own of each task's code.
    pub wbs_mask: Option<WbsCode>,
    pub wbs_parts: HashMap<i64, String>,
    /// The codes typed without a mask.
    pub wbs_typed: HashMap<i64, String>,
    /// Summary tasks whose subtasks are not shown.
    pub collapsed: HashSet<i64>,
    /// The highest unique number of a task, also of one that the plan does not get: of another plan, or an empty row.
    pub highest_task: u32,
    pub elsewhere: Elsewhere,
    pub described: Vec<Described>,
    pub picked: described::Picked,
    /// What could not be kept.
    pub notes: Vec<String>,
    /// How many outline codes tasks and resources have been given.
    pub outline_codes: usize,
}

/// Tenths of a minute, and days since the last day of 1983.
pub fn date(b: &[u8], at: usize) -> Option<NaiveDateTime> {
    let (tenths, day) = (u16_at(b, at)?, u16_at(b, at + 2)?);
    if day == 0 || day == u16::MAX {
        return None;
    }
    let first = NaiveDate::from_ymd_opt(1983, 12, 31)?.and_hms_opt(0, 0, 0)?;
    first.checked_add_signed(TimeDelta::days(day.into()) + TimeDelta::minutes(i64::from(tenths) / 10))
}

/// The fields a table keeps beside its records: by unique number and field.
pub fn beside(c: &mut Container, table: &str, fields: &[u16]) -> HashMap<(i64, u16), Vec<u8>> {
    let (list, data) = (c.stream(&format!("{table}/VarMeta")), c.stream(&format!("{table}/Var2Data")));
    pointed_at(&list, &data, fields)
}

fn pointed_at(list: &[u8], data: &[u8], fields: &[u16]) -> HashMap<(i64, u16), Vec<u8>> {
    let count = u32_at(list, 8).unwrap_or(0) as usize;
    // Each value stands there once. A list that points many entries at one large value would fill the memory.
    let mut room = data.len();
    let mut out = HashMap::new();
    for item in list.get(24..).unwrap_or_default().as_chunks::<12>().0.iter().take(count) {
        let (Some(uid), Some(at), Some(field)) = (u32_at(item, 0), u32_at(item, 4), u16_at(item, 8)) else { continue };
        let at = at as usize;
        if !fields.contains(&field) {
            continue;
        }
        let Some(from) = at.checked_add(4) else { continue };
        let value = u32_at(data, at).and_then(|n| from.checked_add(n as usize)).and_then(|to| data.get(from..to));
        if let Some(v) = value.filter(|v| v.len() <= room) {
            room -= v.len();
            out.entry((i64::from(uid), field)).or_insert_with(|| v.to_vec());
        }
    }
    out
}

/// The stretches of a block of work: a head with the number of stretches, all the work and all the time,
/// then for each stretch the work and the time up to its end.
fn stretches(b: &[u8], head: usize, width: usize, time_at: usize) -> (usize, Vec<Stretch>) {
    // In thousandths of a minute, and in eightieths.
    let work = |v: f64| (v / 1000.0).clamp(0.0, 1.0e12);
    let time = |v: u32| (f64::from(v) / 80.0).round() as i64;
    let count = u16_at(b, 0).unwrap_or(0) as usize;
    if count == 0 {
        let whole = f64_at(b, 16).zip(u32_at(b, 24)).map(|(w, t)| Stretch { from: 0, to: time(t), work: work(w).round() as i64 });
        return (0, whole.into_iter().filter(|s| s.work > 0 && s.to > 0).collect());
    }
    // An idle stretch adds nothing but the last digits. The work of a cost is a small number, a hundredth of it smaller still.
    let least = (f64_at(b, 16).map_or(0.0, work) * 1e-6).clamp(1e-9, 0.5);
    let (mut out, mut done, mut from) = (vec![], 0.0, 0);
    for item in b.get(head..).unwrap_or_default().chunks_exact(width).take(count) {
        let (Some(w), Some(t)) = (f64_at(item, 0), u32_at(item, time_at)) else { break };
        let (upto, to) = (work(w), time(t));
        if upto - done > least && to > from {
            out.push(Stretch { from, to, work: (upto - done).round() as i64 });
        }
        (done, from) = (upto.max(done), to.max(from));
    }
    (count, out)
}

/// Whether there is a break in the work.
fn broken(work: &[Stretch]) -> bool {
    work.windows(2).any(|w| w[1].from > w[0].to)
}

/// Whether work is spread the way a contour spreads it, whatever breaks there are in it.
fn follows(contour: Contour, done: &[Stretch], left: &[Stretch]) -> bool {
    let all = || done.iter().chain(left);
    let (work, time) = (all().map(|s| s.work).sum::<i64>() as f64, all().map(|s| s.to - s.from).sum::<i64>() as f64);
    let mut at = 0.0;
    time > 0.0
        && all().all(|s| {
            let upto = at + (s.to - s.from) as f64;
            let part = work * contour.between(at / time, upto / time);
            at = upto;
            // To the minute at both ends.
            (s.work as f64 - part).abs() <= 2.0 + work * 2.0 / time
        })
}

/// The breaks in the work that is left which leveling made.
fn leveled(b: &[u8]) -> Vec<(i64, i64)> {
    let count = u16_at(b, 0).unwrap_or(0).into();
    let rows = b.get(44..).unwrap_or_default().as_chunks::<28>().0.iter().take(count);
    let time = |at: u32| (f64::from(at) / 80.0).round() as i64;
    let mut from = 0;
    let mut out = vec![];
    for r in rows {
        let to = time(u32_at(r, 24).unwrap_or(0));
        if f64_at(r, 8) == Some(0.0) && u32_at(r, 20) == Some(1) && to > from {
            out.push((from, to));
        }
        from = to.max(from);
    }
    out
}

/// A hyperlink: a head, then its texts, each with a length and a number.
fn hyperlink(b: &[u8]) -> Hyperlink {
    let mut out = Hyperlink::default();
    let mut at = 12;
    for _ in 0..u32_at(b, 8).unwrap_or(0).min(4) {
        let (Some(length), Some(number)) = (u32_at(b, at), u32_at(b, at + 4)) else { break };
        let from = at + 12;
        let Some(data) = from.checked_add(length as usize).and_then(|to| b.get(from..to)) else { break };
        if let Some(slot) = out.0.get_mut(number as usize) {
            *slot = text(data);
        }
        at = from + length as usize;
    }
    out
}

/// The WBS code mask: how many levels, and for each how it counts, how long its part is and what follows it.
fn wbs_mask(b: &[u8], prefix: &[u8]) -> Option<WbsCode> {
    let count = u32_at(b, 0)? as usize;
    let levels = b.get(4..)?.as_chunks::<12>().0.iter().take(count.min(wbs::MOST.0)).map(|l| WbsLevel {
        sequence: wbs::SEQUENCES[usize::from(u16_at(l, 0).unwrap_or(0)).min(3)].into(),
        length: u16_at(l, 2).unwrap_or(0).min(wbs::MOST.1.into()) as u8,
        separator: Some(text(&l[4..6])).filter(|s| wbs::SEPARATORS.contains(&s.as_str())).unwrap_or_else(|| ".".into()),
    });
    let mask = WbsCode { prefix: text(prefix), levels: levels.collect() };
    (!mask.levels.is_empty() || !mask.prefix.trim().is_empty()).then(|| mask.checked().ok()).flatten()
}

/// How much there is of a resource and until when: the most there ever is of it. Only a resource that is not
/// always there in the same number has such a list.
fn most_units(b: &[u8]) -> Option<f64> {
    let rows = b.get(16..)?.as_chunks::<20>().0.iter().take(u16_at(b, 0)?.into());
    // In hundredths of a percent.
    let units: Vec<f64> = rows.filter_map(|r| f64_at(r, 0)).map(|u| u / 10_000.0).filter(|u| *u >= 0.0).collect();
    (units.len() > 1).then(|| units.into_iter().fold(0.0, f64::max))
}

/// Where a field stands in an assignment's record, as the file itself says, or where it is known to be.
fn place(map: &[u8], field: u32, usual: usize) -> usize {
    map.as_chunks::<28>().0.iter()
        .find(|e| u32_at(*e, 12) == Some(0x0f40_0000 | field))
        .filter(|e| u16_at(*e, 4) != Some(u16::MAX) && u16_at(*e, 6) == Some(0))
        .and_then(|e| u16_at(e, 4))
        .map_or(usual, usize::from)
}

fn assignments(c: &mut Container, map: &[u8]) -> Vec<Planned> {
    let (meta, data) = (c.stream("TBkndAssn/FixedMeta"), c.stream("TBkndAssn/FixedData"));
    let blocks = beside(c, "TBkndAssn", &[WORK_LEFT, WORK_DONE, NOTES]);
    let [task, resource, work, start, resume, scale] =
        [(1, 4), (2, 8), (8, 20), (0x14, 52), (0x18, 60), (0x10e, 44)].map(|(field, usual)| place(map, field, usual));
    let mut out = vec![];
    for r in records("TBkndAssn/FixedMeta", &meta, &data) {
        let b = &data[r.at];
        let whole = |at| u32_at(b, at).map(|v| i64::from(v as i32));
        // Deleted ones are short, or belong to no task.
        let (Some(uid), Some(task), Some(resource)) = (whole(0), whole(task), whole(resource)) else { continue };
        if r.flags & 6 != 0 || b.len() < 64 {
            continue;
        }
        let of = |field| blocks.get(&(uid, field)).map(Vec::as_slice).unwrap_or_default();
        let (parts_left, left) = stretches(of(WORK_LEFT), 44, 28, 24);
        let (parts_done, done) = stretches(of(WORK_DONE), 36, 20, 16);
        let contour = match u32_at(of(WORK_LEFT), 28) {
            // With a break in it, or when the units were changed on the way, it is only one if the work says so.
            Some(n @ 1..=7) if broken(&left) || broken(&done) => {
                if follows(Contour::ALL[n as usize], &done, &left) { n as usize } else { exchange::CONTOURED }
            }
            Some(n @ 1..=7) => n as usize,
            // Work that is over has lost the name of its contour, and only the days still show it.
            _ if left.is_empty() && parts_done > 1 => {
                // One with fewer stretches than the contour has steps only looks like it where they meet.
                let steps = |c: Contour| 1 + c.steps().windows(2).filter(|s| s[0] != s[1]).count();
                let is = |n: &usize| done.len() >= steps(Contour::ALL[*n]) && follows(Contour::ALL[*n], &done, &left);
                (1..=7).find(is).unwrap_or(exchange::CONTOURED)
            }
            _ if parts_left > 0 || parts_done > 1 => exchange::CONTOURED,
            _ => 0,
        };
        out.push(Planned {
            uid,
            task,
            resource,
            work: f64_at(b, work).unwrap_or(0.0) / 1000.0,
            start: date(b, start),
            resume: date(b, resume),
            contour,
            done,
            waits: leveled(of(WORK_LEFT)),
            left,
            by_time: b.get(scale..scale + 2).is_some_and(|s| s != [0; 2]),
            // An empty note still has its frame.
            notes: !rtf::plain(of(NOTES)).trim().is_empty(),
        });
    }
    out
}

pub fn read(c: &mut Container) -> Extras {
    let list = c.stream("Props");
    let list = properties(&list);
    let at = |key: u32| list.get(&key).copied().unwrap_or_default();
    let mut x = Extras {
        name: text(at(NAME)),
        usual_week: crate::write::usual_week(at(crate::write::USUAL_WEEK)),
        currency: Some(at(CURRENCY)).filter(|b| !b.is_empty()).map(text),
        critical_slack: u32_at(at(CRITICAL_SLACK), 0).map_or(0, |v| i64::from(v as i32)),
        status_date: date(at(STATUS_DATE), 0),
        new_tasks_manual: at(NEW_TASKS_MANUAL).iter().any(|b| *b != 0),
        wbs_mask: wbs_mask(at(WBS_MASK), at(WBS_PREFIX)),
        elsewhere: elsewhere::read(c, at(elsewhere::FILES)),
        assignments: assignments(c, at(ASSIGNMENT_FIELDS)),
        outline_codes: beside(c, "TBkndTask", &TASK_CODES).len() + beside(c, "TBkndRsc", &RESOURCE_CODES).len(),
        ..Extras::default()
    };
    (x.described, x.picked) = described::read(c, &list, &mut x.notes);
    let (meta, data) = (c.stream("TBkndTask/FixedMeta"), c.stream("TBkndTask/FixedData"));
    for r in records("TBkndTask/FixedMeta", &meta, &data).filter(|r| r.flags & 6 == 0 && r.marked(IGNORES_PEOPLE)) {
        x.ignores_people.extend(u32_at(&data[r.at], 4).map(i64::from));
    }
    for r in records("TBkndTask/FixedMeta", &meta, &data).filter(|r| r.flags & 2 == 0) {
        // Some records are of rows that never were. Those of empty rows have been turned: see `turn_empty_rows`.
        let row = r.flags & 4 != 0;
        let Some(uid) = u32_at(&data[r.at.clone()], 4).filter(|u| *u < u32::MAX >> 1) else { continue };
        if !(row && data.get(r.at.start + 2..r.at.start + 4) == Some(&[0xff, 0xff])) {
            x.highest_task = x.highest_task.max(uid);
        }
        x.collapsed.extend((!row && r.marked(COLLAPSED)).then_some(i64::from(uid)));
    }
    let [start, finish, duration] = WORDS;
    let wanted = [HYPERLINK, EARNED_VALUE_METHOD, CONTACT, RECURRING, WBS_PART, WBS_TYPED, start, finish, duration];
    for ((uid, field), value) in beside(c, "TBkndTask", &wanted) {
        match field {
            HYPERLINK => drop(x.hyperlinks.insert(uid, hyperlink(&value))),
            WBS_PART => drop(x.wbs_parts.insert(uid, text(&value))),
            WBS_TYPED => drop(x.wbs_typed.insert(uid, text(&value))),
            CONTACT if !text(&value).trim().is_empty() => drop(x.contacts.insert(uid)),
            _ if WORDS.contains(&field) && !text(&value).trim().is_empty() => drop(x.words_for_dates.insert(uid)),
            RECURRING if u16_at(&value, 0) == Some(1) => drop(x.recurring.insert(uid)),
            EARNED_VALUE_METHOD if u16_at(&value, 0) == Some(1) => drop(x.measured.insert(uid)),
            _ => {}
        }
    }
    for ((uid, field), value) in beside(c, "TBkndRsc", &[RESOURCE_HYPERLINK, AVAILABILITY]) {
        if field == AVAILABILITY {
            x.changing.extend(most_units(&value).map(|m| (uid, m)));
        } else if hyperlink(&value) != Hyperlink::default() {
            x.resource_hyperlinks.insert(uid);
        }
    }
    let (meta, data) = (c.stream("TBkndRsc/FixedMeta"), c.stream("TBkndRsc/FixedData"));
    let (meta2, data2) = (c.stream("TBkndRsc/Fixed2Meta"), c.stream("TBkndRsc/Fixed2Data"));
    // The second list has the same resources in the same places.
    let second: HashMap<usize, (bool, bool)> =
        records("TBkndRsc/Fixed2Meta", &meta2, &data2).map(|r| (r.number, (r.marked(COSTS), r.marked(BUDGET)))).collect();
    for r in records("TBkndRsc/FixedMeta", &meta, &data).filter(|r| r.flags & 6 == 0) {
        let Some(uid) = u32_at(&data[r.at.clone()], 4).map(i64::from) else { continue };
        let (costs, budget) = second.get(&r.number).copied().unwrap_or_default();
        x.cost_resources.extend(costs.then_some(uid));
        x.budget_resources.extend(budget.then_some(uid));
        x.resource_flags.insert(uid, FLAGS.map(|n| r.marked(n)));
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_count_from_the_last_day_of_1983() {
        let monday = NaiveDate::from_ymd_opt(2026, 1, 9).unwrap().and_hms_opt(17, 0, 0).unwrap();
        assert_eq!(date(&[0xd8, 0x27, 0xf6, 0x3b], 0), Some(monday));
        assert_eq!((date(&[0xff; 4], 0), date(&[0; 4], 0), date(&[1], 0)), (None, None, None));
    }

    #[test]
    fn many_entries_that_point_at_one_value_do_not_fill_the_memory() {
        let mut data = 1000u32.to_le_bytes().to_vec();
        data.extend([7; 1000]);
        let mut list = vec![0u8; 24];
        list[8..12].copy_from_slice(&5000u32.to_le_bytes());
        for uid in 0..5000u32 {
            list.extend(uid.to_le_bytes());
            list.extend([0, 0, 0, 0, 9, 0, 0, 0]);
        }
        assert_eq!(pointed_at(&list, &data, &[9]).len(), 1);
        assert_eq!(pointed_at(&list, &data, &[8]).len(), 0);
    }

    /// Work with a break in it, as Microsoft Project writes it: one day of work, one day without, one with.
    #[test]
    fn work_with_a_break_is_two_stretches() {
        let mut b = vec![0u8; 44];
        b[0] = 3;
        for (work, time) in [(480_000.0f64, 38_400u32), (480_000.0, 76_800), (960_000.0, 115_200)] {
            b.extend(work.to_le_bytes());
            b.extend([0; 16]);
            b.extend(time.to_le_bytes());
        }
        let (first, last) = (Stretch { from: 0, to: 480, work: 480 }, Stretch { from: 960, to: 1440, work: 480 });
        assert_eq!(stretches(&b, 44, 28, 24), (3, vec![first, last]));
        // Of a cost, of which one hundredth is done: six thousandths of a minute.
        let mut small = b[..72].to_vec();
        small[0] = 1;
        small[16..24].copy_from_slice(&6f64.to_le_bytes());
        small[44..52].copy_from_slice(&6f64.to_le_bytes());
        assert_eq!(stretches(&small, 44, 28, 24), (1, vec![Stretch { from: 0, to: 480, work: 0 }]));
        // Cut short, it gives what is there.
        assert_eq!(stretches(&b[..80], 44, 28, 24), (3, vec![first]));
        assert_eq!(stretches(&[], 44, 28, 24), (0, vec![]));
    }

    #[test]
    fn a_hyperlink_is_written_the_way_it_is_read() {
        let first = hyperlink_to("https://example.com/a", &[]);
        assert_eq!(hyperlink(&first), Hyperlink(["https://example.com/a", "https://example.com/a", "", ""].map(String::from)));
        let named = Hyperlink(["The plan", "https://example.com/a", "Part 2", "Look"].map(String::from));
        let mut bytes = first;
        for (from, to) in [(0, "The plan"), (2, "Part 2"), (3, "Look")] {
            // Put the other texts in by hand.
            let mut texts = hyperlink(&bytes).0;
            texts[from] = to.into();
            bytes = texts.iter().enumerate().fold(vec![0, 0, 0, 0, 0, 0, 1, 0, 4, 0, 0, 0], |mut out, (n, t)| {
                let t: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                [t.len() as u32, n as u32, 12].iter().for_each(|h| out.extend(h.to_le_bytes()));
                out.extend(t);
                out
            });
        }
        assert_eq!(hyperlink(&bytes), named);
        assert_eq!(hyperlink(&hyperlink_to("https://example.com/b", &bytes)).0, ["The plan", "https://example.com/b", "Part 2", "Look"]);
    }

    #[test]
    fn lists_that_lie_about_their_length_end_early() {
        assert!(properties(&[0xff; 40]).is_empty());
        assert_eq!((hyperlink(&[0xff; 40]), hyperlink(&[])), Default::default());
        assert_eq!((most_units(&[0xff; 80]), most_units(&[])), (None, None));
        assert_eq!((wbs_mask(&[0; 8], &[]), wbs_mask(&[], &[])), (None, None));
        assert_eq!(wbs_mask(&[0xff; 500], &[]).unwrap().levels.len(), 10);
    }
}
