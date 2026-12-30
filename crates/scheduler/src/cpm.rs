//! Forward pass, backward pass, slack and the critical path.

use crate::graph::{Edge, Graph};
use crate::worktime::WorkTime;
use crate::{rollup, timephased};
use chrono::{Duration as Span, NaiveDateTime};
use core_model::{ConstraintType, LagKind, LinkType, Part, Project, Task, TaskMode, TaskType, Uid};
use serde::Serialize;
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScheduleError {
    #[error("the links form a loop: {}", path.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(" -> "))]
    Cycle {
        /// First and last entries are the same task.
        path: Vec<(Uid, String)>,
    },
    #[error("a link points at task {0}, which does not exist")]
    UnknownTask(Uid),
    #[error("the calendar '{0}' has no working time")]
    NoWorkingTime(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub task: Uid,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleReport {
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub warnings: Vec<Warning>,
}

/// The working times a task runs on: one per distinct resource calendar, and where it is split.
pub(crate) struct TaskTime {
    pub calendars: Vec<WorkTime>,
    /// For each of them, how much of the task's duration its people work: less than all of it if somebody with other days
    /// has more to do.
    shares: Vec<f64>,
    pub elapsed: bool,
    /// `(work before the break, length of the break)` for each split inside the task's work.
    splits: Vec<(i64, i64)>,
    /// The task's whole duration, which the splits are counted in.
    total: i64,
    /// How long the one with most to do works on it, if people with different days do.
    longest: i64,
}

impl TaskTime {
    /// The calendar used for the length of a break.
    pub fn main(&self) -> &WorkTime {
        &self.calendars[0]
    }
    /// The same times for a task that runs in one piece.
    fn whole(mut self) -> Self {
        self.splits.clear();
        self
    }
    /// Where `minutes` of work in one stretch end.
    fn run(&self, start: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if self.elapsed {
            return start + Span::minutes(minutes);
        }
        let all = self.calendars.iter().zip(&self.shares).map(|(c, s)| c.add_working_duration(start, part_of(minutes, *s)));
        all.max().unwrap_or(start)
    }
    /// Where `minutes` of work in one stretch begin.
    fn back(&self, finish: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if self.elapsed {
            return finish - Span::minutes(minutes);
        }
        let all =
            self.calendars.iter().zip(&self.shares).map(|(c, s)| c.subtract_working_duration(finish, part_of(minutes, *s)));
        all.min().unwrap_or(finish)
    }
    /// Where work goes on after a break of `gap` that begins at `t`.
    fn after_gap(&self, t: NaiveDateTime, gap: i64) -> NaiveDateTime {
        if self.elapsed {
            return t + Span::minutes(gap);
        }
        let end = self.main().add_working_duration(t, gap);
        self.calendars.iter().map(|c| c.next_work(end)).min().unwrap_or(end)
    }
    /// Where work stopped before a break of `gap` that ends at `t`.
    fn before_gap(&self, t: NaiveDateTime, gap: i64) -> NaiveDateTime {
        if self.elapsed {
            return t - Span::minutes(gap);
        }
        let begin = self.main().subtract_working_duration(t, gap);
        self.calendars.iter().map(|c| c.prev_work(begin)).max().unwrap_or(begin)
    }
    /// The stretches in which the first `minutes` of the task are worked, from `start`.
    pub fn parts(&self, start: NaiveDateTime, minutes: i64) -> Vec<Part> {
        let (mut out, mut from, mut done) = (vec![], start, 0);
        for &(after, gap) in self.splits.iter().filter(|s| s.0 < minutes) {
            let finish = self.run(from, after - done);
            out.push(Part { start: from, finish });
            (from, done) = (self.after_gap(finish, gap), after);
        }
        out.push(Part { start: from, finish: self.run(from, minutes - done) });
        out
    }
    /// The same of a task that ends at `finish`: one that was typed or reported ends the last stretch.
    fn parts_until(&self, start: NaiveDateTime, minutes: i64, finish: NaiveDateTime) -> Vec<Part> {
        let mut parts = self.parts(start, minutes);
        while parts.len() > 1 && parts.last().is_some_and(|x| x.start >= finish) {
            parts.pop();
        }
        if let Some(last) = parts.last_mut() {
            last.finish = finish;
        }
        parts
    }
    fn finish(&self, start: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if self.splits.is_empty() {
            return self.run(start, minutes);
        }
        self.parts(start, minutes).last().map_or(start, |p| p.finish)
    }
    /// Where the last `minutes` of the task begin when it ends at `finish`. A break that sits
    /// exactly where those minutes begin is not part of them.
    fn start(&self, finish: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        let first = (self.total - minutes).max(0);
        let (mut to, mut left) = (finish, self.total.max(minutes));
        for &(after, gap) in self.splits.iter().rev().filter(|s| s.0 > first) {
            let begin = self.back(to, left - after);
            (to, left) = (self.before_gap(begin, gap), after);
        }
        self.back(to, left - first)
    }
    /// Whether people with different days work on the task in one stretch, each in their own.
    pub fn apart(&self) -> bool {
        !self.elapsed && self.calendars.len() > 1 && self.splits.is_empty()
    }
    /// For each calendar, when its people work on a task whose people have different days and which goes over `part`. Those
    /// who are done last work until its end.
    fn turns(&self, part: Part) -> Vec<Part> {
        let mut out: Vec<Part> = self
            .calendars
            .iter()
            .zip(&self.shares)
            .map(|(c, s)| {
                let finish = c.add_working_duration(part.start, part_of(self.longest, *s)).min(part.finish);
                Part { start: c.next_work(part.start).min(finish), finish }
            })
            .collect();
        if let Some(last) = out.iter_mut().max_by_key(|x| x.finish) {
            last.finish = part.finish;
        }
        out
    }
    /// The time worked in `parts` before `until`: that in which at least one of the people works.
    pub fn worked(&self, parts: &[Part], until: NaiveDateTime) -> i64 {
        if let ([part], true) = (parts, self.apart()) {
            return at_work(self.turns(*part).into_iter().zip(&self.calendars), part.start, until);
        }
        parts.iter().filter(|p| p.start < until).map(|p| self.between(p.start, p.finish.min(until))).sum()
    }
    /// Moves a start onto working time. Milestones may also sit at the end of a shift.
    fn snap_start(&self, t: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if self.elapsed || (minutes == 0 && self.main().touches(t)) {
            return t;
        }
        self.calendars.iter().map(|c| c.next_work(t)).min().unwrap_or(t)
    }
    fn snap_finish(&self, t: NaiveDateTime, minutes: i64) -> NaiveDateTime {
        if self.elapsed || (minutes == 0 && self.main().touches(t)) {
            return t;
        }
        self.calendars.iter().map(|c| c.prev_work(t)).max().unwrap_or(t)
    }
    pub fn between(&self, a: NaiveDateTime, b: NaiveDateTime) -> i64 {
        if self.elapsed {
            (b - a).num_minutes()
        } else {
            self.main().working_duration_between(a, b)
        }
    }
}

/// The time between two moments in which at least one of these people works, each in their own turn and days.
fn at_work<'a>(turns: impl Iterator<Item = (Part, &'a WorkTime)>, from: NaiveDateTime, until: NaiveDateTime) -> i64 {
    let mut busy: Vec<(NaiveDateTime, NaiveDateTime)> = turns
        .filter(|(x, _)| x.start < until && x.finish > from)
        .flat_map(|(x, c)| c.segments(x.start.max(from), x.finish.min(until)))
        .map(|(day, s)| {
            let at = |minute: u32| day.and_time(Default::default()) + Span::minutes(i64::from(minute));
            (at(s.start), at(s.end))
        })
        .collect();
    busy.sort();
    let (mut total, mut upto) = (0, from);
    for (from, to) in busy {
        total += (to - from.max(upto)).num_minutes().max(0);
        upto = upto.max(to);
    }
    total
}

