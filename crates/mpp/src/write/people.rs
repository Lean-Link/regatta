//! What the records of a resource, of its calendar and of its work on a task say. Found, like those of a task, by having
//! Microsoft Project change one thing at a time in our own test plans.

use super::put::{date, hex, text, Half, Put};
use super::task::{amount, work, Plan};
use crate::container::{f64_at, u16_at, u32_at};
use crate::package::Row;
use crate::rtf;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use core_model::{resource::Accrual, resource::CostRate, Assignment, Contour, Resource, ResourceKind, TaskMode};

/// The fields of a resource's record.
pub mod field {
    pub const ID: u16 = 0x00;
    pub const UID: u16 = 0x1b;
    pub const MAX_UNITS: u16 = 0x04;
    /// The first rates of table A: per hour, or per unit of a material.
    pub const RATE: u16 = 0x06;
    pub const OVERTIME_RATE: u16 = 0x07;
    pub const PER_USE: u16 = 0x12;
    /// The units that the two were typed in: 2 for an hour, 3 for a day, and so on.
    pub const RATE_UNIT: u16 = 0x46;
    pub const OVERTIME_RATE_UNIT: u16 = 0x47;
    pub const ACCRUAL: u16 = 0x13;
    pub const CALENDAR: u16 = 0x38;
    /// 1 for a material and a cost.
    pub const KIND: u16 = 0x110;
    pub const WORK: [u16; 2] = [0x0d, 0x26];
    pub const ACTUAL_WORK: u16 = 0x0e;
    pub const REMAINING_WORK: u16 = 0x16;
    /// Overtime, how much of it is done, and how much is left.
    pub const OVERTIME: [u16; 3] = [0x10, 0x27, 0x28];
    pub const GUID: [u16; 2] = [0x2d8, 0x2d9];
    pub const ORDER: u16 = 0x2da;
}
/// The values kept beside it.
pub mod beside {
    pub const NAME: u16 = 0x01;
    pub const INITIALS: u16 = 0x02;
    pub const GROUP: u16 = 0x03;
    pub const CODE: u16 = 0x0a;
    pub const NOTES: u16 = 0x14;
    pub const EMAIL: u16 = 0x23;
    /// Rate tables A to E.
    pub const RATES: u16 = 0x3d;
    /// How many units there are from when to when, if that changes.
    pub const AVAILABILITY: u16 = 0x114;
    pub const LABEL: u16 = 0x12b;
    pub const CREATED: u16 = 0x2d6;
}

pub const NEVER: u32 = 0x340a_75f7;
/// In a cost's record: its units, and the work that stands for an amount of 1.00.
const COST_UNITS: f64 = 6.0;

/// In tenths of a minute since the first day that a file knows.
pub fn tenths_since(d: NaiveDateTime) -> u32 {
    let first = NaiveDate::from_ymd_opt(1983, 12, 31).unwrap_or_default().and_time(NaiveTime::MIN);
    u32::try_from((d - first).num_minutes() * 10).unwrap_or(NEVER)
}

/// A rate table: how many rows, and for each the rates and until when they count.
fn rates(rows: &[CostRate], units: [u16; 2]) -> Vec<u8> {
    let mut out = [rows.len() as u16, 4, 16].into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    out.resize(16, 0);
    for (i, r) in rows.iter().enumerate() {
        let until = rows.get(i + 1).and_then(|next| next.from).map_or(NEVER, tenths_since);
        out.extend(r.standard.to_le_bytes());
        out.extend(u64::from(units[0]).to_le_bytes());
        out.extend(r.overtime.to_le_bytes());
        out.extend(u64::from(units[1]).to_le_bytes());
        out.extend(amount(r.per_use));
        out.extend(until.to_le_bytes());
    }
    out
}

