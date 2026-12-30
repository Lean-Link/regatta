//! What the records say about the baselines: of a task, of somebody's work on it, of a resource and of the whole plan.
//!
//! Beside the sums a file keeps how the work and the cost of a baseline were spread over the time. The plan here has only the
//! sums and the dates. Where these are those of the plan as it is now, the work was spread as it is now; else what is written
//! is an even spread from the start to the finish.

use super::people;
use super::put::{date, fits, tenths, Half, Put};
use super::task::{amount, effort, Plan};
use super::{Tables, WriteError};
use crate::package::Package;
use chrono::{NaiveDateTime, TimeDelta};
use core_model::{Assignment, AssignmentBaseline, Baseline, Contour, Part, Project, Resource, Task, Uid};
use scheduler::WorkTime;
use std::collections::{BTreeSet, HashMap, HashSet};

/// When each of the baselines was saved last.
const SAVED: u32 = 0x0240_1395;
/// In place of an amount of work: that there is none.
const NONE: f64 = -1e-6;
/// More rows than this are drawn together. Only the sum of a very large plan has them.
const MOST_ROWS: usize = 10_000;

type Dates = (NaiveDateTime, NaiveDateTime);

/// Work and money that fall between two dates.
#[derive(Clone, Copy)]
struct Piece {
    start: NaiveDateTime,
    finish: NaiveDateTime,
    /// By whose days, in the list of them.
    clock: usize,
    amounts: [f64; 2],
}

/// How much there is of one of them up to a moment.
#[derive(Debug, Clone, PartialEq)]
struct Step {
    until: NaiveDateTime,
    minutes: i64,
    sum: f64,
}

/// The days that the baselines are spread over.
struct Clocks {
    all: Vec<Option<WorkTime>>,
    calendar: HashMap<Uid, usize>,
}
/// The first two in the list: day and night, and the days of the plan.
const ELAPSED: usize = 0;
const PLAN: usize = 1;

impl Clocks {
    fn new(p: &Project) -> Self {
        let mut out = Self { all: vec![None], calendar: HashMap::new() };
        let used = std::iter::once(p.properties.calendar_uid)
            .chain(p.tasks.iter().filter_map(|t| t.calendar_uid))
            .chain(p.resources.iter().filter_map(|r| r.calendar_uid));
        for uid in used {
            if let std::collections::hash_map::Entry::Vacant(slot) = out.calendar.entry(uid) {
                slot.insert(out.all.len());
                out.all.push(WorkTime::new(&p.calendars, uid));
            }
        }
        out
    }
    fn of(&self, t: &Task, r: Option<&Resource>) -> usize {
        if t.duration.elapsed {
            return ELAPSED;
        }
        let who = r.filter(|r| r.is_work()).and_then(|r| r.calendar_uid);
        who.or(t.calendar_uid).and_then(|c| self.calendar.get(&c)).copied().unwrap_or(PLAN)
    }
    /// So many minutes after a moment, on a clock.
    fn after(&self, clock: usize, from: NaiveDateTime, minutes: f64) -> NaiveDateTime {
        let whole = minutes.floor();
        let at = match self.all.get(clock) {
            Some(Some(time)) => time.add_working_duration(from, whole as i64),
            _ => from + TimeDelta::minutes(whole as i64),
        };
        at + TimeDelta::seconds(((minutes - whole) * 60.0).round() as i64)
    }
    fn between(&self, clock: usize, a: NaiveDateTime, b: NaiveDateTime) -> i64 {
        match self.all.get(clock) {
            Some(Some(time)) => time.working_duration_between(a, b),
            _ => (b - a).num_minutes(),
        }
    }