/// The turns of the people on a task who begin at different times, and the time in which any of them works.
pub(crate) struct Crew<'a> {
    pub turns: Vec<Part>,
    time: &'a TaskTime,
    /// The days of each, if these are not the same for all.
    own: Vec<WorkTime>,
}

impl Crew<'_> {
    /// The time between two moments in which somebody works.
    pub fn between(&self, from: NaiveDateTime, until: NaiveDateTime) -> i64 {
        if !self.own.is_empty() {
            return at_work(self.turns.iter().copied().zip(&self.own), from, until);
        }
        let mut turns: Vec<&Part> = self.turns.iter().filter(|x| x.start < until).collect();
        turns.sort_by_key(|x| x.start);
        let (mut total, mut upto) = (0, from);
        for x in turns {
            let (start, finish) = (x.start.max(upto), x.finish.min(until));
            if finish > start {
                total += self.time.between(start, finish);
                upto = finish;
            }
        }
        total
    }
}

/// `share` of `minutes`, to the minute.
fn part_of(minutes: i64, share: f64) -> i64 {
    if share >= 1.0 { minutes } else { (minutes as f64 * share).round() as i64 }
}

/// Resolved calendars, shared by everything that needs working time.
pub(crate) struct Calendars {
    pub project: WorkTime,
    all: HashMap<Uid, WorkTime>,
    by_task: HashMap<Uid, Vec<usize>>,
}

impl Calendars {
    pub fn new(p: &Project) -> Result<Self, ScheduleError> {
        let mut all = HashMap::new();
        let used = std::iter::once(p.properties.calendar_uid)
            .chain(p.tasks.iter().filter_map(|t| t.calendar_uid))
            .chain(p.resources.iter().filter_map(|r| r.calendar_uid));
        for uid in used {
            if let std::collections::hash_map::Entry::Vacant(slot) = all.entry(uid) {
                let time = WorkTime::new(&p.calendars, uid).ok_or_else(|| {
                    let name = p.calendar(uid).map_or_else(|| uid.to_string(), |c| c.name.clone());
                    ScheduleError::NoWorkingTime(name)
                })?;
                slot.insert(time);
            }
        }
        let project = all[&p.properties.calendar_uid].clone();
        let mut by_task: HashMap<Uid, Vec<usize>> = HashMap::new();
        for (i, a) in p.assignments.iter().enumerate() {
            by_task.entry(a.task_uid).or_default().push(i);
        }
        Ok(Self { project, all, by_task })
    }

    /// How much later a task could be, as its slack counts it: in the days of the plan, or of the task if it has a calendar.
    /// Those of the people on it say when it can be, not how far that is away.
    fn room(&self, task: &Task, a: NaiveDateTime, b: NaiveDateTime) -> i64 {
        if task.duration.elapsed {
            return (b - a).num_minutes();
        }
        self.days_of(task).working_duration_between(a, b)
    }

    /// The calendar that slack, and the lag of a link to the task, are counted in: its own if it has one, or the plan's.
    fn days_of(&self, task: &Task) -> &WorkTime {
        task.calendar_uid.and_then(|c| self.all.get(&c)).unwrap_or(&self.project)
    }