/// Work as it is spread over somebody's own time.
#[derive(Clone, Copy)]
pub struct Spread<'a> {
    /// All of it, as the number in the record's fields.
    pub raw: f64,
    /// The minutes in which it is done, one stretch after the other. The breaks between them count in the time.
    pub stretches: &'a [(i64, i64)],
    /// Which of those breaks leveling made.
    pub leveled: &'a [bool],
    pub contour: Contour,
    /// How many of the minutes are done, if it has begun.
    pub done: Option<f64>,
    /// An amount of money.
    pub cost: bool,
}

/// A row in the list of a spread: until when, in minutes, how much is done by then, how fast, and whether leveling made this break.
#[derive(Clone, Copy)]
struct Step {
    to: f64,
    upto: f64,
    rate: f64,
    leveled: bool,
}

fn fastest(steps: &[Step]) -> f64 {
    steps.iter().map(|s| s.rate).fold(0.0, f64::max)
}

/// In eightieths of a minute.
fn eightieths(minutes: f64) -> u32 {
    (minutes * 80.0).round() as u32
}

impl Spread<'_> {
    pub fn minutes(&self) -> f64 {
        self.stretches.iter().map(|(from, to)| to - from).sum::<i64>() as f64
    }
    /// From the beginning to the end, with the breaks.
    pub fn time(&self) -> f64 {
        self.stretches.last().map_or(0, |s| s.1) as f64
    }
    fn is_done(&self) -> bool {
        self.done.is_some_and(|d| d >= self.minutes())
    }
    /// One stretch at one rate, which has no list.
    fn plain(&self) -> bool {
        self.contour == Contour::Flat && self.stretches.len() < 2
    }

    /// The rows of the work that is done, and of that which is left, counted from where it goes on.
    fn steps(&self) -> [Vec<Step>; 2] {
        let (whole, done) = (self.minutes(), self.done.unwrap_or(0.0));
        let mut out = [vec![], vec![]];
        // Of each half, how much time and how much work there is so far; and the time worked in all.
        let (mut at, mut sum, mut worked) = ([0.0; 2], [0.0; 2], 0.0);
        let mut before = 0;
        for (n, &(from, to)) in self.stretches.iter().enumerate() {
            let long = (to - from) as f64;
            if from > before {
                // A break right after the work that is done belongs to what is left.
                let half = usize::from(worked >= done - 1e-6);
                at[half] += (from - before) as f64;
                let leveled = half == 1 && n > 0 && self.leveled.get(n - 1) == Some(&true);
                out[half].push(Step { to: at[half], upto: sum[half], rate: 0.0, leveled });
            }
            before = to;
            for (a, b, part) in self.contour.pieces(whole, worked, long) {
                // Its steps begin at a tenth of a minute, as all times in a file.
                let tenth = |x: f64| if self.contour == Contour::Flat { x } else { ((worked + x) * 10.0 + 1e-6).floor() / 10.0 - worked };
                let (a, b) = (if a <= 0.0 { 0.0 } else { tenth(a) }, if b >= long - 1e-6 { long } else { tenth(b) });
                let edge = (done - worked).clamp(a, b);
                for (half, from, to) in [(0, a, edge), (1, edge, b)] {
                    if to - from <= 1e-6 {
                        continue;
                    }
                    let work = self.raw * self.contour.between((worked + from) / whole, (worked + to) / whole);
                    let rate = self.raw * part / (whole * self.contour.share());
                    at[half] += to - from;
                    sum[half] += work;
                    match out[half].last_mut() {
                        Some(last) if (last.rate - rate).abs() <= rate * 1e-9 => (last.to, last.upto) = (at[half], sum[half]),
                        _ => out[half].push(Step { to: at[half], upto: sum[half], rate, leveled: false }),
                    }
                }
            }
            worked += long;
        }
        out
    }

    /// The bytes for the work that is left.
    pub fn left(&self) -> Vec<u8> {
        let (minutes, done) = (self.minutes(), self.done);
        let mut out = hex("000020002c00");
        out.resize(72, 0);
        if minutes <= 0.0 && done.is_none() {
            return out;
        }
        if self.is_done() {
            out[32] = 1;
            if self.cost && minutes > 0.0 && self.plain() {
                // All of an amount stays in its list.
                out[6] = 1;
                out[44..].copy_from_slice(&Self { done: None, ..*self }.left()[44..]);
            }
            return out;
        }
        let [_, steps] = self.steps();
        let Some(last) = steps.last() else { return out };
        // The most that is done at a time.
        let full = fastest(&steps) * 160.0;
        let row = |s: &Step| {
            let mut row = s.upto.to_le_bytes().to_vec();
            row.extend((s.rate * 160.0).to_le_bytes());
            row.extend([0; 4]);
            row.extend(u32::from(s.leveled).to_le_bytes());
            row.extend(eightieths(s.to).to_le_bytes());
            row
        };
        let listed = self.cost || self.contour != Contour::Flat || steps.len() > 1;
        out[8..16].copy_from_slice(&full.to_le_bytes());
        out[16..24].copy_from_slice(&last.upto.to_le_bytes());
        out[24..28].copy_from_slice(&eightieths(last.to).to_le_bytes());
        if listed {
            out[..2].copy_from_slice(&(steps.len() as u16).to_le_bytes());
            out[6] = u8::from(self.cost && steps.len() == 1 && done.is_some_and(|d| d > 0.0));
            let contour = Contour::ALL.iter().position(|c| *c == self.contour).unwrap_or(0);
            out[28] = contour as u8;
            out.truncate(44);
            steps.iter().for_each(|s| out.extend(row(s)));
        } else {
            out[32] = 1;
        }
        if done.is_some_and(|d| d > 0.0) && steps.len() == 1 && self.contour == Contour::Flat {
            // What is left stands in the list twice: as it is, and as it was when work was done last.
            out.truncate(44);
            out.extend([row(last), row(last)].concat());
        }
        out
    }

    /// Those for the work that is done, beside a record of work that has begun.
    pub fn did(&self) -> Option<Vec<u8>> {
        let all = self.done?;
        // Of work without any time there is nothing to say but that.
        let steps = if self.is_done() { Self { done: Some(all + 1.0), ..*self }.steps() } else { self.steps() };
        let [steps, _] = steps;
        let mut out = hex("0000180024000000");
        if let Some(last) = steps.last() {
            out[..2].copy_from_slice(&(steps.len() as u16).to_le_bytes());
            out.extend((fastest(&steps) * 10.0).to_le_bytes());
            out.extend(last.upto.to_le_bytes());
            out.extend(eightieths(last.to).to_le_bytes());
            out.extend([0; 8]);
            for s in steps {
                out.extend(s.upto.to_le_bytes());
                out.extend((s.rate * 10.0).to_le_bytes());
                out.extend(eightieths(s.to).to_le_bytes());
            }
        }
        out.resize(out.len().max(56), 0);
        Some(out)
    }
}