    /// The sum of the work or the cost of the pieces at every moment where one begins or ends.
    fn spread(&self, pieces: &[Piece], which: usize) -> Vec<Step> {
        // Work begins with the first who has any.
        let pieces = || pieces.iter().filter(|p| which == 1 || p.amounts[which] > 0.0);
        let mut at: Vec<NaiveDateTime> = pieces().flat_map(|p| [p.start, p.finish]).collect();
        at.sort_unstable();
        at.dedup();
        if at.len() > MOST_ROWS {
            let (every, last) = (at.len().div_ceil(MOST_ROWS), at.len() - 1);
            at = at.into_iter().enumerate().filter(|(i, _)| i % every == 0 || *i == last).map(|(_, d)| d).collect();
        }
        // How much a minute of each clock holds, from which moment on.
        let mut change: Vec<Vec<(usize, i64, f64)>> = vec![vec![]; at.len()];
        for p in pieces() {
            // Of days that are all off by now: day and night.
            let own = self.between(p.clock, p.start, p.finish);
            let (clock, minutes) =
                if own > 0 { (p.clock, own) } else { (ELAPSED, (p.finish - p.start).num_minutes().max(1)) };
            let rate = p.amounts[which] / minutes as f64;
            let place = |d: NaiveDateTime| at.partition_point(|x| *x < d).min(at.len() - 1);
            change[place(p.start)].push((clock, 1, rate));
            change[place(p.finish)].push((clock, -1, -rate));
        }
        let mut now: HashMap<usize, (i64, f64)> = HashMap::new();
        let (mut sum, mut out) = (0.0, vec![]);
        for (i, next) in at.iter().enumerate().skip(1) {
            for (clock, count, rate) in &change[i - 1] {
                let c = now.entry(*clock).or_default();
                c.0 += count;
                c.1 += rate;
            }
            now.retain(|_, c| c.0 > 0);
            let mut longest = 0;
            for (clock, (_, rate)) in &now {
                let minutes = self.between(*clock, at[i - 1], *next);
                longest = longest.max(minutes);
                sum += rate * minutes as f64;
            }
            out.push(Step { until: *next, minutes: longest, sum });
        }
        out
    }
}

/// The two blocks beside a record that say how the work and the cost are spread. `all` is the exact sum of both, `idle` how
/// long a task lasts that nobody and nothing works on.
fn blocks(((start, finish), begin): (Dates, NaiveDateTime), steps: [&[Step]; 2], all: [f64; 2], idle: Option<i64>) -> [Vec<u8>; 2] {
    // To the last digit what the sums say.
    let sum = |i: usize, which: usize| if i + 1 == steps[which].len() { all[which] } else { steps[which][i].sum };
    let mut work = vec![];
    let mut row = |amount: f64, minutes: i64, idle: bool, until: u32| {
        work.extend(amount.to_le_bytes());
        work.extend(u32::try_from(minutes * 10).unwrap_or(u32::MAX).to_le_bytes());
        work.extend(u32::from(idle).to_le_bytes());
        work.extend(until.to_le_bytes());
    };
    let (mut rows, mut time) = (2, 0);
    if all[0] > 0.0 {
        row(NONE, 0, true, people::tenths_since(begin));
        for (i, s) in steps[0].iter().enumerate() {
            row(sum(i, 0), s.minutes, s.minutes == 0, people::tenths_since(s.until));
            time += s.minutes;
        }
        row(all[0], 0, true, people::NEVER);
        rows += steps[0].len();
        if steps[0].last().is_some_and(|s| s.until < finish) {
            // Nobody works any more.
            row(all[0], 0, true, people::tenths_since(finish));
            rows += 1;
        }
    } else if let Some(minutes) = idle.filter(|m| *m > 0) {
        row(NONE, 0, true, people::tenths_since(start));
        row(NONE, minutes, true, people::tenths_since(finish));
        row(NONE, 0, true, people::NEVER);
        (rows, time) = (3, minutes);
    } else {
        row(NONE, 0, true, people::tenths_since(finish));
        row(NONE, 0, true, people::NEVER);
    }
    let mut first = [rows as u16, 16, 28].into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    first.resize(8, 0);
    first.extend(if all[0] > 0.0 { all[0] } else { NONE }.to_le_bytes());
    first.extend(u32::from(all[0] <= 0.0 && time > 0).to_le_bytes());
    first.extend(u32::try_from(time * 10).unwrap_or(u32::MAX).to_le_bytes());
    first.extend(0u32.to_le_bytes());
    first.extend(work);

    let mut cost = [steps[1].len() as u16 + 2, 4, 16].into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    cost.resize(16, 0);
    let mut row = |edge: bool, amount: f64, until: u32| {
        cost.extend(u64::from(edge).to_le_bytes());
        cost.extend(amount.to_le_bytes());
        cost.extend(until.to_le_bytes());
    };
    row(true, NONE, people::tenths_since(start));
    steps[1].iter().enumerate().for_each(|(i, s)| row(false, sum(i, 1), people::tenths_since(s.until)));
    row(true, all[1], people::NEVER);
    [first, cost]
}

