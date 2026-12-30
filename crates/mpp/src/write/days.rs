//! The days of a calendar as a file has them: seven days, then the exceptions, then the work weeks.
//!
//! They are taken apart to pieces that can be put together again byte for byte. A piece that still says what the plan
//! says stays as it is, with all that this program does not know of; only the others are written anew.

use super::put::{day_number, text};
use super::{not_yet, WriteError};
use crate::container::{u16_at, u32_at};
use crate::MppError;
use chrono::{Datelike, Days, NaiveDate};
use core_model::{Calendar, CalendarException, DayHours, Recurrence, Shift, WorkWeek};
use exchange::{Except, On, Repeats};
use std::collections::HashSet;

type Day = [u8; 60];
/// A day that says nothing of its own.
const UNSAID: Day = {
    let mut day = [0; 60];
    day[0] = 1;
    day
};
/// The most stretches of work that a day has room for.
const MOST_SHIFTS: usize = 5;
/// Of a calendar with a longer name of an exception or a work week, Microsoft Project leaves out that one and all that come
/// after it, without a word.
const LONGEST_NAME: usize = 127;

#[derive(Debug, Clone, PartialEq)]
struct Exception {
    from: u16,
    to: u16,
    /// How many days it falls on, or for one that repeats how many times.
    times: u32,
    /// Whether it was typed as a number of times, and not with a last day.
    counted: u32,
    day: Day,
    /// 1: every day of its range; 2 to 7: see `says`.
    kind: u32,
    /// How it repeats, by kind.
    how: [u8; 4],
    id: u32,
    rest: [u8; 4],
    name: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
struct Week {
    week: [Day; 7],
    from: u16,
    to: u16,
    id: u32,
    rest: [u8; 4],
    name: Vec<u8>,
}

/// What a calendar has beside its record for its days.
#[derive(Debug, Clone, PartialEq)]
pub struct Days7 {
    week: [Day; 7],
    exceptions: Vec<Exception>,
    weeks: Vec<Week>,
}

/// Goes through bytes from the front.
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
    fn short(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }
    fn long(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }
    fn week(&mut self) -> Option<[Day; 7]> {
        let mut week = [UNSAID; 7];
        for day in &mut week {
            *day = self.array()?;
        }
        Some(week)
    }
    /// With the bytes behind it that make its length a multiple of four, which mean nothing.
    fn name(&mut self) -> Option<Vec<u8>> {
        let n = self.long()? as usize;
        let name = self.take(n)?.to_vec();
        // The last one of all may do without them.
        self.take((n.next_multiple_of(4) - n).min(self.0.len()))?;
        Some(name)
    }
}

fn date_of(day: u16) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(1983, 12, 31)?.checked_add_days(Days::new(day.into()))
}

/// The hours of a day, if it says any.
fn hours(day: &Day) -> Option<DayHours> {
    if u16_at(day, 0) != Some(0) {
        return None;
    }
    let count = usize::from(u16_at(day, 2)?).min(MOST_SHIFTS);
    let shift = |i: usize| {
        let (from, long) = (u32::from(u16_at(day, 8 + 2 * i)?) / 10, (u32_at(day, 20 + 4 * i)?.min(14400) + 5) / 10);
        Some(Shift::new(from, (from + long).min(1440)))
    };
    Some(Calendar::normalize_shifts(&(0..count).filter_map(shift).collect::<Vec<_>>()))
}

/// A day with these hours.
fn day(shifts: &[Shift]) -> Day {
    let mut out = [0; 60];
    let mut all = 0;
    for (i, s) in shifts.iter().take(MOST_SHIFTS).enumerate() {
        let long = (s.end - s.start) * 10;
        all += long;
        out[8 + 2 * i..][..2].copy_from_slice(&((s.start * 10) as u16).to_le_bytes());
        out[20 + 4 * i..][..4].copy_from_slice(&long.to_le_bytes());
        out[40 + 4 * i..][..4].copy_from_slice(&all.to_le_bytes());
    }
    out[2..4].copy_from_slice(&(shifts.len().min(MOST_SHIFTS) as u16).to_le_bytes());
    out[4..8].copy_from_slice(&all.to_le_bytes());
    out
}