    /// The assignments of `task`, without searching the whole list each time.
    pub fn assignments<'a>(
        &'a self,
        p: &'a Project,
        task: Uid,
    ) -> impl Iterator<Item = &'a core_model::Assignment> {
        self.by_task.get(&task).into_iter().flatten().filter_map(|&i| p.assignments.get(i))
    }

    /// The working time of `resource`, whatever the task.
    pub fn person(&self, p: &Project, resource: Uid) -> &WorkTime {
        p.resource(resource).and_then(|r| r.calendar_uid).and_then(|c| self.all.get(&c)).unwrap_or(&self.project)
    }

    /// The working time of `resource` on `task`.
    pub fn assignment(&self, p: &Project, task: &Task, resource: Uid) -> WorkTime {
        let own = p
            .resource(resource)
            .and_then(|r| r.calendar_uid)
            .and_then(|c| self.all.get(&c))
            .unwrap_or(&self.project);
        match task.calendar_uid.and_then(|c| self.all.get(&c)) {
            None => own.clone(),
            Some(t) if task.ignore_resource_calendar => t.clone(),
            // A task and a person who never overlap: the task calendar decides.
            Some(t) => t.clone().intersect(own).unwrap_or_else(|| t.clone()),
        }
    }

    /// Whether the people on `task` begin at different times: leveling made one of them wait.
    /// Not for a task that is split, done, or scheduled by hand; there everybody works the
    /// task's own stretches.
    pub fn staggered(&self, p: &Project, task: &Task) -> bool {
        task.mode == TaskMode::Auto
            && task.actual_finish.is_none()
            && task.live_splits().next().is_none()
            && self.assignments(p, task.uid).any(|a| {
                a.wait() > 0 && p.resource(a.resource_uid).is_some_and(|r| r.is_work())
            })
    }

    /// The same of a task that is over too, if its people begun one after the other end when it did.
    pub fn in_turns(&self, p: &Project, task: &Task) -> bool {
        if task.actual_finish.is_none() {
            return self.staggered(p, task);
        }
        let open = Task { actual_finish: None, ..task.clone() };
        self.staggered(p, &open)
            && self.last_turn(p, task, task.calc.start, task.duration.minutes) == Some(task.calc.finish)
    }

    /// How long somebody works on a task of `whole` minutes at their units, if that is less.
    fn needs(&self, p: &Project, a: &core_model::Assignment, whole: i64) -> i64 {
        if a.work <= 0 || a.pace() <= 0.0 || !p.resource(a.resource_uid).is_some_and(|r| r.is_work()) {
            return whole;
        }
        let minutes = ((a.work - a.overtime_work).max(0) as f64 / a.pace()).round() as i64;
        // A minute less is rounding. With hardly any units the minutes are the most there can be, to which nothing can be added.
        if minutes >= whole - 1 { whole } else { minutes }
    }

    /// When the person of `a` works on a staggered task that starts at `start` and takes
    /// `minutes`: from the task's start, or from their own later one, until their own work is done.
    fn turn(&self, p: &Project, task: &Task, a: &core_model::Assignment, start: NaiveDateTime, minutes: i64) -> Part {
        let minutes = self.needs(p, a, minutes);
        if task.duration.elapsed {
            let late = start + Span::minutes(a.wait());
            return Part { start: late, finish: late + Span::minutes(minutes) };
        }
        let own = self.assignment(p, task, a.resource_uid);
        if a.wait() <= 0 {
            return Part { start, finish: own.add_working_duration(start, minutes) };
        }
        // The wait is working time, as Microsoft Project counts it for a person.
        let begin = own.next_work(own.add_working_duration(own.next_work(start), a.wait()));
        Part { start: begin, finish: own.add_working_duration(begin, minutes) }
    }

    /// How long somebody can work between two moments on a task: by the clock, or in their own days.
    pub fn room_of(&self, p: &Project, task: &Task, a: &core_model::Assignment, x: &Part) -> i64 {
        if task.duration.elapsed {
            return (x.finish - x.start).num_minutes().max(0);
        }
        self.assignment(p, task, a.resource_uid).working_duration_between(x.start, x.finish).max(0)
    }

    /// When the person of `a` works on a scheduled task, and for how many minutes, if they work at their units until their own
    /// work is done. That can be before the task ends: it lasts as long as the slowest of them.
    pub fn own_turn(&self, p: &Project, task: &Task, a: &core_model::Assignment) -> (Vec<Part>, i64) {
        let whole = task.calc.duration;
        let parts = self.spans(p, task, a);
        let work = p.resource(a.resource_uid).is_some_and(|r| r.is_work());
        if !work || a.pace() <= 0.0 {
            return (parts, whole);
        }
        let minutes = ((a.work - a.overtime_work).max(0) as f64 / a.pace()).round() as i64;
        let [span] = parts[..] else {
            if minutes >= whole && self.task(p, task).calendars.len() == 1 {
                return (parts, whole);
            }
            // In the stretches of the task, until nothing is left.
            let (mut out, mut left) = (vec![], minutes);
            for x in parts {
                let room = self.room_of(p, task, a, &x);
                if room < left {
                    left -= room;
                    out.push(x);
                    continue;
                }
                let finish = match task.duration.elapsed {
                    true => x.start + Span::minutes(left),
                    false => self.assignment(p, task, a.resource_uid).add_working_duration(x.start, left),
                };
                out.push(Part { start: x.start, finish: finish.min(x.finish) });
                break;
            }
            return (out, minutes);
        };
        let (span, minutes) = self.own_stretch(p, task, a, span, minutes);
        (vec![span], minutes)
    }

    fn own_stretch(&self, p: &Project, task: &Task, a: &core_model::Assignment, span: Part, minutes: i64) -> (Part, i64) {
        let whole = task.calc.duration;
        if minutes >= whole {
            // In days longer than those of the plan somebody works more on a task of fixed duration than that lasts.
            let own = |x: &Part| self.assignment(p, task, a.resource_uid).working_duration_between(x.start, x.finish);
            let fixed = task.task_type == TaskType::FixedDuration && !task.duration.elapsed;
            return (span, if fixed { minutes.min(own(&span)).max(whole) } else { whole });
        }
        if task.duration.elapsed {
            let finish = span.start + Span::minutes(minutes);
            return (Part { start: span.start, finish: finish.min(span.finish) }, minutes);
        }
        let own = self.assignment(p, task, a.resource_uid);
        let finish = own.add_working_duration(span.start, minutes).min(span.finish);
        (Part { start: own.next_work(span.start).min(finish), finish }, minutes)
    }

    /// How long somebody works on a staggered task: the time between its people's turns, when
    /// nobody does, is left out, as in a task that is split.
    fn worked(&self, p: &Project, task: &Task, time: &TaskTime, start: NaiveDateTime, minutes: i64) -> i64 {
        let crew = self.crew(p, task, time, |a| vec![self.turn(p, task, a, start, minutes)]);
        let last = crew.turns.iter().map(|x| x.finish).max().unwrap_or(start);
        crew.between(start, last)
    }

    /// The people of a task, each with their own turns.
    pub fn crew<'a>(
        &self,
        p: &Project,
        task: &Task,
        time: &'a TaskTime,
        turns: impl Fn(&core_model::Assignment) -> Vec<Part>,
    ) -> Crew<'a> {
        let mut crew = Crew { turns: vec![], time, own: vec![] };
        for a in self.assignments(p, task.uid).filter(|a| p.resource(a.resource_uid).is_some_and(|r| r.is_work())) {
            for turn in turns(a) {
                crew.turns.push(turn);
                if time.apart() {
                    crew.own.push(self.assignment(p, task, a.resource_uid));
                }
            }
        }
        crew
    }

    /// When a staggered task that starts at `start` ends: with the last of its people.
    fn last_turn(&self, p: &Project, task: &Task, start: NaiveDateTime, minutes: i64) -> Option<NaiveDateTime> {
        self.assignments(p, task.uid)
            .filter(|a| p.resource(a.resource_uid).is_some_and(|r| r.is_work()))
            .map(|a| self.turn(p, task, a, start, minutes).finish)
            .max()
    }

    /// The stretches in which the person of `a` works on a scheduled task: the task's own, or
    /// their own turn when the people on it begin at different times.
    pub fn spans(&self, p: &Project, task: &Task, a: &core_model::Assignment) -> Vec<Part> {
        if !self.in_turns(p, task) {
            let (parts, time) = (task.parts(), self.task(p, task));
            if let ([part], true, TaskMode::Auto) = (&parts[..], time.apart(), task.mode) {
                let own = self.assignment(p, task, a.resource_uid);
                if let Some(i) = time.calendars.iter().position(|c| *c == own) {
                    return vec![time.turns(*part)[i]];
                }
            }
            return parts;
        }
        let mut turn = self.turn(p, task, a, task.calc.start, task.duration.minutes);
        turn.finish = turn.finish.min(task.calc.finish).max(turn.start);
        vec![turn]
    }

    pub fn task(&self, p: &Project, task: &Task) -> TaskTime {
        let elapsed = task.duration.elapsed;
        let (mut calendars, mut most): (Vec<WorkTime>, Vec<f64>) = (vec![], vec![]);
        // A task of fixed duration runs by the days of the plan, or its own, whoever works on it.
        let fixed = (task.task_type == TaskType::FixedDuration || task.calc.summary) && !elapsed;
        for a in self.assignments(p, task.uid).filter(|_| !fixed) {
            if p.resource(a.resource_uid).is_some_and(|r| r.is_work()) {
                let c = self.assignment(p, task, a.resource_uid);
                // Without work, or without units to do it at, somebody is there all the time.
                let work = (a.work - a.overtime_work).max(0) as f64;
                let minutes = if work > 0.0 && a.pace() > 0.0 { work / a.pace() } else { f64::INFINITY };
                match calendars.iter().position(|x| *x == c) {
                    Some(i) => most[i] = most[i].max(minutes),
                    None => {
                        calendars.push(c);
                        most.push(minutes);
                    }
                }
            }
        }
        if calendars.is_empty() {
            let own = task.calendar_uid.and_then(|c| self.all.get(&c));
            calendars.push(own.unwrap_or(&self.project).clone());
        }
        // The one with most to do sets the duration. In a task that is split everybody works its stretches.
        let longest = most.iter().copied().fold(0.0, f64::max);
        let whole = calendars.len() == 1 || longest.is_infinite() || task.live_splits().next().is_some();
        let shares = if whole { vec![1.0; calendars.len()] } else { most.iter().map(|m| m / longest).collect() };
        let splits = task.live_splits().map(|s| (s.after, s.gap)).collect();
        let total = task.duration.minutes;
        // Of a finished task the duration may be the one from its first day to its last.
        let longest = if whole || task.actual_finish.is_none() { total } else { total.min(longest.round() as i64) };
        TaskTime { calendars, shares, elapsed, splits, total, longest }
    }
}

struct Pass<'a> {
    p: &'a Project,
    g: &'a Graph,
    time: &'a [TaskTime],
    minutes: &'a [i64],
    calendars: &'a Calendars,
    /// The tasks whose people begin at different times.
    staggered: &'a [bool],
}

#[derive(Clone)]
struct Dates {
    start: Vec<NaiveDateTime>,
    finish: Vec<NaiveDateTime>,
}