/// The work beside a record as a line: how much there is by when, in minutes. Nothing if the bytes are something else.
fn line(left: Option<&[u8]>, done: Option<&[u8]>) -> Option<Vec<[f64; 2]>> {
    let mut out = vec![[0.0, 0.0]];
    for (b, head, width) in [(done.unwrap_or_default(), 36, 20), (left?, 44, 28)] {
        let (count, [from, sum]) = (u16_at(b, 0).unwrap_or(0).into(), *out.last()?);
        let mut add = |work: Option<f64>, time: Option<u32>| {
            out.push([from + f64::from(time?) / 80.0, sum + work?]);
            Some(())
        };
        if count == 0 {
            add(f64_at(b, 16).or(Some(0.0)), u32_at(b, 24).or(Some(0)))?;
        }
        for row in 0..count {
            let r = b.get(head + row * width..)?.get(..width)?;
            add(f64_at(r, 0), u32_at(r, width - 4))?;
        }
    }
    Some(out)
}

/// Whether two of them spread the same work in the same way, wherever the progress has come to.
pub fn same_line(a: [Option<&[u8]>; 2], b: [Option<&[u8]>; 2]) -> bool {
    let (Some(a), Some(b)) = (line(a[0], a[1]), line(b[0], b[1])) else { return false };
    let by = |line: &[[f64; 2]], time: f64| {
        let next = line.iter().position(|p| p[0] >= time).unwrap_or(line.len() - 1);
        let ([t, w], [u, v]) = (line[next.saturating_sub(1)], line[next]);
        if u > t { w + (v - w) * ((time - t) / (u - t)).clamp(0.0, 1.0) } else { v }
    };
    let [end, other] = [&a, &b].map(|l| l[l.len() - 1]);
    let room = 100.0 + end[1].abs() * 1e-4;
    (end[0] - other[0]).abs() <= 1.0
        && a.iter().chain(&b).all(|p| (by(&a, p[0]) - by(&b, p[0])).abs() <= room.min(end[1].abs() * 1e-2))
}