/// Marks in the entries of a record, given by how many bits from the front.
fn marks(half: Half, bits: impl IntoIterator<Item = usize>, on: bool) -> Vec<Put> {
    bits.into_iter().map(|b| Put::mark(half, b / 8, 1 << (b % 8), on)).collect()
}
fn beside(field: u16, value: impl Into<Vec<u8>>) -> Put {
    Put::Beside(field, Some(value.into()))
}

/// The numbers of a baseline that are written, or that it is not there any more.
struct Sums {
    start: NaiveDateTime,
    finish: NaiveDateTime,
    minutes: i64,
    /// In the units of a file.
    all: [f64; 2],
    blocks: [Vec<u8>; 2],
}

/// The record of a task. `unit` is the one its duration is shown in.
fn of_task(n: u16, unit: u16, fixed_cost: f64, b: Option<&Sums>) -> Result<Vec<Put>, WriteError> {
    let nothing = if b.is_some() { NONE } else { 0.0 }.to_le_bytes();
    let (first, more) = match n {
        0 => ([0x2b, 0x2c, 0x06, 0x01, 0x1b, 0xb3, 0xad, 0xae], 0x496),
        _ => {
            let at = 0x1e2 + 11 * (n - 1) + if n > 5 { 7 } else { 0 };
            ([at, at + 1, at + 2, at + 3, at + 5, at + 6, at + 9, at + 10], 0x49d + 7 * (n - 1))
        }
    };
    let [start, finish, cost, work, duration, shown, work_spread, cost_spread] = first;
    let all = b.map_or([0.0; 2], |b| b.all);
    let mut out = vec![
        beside(start, date(b.map(|b| b.start))),
        beside(finish, date(b.map(|b| b.finish))),
        beside(cost, all[1].to_le_bytes()),
        beside(work, all[0].to_le_bytes()),
        beside(duration, tenths(b.map_or(0, |b| b.minutes))?),
        beside(shown, if b.is_some() { unit } else { 7 }.to_le_bytes()),
        Put::Beside(work_spread, b.map(|b| b.blocks[0].clone())),
        Put::Beside(cost_spread, b.map(|b| b.blocks[1].clone())),
        // Its budget, of which there is none.
        beside(more, [0xff; 4]),
        beside(more + 1, [0xff; 4]),
        beside(more + 2, nothing),
        beside(more + 3, nothing),
    ];
    if n > 0 {
        // The fixed cost alone, and how it falls due.
        out.push(beside(work + 4, amount(if b.is_some() { fixed_cost } else { 0.0 })));
        out.push(beside(more - 1, 3u16.to_le_bytes()));
    }
    let n = usize::from(n);
    // Those of the spread go with it, the others stay for good.
    if n == 0 {
        out.extend(marks(Half::First, 161..=162, b.is_some()));
        if b.is_some() {
            out.extend(marks(Half::First, (168..=172).chain([220]), true));
            out.extend(marks(Half::Second, 629..=632, true));
        }
    } else {
        let at = 95 + 10 * (n - 1);
        out.extend(marks(Half::Second, at + 8..=at + 9, b.is_some()));
        if b.is_some() {
            let more = 635 + 7 * (n - 1);
            out.extend(marks(Half::Second, (at..=at + 6).chain(more..more + 5), true));
        }
    }
    Ok(out)
}