impl Pass<'_> {
    /// `t` moved by the link's lag, in the days of the successor or the plan, not in those of the people on it. `sign` is -1
    /// going backwards.
    fn lagged(&self, e: &Edge, t: NaiveDateTime, sign: i64) -> NaiveDateTime {
        let lag = e.link.lag;
        if lag.value == 0 {
            return t;
        }
        let cal = self.calendars.days_of(&self.p.tasks[e.to]);
        match lag.kind {
            LagKind::Working => cal.add_working_duration(t, sign * lag.value),
            LagKind::Elapsed => t + Span::minutes(sign * lag.value),
            LagKind::Percent => {
                let from = &self.p.tasks[e.from];
                // Of a finished task, as long as it was: its calendars can have changed since its length was typed.
                let length = match (from.actual_start, from.actual_finish) {
                    (Some(s), Some(f)) if !self.g.summary[e.from] => {
                        let time = &self.time[e.from];
                        time.worked(&time.parts_until(s, self.minutes[e.from], f), f)
                    }
                    _ => self.minutes[e.from],
                };
                let of = length as f64 * lag.value as f64 / 100.0;
                cal.add_working_duration(t, sign * of.round() as i64)
            }
        }
    }

    /// The moment the link asks its successor to start or finish.
    fn asked(&self, e: &Edge, d: &Dates) -> NaiveDateTime {
        let from_finish = matches!(e.link.kind, LinkType::Fs | LinkType::Ff);
        self.lagged(e, if from_finish { d.finish[e.from] } else { d.start[e.from] }, 1)
    }

    /// The earliest start the link allows its successor.
    fn earliest(&self, e: &Edge, d: &Dates) -> NaiveDateTime {
        match e.link.kind {
            LinkType::Fs | LinkType::Ss => self.asked(e, d),
            LinkType::Ff | LinkType::Sf => self.time[e.to].start(self.asked(e, d), self.minutes[e.to]),
        }
    }

    fn done(&self, i: usize) -> bool {
        let t = &self.p.tasks[i];
        t.percent_complete >= 100.0 || t.actual_finish.is_some()
    }

    fn begun(&self, i: usize) -> bool {
        let t = &self.p.tasks[i];
        t.percent_complete > 0.0 || t.actual_start.is_some()
    }

    /// Where a task that has begun goes on after what is done, or, if that is earlier, where the rest of it has to go on to end
    /// at `finish`.
    fn resume(&self, i: usize, start: NaiveDateTime, finish: NaiveDateTime) -> NaiveDateTime {
        let done = (self.minutes[i] as f64 * self.p.tasks[i].percent_complete / 100.0).round() as i64;
        let rest = (self.minutes[i] - done).max(0);
        let back = self.time[i].start(finish, rest);
        // The minute after what is done: past a break that comes there.
        if rest > 0 { back.min(self.time[i].finish(start, done + 1) - Span::minutes(1)) } else { back }
    }

    /// The latest finish the link allows leaf `i` (the predecessor or one of its subtasks).
    /// A finished successor holds nothing back. Given the early dates, for the late ones, one that has begun holds its
    /// predecessors only until it goes on after what is done, and a link from the start of one that has begun holds nothing.
    fn latest(&self, e: &Edge, i: usize, succ: &Dates, early: Option<&Dates>) -> Option<NaiveDateTime> {
        let from_its_start = matches!(e.link.kind, LinkType::Ss | LinkType::Sf);
        if self.done(e.to) || early.is_some() && from_its_start && self.begun(i) {
            return None;
        }
        let (time, minutes) = (&self.time[i], self.minutes[i]);
        let from_start =
            |t: NaiveDateTime| time.finish(time.snap_start(t, minutes), minutes);
        let start = match early {
            Some(early) if self.begun(e.to) => self.resume(e.to, early.start[e.to], succ.finish[e.to]),
            _ => succ.start[e.to],
        };
        Some(match e.link.kind {
            LinkType::Fs => self.lagged(e, start, -1),
            LinkType::Ff => self.lagged(e, succ.finish[e.to], -1),
            LinkType::Ss => from_start(self.lagged(e, start, -1)),
            LinkType::Sf => from_start(self.lagged(e, succ.finish[e.to], -1)),
        })
    }

    fn ancestors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let parents = &self.g.parents;
        std::iter::successors(parents[i], move |&q| parents[q])
    }

    /// The summaries above that a task waits with: those under the nearest one that is scheduled by hand.
    fn holding(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let last = self.g.by_hand[i];
        self.ancestors(i).take_while(move |&q| Some(q) != last)
    }

    /// Under a summary scheduled by hand a task begins no earlier than that one does, unless a date of its own says when.
    fn floor(&self, i: usize) -> Option<NaiveDateTime> {
        let t = &self.p.tasks[i];
        let free = t.mode == TaskMode::Auto && !t.constraint.needs_date();
        self.g.by_hand[i].filter(|_| free).and_then(|q| self.p.tasks[q].manual_start)
    }

    /// Links that wait for leaf `i`, directly or through a summary above it.
    fn waiting_on(&self, i: usize) -> impl Iterator<Item = (usize, &Edge)> + '_ {
        let g = self.g;
        std::iter::once(i)
            .chain(self.ancestors(i))
            .flat_map(move |k| g.outgoing[k].iter().map(move |&e| (k, &g.edges[e])))
            .filter(|(_, e)| e.holds)
            // What follows a summary above one that is scheduled by hand waits for that one, not for what is under it.
            .filter(move |(via, _)| g.by_hand[i].is_none_or(|m| *via >= m))
    }

    fn forward(
        &self,
        anchor: NaiveDateTime,
        warnings: &mut Vec<Warning>,
        conflict: &mut [i64],
    ) -> Dates {
        let n = self.p.tasks.len();
        let mut d = Dates { start: vec![anchor; n], finish: vec![anchor; n] };
        let mut open = vec![(NaiveDateTime::MAX, NaiveDateTime::MIN); n];
        for &i in &self.g.order {
            let t = &self.p.tasks[i];
            let (time, minutes) = (&self.time[i], self.minutes[i]);
            if self.g.summary[i] {
                let (s, f) = open[i];
                (d.start[i], d.finish[i]) = if s <= f { (s, f) } else { (anchor, anchor) };
                if let (true, Some(s)) = (self.g.keeps_dates(i), t.manual_start) {
                    let typed = t.manual_finish.filter(|f| *f >= s);
                    (d.start[i], d.finish[i]) = (s, typed.unwrap_or_else(|| time.finish(s, t.duration.minutes)));
                }
            } else {
                // The project's start is where a task goes that nothing else holds: a link or a "no earlier than" may
                // put it before that. A link from finish to finish does not, and in a plan scheduled from its finish,
                // where the start is worked out, nothing does.
                let mut held = self.p.properties.schedule_from_finish.then_some(anchor);
                if self.g.live[i] {
                    for &e in &self.g.incoming[i] {
                        let edge = &self.g.edges[e];
                        held = held.max(Some(self.earliest(edge, &d))).max((edge.link.kind == LinkType::Ff).then_some(anchor));
                    }
                    // A predecessor in another plan holds the task by the dates that plan gave it.
                    // One on a summary holds all tasks under it, as every link does.
                    let above = self.holding(i).map(|q| &self.p.tasks[q]);
                    for l in std::iter::once(t).chain(above).flat_map(|t| &t.outside) {
                        let from = if matches!(l.kind, LinkType::Fs | LinkType::Ff) { l.finish } else { l.start };
                        let moved = match l.lag.kind {
                            _ if l.lag.value == 0 => from,
                            LagKind::Elapsed => from + Span::minutes(l.lag.value),
                            // A share of the other task's length is not known here: it counts as working time.
                            LagKind::Working | LagKind::Percent => {
                                self.calendars.days_of(t).add_working_duration(from, l.lag.value)
                            }
                        };
                        let asked =
                            if matches!(l.kind, LinkType::Fs | LinkType::Ss) { moved } else { time.start(moved, minutes) };
                        held = held.max(Some(asked)).max((l.kind == LinkType::Ff).then_some(anchor));
                    }
                }
                held = held.max(self.floor(i));
                let linked = held.unwrap_or(anchor);
                // A milestone stands where its links put it, also in the evening or on a day off.
                let placed = held.filter(|_| minutes == 0 && !self.p.properties.schedule_from_finish);
                for q in self.holding(i) {
                    let s = &self.p.tasks[q];
                    if let (ConstraintType::Snet, Some(date)) = (s.constraint, s.constraint_date) {
                        held = held.max(Some(date));
                    }
                }
                // A milestone stands on the date it was given, also on a day off.
                let backed = |date| if minutes == 0 { date } else { time.start(time.snap_finish(date, minutes), minutes) };
                match (t.constraint, t.constraint_date) {
                    (ConstraintType::Snet, Some(date)) => held = held.max(Some(date)),
                    (ConstraintType::Fnet, Some(date)) => held = held.max(Some(backed(date))),
                    _ => {}
                }
                let mut bound = held.unwrap_or(anchor);
                let mut broken = false;
                if let Some(date) = t.constraint_date {
                    match t.constraint {
                        ConstraintType::Asap | ConstraintType::Alap | ConstraintType::Snet | ConstraintType::Fnet => {}
                        ConstraintType::Snlt => {
                            broken = bound > date;
                            bound = bound.min(date);
                        }
                        ConstraintType::Fnlt => {
                            broken = bound > backed(date);
                            bound = bound.min(backed(date));
                        }
                        ConstraintType::Mso => {
                            broken = linked > date && linked > anchor;
                            bound = date;
                        }
                        ConstraintType::Mfo => {
                            broken = linked > backed(date) && linked > anchor;
                            bound = backed(date);
                        }
                    }
                }
                let manual = t.mode == TaskMode::Manual;
                if manual {
                    if let Some(s) = t.manual_start {
                        broken = linked > s && linked > anchor;
                        bound = s;
                    } else if let Some(f) = t.manual_finish {
                        bound = time.start(f, minutes);
                    }
                }
                // A task scheduled by hand that leveling moved begins that much after the
                // start it was given, and keeps that start for when leveling is cleared.
                let waits = t.leveling_delay > 0 && t.actual_start.is_none();
                if waits {
                    bound = time.snap_start(bound, minutes) + Span::minutes(t.leveling_delay);
                }
                if let Some(s) = t.actual_start {
                    broken = false;
                    bound = s;
                }
                let given = minutes == 0 && t.constraint.needs_date() && t.constraint_date == Some(bound) || placed == Some(bound);
                // Work that has begun began when it did, also when that is a day off by now.
                let start = if given || t.actual_start.is_some() || manual && t.manual_start.is_some() && !waits {
                    bound
                } else {
                    time.snap_start(bound, minutes)
                };
                let mut finish = time.finish(start, minutes);
                if self.staggered[i] {
                    // The task lasts until the person who began last is done.
                    let last = self.calendars.last_turn(self.p, t, start, minutes);
                    finish = last.map_or(finish, |f| f.max(finish));
                }
                if manual && !waits {
                    finish = t.manual_finish.filter(|f| *f >= start).unwrap_or(finish);
                } else if manual {
                    // Moved by leveling, it keeps the length its typed dates gave it.
                    let length = match (t.manual_start, t.manual_finish) {
                        (Some(s), Some(f)) if f >= s => time.between(s, f),
                        _ => minutes,
                    };
                    finish = time.finish(start, length);
                }
                if let Some(f) = t.actual_finish {
                    finish = f.max(start);
                }
                if broken {
                    // By how much of its working time the links ask it to begin later.
                    conflict[i] = self.calendars.room(t, start, linked).max(1);
                    warnings.push(Warning {
                        task: t.uid,
                        message: format!("'{}' starts before its links allow", t.name),
                    });
                }
                (d.start[i], d.finish[i]) = (start, finish);
            }
            if let (Some(q), true) = (self.g.parents[i], self.g.live[i]) {
                // What is under a summary with dates of its own can go beyond them, and counts for the one above it.
                let (s, f) = open[i];
                open[q].0 = open[q].0.min(d.start[i]).min(s);
                open[q].1 = open[q].1.max(d.finish[i]).max(f);
            }
        }
        d
    }

    /// The latest finish that a deadline, a "no later than" of its own or the end of the plan leaves leaf `i`. A deadline on a summary above it takes the
    /// place of the plan's end, also when it is later; its own does so only in a plan scheduled from its finish.
    fn last(&self, i: usize, end: NaiveDateTime) -> NaiveDateTime {
        let own = self.p.tasks[i].deadline;
        let mut given = self.ancestors(i).filter_map(|q| self.p.tasks[q].deadline).min();
        if self.p.properties.schedule_from_finish {
            given = given.into_iter().chain(own).min();
        }
        let last = given.unwrap_or(end).min(own.unwrap_or(NaiveDateTime::MAX));
        let t = &self.p.tasks[i];
        let (time, minutes) = (&self.time[i], self.minutes[i]);
        match (t.constraint, t.constraint_date) {
            (ConstraintType::Snlt, Some(date)) => last.min(time.finish(time.snap_start(date, minutes), minutes)),
            (ConstraintType::Fnlt, Some(date)) => last.min(date),
            _ => last,
        }
    }

    /// The end of the plan as it counts for leaf `i`: later when what waits for it may end later.
    fn end_for(&self, i: usize, end: NaiveDateTime, succ: &Dates) -> NaiveDateTime {
        self.waiting_on(i).map(|(_, e)| succ.finish[e.to]).fold(end, NaiveDateTime::max)
    }

    fn backward(&self, end: NaiveDateTime, early: &Dates) -> Dates {
        let n = self.p.tasks.len();
        let mut d = Dates { start: vec![end; n], finish: vec![end; n] };
        let mut open = vec![(NaiveDateTime::MAX, NaiveDateTime::MIN); n];
        for &i in self.g.order.iter().rev() {
            if self.g.summary[i] {
                continue;
            }
            let t = &self.p.tasks[i];
            let (time, minutes) = (&self.time[i], self.minutes[i]);
            let mut bound = self.last(i, self.end_for(i, end, &d));
            if self.g.live[i] {
                for (via, e) in self.waiting_on(i) {
                    // A summary starts with its earliest subtask, so only that one is held by a
                    // link from the summary's start.
                    let from_start = matches!(e.link.kind, LinkType::Ss | LinkType::Sf);
                    if via != i && from_start && early.start[i] > early.start[via] {
                        continue;
                    }
                    bound = self.latest(e, i, &d, Some(early)).map_or(bound, |x| bound.min(x));
                }
            }
            for q in self.ancestors(i) {
                let s = &self.p.tasks[q];
                if let (ConstraintType::Fnlt, Some(date)) = (s.constraint, s.constraint_date) {
                    bound = bound.min(date);
                }
            }
            if let Some(date) = t.constraint_date {
                match t.constraint {
                    ConstraintType::Mso => {
                        let s = time.snap_start(date, minutes);
                        bound = bound.min(time.finish(s, minutes));
                    }
                    ConstraintType::Mfo => bound = bound.min(date),
                    _ => {}
                }
            }
            let given = minutes == 0 && t.constraint.needs_date() && t.constraint_date == Some(bound);
            let mut finish = if given { bound } else { time.snap_finish(bound, minutes) };
            // From the plan's finish, a "no earlier than" after it wins.
            if self.p.properties.schedule_from_finish {
                match (t.constraint, t.constraint_date) {
                    (ConstraintType::Snet, Some(date)) => {
                        finish = finish.max(time.finish(time.snap_start(date, minutes), minutes));
                    }
                    (ConstraintType::Fnet, Some(date)) => finish = finish.max(time.snap_finish(date, minutes)),
                    _ => {}
                }
            }
            // A task whose people begin at different times is as long as that makes it.
            let minutes = if self.staggered[i] {
                minutes.max(time.between(early.start[i], early.finish[i]))
            } else {
                minutes
            };
            (d.start[i], d.finish[i]) = (time.start(finish, minutes), finish);
            // Summary late dates come from the subtasks.
            for q in self.ancestors(i) {
                open[q].0 = open[q].0.min(d.start[i]);
                open[q].1 = open[q].1.max(d.finish[i]);
            }
        }
        for (i, (s, f)) in open.into_iter().enumerate() {
            if self.g.summary[i] && s <= f {
                (d.start[i], d.finish[i]) = (s, f);
            }
        }
        d
    }
}

