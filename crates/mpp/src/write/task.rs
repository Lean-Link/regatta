//! What a task's records say. Found by having Microsoft Project change one thing at a time in our own test plans.

use super::put::{date, hex, tenths, text, Half, Put};
use super::{people, WriteError};
use crate::container::f64_at;
use crate::package::Row;
use crate::{rtf, tables};
use core_model::{
    resource::Accrual, Assignment, ConstraintType, LinkType, Project, Resource, Task, TaskMode, TaskType, Uid,
};
use scheduler::{Busy, Placement, Reached, Turn};
use std::collections::{HashMap, HashSet};

/// The fields of a task's record, by number.
pub mod field {
    /// The row comes first in a record, then the unique number.
    pub const ID: u16 = 0x17;
    pub const UID: u16 = 0x56;
    pub const WORK: u16 = 0x00;
    pub const ACTUAL_WORK: u16 = 0x02;
    pub const REMAINING_WORK: u16 = 0x04;
    pub const COST: u16 = 0x05;
    pub const ACTUAL_COST: u16 = 0x07;
    pub const FIXED_COST: u16 = 0x08;
    pub const REMAINING_COST: u16 = 0x0a;
    pub const REMAINING_FIXED_COST: u16 = 0xac;
    pub const CONSTRAINT: u16 = 0x11;
    pub const CONSTRAINT_DATE: u16 = 0x12;
    pub const LEVELING_DELAY: u16 = 0x14;
    pub const FREE_SLACK: u16 = 0x15;
    pub const PRIORITY: u16 = 0x19;
    pub const ACTUAL_DURATION: u16 = 0x1c;
    pub const DURATION: u16 = 0x1d;
    pub const REMAINING: u16 = 0x1f;
    pub const PERCENT: u16 = 0x20;
    pub const PERCENT_WORK: u16 = 0x21;
    pub const START: [u16; 2] = [0x23, 0x25];
    pub const FINISH: [u16; 2] = [0x24, 0x26];
    pub const DATES: [u16; 4] = [START[0], START[1], FINISH[0], FINISH[1]];
    pub const LATE_START: u16 = 0x27;
    pub const LATE_FINISH: u16 = 0x28;
    pub const CREATED: u16 = 0x5d;
    pub const TYPE: u16 = 0x80;
    /// The task one level up.
    pub const PARENT: u16 = 0xa0;
    pub const UNIT: u16 = 0xb5;
    pub const ACCRUAL: u16 = 0xc8;
    /// Marks that say which of the fields above hold anything.
    pub const HELD: u16 = 0xc9;
    pub const LEVEL: u16 = 0xf9;
    /// When the links to the task and the summaries above it let it start; in a plan from its finish, when it has to end.
    pub const AFTER: u16 = 0x183;
    pub const CALENDAR: u16 = 0x191;
    pub const ACTUAL_START: u16 = 0x29;
    pub const ACTUAL_FINISH: u16 = 0x2a;
    /// Where the work goes on, and where it stopped.
    pub const RESUME: u16 = 0x63;
    pub const STOP: u16 = 0x64;
    pub const DEADLINE: u16 = 0x1b5;
    pub const START_SLACK: u16 = 0x1b6;
    pub const FINISH_SLACK: u16 = 0x1b7;
    pub const GUID: u16 = 0x477;
    /// The rows are in the order of this number, which leaves room for rows between two others.
    pub const ORDER: u16 = 0x479;
    pub const PARENT_GUID: u16 = 0x47f;
    /// What gives the task its start, and since when.
    pub const DRIVER: u16 = 0x4e2;
    pub const DRIVEN_FROM: u16 = 0x4e7;
    /// The dates and the duration that were typed for a task scheduled by hand.
    pub const TYPED_START: u16 = 0x503;
    pub const TYPED_FINISH: u16 = 0x504;
    pub const TYPED_DURATION: u16 = 0x508;
    pub const TYPED_UNIT: u16 = 0x509;
}
/// The values kept beside a task's record.
pub mod beside {
    pub const NAME: u16 = 0x0e;
    pub const NOTES: u16 = 0x0f;
    pub const HYPERLINK: u16 = 0xd7;
    pub const CALENDAR: u16 = 0x478;
    /// The tasks before it that give it its start, the first tasks of a summary, and the calendar that moved it on.
    pub const BEFORE: u16 = 0x4e3;
    pub const FIRST: u16 = 0x4e4;
    pub const MOVED: u16 = 0x4e5;
    /// How much was done when.
    pub const PROGRESS: u16 = 0x15e;
    /// Of the overtime: how much is done, how much is left, what it costs, what is spent and what is not.
    pub const OVERTIME: [u16; 5] = [0xa4, 0xa5, 0xa8, 0xa9, 0xaa];
    /// The physical % complete, and whether earned value goes by it.
    pub const PHYSICAL: u16 = 0x45f;
    pub const EARNED_BY: u16 = 0x462;
}
/// The fields of an assignment's record. A task that nobody is assigned to has one too, which holds its work.
pub mod work {
    pub const UID: u16 = 0;
    pub const TASK: u16 = 1;
    pub const RESOURCE: u16 = 2;
    pub const UNITS: u16 = 7;
    /// All of it, that in working time, and that which is left.
    pub const WORK: [u16; 3] = [0x08, 0x0b, 0x0c];
    pub const ACTUAL_WORK: u16 = 0x0a;
    pub const START: u16 = 0x14;
    /// Where it goes on, and where it stopped.
    pub const RESUME: u16 = 0x18;
    pub const STOP: u16 = 0x108;
    pub const FINISH: u16 = 0x15;
    pub const DATES: [u16; 4] = [START, RESUME, STOP, FINISH];
    pub const ENDS: [u16; 2] = [START, FINISH];
    /// How much later than the task it starts.
    pub const DELAY: u16 = 0x19;
    /// The same by leveling.
    pub const LEVELING_DELAY: u16 = 0x91;
    /// Marks that say which of some fields hold anything.
    pub const HELD: u16 = 0x51;
    pub const COST: u16 = 0x1a;
    pub const ACTUAL_COST: u16 = 0x1c;
    pub const REMAINING_COST: u16 = 0x1d;
    pub const RATE_TABLE: u16 = 0x50;
    pub const GUID: u16 = 0x27c;
    pub const TASK_GUID: u16 = 0x27d;
    pub const RESOURCE_GUID: u16 = 0x27e;
    /// Beside the record: the work that is left, day by day, and that which is done.
    pub const LEFT: u16 = 0x31;
    pub const DONE: u16 = 0x32;
    /// All overtime, how much is done and how much is left; what is spent on it and what is not; and when it was done.
    pub const OVERTIME: [u16; 3] = [0x09, 0x0d, 0x0e];
    pub const OVERTIME_COST: [u16; 2] = [0x1e, 0x1f];
    pub const OVERTIME_DONE: u16 = 0x33;
    /// Beside that of a cost: how the amount falls due.
    pub const SPREAD: u16 = 0x28c;
}