/// The record of somebody's work, or of that of nobody.
fn of_work(n: u16, b: Option<&Sums>) -> Vec<Put> {
    let nothing = if b.is_some() { NONE } else { 0.0 }.to_le_bytes();
    let ([work, cost, work_spread, cost_spread, start, finish, other], more) = match n {
        0 => ([0x10, 0x20, 0x34, 0x35, 0x92, 0x93, 0x10b], 0x2a1),
        _ => {
            let at = 0x121 + 9 * (n - 1);
            ([at, at + 1, at + 2, at + 3, at + 6, at + 7, at + 8], 0x2a5 + 4 * (n - 1))
        }
    };
    let all = b.map_or([0.0; 2], |b| b.all);
    let mut out = vec![
        beside(work, all[0].to_le_bytes()),
        beside(cost, all[1].to_le_bytes()),
        Put::Beside(work_spread, b.map(|b| b.blocks[0].clone())),
        Put::Beside(cost_spread, b.map(|b| b.blocks[1].clone())),
        beside(start, date(b.map(|b| b.start))),
        beside(finish, date(b.map(|b| b.finish))),
        beside(other, [0; 8]),
        beside(more, nothing),
        beside(more + 1, nothing),
    ];
    let n = usize::from(n);
    if n == 0 {
        out.extend(marks(Half::First, 120..=121, b.is_some()));
        if b.is_some() {
            out.extend(marks(Half::First, [111, 112, 118, 119, 262], true));
            out.extend(marks(Half::Second, 289..=290, true));
        }
    } else {
        let at = 335 + 8 * (n - 1);
        out.extend(marks(Half::Second, at + 2..=at + 3, b.is_some()));
        if b.is_some() {
            let more = 293 + 4 * (n - 1);
            out.extend(marks(Half::Second, [at, at + 1, at + 5, at + 6, at + 7, more, more + 1], true));
        }
    }
    out
}

/// The record of a resource, which has the sum of its work in it.
fn of_resource(n: u16, b: Option<&Sums>) -> Vec<Put> {
    let ([work, cost, work_spread, cost_spread], more) = match n {
        0 => ([0x0f, 0x11, 0x44, 0x45], 0x2f4),
        _ => {
            let at = 0x156 + 10 * (n - 1);
            ([at, at + 1, at + 8, at + 9], 0x2f8 + 4 * (n - 1))
        }
    };
    let all = b.map_or([0.0; 2], |b| b.all);
    let mut out = vec![
        beside(work, all[0].to_le_bytes()),
        beside(cost, all[1].to_le_bytes()),
        Put::Beside(work_spread, b.map(|b| b.blocks[0].clone())),
        Put::Beside(cost_spread, b.map(|b| b.blocks[1].clone())),
        beside(more, [0; 8]),
        beside(more + 1, [0; 8]),
    ];
    let n = usize::from(n);
    let (half, own, spread, rest) = match n {
        0 => (Half::First, 116, 126, 306),
        _ => (Half::Second, 356 + 4 * (n - 1), 358 + 4 * (n - 1), 310 + 4 * (n - 1)),
    };
    out.extend(marks(half, spread..=spread + 1, b.is_some()));
    if b.is_some() {
        out.extend(marks(half, own..=own + 1, true));
        out.extend(marks(Half::Second, rest..=rest + 1, true));
    }
    out
}

fn number(bytes: Vec<u8>) -> f64 {
    bytes.first_chunk().map_or(0.0, |b| f64::from_le_bytes(*b))
}

/// The baselines of a plan.
pub struct Baselines<'a> {
    plan: &'a Plan<'a>,
    clocks: Clocks,
}

impl<'a> Baselines<'a> {
    pub fn new(plan: &'a Plan<'a>) -> Self {
        Self { clocks: Clocks::new(plan.project), plan }
    }

    fn sums(&self, dates: Dates, minutes: i64, pieces: &[Piece], all: [f64; 2], idle: Option<i64>) -> Sums {
        let begin = pieces.iter().filter(|p| p.amounts[0] > 0.0).map(|p| p.start).min().unwrap_or(dates.0);
        let steps = [0, 1].map(|which| self.clocks.spread(pieces, which));
        let blocks = blocks((dates, begin), [&steps[0], &steps[1]], all, idle);
        Sums { start: dates.0, finish: dates.1, minutes, all, blocks }
    }