/// What one link asks of a task.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkBound {
    pub link: core_model::Dependency,
    /// The task that carries the link: the task itself or a summary above it.
    pub on: Uid,
    /// The moment the link asks the task to start or, for a link to the finish, to finish.
    #[serde(skip)]
    pub asked: NaiveDateTime,
    /// The earliest start the link allows, before it is moved onto working time.
    pub start: NaiveDateTime,
    /// Whether this link is one of the things the start comes from.
    pub driving: bool,
}

/// Why a task with work of its own starts when it does.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartFactors {
    pub links: Vec<LinkBound>,
    /// The earliest start the links allow together, on working time. None without links.
    pub allowed: Option<NaiveDateTime>,
    /// Where the summary scheduled by hand that it is under begins, if it cannot begin before that.
    #[serde(skip)]
    pub floor: Option<NaiveDateTime>,
    /// The task's own date constraint decides.
    pub constraint: bool,
    /// Summaries above it whose "start no earlier than" date decides, or that are scheduled by hand and begin then.
    pub summaries: Vec<Uid>,
    /// Nothing holds it: it starts with the project.
    pub project_start: bool,
    /// The start fell outside working time and was moved on from here.
    pub moved_from: Option<NaiveDateTime>,
    /// It is placed later than all of this asks: as late as possible.
    pub late: bool,
}