/// Whether two values beside a record say the same of the work that is left, or of that which is done: the same rows, to a tenth of
/// a minute. What stands behind the last row counts for nothing.
pub fn same_work(a: &[u8], b: &[u8]) -> bool {
    let (head, width) = match (a.get(2..6), b.get(2..6)) {
        (Some([32, 0, 44, 0]), Some([32, 0, 44, 0])) => (44, 28),
        (Some([24, 0, 36, 0]), Some([24, 0, 36, 0])) => (36, 20),
        _ => return false,
    };
    let near = |x: Option<f64>, y: Option<f64>| x.zip(y).is_some_and(|(x, y)| (x - y).abs() <= x.abs() * 1e-3 + 1e-9);
    let when = |x: Option<u32>, y: Option<u32>| x.zip(y).is_some_and(|(x, y)| x.abs_diff(y) <= 8);
    let count = usize::from(u16_at(a, 0).unwrap_or(0));
    let more = head + count * width;
    a.get(..8) == b.get(..8)
        && near(f64_at(a, 8), f64_at(b, 8))
        && near(f64_at(a, 16), f64_at(b, 16))
        && when(u32_at(a, 24), u32_at(b, 24))
        && a.get(28..head) == b.get(28..head)
        && a.len() >= more
        && b.len() >= more
        && (0..count).map(|n| head + n * width).all(|at| {
            near(f64_at(a, at), f64_at(b, at))
                && near(f64_at(a, at + 8), f64_at(b, at + 8))
                && when(u32_at(a, at + width - 4), u32_at(b, at + width - 4))
                && (width == 20 || a.get(at + 16..at + 24) == b.get(at + 16..at + 24))
        })
}

/// What a record of work says about where it has come to.
pub fn progress(minutes: f64, done: Option<f64>) -> Vec<Put> {
    let marks = match done {
        None => 0,
        Some(d) if d >= minutes => 0x18,
        Some(_) => 8,
    };
    vec![Put::Mark(Half::First, 10, 0x18, marks)]
}

/// The marks of work on a task that has breaks: those that were typed, and those that leveling made.
pub fn breaks(t: &core_model::Task) -> [Put; 2] {
    let some = |leveled| t.live_splits().any(|s| s.leveled == leveled);
    [Put::mark(Half::First, 10, 0x04, some(false)), Put::mark(Half::First, 12, 0x10, some(true))]
}

/// What the record of somebody's work says, in the parts that are compared one by one.
pub struct Does {
    /// How much, from when to when.
    pub work: Vec<Put>,
    /// What it costs, and by which rates.
    pub cost: Vec<Put>,
    /// Whether the task is active, and scheduled by hand.
    pub marks: Vec<Put>,
}