/// A plan, scheduled, with what its tasks' records say beyond the plan itself.
pub struct Plan<'a> {
    pub project: &'a Project,
    placements: Vec<Placement>,
    /// When everybody works, in the order of the plan's assignments.
    pub turns: Vec<Turn>,
    /// How far every task has come, and what of its work and its money is spent by then, in the units of a file.
    far: Vec<Option<Reached>>,
    spent: Vec<[f64; 2]>,
    /// The overtime of each task and how much of it is done, and the same of its cost.
    overtime: Vec<[f64; 4]>,
    /// Of a summary that is scheduled by hand, when what is under it begins and ends, and the time between.
    under: Vec<Option<(chrono::NaiveDateTime, chrono::NaiveDateTime, i64)>>,
    /// When each is worked on.
    pub busy: Vec<Vec<Busy>>,
    /// How many minutes of it are done, and how many there are; of a summary, those of its tasks.
    lengths: Vec<[f64; 2]>,
    /// The tasks that somebody or something is assigned to, and those with people, by the first of them.
    pub staffed: HashSet<Uid>,
    /// Those on which leveling made somebody wait.
    moved: HashSet<Uid>,
    people: HashMap<Uid, Uid>,
    /// The place of each task and of each resource in the plan.
    task_at: HashMap<Uid, usize>,
    person_at: HashMap<Uid, usize>,
    /// When the first of the tasks that wait for each starts; only looked at in a plan that goes from its finish.
    next: HashMap<Uid, chrono::NaiveDateTime>,
    /// The ids of the calendars in the file.
    calendars: &'a HashMap<Uid, [u8; 16]>,
    /// The place in the plan of the task above each, if there is one.
    pub above: Vec<Option<usize>>,
}

pub fn amount(money: f64) -> Vec<u8> {
    // In hundredths.
    (money * 100.0 + 0.0).to_le_bytes().into()
}
pub fn effort(minutes: i64) -> Vec<u8> {
    (minutes as f64 * 1000.0).to_le_bytes().into()
}
/// A percentage as a file has it: whole, and only 0 and 100 when it is that.
pub fn percent(p: f64) -> u16 {
    match p {
        p if p <= 0.0 => 0,
        p if p >= 100.0 => 100,
        p => (p.round() as u16).clamp(1, 99),
    }
}
/// How many tasks there are, and then only the last five of them, by number. Microsoft Project has room for no more, and crashes on
/// a file with a longer list.
fn list(uids: &[Uid]) -> Option<Vec<u8>> {
    let count = u32::try_from(uids.len()).ok().filter(|n| *n > 0)?;
    let mut uids = uids.to_vec();
    uids.sort_unstable();
    let last = uids.split_off(uids.len().saturating_sub(5));
    Some(std::iter::once(count).chain(last).flat_map(u32::to_le_bytes).collect())
}

/// What makes a task a summary, in its record.
fn summary_marks(summary: bool, people: bool) -> [Put; 2] {
    [Put::mark(Half::First, 12, 0x0c, summary), Put::mark(Half::First, 16, 0x10, summary || people)]
}

