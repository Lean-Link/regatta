//! Exact working-time arithmetic, to the minute.

use chrono::{Datelike, Duration as Span, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use core_model::{Calendar, CalendarException, DayHours, Shift, Uid, WorkWeek};

/// Days searched before deciding a calendar never works again (about 27 years).
const HORIZON: usize = 10_000;

/// A calendar flattened for lookups: own hours, then inherited ones.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkTime {
    week: [DayHours; 7],
    exceptions: Vec<CalendarException>,
    work_weeks: Vec<WorkWeek>,
    /// When set, only time that is working in both counts.
    also: Option<Box<WorkTime>>,
}

fn at(date: NaiveDate, minute: u32) -> NaiveDateTime {
    date.and_time(NaiveTime::MIN) + Span::minutes(i64::from(minute))
}

fn split(t: NaiveDateTime) -> (NaiveDate, u32) {
    (t.date(), t.hour() * 60 + t.minute())
}

impl WorkTime {
    /// Resolves `uid` and its bases. `None` if it is missing or has no working time in its week.
    pub fn new(calendars: &[Calendar], uid: Uid) -> Option<Self> {
        let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| None);
        let mut exceptions: Vec<CalendarException> = vec![];
        let mut work_weeks = vec![];
        let mut next = Some(uid);
        let mut hops = 0;
        while let Some(u) = next {
            let c = calendars.iter().find(|c| c.uid == u)?;
            // A day with hours of its own does not follow the work weeks of the calendar below.
            work_weeks.extend(c.work_weeks.iter().cloned().map(|mut w| {
                w.week.iter_mut().zip(&week).filter(|(_, own)| own.is_some()).for_each(|(day, _)| *day = None);
                w
            }));
            for (slot, day) in week.iter_mut().zip(&c.week) {
                if slot.is_none() {
                    slot.clone_from(day);
                }
            }
            // The first that applies counts: those of the calendar itself, then those of the one below.
            let first = exceptions.len();
            exceptions.extend(c.exceptions.iter().cloned());
            exceptions[first..].sort_by_key(CalendarException::rank);
            next = c.base_uid;
            hops += 1;
            if hops > calendars.len() {
                return None;
            }
        }
        let week = week.map(|d| Calendar::normalize_shifts(&d.unwrap_or_default()));
        if week.iter().all(Vec::is_empty) {
            return None;
        }
        Some(Self { week, exceptions, work_weeks, also: None })
    }

    /// Time that is working in both calendars, or `None` if they never overlap in a normal week.
    pub fn intersect(mut self, other: &WorkTime) -> Option<Self> {
        if &self == other {
            return Some(self);
        }
        let overlap = (0..7).any(|d| !both(&self.week[d], &other.week[d]).is_empty());
        self.also = Some(Box::new(other.clone()));
        overlap.then_some(self)
    }

    /// The working intervals of one day.
    pub fn shifts(&self, date: NaiveDate) -> DayHours {
        let weekday = date.weekday().num_days_from_monday() as usize;
        let exception = self.exceptions.iter().find(|x| x.applies(date)).map(|x| &x.shifts);
        let own = exception
            .or_else(|| {
                let weeks = self.work_weeks.iter().filter(|w| w.from <= date && date <= w.to);
                weeks.filter_map(|w| w.week[weekday].as_ref()).next()
            })
            .unwrap_or(&self.week[weekday]);
        match &self.also {
            None => own.clone(),
            Some(o) => both(own, &o.shifts(date)),
        }
    }

    pub fn is_workday(&self, date: NaiveDate) -> bool {
        !self.shifts(date).is_empty()
    }

    /// The first moment at or after `t` when work can happen.
    pub fn next_work(&self, t: NaiveDateTime) -> NaiveDateTime {
        let (mut date, mut minute) = split(t);
        for _ in 0..HORIZON {
            for s in self.shifts(date) {
                if minute < s.end {
                    return at(date, minute.max(s.start));
                }
            }
            let Some(d) = date.succ_opt() else { break };
            (date, minute) = (d, 0);
        }
        t
    }

    /// The last moment at or before `t` when work could have just stopped.
    pub fn prev_work(&self, t: NaiveDateTime) -> NaiveDateTime {
        let (mut date, mut minute) = split(t);
        for _ in 0..HORIZON {
            for s in self.shifts(date).iter().rev() {
                if minute > s.start {
                    return at(date, minute.min(s.end));
                }
            }
            let Some(d) = date.pred_opt() else { break };
            (date, minute) = (d, 1440);
        }
        t
    }

    /// Whether `t` touches working time (inside a shift or at either edge).
    pub fn touches(&self, t: NaiveDateTime) -> bool {
        self.next_work(t) == t || self.prev_work(t) == t
    }

    /// `t` plus `minutes` of working time (minus, when negative).
    pub fn add_working_duration(&self, t: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if minutes < 0 {
            return self.subtract_working_duration(t, -minutes);
        }
        let mut left = minutes;
        if left == 0 {
            return t;
        }
        let (mut date, mut minute) = split(t);
        let mut idle = 0;
        while idle < HORIZON {
            idle += 1;
            for s in self.shifts(date) {
                let from = minute.max(s.start);
                if from < s.end {
                    let available = i64::from(s.end - from);
                    if left <= available {
                        return at(date, from + left as u32);
                    }
                    left -= available;
                    idle = 0;
                }
            }
            let Some(d) = date.succ_opt() else { break };
            (date, minute) = (d, 0);
        }
        at(date, minute)
    }

    /// The moment `minutes` of working time before `t`.
    pub fn subtract_working_duration(&self, t: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if minutes < 0 {
            return self.add_working_duration(t, -minutes);
        }
        let mut left = minutes;
        if left == 0 {
            return t;
        }
        let (mut date, mut minute) = split(t);
        let mut idle = 0;
        while idle < HORIZON {
            idle += 1;
            for s in self.shifts(date).iter().rev() {
                let to = minute.min(s.end);
                if to > s.start {
                    let available = i64::from(to - s.start);
                    if left <= available {
                        return at(date, to - left as u32);
                    }
                    left -= available;
                    idle = 0;
                }
            }
            let Some(d) = date.pred_opt() else { break };
            (date, minute) = (d, 1440);
        }
        at(date, minute)
    }

    /// Working minutes from `a` to `b`; negative when `b` is earlier.
    pub fn working_duration_between(&self, a: NaiveDateTime, b: NaiveDateTime) -> i64 {
        if b < a {
            return -self.working_duration_between(b, a);
        }
        let (first, last) = (a.date(), b.date());
        let mut total = 0;
        let mut date = first;
        while date <= last {
            // Whole ordinary weeks all hold the same amount of work, so they need no walking.
            if date > first {
                let ordinary = self.next_change(date).map_or(last, |d| d.min(last));
                let weeks = (ordinary - date).num_days() / 7;
                if weeks > 0 {
                    let week = date.iter_days().take(7);
                    total += weeks * week.map(|d| self.minutes(d, a, b)).sum::<i64>();
                    date += Span::days(7 * weeks);
                    continue;
                }
            }
            total += self.minutes(date, a, b);
            let Some(next) = date.succ_opt() else { break };
            date = next;
        }
        total
    }

    /// Working minutes on `date` that fall between `a` and `b`.
    fn minutes(&self, date: NaiveDate, a: NaiveDateTime, b: NaiveDateTime) -> i64 {
        let from = if date == a.date() { split(a).1 } else { 0 };
        let to = if date == b.date() { split(b).1 } else { 1440 };
        let within = |s: &Shift| i64::from(s.end.min(to)) - i64::from(s.start.max(from));
        self.shifts(date).iter().map(|s| within(s).max(0)).sum()
    }

    /// The first day from `date` on that an exception or a special work week may cover.
    fn next_change(&self, date: NaiveDate) -> Option<NaiveDate> {
        let exceptions = self.exceptions.iter().map(|x| (x.from, x.to));
        let weeks = self.work_weeks.iter().map(|w| (w.from, w.to));
        let own = exceptions.chain(weeks).filter(|(_, to)| *to >= date).map(|(f, _)| f.max(date));
        own.chain(self.also.iter().filter_map(|o| o.next_change(date))).min()
    }

    /// The working intervals between two moments, day by day.
    pub fn segments(
        &self,
        a: NaiveDateTime,
        b: NaiveDateTime,
    ) -> impl Iterator<Item = (NaiveDate, Shift)> + '_ {
        let ((first, from), (last, to)) = (split(a), split(b));
        first
            .iter_days()
            .take_while(move |d| *d <= last)
            .flat_map(move |d| self.shifts(d).into_iter().map(move |s| (d, s)))
            .filter_map(move |(d, s)| {
                let start = if d == first { s.start.max(from) } else { s.start };
                let end = if d == last { s.end.min(to) } else { s.end };
                (start < end).then_some((d, Shift::new(start, end)))
            })
    }
}

fn both(a: &[Shift], b: &[Shift]) -> DayHours {
    let mut out = vec![];
    for x in a {
        for y in b {
            let (start, end) = (x.start.max(y.start), x.end.min(y.end));
            if start < end {
                out.push(Shift::new(start, end));
            }
        }
    }
    out
}