impl Plan<'_> {
    /// What the record of a resource says about it. `units` are those that the rates in it were typed in.
    pub fn resource(&self, j: usize, units: [u16; 2]) -> Vec<Put> {
        use field::*;
        let r = &self.project.resources[j];
        let short = |f, v: u16| Put::Field(f, v.to_le_bytes().into());
        let first = |at, bits, on| Put::mark(Half::First, at, bits, on);
        let words = |f, t: &str| Put::Beside(f, (!t.is_empty()).then(|| text(t)));
        let own: Vec<&Assignment> = self.project.assignments.iter().filter(|a| a.resource_uid == r.uid).collect();
        let a = r.rate_tables[0].first().copied().unwrap_or_default();
        let accrual = match r.accrue_at {
            Accrual::Start => 1,
            Accrual::End => 2,
            Accrual::Prorated => 3,
        };
        let mut out = vec![
            words(beside::NAME, &r.name),
            words(beside::INITIALS, &r.initials),
            words(beside::GROUP, &r.group),
            first(13, 0x08, !r.group.is_empty()),
            words(beside::CODE, &r.code),
            first(13, 0x10, !r.code.is_empty()),
            words(beside::EMAIL, &r.email),
            first(13, 0x20, !r.email.is_empty()),
            words(beside::LABEL, &r.material_label),
            first(14, 0x01, !r.material_label.is_empty()),
            Put::Field(MAX_UNITS, (r.max_units * 10_000.0).to_le_bytes().into()),
            short(KIND, u16::from(!r.is_work())),
            first(12, 0x14, r.is_work()),
            Put::mark(Half::Second, 8, 0x10, r.kind == ResourceKind::Cost),
            short(ACCRUAL, accrual),
            Put::Field(RATE, a.standard.to_le_bytes().into()),
            Put::Field(OVERTIME_RATE, a.overtime.to_le_bytes().into()),
            Put::Field(PER_USE, amount(a.per_use)),
            first(13, 0x01, own.is_empty()),
        ];
        let units = [if r.kind == ResourceKind::Material { 8 } else { units[0] }, units[1]];
        for (n, rows) in (0u8..).zip(&r.rate_tables) {
            let zero = |r: &CostRate| (r.standard, r.overtime, r.per_use) == (0.0, 0.0, 0.0);
            // The one row of table A stands in the record itself.
            let there = rows.len() > 1 || n > 0 && !rows.iter().all(zero);
            out.push(Put::Beside(beside::RATES + u16::from(n), there.then(|| rates(rows, units))));
            out.push(first(15, 2 << n, there));
        }
        // All that is asked of it.
        if r.kind != ResourceKind::Cost {
            let live = |a: &&&Assignment| self.task_of(a).is_some_and(|t| t.active);
            let sum = |of: &dyn Fn(&Assignment) -> f64| own.iter().filter(live).map(|a| of(a)).sum::<f64>() + 0.0;
            let (all, done) = (sum(&|a| self.raw_work(r, a)), self.raw_done_by(r));
            let overtime = sum(&|a| a.overtime_work as f64 * 1000.0);
            let usual = |f| if f == WORK[1] { all - overtime } else { all };
            out.extend(WORK.map(|f| Put::Field(f, usual(f).to_le_bytes().into())));
            out.push(Put::Field(ACTUAL_WORK, done.to_le_bytes().into()));
            out.push(Put::Field(REMAINING_WORK, (all - done).to_le_bytes().into()));
            let past = self.overtime_done_by(r);
            out.extend(OVERTIME.into_iter().zip([overtime, past, overtime - past]).map(|(f, v)| Put::Field(f, v.to_le_bytes().into())));
        }
        out
    }

    pub fn resource_notes(&self, j: usize) -> Vec<Put> {
        let notes = &self.project.resources[j].notes;
        let first = |at, bits| Put::mark(Half::First, at, bits, !notes.is_empty());
        vec![Put::Beside(beside::NOTES, (!notes.is_empty()).then(|| rtf::rich(notes))), first(11, 0x80), first(35, 0x40)]
    }

    /// The number in the fields for work. For a material it is the quantity, as if it were hours; for a cost the amount.
    pub fn raw_work(&self, r: &Resource, a: &Assignment) -> f64 {
        match r.kind {
            ResourceKind::Work => a.work as f64 * 1000.0,
            ResourceKind::Material => a.units * 60_000.0,
            ResourceKind::Cost if a.cost_amount == 0.0 => {
                self.task_of(a).map_or(0.0, |t| t.calc.duration as f64 * COST_UNITS / 10.0)
            }
            ResourceKind::Cost => a.cost_amount * COST_UNITS,
        }
    }
    /// That for the work that assignment `k` has done.
    pub fn raw_done(&self, r: &Resource, k: usize) -> f64 {
        let (a, part) = (&self.project.assignments[k], self.part_done(k));
        self.raw_work(r, a) * if r.is_work() { a.done(part) } else { part }
    }
    /// How much of the time of assignment `k` is over, of 1.
    fn part_done(&self, k: usize) -> f64 {
        let (a, turn) = (&self.project.assignments[k], &self.turns[k]);
        let complete = self.task_of(a).is_some_and(|t| t.percent_complete >= 100.0);
        if complete { 1.0 } else { turn.done / (turn.minutes as f64).max(0.1) }
    }
    /// The overtime of assignment `k` and how much of it is done, and the same of what it costs.
    pub fn overtime(&self, k: usize) -> [[f64; 2]; 2] {
        let work = self.project.assignments[k].overtime_work as f64 * 1000.0;
        [[work, work * self.part_done(k)], self.turns[k].overtime]
    }
    fn overtime_done_by(&self, r: &Resource) -> f64 {
        let own = self.project.assignments.iter().enumerate().filter(|(_, a)| a.resource_uid == r.uid);
        let live = own.filter(|(_, a)| self.task_of(a).is_some_and(|t| t.active));
        live.map(|(k, _)| self.overtime(k)[0][1]).sum::<f64>() + 0.0
    }
    fn raw_done_by(&self, r: &Resource) -> f64 {
        let own = self.project.assignments.iter().enumerate().filter(|(_, a)| a.resource_uid == r.uid);
        let live = own.filter(|(_, a)| self.task_of(a).is_some_and(|t| t.active));
        live.map(|(k, _)| self.raw_done(r, k)).sum::<f64>() + 0.0
    }

    /// What the record of the work of assignment `k` says. Nothing if its task or its resource is not in the plan.
    pub fn assignment(&self, k: usize) -> Option<Does> {
        let a = &self.project.assignments[k];
        let (t, r) = (self.task_of(a)?, self.person_of(a)?);
        let turn = &self.turns[k];
        let raw = self.raw_work(r, a);
        let done = self.raw_done(r, k);
        let double = |f, v: f64| Put::Field(f, v.to_le_bytes().into());
        let units = if r.kind == ResourceKind::Cost { COST_UNITS } else { a.units * 10_000.0 };
        let overtime = a.overtime_work as f64 * 1000.0;
        let mut out = vec![
            double(work::UNITS, units),
            double(work::WORK[0], raw),
            double(work::WORK[1], raw - overtime),
            double(work::WORK[2], raw - done),
            double(work::ACTUAL_WORK, done),
            Put::Field(work::FINISH, date(Some(turn.finish))),
        ];
        // Where it goes on, and where it stopped.
        out.push(Put::Field(work::START, date(Some(turn.start))));
        out.push(Put::Field(work::RESUME, date(Some(turn.resume))));
        out.push(Put::Field(work::STOP, date(Some(turn.stop))));
        let begun = if t.calc.summary { turn.done > 0.0 } else { self.begun(a.task_uid) };
        let done = begun.then_some(turn.done);
        out.extend(progress(turn.minutes as f64, done));
        let amounts = r.kind == ResourceKind::Cost && a.cost_amount != 0.0;
        let leveled: Vec<bool> = t.live_splits().map(|s| s.leveled).collect();
        let contour = if r.is_work() { a.contour } else { Contour::Flat };
        let spread = Spread { raw: raw - overtime, stretches: &turn.stretches, leveled: &leveled, contour, done, cost: amounts };
        let time = spread.time() as i64;
        out.push(Put::Beside(work::LEFT, Some(spread.left())));
        // A material has a list of what is used from the start.
        let from_the_start = || Spread { done: Some(0.0), ..spread }.did().filter(|_| r.kind == ResourceKind::Material);
        let did = spread.did().or_else(from_the_start);
        out.push(Put::mark(Half::First, 14, 0x04, did.is_some()));
        out.push(Put::Beside(work::DONE, did));
        out.extend(breaks(t));

        // --- a start that is later than that of the task ---
        let tenths = |minutes: i64| i32::try_from(minutes.saturating_mul(10)).unwrap_or(i32::MAX).to_le_bytes().to_vec();
        out.push(Put::Field(work::DELAY, tenths(a.delay)));
        out.push(Put::Bits(work::HELD, 0x1000, if a.delay > 0 { 0x1000 } else { 0 }));
        out.push(Put::Field(work::LEVELING_DELAY, tenths(a.leveling_delay)));
        out.push(Put::mark(Half::First, 12, 0x04, a.leveling_delay > 0 || leveled.contains(&true)));

        // --- overtime ---
        let [[all, past], [price, spent]] = self.overtime(k);
        let some = overtime > 0.0;
        let beside = |f, v: Vec<u8>| Put::Beside(f, some.then_some(v));
        out.push(Put::Bits(work::HELD, 4, if some { 4 } else { 0 }));
        out.push(Put::mark(Half::First, 13, 0x7c, some));
        out.extend(work::OVERTIME.into_iter().zip([all, past, all - past]).map(|(f, v)| beside(f, (v + 0.0).to_le_bytes().into())));
        out.extend(work::OVERTIME_COST.into_iter().zip([spent, price - spent]).map(|(f, v)| beside(f, amount(v))));
        // It goes with the work that is done, in the same stretches.
        let usual = self.raw_done(r, k) - past;
        let along = Spread { raw: spread.raw * if usual > 0.0 { past / usual } else { 0.0 }, ..spread };
        let along = along.did().filter(|_| some && past > 0.0 && usual > 0.0);
        out.push(Put::mark(Half::First, 14, 0x08, along.is_some()));
        out.push(Put::Beside(work::OVERTIME_DONE, along));
        if r.kind == ResourceKind::Cost {
            // The amount falls due over the time of the task, which is counted from a day before it.
            let mut spread = hex(if amounts { "02000400" } else { "01000400" });
            spread.extend(hex("100000000000000000000000"));
            let mut row = |rate: f64, until: u32| {
                spread.extend(rate.to_le_bytes());
                spread.extend(2u64.to_le_bytes());
                spread.extend([0; 8]);
                spread.extend(2u64.to_le_bytes());
                spread.extend([0; 8]);
                spread.extend(until.to_le_bytes());
            };
            if amounts {
                row(1.0, u32::try_from((1440 + time) * 10).unwrap_or(NEVER));
            }
            row(0.0, NEVER);
            out.push(Put::Beside(work::SPREAD, Some(spread)));
        }
        out.push(Put::mark(Half::Second, 8, 0x10, amounts));
        out.push(Put::mark(Half::Second, 8, 0x20, r.kind == ResourceKind::Cost));
        out.push(Put::mark(Half::Second, 41, 0x20, r.kind == ResourceKind::Cost));
        Some(Does {
            work: out,
            cost: vec![
                Put::Field(work::RATE_TABLE, u16::from(a.rate_table).to_le_bytes().into()),
                Put::Field(work::COST, amount(a.cost)),
                Put::Field(work::ACTUAL_COST, amount(turn.spent)),
                Put::Field(work::REMAINING_COST, amount(a.cost - turn.spent)),
            ],
            marks: vec![
                Put::mark(Half::Second, 8, 0x40, t.active),
                Put::mark(Half::Second, 8, 0x80, t.mode == TaskMode::Manual),
            ],
        })
    }
}