/// Puts the hours of a week, Monday first, over that of a file, which begins on Sunday. `usual` is what a day has that says
/// nothing.
fn fill(week: &mut [Day; 7], says: &[Option<DayHours>; 7], usual: Option<&[Option<DayHours>; 7]>) {
    for (i, hours_now) in says.iter().enumerate() {
        let there = &mut week[(i + 1) % 7];
        let meant = hours(there).or_else(|| usual.and_then(|u| u[i].clone()));
        if meant != *hours_now {
            *there = hours_now.as_deref().map_or(UNSAID, day);
        }
    }
}

fn week(there: &[Day; 7], usual: Option<&[Option<DayHours>; 7]>) -> [Option<DayHours>; 7] {
    std::array::from_fn(|i| hours(&there[(i + 1) % 7]).or_else(|| usual.and_then(|u| u[i].clone())))
}

/// The property of the plan that says so.
pub const USUAL: u32 = 0x0240_1388;

/// What a week is where a base calendar says nothing, as `list`, the default working times in the properties of the plan, says it.
/// In most plans that is from 8 to 12 and from 13 to 17, but in other countries Microsoft Project begins with other hours.
pub fn usual(list: &[u8]) -> [Option<DayHours>; 7] {
    let own = Calendar::standard(0).week;
    Reader(list).week().map_or(own.clone(), |there| week(&there, Some(&own)))
}