    /// Baseline `n` of the tasks in `range`: its pieces, and its whole work and cost. A summary counts as what it says itself.
    fn under(&self, n: u8, range: std::ops::Range<usize>) -> (Vec<Piece>, [f64; 2]) {
        let p = self.plan.project;
        let (mut pieces, mut all, mut i) = (vec![], [0.0; 2], range.start);
        while i < range.end {
            let t = &p.tasks[i];
            // One without a baseline can have tasks under it that have one.
            let Some(b) = t.baseline(n) else {
                i += 1;
                continue;
            };
            let amounts = [number(effort(b.work)), number(amount(b.cost))];
            pieces.extend(if t.calc.summary { self.phase(i, b, amounts) } else { self.leaf(i, b, amounts) });
            all = [all[0] + amounts[0], all[1] + amounts[1]];
            i = p.subtree(i).end;
        }
        (pieces, all)
    }

    /// The pieces of the baseline of a summary: those of its people and of what is under it, and what is left, such as a fixed cost.
    fn phase(&self, i: usize, b: &Baseline, amounts: [f64; 2]) -> Vec<Piece> {
        let mut pieces = self.of_people(&self.plan.project.tasks[i], b);
        pieces.extend(self.under(b.number, i + 1..self.plan.project.subtree(i).end).0);
        self.filled(pieces, amounts, (b.start, b.finish))
    }

    /// The pieces of the baseline of the people on a task, which can be a summary.
    fn of_people(&self, t: &Task, b: &Baseline) -> Vec<Piece> {
        let own = self.plan.project.assignments.iter().enumerate().filter(|(_, a)| a.task_uid == t.uid);
        let pieces = own.flat_map(|(k, a)| {
            let work = self.plan.person_of(a).is_some_and(Resource::is_work);
            let own = a.baselines.iter().find(|x| x.number == b.number).map_or(vec![], |x| self.pieces(k, a, x));
            // A quantity of a material is no work.
            own.into_iter().map(move |p| Piece { amounts: [if work { p.amounts[0] } else { 0.0 }, p.amounts[1]], ..p })
        });
        pieces.collect()
    }

    /// The pieces of the baseline of a task that is no summary: those of its people, and what is left.
    fn leaf(&self, i: usize, b: &Baseline, amounts: [f64; 2]) -> Vec<Piece> {
        let t = &self.plan.project.tasks[i];
        let clock = self.clocks.of(t, self.plan.first_person(t.uid));
        let whole = Piece { start: b.start, finish: b.finish, clock, amounts };
        let mut pieces = self.of_people(t, b);
        if pieces.is_empty() && t.unassigned_work > 0 {
            pieces = self.of_nobody(i, b, amounts);
        }
        let rest = [0, 1].map(|which| amounts[which] - pieces.iter().map(|p| p.amounts[which]).sum::<f64>());
        if rest.iter().any(|r| *r < -0.5) || pieces.iter().any(|p| p.start < b.start || p.finish > b.finish) {
            return vec![whole];
        }
        if rest.iter().any(|r| *r > 0.5) || pieces.is_empty() {
            pieces.push(Piece { amounts: rest, ..whole });
        }
        pieces
    }

    /// Work and money spread over the stretches in which somebody works: by the contour, and that for overtime by the time.
    fn shaped(&self, whole: Piece, parts: &[Part], minutes: &[(i64, i64)], contour: Contour, overtime: [f64; 2]) -> Vec<Piece> {
        if contour == Contour::Flat && parts.len() < 2 || parts.len() != minutes.len() {
            return vec![whole];
        }
        let all = minutes.iter().map(|(from, to)| to - from).sum::<i64>() as f64;
        let (mut out, mut worked) = (vec![], 0.0);
        for (part, (from, to)) in parts.iter().zip(minutes) {
            let long = (to - from) as f64;
            // Steps that are the same are one.
            let mut steps: Vec<(f64, f64, f64)> = vec![];
            for step in contour.pieces(all, worked, long) {
                match steps.last_mut().filter(|last| last.2 == step.2) {
                    Some(last) => last.1 = step.1,
                    None => steps.push(step),
                }
            }
            for (a, b, _) in steps {
                // From a tenth of a minute, as all times in a file.
                let at = |x: f64| self.clocks.after(whole.clock, part.start, ((x * 10.0 + 1e-6).floor() / 10.0).max(0.0)).min(part.finish);
                let start = if a <= 0.0 { part.start } else { at(a) };
                let finish = if b >= long - 1e-6 { part.finish } else { at(b) };
                let (from, to) = ((worked + a) / all, (worked + b) / all);
                let amounts = [0, 1].map(|which| (whole.amounts[which] - overtime[which]) * contour.between(from, to) + overtime[which] * (to - from));
                out.push(Piece { start, finish, amounts, ..whole });
            }
            worked += long;
        }
        // On days that are other ones by now there is nothing to go by.
        if out.iter().any(|p| p.finish <= p.start) { vec![whole] } else { out }
    }