/// What the start of a task comes from, on a scheduled project. For a task that has started or
/// is scheduled by hand, only what its links would ask is told; for a summary or a task that is
/// not live, nothing.
pub fn start_factors(p: &Project, uid: Uid) -> Result<StartFactors, ScheduleError> {
    let Some(i) = p.index_of(uid) else { return Err(ScheduleError::UnknownTask(uid)) };
    with_factors(p, |_, factors| factors(i))
}

/// What a file format that stores such things wants to know of each task, on a scheduled project.
#[derive(Debug, Clone, Default)]
pub struct Placement {
    /// What the start comes from; nothing for a summary or a task that is not live.
    pub factors: StartFactors,
    /// How much later it could start, and end, in its own working time.
    pub start_slack: i64,
    pub finish_slack: i64,
}

/// The placement of every task, in the order of the plan.
pub fn placements(p: &Project) -> Result<Vec<Placement>, ScheduleError> {
    let calendars = Calendars::new(p)?;
    with_factors(p, |g, factors| {
        p.tasks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let c = &t.calc;
                // From the start of a plan, "as late as possible" has used up what there was.
                let waited = t.constraint == ConstraintType::Alap && !p.properties.schedule_from_finish && !g.summary[i];
                let start_slack = calendars.room(t, if waited { c.start } else { c.early_start }, c.late_start);
                let finish_slack = calendars.room(t, c.early_finish, c.late_finish);
                Ok(Placement { factors: factors(i)?, start_slack, finish_slack })
            })
            .collect()
    })
}

/// The tasks a task's dates hang together with through links, on a scheduled project.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskPath {
    /// Every task it comes after, however far back.
    pub predecessors: Vec<Uid>,
    /// Those of them that decide when it starts, link by link back to the first.
    pub driving: Vec<Uid>,
    /// Every task that comes after it, however far on.
    pub successors: Vec<Uid>,
    /// Those of them whose start it decides, link by link on to the last.
    pub driven: Vec<Uid>,
}

/// The task path of one task. A link written on a summary counts for the tasks under it; a
/// summary that is linked from stands in the lists itself, with the tasks under it.
pub fn task_path(p: &Project, uid: Uid) -> Result<TaskPath, ScheduleError> {
    let Some(at) = p.index_of(uid) else { return Err(ScheduleError::UnknownTask(uid)) };
    with_factors(p, |g, factors| {
        let n = p.tasks.len();
        let leaves = |k: usize| -> Vec<usize> { p.subtree(k).filter(|&x| !g.summary[x] && g.live[x]).collect() };
        let above = |k: usize| std::iter::successors(g.parents[k], |&q| g.parents[q]);
        // The tasks under a summary that give it the end a link hangs on.
        let ends = |k: usize, kind: LinkType| -> Vec<usize> {
            let finish = matches!(kind, LinkType::Fs | LinkType::Ff);
            let same = |x: &usize| match finish {
                true => p.tasks[*x].calc.finish == p.tasks[k].calc.finish,
                false => p.tasks[*x].calc.start == p.tasks[k].calc.start,
            };
            leaves(k).into_iter().filter(same).collect()
        };
        // Per task: the links that leave it, also those written on a summary above it.
        let mut outgoing: Vec<Vec<usize>> = vec![vec![]; n];
        for (e, edge) in g.edges.iter().enumerate().filter(|(_, e)| e.holds) {
            for x in leaves(edge.from) {
                outgoing[x].push(e);
            }
        }
        let mut memo: HashMap<usize, StartFactors> = HashMap::new();
        let mut why = |k: usize| -> Result<StartFactors, ScheduleError> {
            if let Some(f) = memo.get(&k) {
                return Ok(f.clone());
            }
            let mut f = factors(k)?;
            // Links do not move a task that is scheduled by hand or has begun: none decides.
            if p.tasks[k].mode == TaskMode::Manual || p.tasks[k].actual_start.is_some() {
                f.links.iter_mut().for_each(|l| l.driving = false);
            }
            memo.insert(k, f.clone());
            Ok(f)
        };
        let start = leaves(at);
        let mut seen = [vec![false; n], vec![false; n], vec![false; n], vec![false; n]];

        // Back along every link.
        let mut stack = start.clone();
        while let Some(x) = stack.pop() {
            for &e in &g.incoming[x] {
                let from = g.edges[e].from;
                for k in std::iter::once(from).chain(leaves(from)) {
                    if !std::mem::replace(&mut seen[0][k], true) && !g.summary[k] {
                        stack.push(k);
                    }
                }
            }
        }
        // Back along the links that decide.
        let mut stack = start.clone();
        while let Some(x) = stack.pop() {
            for l in why(x)?.links.iter().filter(|l| l.driving) {
                let Some(from) = p.index_of(l.link.predecessor) else { continue };
                let next = if g.summary[from] { ends(from, l.link.kind) } else { vec![] };
                for k in std::iter::once(from).chain(next) {
                    if !std::mem::replace(&mut seen[1][k], true) && !g.summary[k] {
                        stack.push(k);
                    }
                }
            }
        }
        // On along every link, and along the links that decide.
        for (set, only_driving) in [(2, false), (3, true)] {
            let mut stack = start.clone();
            while let Some(x) = stack.pop() {
                for &e in &outgoing[x] {
                    let (to, link) = (g.edges[e].to, g.edges[e].link);
                    if seen[set][to] {
                        continue;
                    }
                    if only_driving {
                        // The link decides, and where it is written on a summary, this task is one
                        // that gives the summary that end.
                        let from = g.edges[e].from;
                        let decides = why(to)?.links.iter().any(|l| l.driving && l.link == link);
                        if !decides || (from != x && !ends(from, link.kind).contains(&x)) {
                            continue;
                        }
                    }
                    seen[set][to] = true;
                    stack.push(to);
                }
            }
        }
        // The task itself, the tasks under it and the summaries above it are not on its path.
        let own: Vec<usize> = p.subtree(at).chain(above(at)).collect();
        let list = |set: &[bool]| -> Vec<Uid> {
            (0..n).filter(|k| set[*k] && !own.contains(k)).map(|k| p.tasks[k].uid).collect()
        };
        Ok(TaskPath {
            predecessors: list(&seen[0]),
            driving: list(&seen[1]),
            successors: list(&seen[2]),
            driven: list(&seen[3]),
        })
    })
}

