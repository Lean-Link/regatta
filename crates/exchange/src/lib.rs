//! What a file of Microsoft Project says, whatever its format, and the rules that make a plan of it.
//!
//! A reader (XML in `mspdi`, `.mpp` in `mpp`) fills in an [`Exchange`] with the values as they stand in
//! the file; [`Exchange::into_project`] does the rest, so that both formats give the same plan.

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use core_model::{
    project::Properties, Assignment, Calendar, CalendarException, Contour, CostRate, DayHours, Duration, Lag, LagKind,
    Project, Recurrence, Resource, ResourceKind, Split, Task, TaskMode, TaskType, Uid,
};
use scheduler::Gaps;
use std::collections::{HashMap, HashSet};

pub mod custom;
pub mod fields;
pub mod units;

/// An imported project and anything in the file that could not be carried over.
#[derive(Debug, Clone)]
pub struct Imported {
    pub project: Project,
    pub notes: Vec<String>,
    /// What the file says about each task, for [`recalculated_notes`].
    pub stated: Vec<Stated>,
}

/// What the file itself says about a task, to compare with the plan once it has been recalculated.
#[derive(Debug, Clone, PartialEq)]
pub struct Stated {
    pub uid: Uid,
    pub start: Option<NaiveDateTime>,
    pub finish: Option<NaiveDateTime>,
}

/// What a file says about a plan.
pub struct Exchange {
    /// `finish` is the file's whether or not the plan is scheduled from it, and `calendar_uid` counts for
    /// nothing: the field of that name below does.
    pub properties: Properties,
    pub calendar_uid: Option<Uid>,
    pub calendars: Vec<Calendar>,
    pub tasks: Vec<TaskRow>,
    pub resources: Vec<ResourceRow>,
    pub assignments: Vec<AssignmentRow>,
    /// What the reader itself could not carry over.
    pub notes: Vec<String>,
}

/// A task as the file has it. Blank rows and the row of the plan itself are left out.
pub struct TaskRow {
    /// With the start and finish typed for a task scheduled by hand only if the file gives them, and the
    /// milestone mark and the leveling delay as they stand.
    pub task: Task,
    pub start: Option<NaiveDateTime>,
    pub finish: Option<NaiveDateTime>,
    /// Where the work stopped, and where it goes on.
    pub stop: Option<NaiveDateTime>,
    pub resume: Option<NaiveDateTime>,
    /// The task has no work, and the file says so.
    pub no_work: bool,
    /// The row stands for another project; the path is that project's file, if the file names it.
    pub inserted: bool,
    pub inserted_path: Option<String>,
    /// The predecessors whose lag is a percentage of their duration in time on the clock ("20e%").
    pub clock_percent: Vec<Uid>,
    /// The row stands for a task that comes back, or for one of its times.
    pub recurring: bool,
    /// It has a hyperlink of which more is known than its address, or that is no address at all.
    pub partial_hyperlink: bool,
    pub contact: bool,
    /// A manually scheduled task with words where its start, finish or duration would stand.
    pub words_for_dates: bool,
}

pub struct ResourceRow {
    /// With the rates of the file per hour, in any order; a table without rows is empty.
    pub resource: Resource,
    /// The rate to use where the file has no table A.
    pub rate: CostRate,
    /// The resource is there for a while only, or in changing numbers. `max_units` is the most of it there is.
    pub changing: bool,
    pub budget: bool,
    pub hyperlink: bool,
}

pub struct AssignmentRow {
    /// `resource_uid` counts for nothing: the field below does.
    pub assignment: Assignment,
    /// Nobody, or somebody who is not in the file: work that has not been given to anyone yet.
    pub resource_uid: Option<Uid>,
    /// The code of the work contour: 1 to 7 as in `Contour::ALL`, 8 for days listed one by one.
    pub contour: usize,
    /// Every stretch for which the file lists work.
    pub days: Vec<Listed>,
    /// The breaks in it that leveling made, by the dates between which there is none of its work.
    pub leveled: Vec<(NaiveDateTime, NaiveDateTime)>,
    /// Of a material that is used by the time: the units say how much in an hour or a day, and the work the quantity.
    pub by_time: bool,
    pub notes: bool,
}

/// How an exception to a calendar comes back.
#[derive(Debug, Clone, PartialEq)]
pub enum Repeats {
    Daily,
    /// Every so many days.
    EveryDays(u32),
    /// On days of the week (0 is Monday), every so many weeks. A week begins on Sunday.
    Weekly { days: Vec<u8>, every: u32 },
    /// Every so many months.
    Monthly { every: u32, on: On },
    /// In a month from 1 to 12.
    Yearly { month: u32, on: On },
    /// In a way the reader cannot tell.
    Unknown,
}

/// An exception to a calendar as a file has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Except {
    pub name: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub shifts: DayHours,
    pub repeats: Repeats,
}

impl Except {
    /// The days it falls on.
    pub fn dates(&self) -> Vec<NaiveDate> {
        match &self.repeats {
            Repeats::Daily => self.from.iter_days().take_while(|d| *d <= self.to).collect(),
            repeats => repeats.dates(self.from, self.to),
        }
    }