impl<'a> Plan<'a> {
    pub fn new(project: &'a Project, calendars: &'a HashMap<Uid, [u8; 16]>) -> Result<Self, WriteError> {
        let mut next = HashMap::new();
        for t in &project.tasks {
            for l in t.predecessors.iter().filter(|l| l.kind == LinkType::Fs) {
                let at = next.entry(l.predecessor).or_insert(t.calc.start);
                *at = t.calc.start.min(*at);
            }
        }
        let staffed = project.assignments.iter().map(|a| a.task_uid).collect();
        let moved = project.assignments.iter().filter(|a| a.leveling_delay > 0).map(|a| a.task_uid).collect();
        let mut people = HashMap::new();
        let person_at: HashMap<Uid, usize> = project.resources.iter().enumerate().map(|(j, r)| (r.uid, j)).collect();
        let works = |a: &&Assignment| person_at.get(&a.resource_uid).is_some_and(|j| project.resources[*j].is_work());
        for a in project.assignments.iter().filter(works) {
            people.entry(a.task_uid).or_insert(a.resource_uid);
        }
        let mut out = Self {
            far: scheduler::progress(project)?,
            spent: vec![[0.0; 2]; project.tasks.len()],
            overtime: vec![[0.0; 4]; project.tasks.len()],
            busy: scheduler::busy(project)?,
            lengths: vec![[0.0; 2]; project.tasks.len()],
            turns: scheduler::turns(project)?,
            people,
            task_at: project.tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).collect(),
            person_at,
            placements: scheduler::placements(project)?,
            under: scheduler::under(project),
            project,
            calendars,
            above: project.parents(),
            staffed,
            moved,
            next,
        };
        out.add_up();
        Ok(out)
    }

    /// What is spent on every task, added up to the summaries.
    fn add_up(&mut self) {
        for (k, a) in self.project.assignments.iter().enumerate() {
            let Some((i, r)) = self.task_at.get(&a.task_uid).copied().zip(self.person_of(a)) else { continue };
            let work = if r.is_work() { self.raw_done(r, k) } else { 0.0 };
            let money = f64_at(&amount(self.turns[k].spent), 0).unwrap_or(0.0);
            self.spent[i] = [self.spent[i][0] + work, self.spent[i][1] + money];
            let [work, cost] = self.overtime(k);
            let price = cost.map(|c| f64_at(&amount(c), 0).unwrap_or(0.0));
            for (sum, x) in self.overtime[i].iter_mut().zip([work, price].into_iter().flatten()) {
                *sum += x;
            }
        }
        for (i, t) in self.project.tasks.iter().enumerate().rev() {
            let percent = t.calc.percent_complete;
            let own = match t.fixed_cost_accrual {
                Accrual::Prorated => t.fixed_cost * percent / 100.0,
                Accrual::Start if percent > 0.0 => t.fixed_cost,
                Accrual::End if percent >= 100.0 => t.fixed_cost,
                _ => 0.0,
            };
            if !t.calc.summary {
                self.lengths[i] = self.length(i);
            }
            let part = self.far[i].map_or(0.0, |f| f.minutes / (t.calc.duration as f64).max(0.1));
            let part = if percent >= 100.0 { 1.0 } else { part };
            self.spent[i][0] += t.unassigned_work as f64 * 1000.0 * part;
            self.spent[i][1] += f64_at(&amount(own), 0).unwrap_or(0.0);
            if let Some(a) = self.above[i].filter(|_| t.active) {
                self.spent[a] = [0, 1].map(|which| self.spent[a][which] + self.spent[i][which]);
                self.overtime[a] = [0, 1, 2, 3].map(|which| self.overtime[a][which] + self.overtime[i][which]);
                self.lengths[a] = [0, 1].map(|which| self.lengths[a][which] + self.lengths[i][which]);
            }
        }
    }

    /// The breaks of a task that count in its length: those of one whose length is by the clock, or fixed.
    pub fn covered(t: &Task) -> i64 {
        let counts = t.duration.elapsed || t.task_type == TaskType::FixedDuration;
        if counts && t.calc.parts.len() > 1 { t.live_splits().map(|s| s.gap).sum() } else { 0 }
    }
    /// How much of the length of task `i` is over, and all of it, as Microsoft Project counts them.
    fn length(&self, i: usize) -> [f64; 2] {
        let t = &self.project.tasks[i];
        let (done, breaks) = (self.far[i].map_or(0.0, |f| f.minutes), Self::covered(t));
        let whole = t.calc.duration as f64;
        if breaks == 0 {
            return [done, whole];
        }
        // The breaks that are over by then.
        let (mut worked, mut over) = (0, 0);
        for w in self.busy[i].windows(2) {
            worked += w[0].to - w[0].from;
            over += if worked as f64 + 1e-6 < done { w[1].from - w[0].to } else { 0 };
        }
        [done + over as f64, whole + breaks as f64]
    }

    /// As much of `duration` as of the length of all tasks together, to a tenth of a minute.
    fn done_of(&self, [part, all]: [f64; 2], duration: i64) -> f64 {
        if all > 0.0 { (duration as f64 * 10.0 * part / all).round() / 10.0 } else { 0.0 }
    }

    /// Whether anything is done on a task, or was said to have begun.
    pub fn begun(&self, uid: Uid) -> bool {
        self.task_at.get(&uid).is_some_and(|i| self.far[*i].is_some())
    }

    /// Of the tasks in `range`, that begin at `start`: that, if any of them has begun, when the last ended if all have, and
    /// where the first stopped and goes on, with one that has not begun at its start.
    fn progress_of(
        &self,
        start: chrono::NaiveDateTime,
        range: std::ops::Range<usize>,
    ) -> [Option<chrono::NaiveDateTime>; 4] {
        let leaves = || range.clone().filter(|i| !self.project.tasks[*i].calc.summary && self.project.tasks[*i].active);
        let task = |i: usize| &self.project.tasks[i];
        if !leaves().any(|i| self.far[i].is_some()) {
            return [None; 4];
        }
        let all = leaves().all(|i| task(i).percent_complete >= 100.0);
        [
            Some(start),
            leaves().map(|i| task(i).calc.finish).max().filter(|_| all),
            leaves().map(|i| self.far[i].map_or(task(i).calc.start, |f| f.stop)).min(),
            leaves().map(|i| self.far[i].map_or(task(i).calc.start, |f| f.resume)).min(),
        ]
    }

    pub fn task_of(&self, a: &Assignment) -> Option<&'a Task> {
        self.task_at.get(&a.task_uid).map(|i| &self.project.tasks[*i])
    }
    pub fn person_of(&self, a: &Assignment) -> Option<&'a Resource> {
        self.person_at.get(&a.resource_uid).map(|j| &self.project.resources[*j])
    }

    /// The first of the people on a task.
    pub fn first_person(&self, task: Uid) -> Option<&'a Resource> {
        self.people.get(&task).and_then(|r| self.person_at.get(r)).map(|j| &self.project.resources[*j])
    }

    /// The links that give their task its start, from and to.
    pub fn driving(&self) -> HashSet<(Uid, Uid)> {
        self.placements
            .iter()
            .flat_map(|p| p.factors.links.iter().filter(|l| l.driving).map(|l| (l.link.predecessor, l.on)))
            .collect()
    }

    /// The part of a task's WBS code that is its own, in a plan with a mask: without what stands above it.
    fn code_part(&self, i: usize) -> Option<&str> {
        let mask = self.project.properties.wbs_code.as_ref()?;
        let code = self.project.tasks[i].calc.wbs.as_str();
        let Some(a) = self.above[i] else {
            return code.strip_prefix(mask.prefix.as_str());
        };
        let level = self.project.tasks[i].outline_level.max(2) as usize;
        let between = mask.levels.get(level - 2).or(mask.levels.last()).map_or(".", |l| l.separator.as_str());
        code.strip_prefix(self.project.tasks[a].calc.wbs.as_str())?.strip_prefix(between)
    }
    /// A code that cannot be written, for a file only holds each task's own part.
    pub fn lost_code(&self, i: usize) -> Option<&str> {
        let code = self.project.tasks[i].calc.wbs.as_str();
        (self.project.properties.wbs_code.is_some() && self.code_part(i).is_none()).then_some(code)
    }

    /// The first tasks right under a summary, or of the plan.
    fn first(&self, of: Option<usize>, start: chrono::NaiveDateTime) -> Vec<Uid> {
        let under = self
            .above
            .iter()
            .zip(&self.project.tasks)
            .filter(|(above, t)| **above == of && t.active && t.calc.start == start);
        under.map(|(_, t)| t.uid).collect()
    }

    /// Whether anything in a summary, or in the plan, is an estimate.
    fn estimated(&self, of: Option<usize>) -> bool {
        let tasks = &self.project.tasks;
        let range = match of {
            Some(i) => i + 1..self.project.subtree(i).end,
            None => 0..tasks.len(),
        };
        { range }.any(|i| tasks[i].duration.estimated && !tasks[i].calc.summary && tasks[i].active)
    }

    /// What the record of a task says about it.
    pub fn task(&self, i: usize) -> Result<Vec<Put>, WriteError> {
        use field::*;
        let (t, placed) = (&self.project.tasks[i], &self.placements[i]);
        let c = &t.calc;
        let manual = t.mode == TaskMode::Manual;
        let from_finish = self.project.properties.schedule_from_finish;
        let short = |f, v: u16| Put::Field(f, v.to_le_bytes().into());
        let long = |f, v: u32| Put::Field(f, v.to_le_bytes().into());
        let first = |at, bits, on| Put::mark(Half::First, at, bits, on);
        let second = |at, bits, on| Put::mark(Half::Second, at, bits, on);

        // --- what was typed ---
        // From the finish, "as late as possible" is how a task is placed by itself, and "as soon as possible" the wish.
        let constraint = match t.constraint {
            ConstraintType::Asap => 0,
            ConstraintType::Alap => 1,
            ConstraintType::Mso => 2,
            ConstraintType::Mfo => 3,
            ConstraintType::Snet => 4,
            ConstraintType::Snlt => 5,
            ConstraintType::Fnet => 6,
            ConstraintType::Fnlt => 7,
        };
        let constraint_date = t.constraint_date.filter(|_| t.constraint.needs_date());
        let accrual = match t.fixed_cost_accrual {
            Accrual::Start => 1,
            Accrual::End => 2,
            Accrual::Prorated => 3,
        };
        let done_by_percent = t.percent_complete > 0.0 && !c.summary;
        let held = [
            (0x9000, done_by_percent),
            (0x20, t.fixed_cost != 0.0),
            (0x100, constraint != u16::from(from_finish)),
            (0x200, constraint_date.is_some()),
            (0x400, t.leveling_delay != 0),
            (0x0200_0000, accrual != 3),
        ];
        // A summary is of fixed duration, whatever it was before it had tasks under it, and its marks stay the usual ones.
        let kind = if c.summary { TaskType::FixedUnits } else { t.task_type };
        let unit = if c.summary && !manual {
            0x15 + if self.estimated(Some(i)) { 0x20 } else { 0 }
        } else {
            exchange::units::duration_format(t.duration.unit, t.duration.elapsed, t.duration.estimated) as u16
        };
        let calendar = t.calendar_uid.and_then(|u| Some((u, self.calendars.get(&u)?)));
        let mask = self.project.properties.wbs_code.as_ref();
        let part = self.code_part(i);
        let typed = t.wbs.as_deref().filter(|w| mask.is_none() && !w.is_empty());
        let shown = std::iter::successors(self.above[i], |a| self.above[*a]).all(|a| !self.project.tasks[a].collapsed);
        // Whether what is under a summary scheduled by hand has other dates than that one.
        let beyond = self.under[i].is_some_and(|(s, f, _)| (s, f) != (c.start, c.finish));
        // Microsoft Project says once that a task starts before the project, and marks it. Without the mark it says so when
        // it opens the file. One scheduled by hand it marks without a word.
        let early = !c.summary && !from_finish && c.start < self.project.properties.start;
        let by_hand = |d| if manual { date(Some(d)) } else { date(None) };
        let mut out = vec![
            Put::Beside(beside::NAME, Some(text(&t.name))),
            short(LEVEL, t.outline_level.max(1).min(u16::MAX.into()) as u16),
            short(CONSTRAINT, constraint),
            Put::Field(CONSTRAINT_DATE, date(constraint_date)),
            Put::Field(LEVELING_DELAY, tenths(t.leveling_delay)?),
            first(16, 0x20, t.leveling_delay != 0 || self.moved.contains(&t.uid) || t.live_splits().any(|s| s.leveled)),
            short(PRIORITY, t.priority.min(1000) as u16),
            short(
                TYPE,
                if c.summary {
                    1
                } else {
                    [TaskType::FixedUnits, TaskType::FixedDuration, TaskType::FixedWork]
                        .iter()
                        .position(|k| *k == kind)
                        .unwrap_or(0) as u16
                },
            ),
            first(11, 0x01, kind == TaskType::FixedDuration),
            first(16, 0x04, kind != TaskType::FixedDuration),
            first(13, 0x08, !c.summary && (t.effort_driven || kind == TaskType::FixedWork)),
            short(UNIT, unit),
            // By itself it is in days; this only counts for a task scheduled by hand.
            short(TYPED_UNIT, if manual { unit } else { 7 + if unit >= 32 { 0x20 } else { 0 } }),
            // A task of no length is a milestone, as Microsoft Project marks it when the length is typed.
            first(10, 0x02, t.milestone || c.milestone),
            Put::Field(DEADLINE, date(t.deadline)),
            long(CALENDAR, calendar.map_or(u32::MAX, |c| c.0)),
            Put::Beside(beside::CALENDAR, calendar.map(|c| c.1.to_vec())),
            second(77, 0x10, calendar.is_some()),
            first(17, 0x20, t.ignore_resource_calendar),
            Put::Field(FIXED_COST, amount(t.fixed_cost)),
            short(ACCRUAL, accrual),
            second(8, 0x40, t.active),
            second(8, 0x80, manual),
            first(17, 0x04, manual && !beyond),
            first(18, 0x20, !manual || beyond),
            Put::Field(TYPED_START, by_hand(c.start)),
            Put::Field(TYPED_FINISH, by_hand(c.finish)),
            Put::Field(TYPED_DURATION, if manual { tenths(c.duration)? } else { vec![0xff; 4] }),
            first(15, 0x02, t.collapsed && c.summary),
            first(15, 0x01, shown),
            first(15, 0x08, early),
            Put::Beside(tables::WBS_TYPED, typed.map(text)),
            first(20, 0x20, typed.is_some()),
            Put::Beside(tables::WBS_PART, part.map(text)),
            first(20, 0x80, part.is_some()),
        ];
        out.extend(held.map(|(bit, on)| Put::Bits(HELD, bit, if on { bit } else { 0 })));
        // Work that was typed, whoever may do it.
        let work = !c.summary && t.unassigned_work > 0;
        out.push(Put::Bits(HELD, 5, if work { 5 } else { 0 }));
        out.extend(summary_marks(c.summary, work || self.staffed.contains(&t.uid)));

        // --- what follows from it ---
        let mut when = self.progress_of(c.start, self.project.subtree(i));
        if !c.summary {
            // The dates that were typed, also when they are days off by now.
            when[0] = when[0].map(|start| t.actual_start.unwrap_or(start));
            when[1] = when[1].map(|finish| t.actual_finish.unwrap_or(finish));
        }
        let far = self.far[i];
        let covered = if c.summary { 0 } else { Self::covered(t) };
        let duration = c.duration + covered;
        let done = self.done_of(self.lengths[i], duration);
        let come_to = if covered > 0 { 100.0 * done / duration as f64 } else { c.percent_complete };
        let tenth = |minutes: f64| ((minutes * 10.0).round() as i32).to_le_bytes().to_vec();
        let [work_done, spent] = self.spent[i];
        let (all, price) = (c.work as f64 * 1000.0, f64_at(&amount(c.cost), 0).unwrap_or(0.0));
        let number = |v: f64| (v + 0.0).to_le_bytes().to_vec();
        // Of a task without work it is only said at the end.
        let percent_work = match c.work {
            0 if percent(c.percent_complete) < 100 => 0,
            0 => 100,
            _ => percent(100.0 * work_done / all),
        };
        // Its own dates are the typed ones; here a summary says what is under it.
        let (first_start, last_finish, length) = self.under[i].unwrap_or((c.start, self.finish(i), duration));
        out.extend([
            first(9, 0x40, c.critical),
            Put::Field(START[0], date(Some(first_start))),
            Put::Field(FINISH[0], date(Some(last_finish))),
            Put::Field(START[1], date(Some(c.early_start))),
            Put::Field(FINISH[1], date(Some(if c.early_finish == c.finish { self.finish(i) } else { c.early_finish }))),
            Put::Field(LATE_START, date(Some(c.late_start))),
            Put::Field(LATE_FINISH, date(Some(c.late_finish))),
            Put::Field(DURATION, tenths(length)?),
            Put::Field(REMAINING, tenth(duration as f64 - done)),
            Put::Field(ACTUAL_DURATION, tenth(done)),
            Put::Field(ACTUAL_START, date(when[0])),
            Put::Field(ACTUAL_FINISH, date(when[1])),
            Put::Field(STOP, date(when[2])),
            Put::Field(RESUME, date(when[3])),
            Put::Field(FREE_SLACK, tenths(if c.summary { c.free_slack.max(0) } else { c.free_slack })?),
            Put::Field(START_SLACK, tenths(if c.summary && when[0].is_some() { 0 } else { placed.start_slack })?),
            Put::Field(FINISH_SLACK, tenths(placed.finish_slack)?),
            short(PERCENT, percent(come_to)),
            short(PERCENT_WORK, percent_work),
            Put::Field(WORK, effort(c.work)),
            Put::Field(ACTUAL_WORK, number(work_done)),
            Put::Field(REMAINING_WORK, number(all - work_done)),
            Put::Field(COST, amount(c.cost)),
            Put::Field(ACTUAL_COST, number(spent)),
            Put::Field(REMAINING_COST, number(price - spent)),
            Put::Field(REMAINING_FIXED_COST, amount(t.fixed_cost * (1.0 - c.percent_complete / 100.0))),
        ]);

        let [work, past, cost, spent] = self.overtime[i];
        out.extend(beside::OVERTIME.into_iter().zip([past, work - past, cost, spent, cost - spent]).map(|(f, v)| Put::Beside(f, Some(number(v)))));

        // --- what gives it its start ---
        let why = &placed.factors;
        let before = |kinds: &[LinkType], link: &scheduler::LinkBound| kinds.contains(&link.link.kind);
        let above = || std::iter::successors(self.above[i], |k| self.above[*k]).map(|k| &self.project.tasks[k]);
        let after = if from_finish {
            let deadlines = above().map(|t| t.deadline).chain([t.deadline]).flatten();
            self.next.get(&t.uid).copied().into_iter().chain(deadlines).min()
        } else {
            let wishes = above().filter(|t| t.constraint == ConstraintType::Snet).filter_map(|t| t.constraint_date).filter(|_| why.floor.is_none());
            let wishes = wishes.chain(why.floor);
            let links = why.links.iter().filter(|l| before(&[LinkType::Fs, LinkType::Ss], l)).map(|l| l.start);
            links.chain(wishes).max()
        };
        let mut driving: Vec<Uid> =
            why.links.iter().filter(|l| l.driving && l.on == t.uid && !manual).map(|l| l.link.predecessor).collect();
        let mut through = why.links.iter().any(|l| l.driving && l.on != t.uid && !manual) || !why.summaries.is_empty();
        let mut moved = why.moved_from.filter(|_| !from_finish).filter(|_| !driving.is_empty() || through || self.people.contains_key(&t.uid));
        let mut held = why.constraint
            || matches!(t.constraint, ConstraintType::Alap | ConstraintType::Mso | ConstraintType::Mfo) && !from_finish;
        let mut firsts = vec![];
        if c.summary {
            // Its own links count when the task they hold is its first.
            let under = self.project.subtree(i).skip(1);
            let on = |k: usize| {
                self.placements[k]
                    .factors
                    .links
                    .iter()
                    .filter(|l| l.driving && l.on == t.uid)
                    .map(|l| l.link.predecessor)
            };
            driving = under.filter(|k| self.project.tasks[*k].calc.start == c.start).flat_map(on).collect();
            driving.sort_unstable();
            driving.dedup();
            held = c.start == constraint_date.unwrap_or_default() && t.constraint == ConstraintType::Snet;
            (through, moved) = (false, None);
            if driving.is_empty() && !held && !manual && !from_finish {
                firsts = self.first(Some(i), c.start);
            }
            // Of one scheduled by hand it counts what begins before it does.
            if manual && first_start < c.start {
                firsts = self.first(Some(i), first_start);
            }
        }
        let driver = if held {
            4
        } else {
            let links = if driving.is_empty() { 0 } else { 8 } + if through { 0x80 } else { 0 };
            match links {
                0 if c.summary => {
                    if firsts.is_empty() {
                        0
                    } else {
                        0x40
                    }
                }
                0 if from_finish => 0,
                0 => 0x10 + if moved.is_some() { 0x20 } else { 0 },
                _ => links + if moved.is_some() { 0x20 } else { 0 },
            }
        } + if t.leveling_delay != 0 { 2 } else { 0 };
        // Once it has begun, that is all there is to say.
        let (begun, complete) = (far.is_some() && !c.summary, far.is_some() && percent(t.percent_complete) >= 100);
        let (driver, held, firsts) = if begun { (1, true, vec![]) } else { (driver, held, firsts) };
        // Of one that has begun it is where it began; of one that is over, what its links ask for, and nothing at the plan's start.
        let own_start = !complete || c.start != self.project.properties.start;
        let after = after
            .filter(|_| !begun || complete && placed.factors.links.iter().any(|l| l.driving))
            .or(when[0].filter(|_| begun && own_start))
            // Where it would be without leveling.
            .or_else(|| (t.leveling_delay > 0 && !begun).then(|| c.start - chrono::TimeDelta::minutes(t.leveling_delay)));
        let waits = !held && !driving.is_empty();
        let marks = if waits { 4 } else { 0 }
            + if !held && moved.is_some() { 0x10 } else { 0 }
            + if firsts.is_empty() { 0 } else { 8 };
        let since = match t.constraint {
            _ if c.summary || complete => None,
            _ if begun => when[0],
            ConstraintType::Mfo => None,
            _ => moved.filter(|_| !held && t.leveling_delay == 0).or(Some(c.start)),
        };
        out.extend([
            Put::Field(AFTER, date(if manual && !c.summary { Some(c.start) } else { after.filter(|_| !c.summary && t.active) })),
            long(DRIVER, driver),
            Put::Field(DRIVEN_FROM, date(since)),
            Put::Mark(Half::Second, 95, 0x1c, marks),
            Put::Beside(beside::BEFORE, list(&driving).filter(|_| waits)),
            Put::Beside(beside::FIRST, list(&firsts)),
            Put::Beside(
                beside::MOVED,
                moved.filter(|_| !held).map(|_| {
                    let who = match self.people.get(&t.uid) {
                        Some(person) => *person,
                        None => 0xffff_0000 | calendar.map_or(self.project.properties.calendar_uid, |c| c.0) & 0xffff,
                    };
                    [1u32, who].into_iter().flat_map(u32::to_le_bytes).collect()
                }),
            ),
        ]);
        Ok(out)
    }

    /// What is only written for a task that is not a summary: how much was done when, and what was measured.
    pub fn measured(&self, i: usize) -> Vec<Put> {
        let t = &self.project.tasks[i];
        let spread = self.far[i].filter(|_| t.percent_complete > 0.0).map(|far| {
            let mut out = vec![0, 0, 4, 0, 16];
            out.resize(16, 0);
            let mut row = |edge: bool, value: f64, until: u32| {
                out.extend(u64::from(edge).to_le_bytes());
                out.extend(value.to_le_bytes());
                out.extend(until.to_le_bytes());
            };
            let covered = Self::covered(t) > 0;
            let [done, whole] = self.length(i);
            let part = f64::from(percent(if covered { 100.0 * done / whole } else { t.percent_complete }));
            let stop = people::tenths_since(far.stop.max(t.calc.start + chrono::TimeDelta::minutes(1)));
            row(true, 32768.0, people::tenths_since(t.calc.start));
            // Up to each break, and from there on as far as it has come.
            let whole = (t.calc.duration as f64).max(0.1);
            let mut worked = 0;
            for w in self.busy[i].windows(2).filter(|_| !covered) {
                worked += w[0].to - w[0].from;
                if worked as f64 >= far.minutes - 1e-6 {
                    break;
                }
                let upto = 100.0 * worked as f64 / whole;
                row(false, upto, people::tenths_since(w[0].finish));
                row(true, upto, people::tenths_since(w[1].start));
            }
            row(false, part, stop);
            row(true, part, people::NEVER);
            out[0] = ((out.len() - 16) / 20) as u8;
            out
        });
        let (some, done) = (spread.is_some(), spread);
        vec![Put::Beside(beside::PROGRESS, done), Put::mark(Half::First, 44, 0x08, some)]
    }
    /// That the earned value goes by a percentage that somebody measured.
    pub fn physical(&self, i: usize) -> Vec<Put> {
        let physical = self.project.tasks[i].physical_percent;
        let short = |v: u16| Some(v.to_le_bytes().to_vec());
        vec![
            Put::Beside(beside::PHYSICAL, physical.filter(|p| *p > 0.0).and_then(|p| short(percent(p)))),
            Put::Beside(beside::EARNED_BY, physical.and_then(|_| short(1))),
            Put::mark(Half::Second, 76, 0x80, physical.is_some_and(|p| p > 0.0)),
            Put::mark(Half::Second, 77, 0x01, physical.is_some()),
        ]
    }

    /// A task that ends when another starts has that moment as its finish, though its work ended the evening before.
    fn finish(&self, i: usize) -> chrono::NaiveDateTime {
        let t = &self.project.tasks[i];
        let links = self.placements[i].factors.links.iter().filter(|l| l.link.kind == LinkType::Sf && l.driving);
        let next = |at: &chrono::NaiveDateTime| {
            *at > t.calc.finish && scheduler::next_work(self.project, t, t.calc.finish).is_ok_and(|n| n >= *at)
        };
        links.map(|l| l.asked).find(next).filter(|_| t.mode == TaskMode::Auto && t.actual_start.is_none()).unwrap_or(t.calc.finish)
    }

    /// What the notes and the hyperlink of a task say. These replace more than the plan here knows of, so they are
    /// only written when they were changed here.
    pub fn words(&self, i: usize, hyperlink: Option<&[u8]>) -> [Vec<Put>; 2] {
        let t = &self.project.tasks[i];
        let first = |at, bits, on| Put::mark(Half::First, at, bits, on);
        let (notes, link) = (!t.notes.is_empty(), !t.hyperlink.is_empty());
        [
            vec![
                Put::Beside(beside::NOTES, notes.then(|| rtf::rich(&t.notes))),
                first(14, 0x10, notes),
                first(44, 0x10, notes),
            ],
            vec![
                Put::Beside(
                    beside::HYPERLINK,
                    link.then(|| tables::hyperlink_to(&t.hyperlink, hyperlink.unwrap_or_default())),
                ),
                first(15, 0x20, link),
                first(44, 0x04, link),
            ],
        ]
    }

    /// What the record of the work of a task says when nobody does it yet.
    pub fn nobody(&self, i: usize) -> Vec<Put> {
        let t = &self.project.tasks[i];
        let c = &t.calc;
        let minutes = if t.unassigned_work > 0 { t.unassigned_work } else { c.duration };
        let (raw, far) = (minutes as f64 * 1000.0, self.far[i]);
        let part = far.map_or(0.0, |f| if t.percent_complete >= 100.0 { 1.0 } else { f.minutes / (c.duration as f64).max(0.1) });
        let mut out: Vec<Put> = [(work::WORK[0], raw), (work::WORK[1], raw), (work::WORK[2], raw - raw * part), (work::ACTUAL_WORK, raw * part)]
            .map(|(f, v)| Put::Field(f, (v + 0.0).to_le_bytes().into()))
            .into();
        let stretches: Vec<_> = self.busy[i].iter().map(|b| (b.from, b.to)).collect();
        let leveled: Vec<_> = t.live_splits().map(|s| s.leveled).collect();
        let done = far.map(|f| f.minutes);
        let contour = core_model::Contour::Flat;
        let spread = people::Spread { raw, stretches: &stretches, leveled: &leveled, contour, done, cost: false };
        out.extend(people::progress(c.duration as f64, far.map(|f| f.minutes)));
        let did = spread.did();
        out.extend([
            Put::Beside(work::LEFT, Some(spread.left())),
            Put::mark(Half::First, 14, 0x04, did.is_some()),
            Put::Beside(work::DONE, did),
        ]);
        out.extend(people::breaks(t));
        out.extend([
            Put::Field(work::FINISH, date(Some(c.finish))),
            Put::Field(work::START, date(Some(c.start))),
            Put::Field(work::RESUME, date(Some(far.map_or(c.start, |f| f.resume)))),
            Put::Field(work::STOP, date(Some(far.map_or(c.start, |f| f.stop)))),
            Put::mark(Half::Second, 9, 0x08, t.unassigned_work > 0),
            Put::mark(Half::Second, 8, 0x40, t.active),
            Put::mark(Half::Second, 8, 0x80, t.mode == TaskMode::Manual),
        ]);
        out
    }

    /// What the record of the task that stands for the whole plan says.
    pub fn whole(&self) -> Result<Vec<Put>, WriteError> {
        use field::*;
        let p = self.project;
        let anchor = p.properties.start;
        let live = || p.tasks.iter().filter(|t| t.active);
        let start = live().map(|t| t.calc.start).min().unwrap_or(anchor);
        let finish = live().map(|t| t.calc.finish).max().unwrap_or(anchor);
        let top =
            || self.above.iter().zip(&p.tasks).filter(|(above, t)| above.is_none() && t.active).map(|(_, t)| &t.calc);
        // From its finish, a task that a deadline leaves until after that does not move it.
        let from_finish = p.properties.schedule_from_finish;
        let end = live().filter(|t| !t.calc.summary).map(|t| t.calc.early_finish).chain(p.properties.finish).max();
        let end = end.filter(|_| from_finish).map_or(finish, |end| finish.min(end));
        let late = top().map(|c| c.late_finish).max().filter(|_| !from_finish).unwrap_or(finish);
        let time = scheduler::WorkTime::new(&p.calendars, p.properties.calendar_uid);
        // From the start, a plan begins where it was told to, or at the first work after that, also when its first task is
        // later.
        let anchor = time.as_ref().map_or(anchor, |t| t.next_work(anchor));
        let start = if p.properties.schedule_from_finish { start } else { start.min(anchor) };
        let duration = time.map_or(0, |t| t.working_duration_between(start, finish));
        let some = !p.tasks.is_empty();
        let top_of = |of: &[[f64; 2]]| {
            let top = self.above.iter().zip(&p.tasks).zip(of).filter(|((above, t), _)| above.is_none() && t.active);
            top.fold([0.0; 2], |sum, (_, x)| [sum[0] + x[0], sum[1] + x[1]])
        };
        let done = (self.done_of(top_of(&self.lengths), duration) * 10.0) as i32;
        let first = self.first(None, start);
        let when = self.progress_of(start, 0..p.tasks.len());
        let spent = top_of(&self.spent);
        let mut overtime = [0.0; 4];
        for ((above, t), x) in self.above.iter().zip(&p.tasks).zip(&self.overtime) {
            if above.is_none() && t.active {
                overtime = [0, 1, 2, 3].map(|which| overtime[which] + x[which]);
            }
        }
        let number = |v: f64| (v + 0.0).to_le_bytes().to_vec();
        let work = top().map(|c| c.work).sum::<i64>() as f64 * 1000.0;
        let cost = f64_at(&amount(top().map(|c| c.cost).sum()), 0).unwrap_or(0.0);
        let mut named = p.properties.clone();
        super::settings::plain(&mut named);
        let mut out = vec![
            Put::Beside(beside::NAME, Some(text(&named.title))),
            Put::Field(ACTUAL_START, date(when[0])),
            Put::Field(ACTUAL_FINISH, date(when[1])),
            Put::Field(STOP, date(when[2])),
            Put::Field(RESUME, date(when[3])),
            Put::Field(START[0], date(Some(start))),
            Put::Field(START[1], date(Some(start))),
            Put::Field(FINISH[0], date(Some(finish))),
            Put::Field(FINISH[1], date(Some(end))),
            Put::Field(LATE_START, date(Some(top().map(|c| c.late_start).min().unwrap_or(start)))),
            Put::Field(LATE_FINISH, date(Some(late))),
            Put::Field(DURATION, tenths(duration)?),
            Put::Field(REMAINING, (i32::try_from(duration * 10).unwrap_or(i32::MAX) - done).to_le_bytes().into()),
            Put::Field(ACTUAL_DURATION, done.to_le_bytes().into()),
            Put::Field(WORK, effort(top().map(|c| c.work).sum())),
            Put::Field(ACTUAL_WORK, number(spent[0])),
            Put::Field(REMAINING_WORK, number(work - spent[0])),
            Put::Field(COST, amount(top().map(|c| c.cost).sum())),
            Put::Field(ACTUAL_COST, number(spent[1])),
            Put::Field(REMAINING_COST, number(cost - spent[1])),
            Put::Field(UNIT, (0x15u16 + if self.estimated(None) || !some { 0x20 } else { 0 }).to_le_bytes().into()),
            Put::Field(TYPED_UNIT, (if self.estimated(None) || !some { 0x27u16 } else { 7 }).to_le_bytes().into()),
            Put::Field(DRIVER, (if some { 0x40u32 } else { 0x10 }).to_le_bytes().into()),
            Put::Mark(Half::Second, 95, 0x1c, if some { 8 } else { 0 }),
            Put::Beside(beside::FIRST, list(&first)),
        ];
        let [all, past, price, gone] = overtime;
        out.extend(beside::OVERTIME.into_iter().zip([past, all - past, price, gone, price - gone]).map(|(f, v)| Put::Beside(f, Some(number(v)))));
        // Of a plan without tasks it is an ordinary task.
        out.extend([Put::mark(Half::First, 18, 0x20, some)]);
        Ok(out)
    }
}