/// A row of bytes with a few that are not zero.
fn bytes(length: usize, some: &[(usize, &str)]) -> Vec<u8> {
    let mut out = vec![0; length];
    for (at, value) in some {
        let value = hex(value);
        out[*at..*at + value.len()].copy_from_slice(&value);
    }
    out
}

/// The record of a resource as Microsoft Project makes it for a name that was typed in.
pub fn new_resource() -> Row {
    Row {
        entry: bytes(37, &[(8, "e3fffd3f5c47")]),
        data: bytes(172, &[(13, "88c340"), (80, "03"), (154, "07"), (158, "ffffffffffffffff"), (166, "0200"), (168, "0200")]),
        entry2: bytes(51, &[(8, "0b"), (37, "c0")]),
        data2: vec![0; 40],
    }
}
/// The values beside it that every resource has.
pub fn usual(now: NaiveDateTime) -> [(u16, Vec<u8>); 3] {
    [(0x55, hex("02000000")), (beside::CREATED, date(Some(now))), (0x2e3, vec![0; 16])]
}

/// The record of the calendar of a resource: the days are those of another calendar, given with its id.
pub fn new_calendar(uid: u32, (owner, owner_id): (u32, [u8; 16]), (base, base_id): (u32, [u8; 16])) -> Row {
    Row {
        entry: bytes(10, &[(8, "0e")]),
        data: [base, owner, uid].into_iter().flat_map(u32::to_le_bytes).collect(),
        entry2: bytes(10, &[(8, "0e")]),
        data2: [owner_id, owner_id, base_id].concat(),
    }
}
/// The record of a base calendar.
pub fn new_base_calendar(uid: u32, id: [u8; 16]) -> Row {
    Row {
        entry: bytes(10, &[(8, "8f")]),
        data: [0, u32::MAX, uid].into_iter().flat_map(u32::to_le_bytes).collect(),
        entry2: bytes(10, &[(8, "0e")]),
        data2: [id, [0; 16], [0; 16]].concat(),
    }
}
/// Where those stand in it.
pub mod calendar {
    pub const BASE_AT: usize = 0;
    pub const OWNER_AT: usize = 4;
    pub const UID_AT: usize = 8;
    pub const BASE_ID_AT: usize = 32;
    /// In its entry in the list: whether there are days beside it.
    pub const MARKS_AT: usize = 8;
    pub const HAS_DAYS: u8 = 0x40;
    /// The values beside it.
    pub const NAME: u16 = 1;
    pub const DAYS: u16 = 8;
}

/// The record of somebody's work, before anything is known about it.
pub fn new_work() -> Row {
    Row {
        entry: bytes(34, &[(2, "09"), (8, "f1ff23f06981c3"), (32, "40")]),
        data: bytes(110, &[(92, "0700")]),
        entry2: bytes(53, &[(8, "4f08"), (35, "10"), (52, "28")]),
        data2: vec![0; 48],
    }
}
/// The values beside it that everybody's work has.
pub fn usual_of_work(now: NaiveDateTime) -> [(u16, Vec<u8>); 8] {
    let zeros = |f, n| (f, vec![0; n]);
    let none = |f| (f, vec![0xff; 4]);
    [
        zeros(0x10, 8),
        zeros(0x20, 8),
        none(0x92),
        none(0x93),
        zeros(0x10b, 8),
        (0x27a, date(Some(now))),
        zeros(0x299, 16),
        zeros(0x29b, 16),
    ]
}