    /// Which one counts for Microsoft Project on a day that several of them fall on: the lowest. It allows that only for
    /// those that repeat in different ways.
    fn rank(&self) -> u8 {
        match self.repeats {
            Repeats::Daily | Repeats::EveryDays(0 | 1) | Repeats::Unknown => 0,
            Repeats::Yearly { .. } => 1,
            Repeats::Monthly { .. } => 2,
            Repeats::Weekly { .. } => 3,
            Repeats::EveryDays(_) => 4,
        }
    }
}

/// The exceptions of a calendar in the form they have here, a list for each one of the file. On a day on which another one
/// counts, one that is written out in single days has none.
pub fn exceptions(calendar: &str, all: &[Except], notes: &mut Vec<String>) -> Vec<Vec<CalendarException>> {
    let mut out: Vec<Vec<CalendarException>> = all.iter().map(|x| exception(calendar, x, notes)).collect();
    for (i, x) in all.iter().enumerate().filter(|(_, x)| x.rank() > 0) {
        let stronger: Vec<&Except> = all.iter().filter(|y| y.rank() < x.rank() && y.from <= x.to && x.from <= y.to).collect();
        if out[i].iter().any(|one| one.recurrence != Recurrence::Daily) || stronger.is_empty() {
            continue;
        }
        let days: HashSet<NaiveDate> =
            stronger.iter().filter(|y| y.rank() > 0).flat_map(|y| y.repeats.dates(y.from, y.to)).collect();
        let covered = |d: NaiveDate| {
            days.contains(&d) || stronger.iter().any(|y| y.rank() == 0 && y.from <= d && d <= y.to)
        };
        out[i].retain(|one| !covered(one.from));
    }
    out
}

/// A day in a month.
#[derive(Debug, Clone, PartialEq)]
pub enum On {
    Day(u32),
    /// The first (1) to the fourth, or with 5 the last, of the days that fall on one of these days of the
    /// week: the last Friday, the first working day.
    Nth { nth: u32, days: Vec<u8> },
}

impl On {
    fn date(&self, year: i32, month: u32) -> Option<NaiveDate> {
        match self {
            Self::Day(day) => NaiveDate::from_ymd_opt(year, month, *day),
            Self::Nth { nth, days } => {
                let all = (1..=31).filter_map(|d| NaiveDate::from_ymd_opt(year, month, d));
                let mut found = all.filter(|d| days.contains(&(d.weekday().num_days_from_monday() as u8)));
                if *nth >= 5 { found.next_back() } else { found.nth(nth.saturating_sub(1) as usize) }
            }
        }
    }
}

/// The most single days one repeating exception is written out in.
const MOST_DAYS: usize = 1000;

impl Repeats {
    /// The days it falls on, from the first to the last given.
    fn dates(&self, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
        // No calendar of a plan runs longer; a damaged file may say otherwise.
        let years = to.year().saturating_sub(from.year()).clamp(0, 200);
        let months = |every: u32| (0..=(years as u32 + 1) * 12).step_by(every.max(1) as usize);
        let month = |n: u32| (from.year() + ((from.month0() + n) / 12) as i32, (from.month0() + n) % 12 + 1);
        let fits = |d: &NaiveDate| *d >= from && *d <= to;
        let each = || from.iter_days().take_while(|d| *d <= to).take(366 * 200);
        match self {
            Self::EveryDays(n) => each().step_by((*n).max(1) as usize).take(MOST_DAYS).collect(),
            Self::Weekly { days, every } => {
                let ahead = i64::from(from.weekday().num_days_from_sunday());
                each()
                    .filter(|d| ((*d - from).num_days() + ahead) / 7 % i64::from((*every).max(1)) == 0)
                    .filter(|d| days.contains(&(d.weekday().num_days_from_monday() as u8)))
                    .take(MOST_DAYS)
                    .collect()
            }
            Self::Monthly { every, on } => {
                months(*every).filter_map(|n| on.date(month(n).0, month(n).1)).filter(fits).take(MOST_DAYS).collect()
            }
            Self::Yearly { month, on } => {
                (from.year()..=from.year() + years).filter_map(|y| on.date(y, *month)).filter(fits).take(MOST_DAYS).collect()
            }
            Self::Daily | Self::Unknown => vec![from],
        }
    }
}

/// An exception to a calendar, from its first day to its last. One that repeats in a way that is not kept
/// here comes in as the single days it falls on, with a note that says so.
fn exception(calendar: &str, x: &Except, notes: &mut Vec<String>) -> Vec<CalendarException> {
    let Except { name, from, to, shifts, repeats } = x;
    let (from, to) = (*from, *to);
    let one = |name: &str, from, to: NaiveDate, recurrence| CalendarException {
        name: name.into(),
        from,
        to: to.max(from),
        shifts: shifts.clone(),
        recurrence,
    };
    match repeats {
        Repeats::Daily | Repeats::EveryDays(0 | 1) => vec![one(name, from, to, Recurrence::Daily)],
        // The range may begin before the first occurrence.
        Repeats::Yearly { on: On::Day(_), .. } => {
            let first = repeats.dates(from, to).first().copied().unwrap_or(from);
            vec![one(name, first, to, Recurrence::Yearly)]
        }
        Repeats::Weekly { days, every: 0 | 1 } => vec![one(name, from, to, Recurrence::Weekly { days: days.clone() })],
        Repeats::Unknown => {
            notes.push(format!("Calendar '{calendar}': the repeating exception '{name}' was imported for its first date only."));
            vec![one(name, from, from, Recurrence::Daily)]
        }
        _ => {
            let dates = repeats.dates(from, to);
            notes.push(format!(
                "Calendar '{calendar}': '{name}' repeats in a way that is not kept here. It came in as {}{}.",
                count(dates.len(), "single day", "single days"),
                match dates.last() {
                    Some(last) if dates.len() == MOST_DAYS => format!(", the last on {last}"),
                    _ => String::new(),
                }
            ));
            dates.into_iter().map(|d| one(name, d, d, Recurrence::Daily)).collect()
        }
    }
}