fn put_name(out: &mut Vec<u8>, name: &[u8]) {
    out.extend((name.len() as u32).to_le_bytes());
    out.extend(name);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn name_of(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// The bytes of a name; one that is empty has none.
fn named(name: &str) -> Vec<u8> {
    if name.is_empty() { vec![] } else { text(name) }
}

impl Exception {
    fn says(&self) -> Option<Except> {
        let [a, b, c, _] = self.how.map(u32::from);
        // Of a week that begins on Sunday; 0 to 2 are all days, working days and the weekend.
        let item = |n: u32| match n {
            0 => Some((0..7).collect()),
            1 => Some((0..5).collect()),
            2 => Some(vec![5, 6]),
            3..=9 => Some(vec![((n + 3) % 7) as u8]),
            _ => None,
        };
        let nth = |position: u32, n: u32| Some(On::Nth { nth: position.min(4) + 1, days: item(n)? });
        let repeats = match self.kind {
            1 => Some(Repeats::Daily),
            2 => Some(Repeats::Yearly { month: a + 1, on: On::Day(b) }),
            3 => nth(b, c).map(|on| Repeats::Yearly { month: a + 1, on }),
            4 => Some(Repeats::Monthly { every: c, on: On::Day(a) }),
            5 => nth(a, b).map(|on| Repeats::Monthly { every: c, on }),
            6 => Some(Repeats::Weekly { days: (0..7u8).filter(|d| a & 1 << ((d + 1) % 7) != 0).collect(), every: c }),
            7 => Some(Repeats::EveryDays(u32::from_le_bytes(self.how))),
            _ => None,
        };
        Some(Except {
            name: name_of(&self.name),
            from: date_of(self.from)?,
            to: date_of(self.to)?,
            shifts: hours(&self.day).unwrap_or_default(),
            repeats: repeats.unwrap_or(Repeats::Unknown),
        })
    }

    /// Those that are of one group may not fall on the same day.
    fn group(&self) -> u32 {
        match self.kind {
            2 | 3 => 2,
            4 | 5 => 4,
            kind => kind,
        }
    }

    fn new(x: &CalendarException, id: u32) -> Self {
        let days = || x.from.iter_days().take_while(|d| *d <= x.to).filter(|d| x.applies(*d)).count() as u32;
        let (kind, how) = match &x.recurrence {
            Recurrence::Daily => (1, [0; 4]),
            Recurrence::Yearly => (2, [x.from.month0() as u8, x.from.day() as u8, 0, 0]),
            Recurrence::Weekly { days } => (6, [days.iter().fold(0, |all, d| all | 1 << ((d + 1) % 7)), 0, 1, 0]),
        };
        Self {
            from: day_number(x.from).unwrap_or_default(),
            to: day_number(x.to).unwrap_or_default(),
            times: days(),
            counted: 0,
            day: day(&x.shifts),
            kind,
            how,
            id,
            rest: [0; 4],
            name: named(&x.name),
        }
    }
}

impl Week {
    fn says(&self) -> Option<WorkWeek> {
        let (from, to) = (date_of(self.from)?, date_of(self.to)?);
        Some(WorkWeek { name: name_of(&self.name), from, to: to.max(from), week: week(&self.week, None) })
    }
}

/// The days of a calendar in one form: whatever does not matter is the same in two that say the same.
pub fn tidy(c: &mut Calendar) {
    for hours in c.week.iter_mut().chain(c.work_weeks.iter_mut().flat_map(|w| &mut w.week)) {
        *hours = hours.as_deref().map(Calendar::normalize_shifts);
    }
    if c.base_uid.is_none() {
        c.week.iter_mut().for_each(|day| _ = day.get_or_insert_default());
    }
    for x in &mut c.exceptions {
        x.shifts = Calendar::normalize_shifts(&x.shifts);
        if let Recurrence::Weekly { days } = &mut x.recurrence {
            days.retain(|d| *d < 7);
            days.sort_unstable();
            days.dedup();
        }
    }
    let key = |x: &CalendarException| (x.from, x.to, x.rank(), x.name.clone());
    c.exceptions.sort_by_key(key);
    c.work_weeks.sort_by_key(|w| (w.from, w.to, w.name.clone()));
}

impl Days7 {
    /// Those of a new calendar: a base calendar works from Monday to Friday, and the calendar of somebody as its base does.
    pub fn new() -> Self {
        Self { week: [UNSAID; 7], exceptions: vec![], weeks: vec![] }
    }

    pub fn read(b: &[u8]) -> Result<Self, MppError> {
        let read = || {
            let mut r = Reader(b);
            let mut out = Self { week: r.week()?, exceptions: vec![], weeks: vec![] };
            for _ in 0..r.long()? {
                let (from, to, times, counted) = (r.short()?, r.short()?, r.long()?, r.long()?);
                let (day, kind, how, id) = (r.array()?, r.long()?, r.array()?, r.long()?);
                let (rest, name) = (r.array()?, r.name()?);
                out.exceptions.push(Exception { from, to, times, counted, day, kind, how, id, rest, name });
            }
            for _ in 0..r.long()? {
                let (week, from, to, id) = (r.week()?, r.short()?, r.short()?, r.long()?);
                let (rest, name) = (r.array()?, r.name()?);
                out.weeks.push(Week { week, from, to, id, rest, name });
            }
            Some(out)
        };
        read().ok_or_else(|| MppError::Damaged("the days of a calendar".into()))
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = self.week.concat();
        out.extend((self.exceptions.len() as u32).to_le_bytes());
        for x in &self.exceptions {
            out.extend(x.from.to_le_bytes());
            out.extend(x.to.to_le_bytes());
            out.extend(x.times.to_le_bytes());
            out.extend(x.counted.to_le_bytes());
            out.extend(x.day);
            out.extend(x.kind.to_le_bytes());
            out.extend(x.how);
            out.extend(x.id.to_le_bytes());
            out.extend(x.rest);
            put_name(&mut out, &x.name);
        }
        out.extend((self.weeks.len() as u32).to_le_bytes());
        for w in &self.weeks {
            out.extend(w.week.concat());
            out.extend(w.from.to_le_bytes());
            out.extend(w.to.to_le_bytes());
            out.extend(w.id.to_le_bytes());
            out.extend(w.rest);
            put_name(&mut out, &w.name);
        }
        out
    }

    /// The highest number of an exception or a work week. Each has one of its own in the whole plan.
    pub fn last_id(&self) -> u32 {
        self.exceptions.iter().map(|x| x.id).chain(self.weeks.iter().map(|w| w.id)).max().unwrap_or(0)
    }

    /// The exceptions as the plan here has them, for each one of the file.
    fn exceptions(&self) -> Vec<Vec<CalendarException>> {
        let all: Option<Vec<Except>> = self.exceptions.iter().map(Exception::says).collect();
        exchange::exceptions("", &all.unwrap_or_default(), &mut vec![])
    }

    /// Puts them in a calendar, whose base says whether it is one that others build on; `usual` is what a day has then.
    pub fn say(&self, c: &mut Calendar, usual: &[Option<DayHours>; 7]) {
        c.week = week(&self.week, c.base_uid.is_none().then_some(usual));
        c.exceptions = self.exceptions().concat();
        c.work_weeks = self.weeks.iter().filter_map(Week::says).collect();
        tidy(c);
    }

    /// Makes them those of `c`, in the form of `tidy`. `last` is the highest number that was given out.
    pub fn become_those_of(&mut self, c: &Calendar, last: &mut u32, usual: &[Option<DayHours>; 7]) -> Result<(), WriteError> {
        if c.week.iter().flatten().any(|hours| hours.len() > MOST_SHIFTS) {
            return crowded(&c.name);
        }
        fill(&mut self.week, &c.week, c.base_uid.is_none().then_some(usual));
        let mut next = || {
            *last += 1;
            *last
        };

        let was = self.exceptions();
        let kept = |single: bool| {
            // One that repeats in a way of its own came in as many days. It stays only if they are all still there.
            let mut left = c.exceptions.clone();
            let mut kept = vec![];
            for (x, says) in self.exceptions.iter().zip(&was) {
                let mut rest = left.clone();
                let all = says.iter().all(|one| rest.iter().position(|o| o == one).map(|i| rest.remove(i)).is_some());
                if all && !(single && !matches!(x.kind, 1 | 2 | 6)) {
                    left = rest;
                    kept.push(x.clone());
                }
            }
            (kept, left)
        };
        let mut out = vec![];
        for single in [false, true] {
            let (kept, new) = kept(single);
            new.iter().try_for_each(|x| check(x, &c.name))?;
            out = kept.into_iter().map(|x| (x, false)).collect();
            out.extend(new.iter().map(|x| (Exception::new(x, 0), true)));
            out.sort_by_key(|(x, _)| x.from);
            // One that stayed may now fall on a day that another one had before.
            let mut there = Calendar { exceptions: vec![], ..c.clone() };
            let all = Self { week: self.week, exceptions: out.iter().map(|(x, _)| x.clone()).collect(), weeks: vec![] };
            there.exceptions = all.exceptions().concat();
            tidy(&mut there);
            if there.exceptions == c.exceptions {
                break;
            }
        }
        out.iter_mut().filter(|(_, new)| *new).for_each(|(x, _)| x.id = next());
        together(&out, &c.name)?;
        self.exceptions = out.into_iter().map(|(x, _)| x).collect();

        let mut left = c.work_weeks.clone();
        self.weeks.retain(|w| {
            let at = w.says().and_then(|says| left.iter().position(|o| *o == says));
            at.map(|i| left.remove(i)).is_some()
        });
        for w in &left {
            check_week(w, c)?;
        }
        for w in left {
            let mut days = [UNSAID; 7];
            fill(&mut days, &w.week, None);
            let (from, to) = (day_number(w.from).unwrap_or_default(), day_number(w.to).unwrap_or_default());
            self.weeks.push(Week { week: days, from, to, id: next(), rest: [0; 4], name: named(&w.name) });
        }
        self.weeks.sort_by_key(|w| w.from);
        Ok(())
    }
}

/// Refuses two exceptions of the same kind on one day: Microsoft Project takes no such file apart as the plan here does. Those
/// that stood there before may.
fn together(all: &[(Exception, bool)], calendar: &str) -> Result<(), WriteError> {
    let said: Vec<_> = all.iter().map(|(x, new)| (x, *new, x.says())).collect();
    for (i, (x, new, a)) in said.iter().enumerate() {
        for (y, newer, b) in &said[i + 1..] {
            let (Some(a), Some(b)) = (a, b) else { continue };
            if !(*new || *newer) || x.group() != y.group() || a.from > b.to || b.from > a.to {
                continue;
            }
            let days: HashSet<NaiveDate> = a.dates().into_iter().collect();
            if b.dates().iter().any(|d| days.contains(d)) {
                return not_yet(format!("two exceptions of the calendar '{calendar}' on the same day ('{}' and '{}')", a.name, b.name));
            }
        }
    }
    Ok(())
}

fn crowded<T>(calendar: &str) -> Result<T, WriteError> {
    not_yet(format!("a day with more than {MOST_SHIFTS} shifts in the calendar '{calendar}'"))
}

/// Whether a file has no room for a name or for these dates.
fn odd(name: &str, from: NaiveDate, to: NaiveDate) -> Option<&'static str> {
    if name.encode_utf16().count() > LONGEST_NAME || name.contains('\0') {
        Some("its long name")
    } else if day_number(from).is_none() || day_number(to).is_none() {
        Some("a date before 1984 or after 2149")
    } else {
        (to < from).then_some("an end before its beginning")
    }
}

/// Refuses an exception that a file has no room for.
fn check(x: &CalendarException, calendar: &str) -> Result<(), WriteError> {
    let of = format!("the exception '{}' of the calendar '{calendar}'", x.name);
    if x.shifts.len() > MOST_SHIFTS {
        return crowded(calendar);
    }
    if let Some(why) = odd(&x.name, x.from, x.to) {
        return not_yet(format!("{of}, with {why}"));
    }
    // Microsoft Project has it on another day in the years that have no such day.
    if x.recurrence == Recurrence::Yearly && (x.from.month(), x.from.day()) == (2, 29) {
        return not_yet(format!("{of}, every year on 29 February"));
    }
    if !x.from.iter_days().take_while(|d| *d <= x.to).any(|d| x.applies(d)) {
        return not_yet(format!("{of}, which falls on no day"));
    }
    Ok(())
}

/// Refuses a work week that a file has no room for, or that comes at the same time as another one.
fn check_week(w: &WorkWeek, c: &Calendar) -> Result<(), WriteError> {
    let of = format!("the work week '{}' of the calendar '{}'", w.name, c.name);
    if w.week.iter().flatten().any(|hours| hours.len() > MOST_SHIFTS) {
        return crowded(&c.name);
    }
    if let Some(why) = odd(&w.name, w.from, w.to) {
        return not_yet(format!("{of}, with {why}"));
    }
    let mut others = c.work_weeks.iter().filter(|o| o.from <= w.to && w.from <= o.to);
    if others.clone().count() > 1 {
        let other = others.find(|o| *o != w).unwrap_or(w);
        return not_yet(format!("{of}, which comes at the same time as '{}'", other.name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{Package, Table};

    /// What is taken apart here is what the reader makes of the same file, and put together again it has the same bytes; a day
    /// that is written has the bytes that Microsoft Project gives it.
    #[test]
    fn the_days_of_all_test_plans_are_understood() {
        let own = std::env::var("MPP_PLANS").is_err();
        let folder = std::env::var("MPP_PLANS").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp").into());
        let mut seen = [0; 4];
        for f in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "mpp")) {
            let bytes = std::fs::read(&f).unwrap();
            let plan = crate::from_mpp(&bytes).unwrap().project;
            let file = Package::open(&bytes).unwrap();
            let mut table = Table::read(&file, Table::CALENDARS).unwrap();
            let usual = usual(&file.property(USUAL));
            for c in &plan.calendars {
                let Some(there) = table.get(c.uid, super::super::people::calendar::DAYS).map(<[u8]>::to_vec) else {
                    assert!(c.exceptions.is_empty() && c.work_weeks.is_empty(), "{f:?} {}", c.name);
                    continue;
                };
                let days = Days7::read(&there).unwrap();
                let (mut a, mut b) = (c.clone(), c.clone());
                days.say(&mut a, &usual);
                tidy(&mut b);
                assert_eq!(a, b, "{f:?}");
                let again = days.bytes();
                assert_eq!(again.len(), there.len().next_multiple_of(4), "{f:?} {}", c.name);
                assert_eq!(Days7::read(&again).unwrap(), days);
                let all = days.week.iter().chain(days.exceptions.iter().map(|x| &x.day)).chain(days.weeks.iter().flat_map(|w| &w.week));
                for d in all {
                    if let Some(hours) = hours(d) {
                        assert_eq!(day(&hours), *d, "{f:?} {}", c.name);
                        seen[3] += 1;
                    }
                }
                for (x, says) in days.exceptions.iter().zip(days.exceptions()) {
                    if matches!(x.kind, 1 | 2 | 6) && x.counted == 0 && says.len() == 1 && x.how[2] < 2 {
                        let new = Exception::new(&says[0], x.id);
                        // The range may begin before the first time that it applies, and four bytes hold whatever was there.
                        assert_eq!(Exception { from: new.from, rest: new.rest, ..x.clone() }, new, "{f:?} {}", c.name);
                    }
                }
                // Told to become what it is, nothing changes.
                let mut same = days.clone();
                same.become_those_of(&b, &mut 0, &usual).unwrap();
                assert_eq!(same, days, "{f:?} {}", c.name);
                seen[0] += 1;
                seen[1] += days.exceptions.len();
                seen[2] += days.weeks.len();
            }
        }
        println!("{} calendars, {} exceptions, {} work weeks, {} days", seen[0], seen[1], seen[2], seen[3]);
        assert!(!own || seen[0] > 10 && seen[1] > 10 && seen[2] > 0, "{seen:?}");
    }
}
