//! Working calendars: weekly hours, inheritance and dated exceptions.

use crate::Uid;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

/// A working interval inside one day, in minutes from midnight. `end` may be 1440 (24:00).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shift {
    pub start: u32,
    pub end: u32,
}

impl Shift {
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }
    pub const fn hours(start: u32, end: u32) -> Self {
        Self { start: start * 60, end: end * 60 }
    }
}

/// The hours of one day; empty means nonworking.
pub type DayHours = Vec<Shift>;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Recurrence {
    /// Every day from `from` to `to`.
    #[default]
    Daily,
    /// The month and day of `from`, each year until `to`.
    Yearly,
    /// Chosen weekdays (0 = Monday) between `from` and `to`.
    Weekly { days: Vec<u8> },
}

/// A dated change to the normal week: a holiday when `shifts` is empty, special hours otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarException {
    pub name: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    #[serde(default)]
    pub shifts: DayHours,
    #[serde(default)]
    pub recurrence: Recurrence,
}

impl CalendarException {
    /// Which of several exceptions of one calendar counts on a day that all of them fall on: the lowest, and of two alike
    /// the first in the list. As Microsoft Project has it, whatever the order they were made in.
    pub fn rank(&self) -> u8 {
        match self.recurrence {
            Recurrence::Daily => 0,
            Recurrence::Yearly => 1,
            Recurrence::Weekly { .. } => 2,
        }
    }

    pub fn holiday(name: &str, from: NaiveDate, to: NaiveDate) -> Self {
        Self { name: name.into(), from, to, shifts: vec![], recurrence: Recurrence::Daily }
    }

    pub fn applies(&self, date: NaiveDate) -> bool {
        date >= self.from
            && date <= self.to
            && match &self.recurrence {
                Recurrence::Daily => true,
                Recurrence::Yearly => {
                    date.month() == self.from.month() && date.day() == self.from.day()
                }
                Recurrence::Weekly { days } => {
                    days.contains(&(date.weekday().num_days_from_monday() as u8))
                }
            }
    }
}

/// A different normal week between two dates (summer hours, a crunch month).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkWeek {
    pub name: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Monday first. `None` keeps the calendar's usual hours.
    pub week: [Option<DayHours>; 7],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calendar {
    pub uid: Uid,
    pub name: String,
    /// The calendar whose hours apply where this one says nothing (resource calendars use this).
    #[serde(default)]
    pub base_uid: Option<Uid>,
    /// Monday first. `None` inherits from the base (nonworking when there is no base).
    pub week: [Option<DayHours>; 7],
    #[serde(default)]
    pub exceptions: Vec<CalendarException>,
    #[serde(default)]
    pub work_weeks: Vec<WorkWeek>,
}

impl Calendar {
    /// Monday to Friday, 08:00-12:00 and 13:00-17:00.
    pub fn standard(uid: Uid) -> Self {
        let day = vec![Shift::hours(8, 12), Shift::hours(13, 17)];
        let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| Some(day.clone()));
        week[5] = Some(vec![]);
        week[6] = Some(vec![]);
        Self { uid, name: "Standard".into(), base_uid: None, week, exceptions: vec![], work_weeks: vec![] }
    }

    pub fn twenty_four_hours(uid: Uid) -> Self {
        Self {
            uid,
            name: "24 Hours".into(),
            base_uid: None,
            week: std::array::from_fn(|_| Some(vec![Shift::hours(0, 24)])),
            exceptions: vec![],
            work_weeks: vec![],
        }
    }

    /// 23:00-08:00 with an hour's break at 03:00, Monday night to Saturday morning.
    pub fn night_shift(uid: Uid) -> Self {
        let night = Shift::hours(23, 24);
        let morning = [Shift::hours(0, 3), Shift::hours(4, 8)];
        let mut full = morning.to_vec();
        full.push(night);
        let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| Some(full.clone()));
        week[0] = Some(vec![night]);
        week[5] = Some(morning.to_vec());
        week[6] = Some(vec![]);
        Self { uid, name: "Night Shift".into(), base_uid: None, week, exceptions: vec![], work_weeks: vec![] }
    }

    /// A calendar that inherits everything from `base`.
    pub fn derived(uid: Uid, name: &str, base: Uid) -> Self {
        Self {
            uid,
            name: name.into(),
            base_uid: Some(base),
            week: std::array::from_fn(|_| None),
            exceptions: vec![],
            work_weeks: vec![],
        }
    }

    /// Sorts and merges shifts, dropping empty or out-of-range ones.
    pub fn normalize_shifts(shifts: &[Shift]) -> DayHours {
        let mut s: Vec<Shift> = shifts
            .iter()
            .map(|s| Shift::new(s.start.min(1440), s.end.min(1440)))
            .filter(|s| s.start < s.end)
            .collect();
        s.sort_by_key(|s| s.start);
        let mut out: DayHours = Vec::with_capacity(s.len());
        for shift in s {
            match out.last_mut() {
                Some(last) if shift.start <= last.end => last.end = last.end.max(shift.end),
                _ => out.push(shift),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn shifts_are_merged_and_sorted() {
        let s = Calendar::normalize_shifts(&[
            Shift::hours(13, 17),
            Shift::hours(8, 12),
            Shift::hours(11, 13),
            Shift::new(5, 5),
        ]);
        assert_eq!(s, vec![Shift::hours(8, 17)]);
    }

    #[test]
    fn yearly_exception_repeats() {
        let mut x = CalendarException::holiday("New Year", d(2026, 1, 1), d(2030, 12, 31));
        x.recurrence = Recurrence::Yearly;
        assert!(x.applies(d(2028, 1, 1)));
        assert!(!x.applies(d(2028, 1, 2)));
        assert!(!x.applies(d(2031, 1, 1)));
    }

    #[test]
    fn weekly_exception_matches_days() {
        let mut x = CalendarException::holiday("Fridays off", d(2026, 6, 1), d(2026, 6, 30));
        x.recurrence = Recurrence::Weekly { days: vec![4] };
        assert!(x.applies(d(2026, 6, 5)));
        assert!(!x.applies(d(2026, 6, 4)));
    }
}