/// The work contour whose days are listed one by one.
pub const CONTOURED: usize = 8;

/// A stretch for which the file lists work of an assignment, and how much.
pub type Listed = (NaiveDateTime, NaiveDateTime, i64);

/// What the file shows of the work on one task: when it is worked on, and where it stopped.
#[derive(Default)]
struct Worked {
    /// Every stretch for which an assignment lists work.
    busy: Vec<(NaiveDateTime, NaiveDateTime)>,
    /// The same for each assignment, of those with more than one.
    each: Vec<Vec<(NaiveDateTime, NaiveDateTime)>>,
    /// The stretches without any that leveling made.
    leveled: Vec<(NaiveDateTime, NaiveDateTime)>,
    /// Assignments whose days the file lists one by one (the work contour "Contoured"): their
    /// name, and how much work each stretch holds.
    listed: Vec<(String, Uid, Vec<Listed>)>,
    /// Work that stopped at one moment and goes on at a later one.
    stop: Option<(NaiveDateTime, NaiveDateTime)>,
    /// Where the file says the work has got to.
    upto: Option<NaiveDateTime>,
}

impl Worked {
    /// The stretches inside the task without any work, in order. The file lists work by the day,
    /// so a pause shorter than a day shows only where the work stopped and went on.
    fn pauses(&mut self) -> Vec<(NaiveDateTime, NaiveDateTime)> {
        self.busy.sort();
        let mut pauses: Vec<(NaiveDateTime, NaiveDateTime)> = vec![];
        let mut end: Option<NaiveDateTime> = None;
        for &(from, to) in &self.busy {
            if let Some(end) = end.filter(|e| from > *e) {
                pauses.push((end, from));
            }
            end = Some(end.map_or(to, |e| e.max(to)));
        }
        pauses.extend(self.stop);
        pauses.sort();
        // One stop is often listed twice: by the task and by the days of its assignments.
        let mut merged: Vec<(NaiveDateTime, NaiveDateTime)> = vec![];
        for (from, to) in pauses {
            match merged.last_mut().filter(|last| from <= last.1) {
                Some(last) => last.1 = last.1.max(to),
                None => merged.push((from, to)),
            }
        }
        merged
    }
}

/// A wait as a file gives it, in minutes. One of more than ten thousand working days is damage: the plan would end after the last
/// date there is in a file, and all the days until then would be gone through.
fn wait(minutes: i64) -> i64 {
    if (0..=10_000 * 480).contains(&minutes) { minutes } else { 0 }
}

/// The note on outline codes, of which a file has this many.
pub fn no_outline_codes(codes: usize) -> Option<String> {
    (codes > 0).then(|| format!("Outline codes are not kept ({}).", count(codes, "value", "values")))
}