    /// The pieces that make up `all` between two dates: those that are given, and what is left to it.
    fn filled(&self, mut pieces: Vec<Piece>, all: [f64; 2], (start, finish): Dates) -> Vec<Piece> {
        let sum = |which: usize| pieces.iter().map(|p| p.amounts[which]).sum::<f64>();
        let rest = [all[0] - sum(0), all[1] - sum(1)];
        if rest.iter().any(|r| *r < -0.5) || pieces.iter().any(|p| p.start < start || p.finish > finish) {
            return vec![Piece { start, finish, clock: PLAN, amounts: all }];
        }
        if rest.iter().any(|r| *r > 0.5) || pieces.is_empty() {
            pieces.push(Piece { start, finish, clock: PLAN, amounts: rest });
        }
        pieces
    }

    /// What the record of task `i` says about its baseline `n`.
    pub fn task(&self, i: usize, n: u8) -> Result<Vec<Put>, WriteError> {
        let t = &self.plan.project.tasks[i];
        let sums = t.baseline(n).map(|b| self.sums_of(i, b));
        let unit = if t.calc.summary {
            0x15
        } else {
            exchange::units::duration_format(t.duration.unit, t.duration.elapsed, t.duration.estimated) as u16
        };
        // The plan here has the fixed cost of a baseline only as a part of all of it: it is taken to be that of now.
        of_task(n.into(), unit, t.baseline(n).map_or(0.0, |b| t.fixed_cost.min(b.cost)), sums.as_ref())
    }
    fn sums_of(&self, i: usize, b: &Baseline) -> Sums {
        let p = self.plan.project;
        let (dates, all) = ((b.start, b.finish), [number(effort(b.work)), number(amount(b.cost))]);
        let pieces = if p.tasks[i].calc.summary { self.phase(i, b, all) } else { self.leaf(i, b, all) };
        let idle = !p.tasks[i].calc.summary && !self.plan.staffed.contains(&p.tasks[i].uid);
        self.sums(dates, b.duration, &pieces, all, idle.then_some(b.duration))
    }

    /// That of the work that nobody does yet of task `i`: what of it was typed.
    pub fn nobody(&self, i: usize, n: u8) -> Vec<Put> {
        let b = self.plan.project.tasks[i].baseline(n);
        let sums = b.map(|b| {
            let all = [number(effort(b.work)), 0.0];
            let pieces = self.of_nobody(i, b, all);
            self.sums((b.start, b.finish), b.duration, &pieces, all, None)
        });
        of_work(n.into(), sums.as_ref())
    }

    fn of_nobody(&self, i: usize, b: &Baseline, amounts: [f64; 2]) -> Vec<Piece> {
        let t = &self.plan.project.tasks[i];
        let whole = Piece { start: b.start, finish: b.finish, clock: self.clocks.of(t, None), amounts };
        if (b.start, b.finish, b.work) != (t.calc.start, t.calc.finish, t.calc.work) {
            return vec![whole];
        }
        let (parts, minutes): (Vec<_>, Vec<_>) =
            self.plan.busy[i].iter().map(|b| (Part { start: b.start, finish: b.finish }, (b.from, b.to))).unzip();
        self.shaped(whole, &parts, &minutes, Contour::Flat, [0.0; 2])
    }

