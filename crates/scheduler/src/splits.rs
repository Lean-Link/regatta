//! Where a task is split: turning moments into places in the task's work.

use crate::cpm::{Calendars, ScheduleError};
use chrono::{Duration as Span, NaiveDateTime};
use core_model::{Project, Split, Task, TaskType};

/// The work of a task on one day.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    /// How much of the task's duration is worked in it.
    pub minutes: i64,
    /// This work is done.
    pub done: bool,
    /// The task stops for a while after it, or ends.
    pub last: bool,
    /// Nothing more can be worked on the task between its end and the same time a day after
    /// its start: it is a whole day's work, or the rest of one.
    pub whole: bool,
}

/// The work of a scheduled task day by day, part by part, with the work that is done apart from
/// the work that is left.
pub fn stretches(p: &Project, t: &Task) -> Result<Vec<Stretch>, ScheduleError> {
    let time = Calendars::new(p)?.task(p, t);
    let mut days: Vec<Stretch> = vec![];
    for part in t.parts() {
        let first = days.len();
        if t.duration.elapsed {
            // Days of the clock, counted from the moment the part begins.
            let mut start = part.start;
            while start < part.finish {
                let finish = (start + Span::days(1)).min(part.finish);
                let minutes = (finish - start).num_minutes();
                days.push(Stretch { start, finish, minutes, done: false, last: false, whole: false });
                start = finish;
            }
        } else {
            for (d, s) in time.main().segments(part.start, part.finish) {
                let midnight = d.and_time(Default::default());
                let (start, finish) = (
                    midnight + Span::minutes(i64::from(s.start)),
                    midnight + Span::minutes(i64::from(s.end)),
                );
                let minutes = i64::from(s.end - s.start);
                match days[first..].last_mut().filter(|x| x.start.date() == d) {
                    Some(day) => {
                        day.finish = finish;
                        day.minutes += minutes;
                    }
                    None => days.push(Stretch { start, finish, minutes, done: false, last: false, whole: false }),
                }
            }
        }
        if let Some(day) = days[first..].last_mut() {
            day.last = true;
        }
    }
    for day in &mut days {
        day.whole = time.between(day.finish, (day.start + Span::days(1)).max(day.finish)) <= 0;
    }
    let total: i64 = days.iter().map(|d| d.minutes).sum();
    let mut done = (total as f64 * t.percent_complete / 100.0).round() as i64;
    let mut out = vec![];
    for day in days {
        if done >= day.minutes {
            done -= day.minutes;
            out.push(Stretch { done: true, ..day });
        } else if done > 0 {
            // The day the work has got to: done up to a moment, left from there.
            let (stop, resume) = if t.duration.elapsed {
                let at = day.start + Span::minutes(done);
                (at, at)
            } else {
                let at = time.main().add_working_duration(day.start, done);
                (time.main().prev_work(at), time.main().next_work(at))
            };
            out.push(Stretch { finish: stop, minutes: done, done: true, last: false, whole: false, ..day });
            out.push(Stretch { start: resume, minutes: day.minutes - done, ..day });
            done = 0;
        } else {
            out.push(day);
        }
    }
    Ok(out)
}

/// How much of a scheduled task is worked before `at`.
pub fn worked_before(p: &Project, t: &Task, at: NaiveDateTime) -> Result<i64, ScheduleError> {
    Ok(Calendars::new(p)?.task(p, t).worked(&t.parts(), at))
}

/// The first moment at or after `at` at which `t` can be worked on: `at` itself for a task with
/// an elapsed duration.
pub fn next_work(p: &Project, t: &Task, at: NaiveDateTime) -> Result<NaiveDateTime, ScheduleError> {
    if t.duration.elapsed {
        return Ok(at);
    }
    Ok(Calendars::new(p)?.task(p, t).main().next_work(at))
}

/// The length of a break in `t` that lasts from `from` to `to`: working time on the task's
/// calendar, or plain time for a task with an elapsed duration.
pub fn gap_between(
    p: &Project,
    t: &Task,
    from: NaiveDateTime,
    to: NaiveDateTime,
) -> Result<i64, ScheduleError> {
    Ok(Gaps::new(p)?.between(p, t, from, to))
}

/// The breaks of many tasks of one plan, whose calendars are worked out only once. They must not change meanwhile,
/// nor who works on what.
pub struct Gaps(Calendars);

impl Gaps {
    pub fn new(p: &Project) -> Result<Self, ScheduleError> {
        Ok(Self(Calendars::new(p)?))
    }

    /// See [`gap_between`].
    pub fn between(&self, p: &Project, t: &Task, from: NaiveDateTime, to: NaiveDateTime) -> i64 {
        self.0.task(p, t).between(from, to).max(0)
    }

    /// How long `t` lasts from `start`, and when it ends, if the one with most to do works on it for `minutes`: nothing unless
    /// its people have different days and it goes on in one stretch. See [`core_model::TaskCalc::duration`].
    pub fn together(&self, p: &Project, t: &Task, start: NaiveDateTime, minutes: i64) -> Option<(i64, NaiveDateTime)> {
        let mut t = t.clone();
        t.duration.minutes = minutes;
        let time = self.0.task(p, &t);
        let parts = time.parts(start, minutes);
        time.apart().then(|| (time.worked(&parts, parts[0].finish), parts[0].finish))
    }

    /// See [`splits_for_pauses`].
    pub fn splits(
        &self,
        p: &Project,
        t: &Task,
        start: NaiveDateTime,
        pauses: &[(NaiveDateTime, NaiveDateTime)],
    ) -> Vec<Split> {
        self.splits_of(p, t, start, pauses).into_iter().map(|(_, split)| split).collect()
    }

    /// The same, each with the number of the pause that it comes from.
    pub fn splits_of(
        &self,
        p: &Project,
        t: &Task,
        start: NaiveDateTime,
        pauses: &[(NaiveDateTime, NaiveDateTime)],
    ) -> Vec<(usize, Split)> {
        let mut whole = t.clone();
        whole.splits.clear();
        let time = self.0.task(p, &whole);
        // Also where the task runs by the days of the plan: the days off of its people are no break in their work.
        whole.task_type = TaskType::FixedUnits;
        let people = self.0.task(p, &whole);
        let (mut out, mut idle) = (vec![], 0);
        for (n, &(from, to)) in pauses.iter().enumerate() {
            let gap = time.between(from, to);
            let after = time.between(start, from) - idle;
            if gap <= 0 || people.between(from, to) <= 0 {
                continue;
            }
            idle += gap;
            let last = out.last().map_or(0, |(_, s): &(usize, Split)| s.after);
            if after > last && after < t.duration.minutes {
                out.push((n, Split::new(after, gap)));
            }
        }
        out
    }
}

/// The splits of a task that starts at `start` and does no work in each of `pauses`, which come
/// in order and do not overlap. A pause before any work, after all of it, or without working
/// time in it is left out.
pub fn splits_for_pauses(
    p: &Project,
    t: &Task,
    start: NaiveDateTime,
    pauses: &[(NaiveDateTime, NaiveDateTime)],
) -> Result<Vec<Split>, ScheduleError> {
    Ok(Gaps::new(p)?.splits(p, t, start, pauses))
}