/// `'A', 'B', 'C' and 4 more`.
pub fn listing<S: AsRef<str>>(names: &[S]) -> String {
    let shown: Vec<String> = names.iter().take(3).map(|n| format!("'{}'", n.as_ref())).collect();
    match names.len().saturating_sub(3) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Notes that can only be made once the imported plan has been recalculated: tasks whose dates
/// came out different from the file's.
pub fn recalculated_notes(p: &Project, stated: &[Stated]) -> Vec<String> {
    let mut moved = vec![];
    for s in stated {
        let Some(t) = p.task(s.uid).filter(|t| t.active && !t.calc.summary) else { continue };
        if let (Some(start), Some(finish)) = (s.start, s.finish) {
            if (start, finish) != (t.calc.start, t.calc.finish) {
                moved.push(&t.name);
            }
        }
    }
    let mut notes = vec![];
    if !moved.is_empty() {
        notes.push(format!(
            "{} at another time here than in the file: {}.",
            count(moved.len(), "task starts or finishes", "tasks start or finish"),
            listing(&moved)
        ));
    }
    notes
}

/// Whether work listed day by day goes at one pace whenever there is any: then the list only
/// says where the task stops, which is kept as splits. Otherwise the work is spread unevenly.
fn even(p: &Project, gaps: Option<&Gaps>, t: &Task, days: &[Listed]) -> bool {
    let room: Vec<i64> =
        days.iter().map(|d| gaps.map_or(0, |c| c.between(p, t, d.0, d.1))).collect();
    let (work, time) = (days.iter().map(|d| d.2).sum::<i64>() as f64, room.iter().sum::<i64>() as f64);
    // To the minute, with room for each day's rounding.
    time > 0.0 && days.iter().zip(&room).all(|(d, r)| (d.2 as f64 - work * *r as f64 / time).abs() <= 2.0)
}

/// Gives work with a break in it its contour back, where the days listed show one: Microsoft Project then gives it no name.
fn name_contours(p: &mut Project, worked: &mut HashMap<Uid, Worked>) {
    let Ok(gaps) = Gaps::new(p) else { return };
    let mut found = vec![];
    for (task, w) in worked.iter_mut() {
        let Some(t) = p.task(*task) else { continue };
        w.listed.retain(|(_, uid, days)| {
            let person = p.assignments.iter().position(|a| a.uid == *uid && a.work > 0);
            let contour = person.filter(|_| !even(p, Some(&gaps), t, days)).and_then(|k| Some((k, contour_of(p, &gaps, t, days)?)));
            found.extend(contour);
            contour.is_none()
        });
    }
    found.into_iter().for_each(|(k, contour)| p.assignments[k].contour = contour);
}

/// The contour that spreads work over its days as they are listed.
fn contour_of(p: &Project, gaps: &Gaps, t: &Task, days: &[Listed]) -> Option<Contour> {
    let room: Vec<f64> = days.iter().map(|d| gaps.between(p, t, d.0, d.1) as f64).collect();
    let (work, time) = (days.iter().map(|d| d.2).sum::<i64>() as f64, room.iter().sum::<f64>());
    // Two or three days can look like anything.
    let follows = |c: &Contour| {
        let mut at = 0.0;
        days.iter().zip(&room).all(|(d, r)| {
            let from = at;
            at += r;
            (d.2 as f64 - work * c.between(from / time, at / time)).abs() <= 2.0
        })
    };
    let mut found = Contour::ALL[1..].iter().copied().filter(follows);
    found.next().filter(|_| time > 0.0 && days.len() > 3 && found.next().is_none())
}

/// A task on which leveling made somebody wait is written by Microsoft Project with the time
/// from its first person's start to its last person's finish as its duration. Here the duration
/// is how long each person works, and the wait does the rest; the days between two people's
/// turns are no split either. Returns the tasks with a break in somebody's own work, for which there is no place here beside
/// the wait.
fn own_turns(p: &mut Project, worked: &mut HashMap<Uid, Worked>) -> Vec<String> {
    let mut broken = vec![];
    for i in 0..p.tasks.len() {
        let t = &p.tasks[i];
        if t.mode != TaskMode::Auto || p.is_summary(i) {
            continue;
        }
        let people = || {
            p.assignments_of(t.uid).filter(|a| a.pace() > 0.0 && p.resource(a.resource_uid).is_some_and(|r| r.is_work()))
        };
        if !people().any(|a| a.wait() > 0) {
            continue;
        }
        let own = Gaps::new(p).ok().zip(worked.get(&t.uid));
        if own.is_some_and(|(gaps, w)| w.each.iter().any(|x| x.windows(2).any(|x| gaps.between(p, t, x[0].1, x[1].0) > 0))) {
            broken.push(t.name.clone());
        }
        let turn = people().map(|a| ((a.work - a.overtime_work) as f64 / a.pace()).round() as i64).max().unwrap_or(0);
        let uid = t.uid;
        if turn > 0 && turn < t.duration.minutes {
            p.tasks[i].duration.minutes = turn;
        }
        worked.remove(&uid);
    }
    broken
}

/// A task whose people have different days is written by Microsoft Project with all the time in which somebody works on it as
/// its duration. Here that is how long the one with most to do works, and their days do the rest. Nor is a time when those who
/// have something left to do are off a break in the task.
fn own_days(p: &mut Project, worked: &mut HashMap<Uid, Worked>, stated: &[Stated]) {
    let Ok(gaps) = scheduler::Gaps::new(p) else { return };
    let dates: HashMap<Uid, _> = stated.iter().filter_map(|s| Some((s.uid, (s.start?, s.finish?)))).collect();
    for i in 0..p.tasks.len() {
        let t = &p.tasks[i];
        if t.mode != TaskMode::Auto || t.duration.elapsed || t.actual_finish.is_some() || p.is_summary(i) {
            continue;
        }
        let people = p.assignments_of(t.uid).filter(|a| a.pace() > 0.0 && p.resource(a.resource_uid).is_some_and(|r| r.is_work()));
        let turn = people.map(|a| ((a.work - a.overtime_work) as f64 / a.pace()).round() as i64).max().unwrap_or(0);
        if turn <= 0 || turn > t.duration.minutes {
            continue;
        }
        let Some(&(start, finish)) = dates.get(&t.uid) else { continue };
        let Some((minutes, last)) = gaps.together(p, t, t.actual_start.unwrap_or(start), turn) else { continue };
        // To the minute, with room for the rounding of each of them. With a break in the task it would end later.
        if (minutes - t.duration.minutes).abs() <= 2 && (last - finish).num_minutes().abs() <= 2 {
            if let Some(w) = worked.get_mut(&t.uid) {
                let ends = (w.busy.iter().map(|b| b.0).min(), w.busy.iter().map(|b| b.1).max());
                w.busy = ends.0.zip(ends.1).into_iter().collect();
            }
            p.tasks[i].duration.minutes = turn;
        }
    }
}

/// Splits the tasks where the file shows a stretch without work on them. Returns the notes on
/// what could not be kept of that, and the assignments whose listed work is uneven.
fn split_tasks(
    p: &mut Project,
    mut worked: HashMap<Uid, Worked>,
    stated: &mut [Stated],
) -> (Vec<String>, Vec<String>) {
    let (mut late, mut uneven) = (vec![], vec![]);
    // Once for all tasks. None when a calendar has no working time, which the first schedule reports.
    let gaps = Gaps::new(p).ok();
    let gaps = gaps.as_ref();
    for s in stated {
        let Some(mut w) = worked.remove(&s.uid) else { continue };
        if let Some(t) = p.task(s.uid) {
            let odd = w.listed.iter().filter(|(_, _, days)| !even(p, gaps, t, days));
            uneven.extend(odd.map(|(label, ..)| label.clone()));
        }
        let Some(i) = p.index_of(s.uid).filter(|i| !p.is_summary(*i)) else { continue };
        let t = &p.tasks[i];
        let Some(mut start) = t.actual_start.or(s.start) else { continue };
        let (pauses, stop) = (w.pauses(), w.upto);
        // Microsoft Project writes a task whose work was moved later as started, then idle.
        let first = w.busy.first().map(|b| b.0).filter(|first| *first > start);
        let waited = first.zip(gaps).is_some_and(|(f, c)| c.between(p, t, start, f) > 0);
        if let Some(first) = first.filter(|_| waited) {
            start = first;
            if t.actual_start.is_some() {
                late.push(t.name.clone());
                s.start = Some(first);
                p.tasks[i].actual_start = Some(first);
            }
        }
        let mut splits: Vec<Split> = gaps.map_or(vec![], |c| c.splits_of(p, &p.tasks[i], start, &pauses)).into_iter().map(|(n, x)| {
            let (from, to) = pauses[n];
            Split { leveled: w.leveled.iter().any(|l| l.0 < to && from < l.1), ..x }
        }).collect();
        // Work that is listed to the minute may seem to stop a minute before the day ends.
        splits.retain(|x| x.gap > 1);
        // A length in days of the clock covers the breaks in Microsoft Project, and so does a fixed one; here it is the
        // time the task is worked on.
        let span = |to| gaps.map_or(0, |c| c.between(p, &p.tasks[i], start, to));
        let (long, upto) = (s.finish.map(span), stop.map(span));
        let (t, breaks) = (&mut p.tasks[i], splits.iter().map(|x| x.gap).sum::<i64>());
        let covers = long.is_some_and(|long| long <= t.duration.minutes);
        if (t.duration.elapsed || t.task_type == TaskType::FixedDuration) && covers && breaks > 0 && breaks < t.duration.minutes {
            let whole = t.duration.minutes;
            t.duration.minutes -= breaks;
            // Its progress runs over the breaks too in the file, and over the time worked here.
            if t.percent_complete > 0.0 && t.percent_complete < 100.0 {
                let mut done = upto.unwrap_or((whole as f64 * t.percent_complete / 100.0).round() as i64);
                for x in &splits {
                    if x.after < done {
                        done -= x.gap.min(done - x.after);
                    }
                }
                t.percent_complete = (done as f64 * 100.0 / t.duration.minutes as f64).round().clamp(0.0, 100.0);
            }
        }
        t.splits = splits;
    }
    if late.is_empty() {
        return (vec![], uneven);
    }
    let note = format!(
        "{} begun in the file, but with no work until a later day. Here such a task begins with its \
         first work: {}.",
        count(late.len(), "task has", "tasks have"),
        listing(&late)
    );
    (vec![note], uneven)
}

/// The rules for one task that both formats share.
fn settle(row: &TaskRow) -> Task {
    let mut t = row.task.clone();
    t.leveling_delay = wait(t.leveling_delay);
    let typed = t.manual_start;
    if t.mode == TaskMode::Manual {
        t.manual_start = typed.or(row.start);
        // A task scheduled by hand waits from the start it was given. A file that gives the moved
        // start as that start has the delay in it already.
        if typed.is_none_or(|s| Some(s) == row.start) {
            t.leveling_delay = 0;
        }
        // With a delay the finish the file gives is the moved one; only a finish that was typed counts.
        if t.leveling_delay == 0 {
            t.manual_finish = t.manual_finish.or(row.finish);
        }
    }
    t.milestone = t.milestone && t.duration.minutes > 0;
    // An inserted project that names its file stands for that file, with the dates the file gives it.
    if let (true, Some(path), Some(start), Some(finish)) = (row.inserted, &row.inserted_path, row.start, row.finish) {
        t.subproject = Some(core_model::Subproject { path: path.clone(), start, finish, tasks: 0, work: 0 });
    }
    t.priority = t.priority.min(1000);
    t.percent_complete = t.percent_complete.clamp(0.0, 100.0);
    t.physical_percent = t.physical_percent.map(|p| p.clamp(0.0, 100.0));
    if t.constraint.needs_date() && t.constraint_date.is_none() {
        t.constraint = Default::default();
    }
    let mut seen = HashSet::new();
    t.predecessors.retain(|d| seen.insert(d.predecessor));
    t.baselines.sort_by_key(|b| b.number);
    t
}

fn settle_rates(row: ResourceRow) -> Resource {
    let mut r = row.resource;
    for (i, rows) in r.rate_tables.iter_mut().enumerate() {
        rows.sort_by_key(|r| r.from);
        match rows.first_mut() {
            Some(first) => first.from = None,
            None if i == 0 => rows.push(CostRate { from: None, ..row.rate }),
            None => rows.push(CostRate::default()),
        }
    }
    r
}

impl Exchange {
    /// The plan the file describes. Dates are recalculated by the scheduler afterwards.
    pub fn into_project(self) -> Result<Imported, core_model::ModelError> {
        let Exchange { mut properties, calendar_uid, mut calendars, tasks: rows, resources, assignments: given, mut notes } = self;
        if calendars.is_empty() {
            calendars.push(Calendar::standard(1));
        }
        let known: HashSet<Uid> = calendars.iter().map(|c| c.uid).collect();
        for c in &mut calendars {
            if c.base_uid.is_some_and(|b| !known.contains(&b)) {
                c.base_uid = None;
            }
        }
        properties.calendar_uid = calendar_uid.filter(|c| known.contains(c)).unwrap_or(calendars[0].uid);
        properties.schedule_from_finish &= properties.finish.is_some();
        properties.finish = properties.finish.filter(|_| properties.schedule_from_finish);

        let mut tasks: Vec<Task> = rows.iter().map(settle).collect();
        for t in &mut tasks {
            t.calendar_uid = t.calendar_uid.filter(|c| known.contains(c));
        }

        // A lag in percent is working time here, so one that runs on the clock becomes as many minutes.
        let length: HashMap<Uid, i64> = tasks.iter().map(|t| (t.uid, t.duration.minutes)).collect();
        let mut fixed = vec![];
        for (t, row) in tasks.iter_mut().zip(&rows).filter(|(_, row)| !row.clock_percent.is_empty()) {
            for d in t.predecessors.iter_mut().filter(|d| d.lag.kind == LagKind::Percent && row.clock_percent.contains(&d.predecessor)) {
                let part = *length.get(&d.predecessor).unwrap_or(&0) as f64 * d.lag.value as f64 / 100.0;
                d.lag = Lag::elapsed(part.round() as i64);
            }
            fixed.push(&row.task.name);
        }
        if !fixed.is_empty() {
            notes.push(format!(
                "{} a lag in elapsed percent of the task before it. Here that lag is a fixed length of elapsed time: {}.",
                count(fixed.len(), "task has", "tasks have"),
                listing(&fixed)
            ));
        }

        let standing: Vec<String> = tasks.iter().filter(|t| t.subproject.is_some()).map(|t| t.name.clone()).collect();
        if !standing.is_empty() {
            notes.push(format!(
                "Inserted projects are not opened. {} for {} as last read: {}. Project > Update Subprojects reads a file that Regatta can open.",
                if standing.len() == 1 { "This task stands" } else { "These tasks stand" },
                if standing.len() == 1 { "its file" } else { "their files" },
                listing(&standing)
            ));
        }
        let inserted: Vec<String> = rows
            .iter()
            .filter(|r| r.inserted && !standing.contains(&r.task.name))
            .map(|r| r.task.name.clone())
            .collect();
        if !inserted.is_empty() {
            notes.push(format!(
                "Inserted projects are not opened. {} came in as {}: {}.",
                if inserted.len() == 1 { "This one" } else { "These" },
                if inserted.len() == 1 { "an ordinary task" } else { "ordinary tasks" },
                listing(&inserted)
            ));
        }
        let changing: Vec<&str> = resources.iter().filter(|r| r.changing).map(|r| r.resource.name.as_str()).collect();
        if !changing.is_empty() {
            notes.push(format!(
                "{} over time in the file. Here a resource has one maximum for the whole plan: {}.",
                count(changing.len(), "resource's availability changes", "resources' availability changes"),
                listing(&changing)
            ));
        }
        let budgets: Vec<&str> = resources.iter().filter(|r| r.budget).map(|r| r.resource.name.as_str()).collect();
        if !budgets.is_empty() {
            notes.push(format!(
                "Budget resources are not kept apart. {} came in as {}: {}.",
                if budgets.len() == 1 { "This one" } else { "These" },
                if budgets.len() == 1 { "an ordinary resource" } else { "ordinary resources" },
                listing(&budgets)
            ));
        }
        // Its single times are marked like the recurring task itself; only that one has tasks under it.
        let recurring: Vec<&str> = rows
            .windows(2)
            .filter(|r| r[0].recurring && r[1].task.outline_level > r[0].task.outline_level)
            .map(|r| r[0].task.name.as_str())
            .collect();
        if !recurring.is_empty() {
            notes.push(format!(
                "{} here, with an ordinary task under it for each time: {}.",
                count(recurring.len(), "recurring task is an ordinary summary task", "recurring tasks are ordinary summary tasks"),
                listing(&recurring)
            ));
        }
        let left_out = [
            (rows.iter().filter(|r| r.partial_hyperlink).count(), "the name, the place in the page or the tip of a hyperlink", "task", "tasks"),
            (rows.iter().filter(|r| r.contact).count(), "the contact", "task", "tasks"),
            (rows.iter().filter(|r| r.words_for_dates).count(), "the words in place of a start, finish or duration", "task", "tasks"),
            (resources.iter().filter(|r| r.hyperlink).count(), "the hyperlink", "resource", "resources"),
            (given.iter().filter(|a| a.notes).count(), "the notes", "assignment", "assignments"),
        ];
        let left_out: Vec<String> = left_out
            .into_iter()
            .filter(|(n, ..)| *n > 0)
            .map(|(n, what, one, many)| format!("{what} of {}", count(n, one, many)))
            .collect();
        if !left_out.is_empty() {
            notes.push(format!("Not kept: {}.", left_out.join("; ")));
        }
        let mut resources: Vec<Resource> = resources.into_iter().map(settle_rates).collect();
        for r in &mut resources {
            r.calendar_uid = r.calendar_uid.filter(|c| known.contains(c));
        }
        let mut stated: Vec<Stated> =
            rows.iter().map(|r| Stated { uid: r.task.uid, start: r.start, finish: r.finish }).collect();
        let mut worked: HashMap<Uid, Worked> = HashMap::new();
        for r in &rows {
            if let (Some(from), Some(to)) = (r.stop, r.resume) {
                let w = worked.entry(r.task.uid).or_default();
                w.upto = Some(from);
                if to > from {
                    w.stop = Some((from, to));
                }
            }
        }

        let no_work: HashSet<Uid> = rows.iter().filter(|r| r.no_work).map(|r| r.task.uid).collect();
        let (mut uneven, mut delayed, mut used) = (vec![], vec![], vec![]);
        let mut assignments = vec![];
        // For the order of the notes: that of the file.
        let order: Vec<(Uid, Option<Uid>)> = given.iter().map(|a| (a.assignment.task_uid, a.resource_uid)).collect();
        let place: HashMap<Uid, usize> = tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).rev().collect();
        for row in given {
            let AssignmentRow { assignment: mut a, resource_uid, contour, days, leveled, by_time, notes: _ } = row;
            let (task_uid, work) = (a.task_uid, a.work.max(0));
            let who = resource_uid.and_then(|u| resources.iter().find(|r| r.uid == u));
            if let Some(t) = place.get(&task_uid).map(|i| &tasks[*i]) {
                let label = match who {
                    Some(r) => format!("{} ({})", t.name, r.name),
                    None => t.name.clone(),
                };
                match contour {
                    0..=7 => {}
                    // The days are listed one by one: uneven only if they turn out to be.
                    CONTOURED if !days.is_empty() => {
                        worked.entry(task_uid).or_default().listed.push((label.clone(), a.uid, days.clone()));
                    }
                    _ => uneven.push(label.clone()),
                }
                // The wait of somebody is kept, that of a material or a cost is not.
                if a.delay > 0 && !who.is_some_and(Resource::is_work) {
                    delayed.push(label.clone());
                }
                if by_time && who.is_some_and(|r| r.kind == ResourceKind::Material) {
                    a.units = work as f64 / 60.0;
                    used.push(label);
                }
                if !days.is_empty() {
                    let w = worked.entry(task_uid).or_default();
                    w.busy.extend(days.iter().map(|d| (d.0, d.1)));
                    if days.len() > 1 {
                        w.each.push(days.iter().map(|d| (d.0, d.1)).collect());
                    }
                    w.leveled.extend(leveled);
                }
            }
            let Some(r) = who else {
                // Work that nobody has been given yet. Microsoft Project also writes a placeholder here
                // for tasks without people, as long as the task itself; those have no work of their own.
                if no_work.contains(&task_uid) {
                    continue;
                }
                if let Some(t) = tasks.iter_mut().find(|t| t.uid == task_uid) {
                    t.unassigned_work += work;
                }
                continue;
            };
            a.resource_uid = r.uid;
            if !a.units.is_finite() || a.units < 0.0 {
                a.units = 1.0;
            }
            a.work = if r.is_work() { work } else { 0 };
            a.contour = match contour {
                n @ 1..=7 if r.is_work() => Contour::ALL[n],
                _ => Contour::Flat,
            };
            a.overtime_work = a.overtime_work.max(0);
            a.rate_table = a.rate_table.min(4);
            a.leveling_delay = if r.is_work() { wait(a.leveling_delay) } else { 0 };
            a.delay = if r.is_work() { wait(a.delay) } else { 0 };
            if r.kind == ResourceKind::Cost {
                a.cost_amount = a.cost;
            }
            // For materials this field holds the quantity.
            if !r.is_work() {
                a.baselines.iter_mut().for_each(|b| b.work = 0);
            }
            assignments.push(a);
        }
        // Where the note on uneven work goes, once the days listed one by one have been looked at.
        let uneven_at = notes.len();
        if !delayed.is_empty() {
            notes.push(format!(
                "{} later than the task. Here an assignment starts with its task: {}.",
                count(delayed.len(), "assignment starts", "assignments start"),
                listing(&delayed)
            ));
        }
        if !used.is_empty() {
            notes.push(format!(
                "{} by the time it takes. Here it is a quantity that stays the same when the task gets longer: {}.",
                count(used.len(), "assignment uses its material", "assignments use their material"),
                listing(&used)
            ));
        }

        // Elapsed durations on summaries and similar oddities do not matter: summaries are rolled up.
        for i in 1..tasks.len() {
            if tasks[i].outline_level > tasks[i - 1].outline_level {
                tasks[i - 1].duration = Duration { elapsed: false, ..tasks[i - 1].duration };
            }
        }

        let mut project = Project::from_parts(properties, calendars, tasks, resources, assignments);
        // A code that is what the mask makes anyway was not typed by hand.
        if project.properties.wbs_code.is_some() {
            let mut plain = project.clone();
            plain.tasks.iter_mut().for_each(|t| t.wbs = None);
            let made = plain.wbs_codes();
            for (t, made) in project.tasks.iter_mut().zip(made) {
                t.wbs = t.wbs.take().filter(|w| *w != made);
            }
        }
        let links = |p: &Project| p.tasks.iter().map(|t| t.predecessors.len()).sum::<usize>();
        let before = links(&project);
        project.drop_dangling();
        if links(&project) < before {
            notes.push("Links to tasks in other projects were left out.".into());
        }
        name_contours(&mut project, &mut worked);
        let broken = own_turns(&mut project, &mut worked);
        if !broken.is_empty() {
            notes.push(format!(
                "{} whose people do not all begin with it. Here such a task goes on without a break: {}.",
                count(broken.len(), "task has breaks", "tasks have breaks"),
                listing(&broken)
            ));
        }
        own_days(&mut project, &mut worked, &stated);
        let (late, listed) = split_tasks(&mut project, worked, &mut stated);
        notes.extend(late);
        // In the order of the file, as for the other notes.
        let order: Vec<String> = order
            .into_iter()
            .filter_map(|(task, who)| {
                let t = project.task(task)?;
                Some(match who.and_then(|u| project.resource(u)) {
                    Some(r) => format!("{} ({})", t.name, r.name),
                    None => t.name.clone(),
                })
            })
            .collect();
        uneven.extend(listed);
        uneven.sort_by_key(|label| order.iter().position(|o| o == label));
        if !uneven.is_empty() {
            let note = format!(
                "{} work unevenly over the task (a work contour). Here work is spread evenly: {}.",
                count(uneven.len(), "assignment spreads its", "assignments spread their"),
                listing(&uneven)
            );
            notes.insert(uneven_at, note);
        }
        project.validate()?;
        Ok(Imported { project, notes, stated })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }
    fn dates(repeats: Repeats, from: &str, to: &str) -> Vec<String> {
        repeats.dates(day(from), day(to)).iter().map(|d| d.format("%m-%d").to_string()).collect()
    }

    /// The exceptions of the test plan opx-repeating, with the last days that Microsoft Project worked out.
    #[test]
    fn repeating_exceptions_fall_on_the_days_microsoft_project_gives_them() {
        let friday = On::Nth { nth: 5, days: vec![4] };
        assert_eq!(dates(Repeats::Monthly { every: 1, on: friday }, "2026-01-01", "2026-04-24"), ["01-30", "02-27", "03-27", "04-24"]);
        assert_eq!(dates(Repeats::Monthly { every: 1, on: On::Day(10) }, "2026-01-01", "2026-05-10").len(), 5);
        let tuesdays = Repeats::Weekly { days: vec![1], every: 2 };
        assert_eq!(dates(tuesdays, "2026-01-05", "2026-03-17"), ["01-06", "01-20", "02-03", "02-17", "03-03", "03-17"]);
        assert_eq!(dates(Repeats::EveryDays(3), "2026-03-02", "2026-03-11"), ["03-02", "03-05", "03-08", "03-11"]);
        let first_workday = On::Nth { nth: 1, days: (0..5).collect() };
        assert_eq!(dates(Repeats::Yearly { month: 8, on: first_workday }, "2026-01-01", "2028-12-31"), ["08-03", "08-02", "08-01"]);
    }

    /// As Microsoft Project does, compared in twelve plans: every second day off, but Tuesday the 13th has hours.
    #[test]
    fn the_stronger_exception_has_the_day() {
        let x = |name: &str, repeats| Except { name: name.into(), from: day("2026-01-05"), to: day("2026-01-31"), shifts: vec![], repeats };
        let all = [
            x("Every other day", Repeats::EveryDays(2)),
            x("Tuesdays", Repeats::Weekly { days: vec![1], every: 1 }),
            x("The seventh", Repeats::Monthly { every: 1, on: On::Day(7) }),
            Except { to: day("2026-01-11"), from: day("2026-01-11"), ..x("Once", Repeats::Daily) },
        ];
        let out = exceptions("Site", &all, &mut vec![]);
        let days = |i: usize| out[i].iter().map(|x| x.from.format("%d").to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(days(0), "05 09 15 17 19 21 23 25 29 31");
        assert_eq!((days(1), days(2), days(3)), ("05".into(), "07".into(), "11".into()));
    }

    #[test]
    fn an_exception_that_goes_on_for_ever_ends() {
        let mut notes = vec![];
        let long = (day("1984-01-01"), NaiveDate::MAX);
        for repeats in [Repeats::EveryDays(2), Repeats::Weekly { days: vec![], every: 2 }, Repeats::Monthly { every: 0, on: On::Day(31) }] {
            let x = Except { name: "Off".into(), from: long.0, to: long.1, shifts: vec![], repeats };
            assert!(exception("Site", &x, &mut notes).len() <= MOST_DAYS);
        }
        assert!(notes[0].contains("1000 single days, the last on"), "{}", notes[0]);
    }
}