type Factors<'a> = dyn Fn(usize) -> Result<StartFactors, ScheduleError> + 'a;

/// Sets up what the start of any task is worked out from, once, and hands it to `f`.
fn with_factors<R>(
    p: &Project,
    f: impl FnOnce(&Graph, &Factors) -> Result<R, ScheduleError>,
) -> Result<R, ScheduleError> {
    let g = Graph::build(p)?;
    let calendars = Calendars::new(p)?;
    let time: Vec<TaskTime> = p
        .tasks
        .iter()
        .enumerate()
        .map(|(k, t)| if g.summary[k] { calendars.task(p, t).whole() } else { calendars.task(p, t) })
        .collect();
    let minutes: Vec<i64> =
        p.tasks.iter().enumerate().map(|(k, t)| if g.summary[k] { t.calc.duration } else { t.duration.minutes }).collect();
    let staggered = vec![false; p.tasks.len()];
    let pass = Pass { p, g: &g, time: &time, minutes: &minutes, calendars: &calendars, staggered: &staggered };
    let d = Dates {
        start: p.tasks.iter().map(|t| t.calc.start).collect(),
        finish: p.tasks.iter().map(|t| t.calc.finish).collect(),
    };
    f(&g, &|i| factors_of(p, &g, &pass, &d, &time, &minutes, i))
}

fn factors_of(
    p: &Project,
    g: &Graph,
    pass: &Pass,
    d: &Dates,
    time: &[TaskTime],
    minutes: &[i64],
    i: usize,
) -> Result<StartFactors, ScheduleError> {
    let mut out = StartFactors::default();
    if g.summary[i] || !g.live[i] {
        return Ok(out);
    }
    let t = &p.tasks[i];
    let (own, length) = (&time[i], minutes[i]);
    for &e in &g.incoming[i] {
        let edge = &g.edges[e];
        let carries = |k: &usize| p.tasks[*k].predecessors.contains(&edge.link);
        let on = std::iter::once(i).chain(pass.ancestors(i)).find(carries).unwrap_or(i);
        out.links.push(LinkBound {
            link: edge.link,
            on: p.tasks[on].uid,
            asked: pass.asked(edge, d),
            start: pass.earliest(edge, d),
            driving: false,
        });
    }
    let linked = out.links.iter().map(|l| l.start).max();
    // A milestone stands where its links put it, as in the forward pass.
    let placed = linked.filter(|_| length == 0 && !p.properties.schedule_from_finish);
    out.allowed = placed.or(linked.map(|b| own.snap_start(b, length)));
    if t.actual_start.is_some() || t.mode == TaskMode::Manual {
        // Its links do not move it; told is what they would ask.
        for l in &mut out.links {
            l.driving = Some(l.start) == linked;
        }
        out.moved_from = linked.filter(|b| Some(*b) != out.allowed);
        return Ok(out);
    }
    // The same order as the forward pass: the project, the links, the summaries, the task's own
    // constraint. Whatever gives the latest of the earliest dates decides.
    let anchor = (!p.properties.schedule_from_finish).then_some(p.properties.start);
    let mut bound = linked;
    if out.links.iter().any(|l| l.link.kind == LinkType::Ff) {
        bound = bound.max(anchor);
    }
    let snet = |k: usize| match (p.tasks[k].constraint, p.tasks[k].constraint_date) {
        (ConstraintType::Snet, Some(date)) => Some(date),
        _ => None,
    };
    out.floor = pass.floor(i);
    bound = bound.max(out.floor);
    for q in pass.holding(i) {
        bound = bound.max(snet(q));
    }
    let backed = |date: NaiveDateTime| own.start(own.snap_finish(date, length), length);
    let wish = t.constraint_date.and_then(|date| match t.constraint {
        ConstraintType::Snet | ConstraintType::Snlt | ConstraintType::Mso => Some(date),
        ConstraintType::Fnet | ConstraintType::Fnlt | ConstraintType::Mfo => Some(backed(date)),
        ConstraintType::Asap | ConstraintType::Alap => None,
    });
    if !matches!((t.constraint, wish), (ConstraintType::Snet | ConstraintType::Fnet, Some(_))) {
        bound = bound.or(anchor);
    }
    let before = bound;
    match (t.constraint, wish) {
        (ConstraintType::Snet | ConstraintType::Fnet, Some(w)) => bound = bound.max(Some(w)),
        (ConstraintType::Snlt | ConstraintType::Fnlt, Some(w)) => bound = bound.map(|b| b.min(w)),
        (ConstraintType::Mso | ConstraintType::Mfo, Some(w)) => bound = Some(w),
        _ => {}
    }
    let Some(bound) = bound else { return Ok(out) };
    let pinned = matches!(t.constraint, ConstraintType::Mso | ConstraintType::Mfo);
    let capped = matches!(t.constraint, ConstraintType::Snlt | ConstraintType::Fnlt) && before != Some(bound);
    out.constraint = match t.constraint {
        ConstraintType::Mso | ConstraintType::Mfo => true,
        ConstraintType::Snlt | ConstraintType::Fnlt => capped,
        _ => wish == Some(bound),
    };
    if !pinned && !capped {
        for l in &mut out.links {
            l.driving = l.start == bound;
        }
        let hold = pass.holding(i).filter(|&q| snet(q) == Some(bound));
        let floor = g.by_hand[i].filter(|_| out.floor == Some(bound));
        out.summaries = hold.chain(floor).map(|q| p.tasks[q].uid).collect();
        out.project_start = anchor == Some(bound);
    }
    let snapped = if placed == Some(bound) { bound } else { own.snap_start(bound, length) };
    out.moved_from = (snapped != bound).then_some(bound);
    let waited = if t.leveling_delay > 0 {
        own.snap_start(snapped + Span::minutes(t.leveling_delay), length)
    } else {
        snapped
    };
    out.late = t.calc.start > waited;
    Ok(out)
}