    /// That of the work of assignment `k`.
    pub fn work(&self, k: usize, n: u8) -> Vec<Put> {
        let a = &self.plan.project.assignments[k];
        let sums = a.baselines.iter().find(|b| b.number == n).map(|b| {
            let all = self.piece(a, b).amounts;
            self.sums((b.start, b.finish), 0, &self.pieces(k, a, b), all, None)
        });
        of_work(n.into(), sums.as_ref())
    }
    fn pieces(&self, k: usize, a: &Assignment, b: &AssignmentBaseline) -> Vec<Piece> {
        let (whole, turn) = (self.piece(a, b), &self.plan.turns[k]);
        let work = self.plan.person_of(a).is_some_and(Resource::is_work);
        if (b.start, b.finish) != (turn.start, turn.finish) || work && b.work != a.work {
            return vec![whole];
        }
        let [[overtime, _], [price, _]] = self.plan.overtime(k);
        self.shaped(whole, &turn.parts, &turn.stretches, if work { a.contour } else { Contour::Flat }, [overtime, number(amount(price))])
    }
    fn piece(&self, a: &Assignment, b: &AssignmentBaseline) -> Piece {
        let (t, r) = (self.plan.task_of(a), self.plan.person_of(a));
        // The plan here knows no quantity of a material in a baseline: it is that of now.
        let work = match r {
            Some(r) if !r.is_work() => self.plan.raw_work(r, a),
            _ => number(effort(b.work)),
        };
        let clock = t.map_or(PLAN, |t| self.clocks.of(t, r));
        Piece { start: b.start, finish: b.finish, clock, amounts: [work, number(amount(b.cost))] }
    }

    /// That of resource `j`: all that it does.
    pub fn resource(&self, j: usize, n: u8) -> Vec<Put> {
        let r = &self.plan.project.resources[j];
        let own = self.plan.project.assignments.iter().enumerate().filter(|(_, a)| a.resource_uid == r.uid);
        let found = own.filter_map(|(k, a)| Some(self.pieces(k, a, a.baselines.iter().find(|b| b.number == n)?)));
        let pieces: Vec<Piece> = found.flatten().collect();
        let dates = pieces.iter().map(|p| p.start).min().zip(pieces.iter().map(|p| p.finish).max());
        let sums = dates.map(|dates| {
            let sum = |which: usize| pieces.iter().map(|p| p.amounts[which]).sum::<f64>();
            let mut sums = self.sums(dates, 0, &pieces, [sum(0), sum(1)], None);
            if r.kind == core_model::ResourceKind::Cost {
                // An amount is no work.
                sums.all[0] = 0.0;
            }
            sums
        });
        of_resource(n.into(), sums.as_ref())
    }

    /// That of the whole plan.
    pub fn whole(&self, n: u8) -> Result<Vec<Put>, WriteError> {
        let p = self.plan.project;
        let own = || p.tasks.iter().filter_map(|t| t.baseline(n));
        let dates = own().map(|b| b.start).min().zip(own().map(|b| b.finish).max());
        let sums = dates.map(|dates| {
            let (pieces, all) = self.under(n, 0..p.tasks.len());
            let pieces = self.filled(pieces, all, dates);
            self.sums(dates, self.clocks.between(PLAN, dates.0, dates.1), &pieces, all, None)
        });
        of_task(n.into(), 0x15, 0.0, sums.as_ref())
    }
}

/// What about the baselines cannot be written.
pub fn unwritable(p: &Project) -> Option<String> {
    let odd = |n: u8, a: NaiveDateTime, b: NaiveDateTime| n > 10 || !fits(a) || !fits(b) || b < a;
    let task = p.tasks.iter().find(|t| {
        t.baselines.iter().any(|b| odd(b.number, b.start, b.finish) || b.work < 0 || b.duration < 0 || !b.cost.is_finite())
    });
    let named = |t: &Task| format!("the baselines of '{}'", t.name);
    task.map(named).or_else(|| {
        let bad = |a: &&Assignment| {
            a.baselines.iter().any(|b| odd(b.number, b.start, b.finish) || b.work < 0 || !b.cost.is_finite())
        };
        p.assignments.iter().find(bad).and_then(|a| p.task(a.task_uid)).map(named)
    })
}

/// The numbers of the baselines that two lists do not have in common.
fn other<T: PartialEq>(was: &[T], is: &[T], number: impl Fn(&T) -> u8) -> BTreeSet<u8> {
    let not_in = |a: &[T], b: &[T]| a.iter().filter(|x| !b.contains(x)).map(&number).collect::<Vec<_>>();
    not_in(was, is).into_iter().chain(not_in(is, was)).collect()
}