/// The records of a task and of its work as Microsoft Project makes them for a task that was typed in and of which
/// nothing else is known; found in our own test plans. What is particular to the task is put in afterwards.
pub fn new_task() -> Row {
    let mut data = vec![0; 202];
    for (at, bytes) in [
        (66, "ffffffff"),
        (78, "f401"),
        (120, "ffffffffffffffff"),
        (132, "ffffffffffffffff"),
        (162, "0800070003008020000001"),
        (174, "ffffffffffffffffffffffff"),
    ] {
        let bytes = hex(bytes);
        data[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    let mut entry = hex("0000080000000000e3bffdfe71c167010748ef1f10");
    entry.resize(47, 0);
    let mut entry2 = hex("00000000000000007f4f8001");
    entry2.resize(96, 0);
    let mut data2 = vec![0; 40];
    data2.extend(hex("0300100000000000000000000000ffffffffffffffff0700"));
    data2[50..62].fill(0xff);
    Row { entry, data, entry2, data2 }
}
/// The values beside it that every task has.
pub fn usual() -> impl Iterator<Item = (u16, Vec<u8>)> {
    let zeros = [0xa4, 0xa5, 0xa8, 0xa9, 0xaa].map(|f| (f, vec![0; 8]));
    zeros.into_iter().chain([0x563, 0x564].map(|f| (f, vec![0xff; 4])))
}

pub fn new_work() -> Row {
    let mut data = vec![0; 110];
    for (at, bytes) in [(8, "0100ffff000000000088c340"), (92, "0700")] {
        let bytes = hex(bytes);
        data[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    let mut entry = hex("0000030000000000f1ff23f0690102");
    entry.resize(34, 0);
    let mut entry2 = vec![0; 53];
    entry2[8] = 0x4f;
    entry2[35] = 0x10;
    entry2[52] = 0x08;
    let mut data2 = vec![0; 32];
    // Nobody.
    data2.extend(hex("788bcba08c2a6d4300000000000000ff"));
    Row { entry, data, entry2, data2 }
}