/// Recalculates every task. On error the project is left as it was.
pub fn schedule(p: &mut Project) -> Result<ScheduleReport, ScheduleError> {
    let g = Graph::build(p)?;
    let calendars = Calendars::new(p)?;
    // A summary is as long as its subtasks make it, so it cannot be split itself.
    let time: Vec<TaskTime> = p
        .tasks
        .iter()
        .enumerate()
        .map(|(i, t)| if g.summary[i] { calendars.task(p, t).whole() } else { calendars.task(p, t) })
        .collect();
    let mut minutes: Vec<i64> = p.tasks.iter().map(|t| t.duration.minutes).collect();
    let staggered: Vec<bool> =
        p.tasks.iter().enumerate().map(|(i, t)| !g.summary[i] && calendars.staggered(p, t)).collect();
    // A percent lag on a summary's link needs the summary's length, which is only known after a
    // first pass.
    let percent_on_summary =
        g.edges.iter().any(|e| g.summary[e.from] && e.link.lag.kind == LagKind::Percent);
    let n = p.tasks.len();
    let mut warnings = vec![];
    let mut conflict = vec![0i64; n];

    let leaves: Vec<usize> = (0..n).filter(|&i| !g.summary[i] && g.live[i]).collect();
    // What has dates of its own: the tasks, and the summaries that are scheduled by hand.
    let dated: Vec<usize> = (0..n).filter(|&i| g.live[i] && (!g.summary[i] || g.keeps_dates(i))).collect();
    let end_of = |d: &Dates| dated.iter().map(|&i| d.finish[i]).max();

    let mut anchor = p.properties.start;
    if percent_on_summary {
        let d = Pass { p, g: &g, time: &time, minutes: &minutes, calendars: &calendars, staggered: &staggered }.forward(
            anchor,
            &mut vec![],
            &mut vec![0; n],
        );
        for i in (0..n).filter(|&i| g.summary[i]) {
            minutes[i] = calendars.project.working_duration_between(d.start[i], d.finish[i]);
        }
    }
    let pass = Pass { p, g: &g, time: &time, minutes: &minutes, calendars: &calendars, staggered: &staggered };
    let mut end = None;
    if let (true, Some(finish)) = (p.properties.schedule_from_finish, p.properties.finish) {
        // Working back from the end gives the latest day the project can start.
        let guess = pass.forward(anchor, &mut vec![], &mut vec![0; n]);
        let late = pass.backward(finish, &guess);
        anchor = leaves.iter().map(|&i| late.start[i]).min().unwrap_or(finish);
        end = Some(finish);
    }

    let mut early = pass.forward(anchor, &mut warnings, &mut conflict);
    let finish = end_of(&early).unwrap_or(anchor);
    let end = end.unwrap_or(finish);
    let late = pass.backward(end, &early);

    // "As late as possible" tasks use up their free time without moving anything else. In a plan scheduled from its finish
    // so does every task but those that are to be as soon as possible or on a day of their own.
    let from_finish = p.properties.schedule_from_finish;
    let waits = |c: ConstraintType| match c {
        ConstraintType::Alap => true,
        ConstraintType::Asap | ConstraintType::Mso | ConstraintType::Mfo => false,
        _ => from_finish,
    };
    let mut dates = early.clone();
    for &i in g.order.iter().rev() {
        let t = &p.tasks[i];
        if g.summary[i]
            || !g.live[i]
            || !waits(t.constraint)
            || t.mode == TaskMode::Manual
            || t.actual_start.is_some()
        {
            continue;
        }
        let mut bound = pass.last(i, pass.end_for(i, end, &dates));
        for (_, e) in pass.waiting_on(i) {
            bound = pass.latest(e, i, &dates, None).map_or(bound, |x| bound.min(x));
        }
        let f = time[i].snap_finish(bound, minutes[i]);
        if f > dates.finish[i] {
            (dates.start[i], dates.finish[i]) = (time[i].start(f, minutes[i]), f);
            // The summaries above it are where the tasks under them are now. What waits for one of them, or they for
            // it, comes later in this loop.
            for q in pass.ancestors(i).filter(|&q| !g.keeps_dates(q)) {
                let under = p.subtree(q).filter(|k| *k > q && dated.binary_search(k).is_ok());
                let (s, f) = under.fold((NaiveDateTime::MAX, NaiveDateTime::MIN), |(s, f), k| {
                    (s.min(dates.start[k]), f.max(dates.finish[k]))
                });
                (dates.start[q], dates.finish[q]) = (s, f);
                (early.start[q], early.finish[q]) = (s, f);
            }
        }
    }

    // Free slack: how far each task can slip before the next one moves.
    let mut free = vec![0i64; n];
    for &i in &leaves {
        let away = |to| calendars.room(&p.tasks[i], dates.finish[i], to);
        let mut room = away(pass.last(i, pass.end_for(i, end, &dates)).max(dates.finish[i]));
        for (via, e) in pass.waiting_on(i) {
            // A summary that is scheduled by hand stays when what is under it moves.
            if g.keeps_dates(via) {
                continue;
            }
            if let Some(limit) = pass.latest(e, i, &dates, None) {
                room = room.min(away(limit).max(0));
            }
        }
        free[i] = room.max(0);
    }

    // How long somebody works on each task whose people begin at different times.
    let worked: Vec<i64> = (0..n)
        .map(|i| if staggered[i] { calendars.worked(p, &p.tasks[i], &time[i], dates.start[i], minutes[i]) } else { 0 })
        .collect();
    let limit = p.properties.critical_slack_limit;
    let outline = p.outline_numbers();
    let wbs = p.wbs_codes();
    for i in 0..n {
        let t = &mut p.tasks[i];
        let c = &mut t.calc;
        c.id = i as u32 + 1;
        c.outline.clone_from(&outline[i]);
        c.wbs.clone_from(&wbs[i]);
        c.summary = g.summary[i];
        c.milestone = !g.summary[i] && (t.milestone || t.duration.minutes == 0);
        (c.start, c.finish) = (dates.start[i], dates.finish[i]);
        (c.early_start, c.early_finish) = (early.start[i], early.finish[i]);
        (c.late_start, c.late_finish) = (late.start[i], late.finish[i]);
        c.conflict = conflict[i] > 0;
        c.parts.clear();
        if g.summary[i] {
            continue;
        }
        let parts = time[i].parts_until(c.start, minutes[i], c.finish);
        c.duration = if staggered[i] {
            worked[i]
        } else if t.mode == TaskMode::Manual || t.actual_finish.is_some() || time[i].apart() {
            time[i].worked(&parts, c.finish)
        } else {
            t.duration.minutes
        };
        if parts.len() > 1 {
            c.parts = parts;
        }
        let done = t.percent_complete >= 100.0 || t.actual_finish.is_some();
        if !g.live[i] || done {
            (c.total_slack, c.free_slack, c.critical) = (0, 0, false);
            if done {
                (c.late_start, c.late_finish) = (c.start, c.finish);
            }
            continue;
        }
        // In a plan scheduled from its finish a task that waits still has the room it gave up.
        let (start, finish) = if from_finish { (c.early_start, c.early_finish) } else { (c.start, c.finish) };
        let (late_start, late_finish) = (c.late_start, c.late_finish);
        let room = calendars.room(t, start, late_start).min(calendars.room(t, finish, late_finish));
        let c = &mut t.calc;
        c.total_slack = room;
        if t.percent_complete > 0.0 || t.actual_start.is_some() {
            // Work that has begun cannot begin any later.
            c.late_start = c.start;
        }
        if conflict[i] > 0 && t.mode != TaskMode::Manual {
            // A date that must be kept against a link: Microsoft Project gives the task the time
            // it starts too early as slack below zero (compared on 2026-12-24).
            c.total_slack = c.total_slack.min(-conflict[i]);
        }
        // A task that is already late against its deadline has no room left of its own, as in
        // Microsoft Project: free slack is never more than total slack, and never below zero.
        c.free_slack = free[i].min(c.total_slack.max(0));
        c.critical = c.total_slack <= limit;
        c.deadline_missed = t.deadline.is_some_and(|x| c.finish > x);
    }
    rollup::summarize(p, &g, &calendars);
    let over = timephased::overallocated_tasks(p, &calendars);
    for t in &mut p.tasks {
        t.calc.overallocated = over.contains(&t.uid);
    }
    // Last, because a formula may read anything worked out above.
    crate::formula::apply(p, &calendars);
    let start = dated.iter().map(|&i| dates.start[i]).min().unwrap_or(anchor);
    // A task that a deadline leaves until after the plan's end does not move that end.
    let finish = end_of(&dates).map_or(anchor, |f| f.min(end.max(finish)));
    Ok(ScheduleReport { start: start.min(anchor), finish, warnings })
}