impl Tables {
    /// Writes the baselines that are other ones than they were.
    pub fn keep_baselines(&mut self, was: &Plan, is: &Plan, file: &mut Package, now: NaiveDateTime) -> Result<(), WriteError> {
        let (before, after) = (was.project, is.project);
        let says = Baselines::new(is);
        let mut changed = BTreeSet::new();
        let old: HashMap<Uid, &Task> = before.tasks.iter().map(|t| (t.uid, t)).collect();
        for (i, t) in after.tasks.iter().enumerate() {
            let earlier = old.get(&t.uid).map_or(&[][..], |t| &t.baselines);
            for n in other(earlier, &t.baselines, |b| b.number) {
                changed.insert(n);
                let row = self.row(t.uid)?;
                super::put::apply(None, &says.task(i, n)?, &mut self.tasks, &self.task, row, t.uid)?;
                if let Some(at) = self.nobody.get(&t.uid).copied().filter(|_| !is.staffed.contains(&t.uid)) {
                    let number = crate::container::u32_at(&self.work.rows[at].data, 0).unwrap_or(0);
                    super::put::apply(None, &says.nobody(i, n), &mut self.work, &self.assignment, at, number)?;
                }
            }
        }
        let old: HashMap<Uid, &Assignment> = before.assignments.iter().map(|a| (a.uid, a)).collect();
        let mut theirs: HashSet<(Uid, u8)> = HashSet::new();
        for (k, a) in after.assignments.iter().enumerate() {
            let earlier = old.get(&a.uid).map_or(&[][..], |a| &a.baselines);
            for n in other(earlier, &a.baselines, |b| b.number) {
                theirs.insert((a.resource_uid, n));
                if let Some(row) = self.does.get(&a.uid).copied() {
                    super::put::apply(None, &says.work(k, n), &mut self.work, &self.assignment, row, a.uid)?;
                }
            }
        }
        for (j, r) in after.resources.iter().enumerate() {
            for n in (0..=10).filter(|n| theirs.contains(&(r.uid, *n))) {
                let row = self.person[&r.uid];
                super::put::apply(None, &says.resource(j, n), &mut self.resources, &self.resource, row, r.uid)?;
            }
        }
        let row = self.row(0)?;
        for n in changed {
            super::put::apply(None, &says.whole(n)?, &mut self.tasks, &self.task, row, 0)?;
            let any = after.tasks.iter().any(|t| t.baseline(n).is_some());
            file.set_property(SAVED + u32::from(n), &date(any.then_some(now)))?;
        }
        Ok(())
    }
}

/// Whether two spreads have the same start and the same sums at every moment that both have a row for, for all that the plan
/// here knows of a baseline: not when within its time what was done, nor bytes that mean nothing.
#[cfg(test)]
pub fn same_spread(a: &Put, b: &Put) -> bool {
    let (Put::Beside(f, Some(a)), Put::Beside(g, Some(b))) = (a, b) else { return false };
    if let (8, 8) = (a.len(), b.len()) {
        // Of sixteen digits the last does not count.
        let (a, b) = (number(a.clone()), number(b.clone()));
        return f == g && (a - b).abs() <= a.abs() * 1e-12;
    }
    let read = |b: &[u8]| -> Option<Vec<(u32, f64)>> {
        let head: [u16; 3] = [0, 2, 4].map(|at| crate::container::u16_at(b, at).unwrap_or(0));
        let at = match head {
            [_, 16, 28] => 0,
            [_, 4, 16] => 8,
            _ => return None,
        };
        let rows = b.get(head[2].into()..)?.as_chunks::<20>().0.iter().take(head[0].into());
        rows.map(|r| Some((crate::container::u32_at(r, 16)?, crate::container::f64_at(r, at)?))).collect()
    };
    let (Some(a), Some(b)) = (read(a), read(b)) else { return false };
    let all = a.last().map_or(0.0, |r| r.1.abs());
    let by_date: HashMap<u32, f64> = b.iter().copied().collect();
    f == g
        && a.first() == b.first()
        && a.iter().all(|(d, x)| by_date.get(d).is_none_or(|y| (x - y).abs() <= all * 1e-9 + 1e-5))
        && by_date.contains_key(&people::NEVER)
}
