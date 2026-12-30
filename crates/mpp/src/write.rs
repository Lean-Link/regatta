//! Puts a changed plan into the `.mpp` it came from, by changing only the records of what is different.
//!
//! What the records of a plan say is worked out twice (`task`): for the plan in the file and for the changed one.
//! Only where the two differ is anything written, so whatever this program does not know of stays as it was.
//! A difference that cannot be written is refused: a plan that is saved in part is a plan that is damaged.

mod baselines;
mod blank;
mod calendars;
mod custom;
mod days;
mod link;
mod people;
mod put;
mod settings;
mod staff;
mod summary;
mod task;

pub(crate) use blank::fresh;
pub(crate) use days::{usual as usual_week, USUAL as USUAL_WEEK};
use crate::container::{f64_at, properties, u32_at};
use crate::package::{Package, Row, Table};
use crate::{rtf, MppError, Original};
use chrono::NaiveDateTime;
use core_model::{DayHours, Project, Split, Task, TaskCalc, TaskMode, TaskType, Uid};
use put::{date, fits, new_id, Fields};
use std::collections::{HashMap, HashSet};
use task::{beside, field, work, Plan};

/// Why a plan was not written.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("{}", unfit(.0))]
    File(#[from] MppError),
    #[error("This cannot be saved in an .mpp file yet: {0}.")]
    NotYet(String),
    #[error("The file could not be put together ({0}).")]
    Container(#[from] std::io::Error),
    #[error(transparent)]
    Schedule(#[from] scheduler::ScheduleError),
}

/// Said of a file that is open here, so not in the words for one that cannot be opened.
fn unfit(e: &MppError) -> String {
    match e {
        MppError::Damaged(what) => {
            format!("The .mpp file that this plan came from is damaged, so nothing can be saved in it: {what}.")
        }
        other => other.to_string(),
    }
}

/// Whether the file is whole enough to put a plan in.
pub(crate) fn writable(file: &Original) -> Result<(), WriteError> {
    Tables::read(&Package::open(file.bytes())?).map(drop)
}

fn not_yet<T>(what: impl Into<String>) -> Result<T, WriteError> {
    Err(WriteError::NotYet(what.into()))
}

/// A file with the changed plan in it.
#[derive(Debug)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// What of the plan an `.mpp` has no place for, in words for the user.
    pub notes: Vec<String>,
}

const TASK_FIELDS: u32 = 0x0002_0014;
const RESOURCE_FIELDS: u32 = 0x0002_0015;
const ASSIGNMENT_FIELDS: u32 = 0x0002_0017;

/// An amount to a millionth, or to twelve digits when it is so large that a millionth is no more than what is lost by counting
/// it in hundredths and back.
fn money(x: f64) -> f64 {
    let scale = 10f64.powi((11 - x.abs().max(1.0).log10() as i32).min(6));
    (x * scale).round() / scale
}

/// The plan as far as an `.mpp` can hold it: the look of this program's own chart and sheet is left out, and what
/// has no meaning is the same in every plan.
fn plain(p: &Project) -> Project {
    let mut p = p.clone();
    staff::plain(&mut p);
    custom::plain(&mut p);
    settings::plain(&mut p.properties);
    let masked = p.properties.wbs_code.is_some();
    for i in 0..p.tasks.len() {
        let summary = p.is_summary(i);
        let t = &mut p.tasks[i];
        (t.bar_color, t.timeline) = (None, false);
        t.formats.clear();
        // A task that is not scheduled by hand only has these from being read. For one that is, they are where it is.
        (t.manual_start, t.manual_finish) = match t.mode {
            TaskMode::Auto => (None, None),
            TaskMode::Manual => (Some(t.calc.start), Some(t.calc.finish)),
        };
        // It lasts from the one to the other, however long that was before the calendar changed.
        // So does one that has ended.
        if (t.mode == TaskMode::Manual || t.percent_complete >= 100.0) && !summary {
            t.duration.minutes = t.calc.duration;
        }
        // These mean nothing to the constraint, or only one thing to the type.
        t.constraint_date = t.constraint_date.filter(|_| t.constraint.needs_date());
        t.effort_driven |= t.task_type == TaskType::FixedWork;
        // A file counts money in hundredths, with many more digits behind them than anybody sees.
        t.fixed_cost = money(t.fixed_cost);
        t.baselines.iter_mut().for_each(|b| b.cost = money(b.cost));
        t.notes = t.notes.replace("\r\n", "\n").trim_end().to_owned();
        t.hyperlink = t.hyperlink.trim().to_owned();
        t.milestone &= t.duration.minutes > 0;
        // Of work that is done nothing says who made the break in it.
        let done = t.percent_complete / 100.0 * t.duration.minutes as f64;
        t.splits = t.live_splits().map(|s| Split { leveled: s.leveled && s.after as f64 >= done - 1.0, ..*s }).collect();
        // Whole percentages. With any of it done a task has begun, and with all of it, ended.
        t.percent_complete = task::percent(t.percent_complete).into();
        t.physical_percent = t.physical_percent.map(|p| task::percent(p).into());
        t.actual_start = t.actual_start.or((t.percent_complete > 0.0).then_some(t.calc.start));
        t.actual_finish = t.actual_finish.or((t.percent_complete >= 100.0).then_some(t.calc.finish));
        t.collapsed &= summary;
        t.predecessors.sort_by_key(|l| l.predecessor);
        if masked {
            // With a mask every code is typed or made by it; the code itself is what counts.
            t.wbs = Some(t.calc.wbs.clone());
        }
        if summary {
            // These say nothing of a task that is as long as the tasks under it.
            let bare = Task::new(0, "", core_model::Duration { minutes: 0, elapsed: false, ..t.duration });
            (t.task_type, t.effort_driven, t.milestone, t.percent_complete) =
                (bare.task_type, bare.effort_driven, false, 0.0);
            (t.actual_start, t.actual_finish) = (None, None);
            t.duration = core_model::Duration { unit: core_model::TimeUnit::Day, estimated: false, ..bare.duration };
        }
        t.calc = TaskCalc::default();
    }
    p
}

/// What the first thing is that is not in the file `bytes` as it is in `plan`, in words for the user. `original` is
/// the file that `new` was made of.
pub(crate) fn difference(original: &Original, new: &Original, plan: &Project) -> Result<Option<String>, WriteError> {
    let Ok(read) = new.read() else { return Ok(Some("the file as a whole".into())) };
    let (mut there, mut plan) = (read.project.clone(), plan.clone());
    scheduler::schedule(&mut there)?;
    scheduler::schedule(&mut plan)?;
    // Microsoft Project shows the dates that stand in the file until it works them out anew. Those of a task that did
    // not move stay as Microsoft Project left them, for it comes to other ones than this program in a few cases.
    let before: HashMap<Uid, _> = original.read()?.stated.iter().map(|s| (s.uid, s)).collect();
    let tasks: HashMap<Uid, &Task> = plan.tasks.iter().map(|t| (t.uid, t)).collect();
    for s in &read.stated {
        let Some(t) = tasks.get(&s.uid) else { return Ok(Some("the list of tasks".into())) };
        let (start, finish) = (t.calc.start, t.calc.finish);
        // Worked out anew from what the file says, they are the plan's as well.
        if there.task(s.uid).is_some_and(|x| (x.calc.start, x.calc.finish) != (start, finish)) {
            return Ok(Some(format!("the dates of '{}' when they are worked out anew", t.name)));
        }
        if (s.start, s.finish) != (Some(start), Some(finish))
            && before.get(&s.uid) != Some(&s)
            // Of a link from start to finish.
            && !s.finish.zip(s.start).is_some_and(|(f, at)| {
                at == start && f > finish && scheduler::next_work(&plan, t, finish).is_ok_and(|next| next >= f)
            })
        {
            return Ok(Some(format!("the dates of '{}'", t.name)));
        }
    }
    // A task of another plan has a row in the file and none here. Between a task and the one above it, it would take the
    // place of that one.
    let tables = Tables::read(&Package::open(new.bytes())?)?;
    let above: HashMap<Uid, Uid> = tables.tree().into_iter().collect();
    let parents = plan.parents();
    for (t, parent) in plan.tasks.iter().zip(&parents) {
        if above.get(&t.uid) != Some(&parent.map_or(0, |i| plan.tasks[i].uid)) {
            return Ok(Some(format!("the task above '{}'", t.name)));
        }
    }
    // Nor may it stand under a summary that it has a link with: that is a circle.
    for uid in above.keys().filter(|u| !tasks.contains_key(u)) {
        let friends = tables.linked_with(*uid);
        if std::iter::successors(above.get(uid), |a| above.get(a)).any(|a| friends.contains(a)) {
            return Ok(Some("the place of the links to other plans".into()));
        }
    }
    let (a, b) = (plain(&there), plain(&plan));
    if a.tasks.iter().map(|t| t.uid).ne(b.tasks.iter().map(|t| t.uid)) {
        return Ok(Some("the list of tasks".into()));
    }
    if let Some((a, b)) = a.tasks.iter().zip(&b.tasks).find(|(a, b)| a != b) {
        let what = [
            (a.name != b.name, "the name"),
            (a.outline_level != b.outline_level, "the level"),
            (a.predecessors != b.predecessors, "the predecessors"),
            (a.duration != b.duration, "the duration"),
            (a.splits != b.splits, "the breaks"),
            ((a.manual_start, a.manual_finish) != (b.manual_start, b.manual_finish), "the dates"),
            (a.constraint != b.constraint || a.constraint_date != b.constraint_date, "the constraint"),
            (a.notes != b.notes, "the notes"),
            (a.hyperlink != b.hyperlink, "the hyperlink"),
            (a.wbs != b.wbs, "the WBS code"),
            (a.baselines != b.baselines, "the baselines"),
            (a.custom != b.custom, "the custom fields"),
            (
                (a.percent_complete, a.physical_percent, a.actual_start, a.actual_finish)
                    != (b.percent_complete, b.physical_percent, b.actual_start, b.actual_finish),
                "the progress",
            ),
        ];
        let what = what.iter().find(|(differs, _)| *differs).map_or("something", |(_, what)| what);
        return Ok(Some(format!("{what} of '{}'", b.name)));
    }
    let what = [
        (a.properties.custom_fields != b.properties.custom_fields, "what the custom fields are called and take"),
        (a.properties != b.properties, "the settings of the plan"),
        (a.calendars != b.calendars, "a calendar"),
        (a.resources != b.resources, "a resource"),
        (a.assignments != b.assignments, "who works on which task"),
    ];
    Ok(what.iter().find(|(differs, _)| *differs).map(|(_, what)| (*what).into()))
}

/// The tasks of a plan without everything that can be written here, so that what is left are the differences that
/// cannot.
fn rest(t: &Task) -> Task {
    Task {
        subproject: t.subproject.clone(),
        outside: t.outside.clone(),
        ..Task::new(
            t.uid,
            "",
            core_model::Duration { minutes: 0, elapsed: false, unit: core_model::TimeUnit::Day, estimated: false },
        )
    }
}

fn unwritable(before: &Project, after: &Project) -> Option<String> {
    let still: HashSet<Uid> = after.tasks.iter().map(|t| t.uid).collect();
    let mut gone = before.tasks.iter().filter(|t| !still.contains(&t.uid));
    if let Some(t) = gone.find(|t| t.subproject.is_some()) {
        return Some(format!("deleting '{}', which stands for another plan", t.name));
    }
    if let Some(what) = staff::unwritable(before, after).or_else(|| custom::unwritable(before, after)) {
        return Some(what);
    }
    let known: HashMap<Uid, &Task> = before.tasks.iter().map(|t| (t.uid, t)).collect();
    for t in &after.tasks {
        let new = Task::new(t.uid, "", t.duration);
        let (was, now) = (rest(known.get(&t.uid).copied().unwrap_or(&new)), rest(t));
        let what = [
            (was.subproject != now.subproject, "the inserted plan"),
            (was.outside != now.outside, "the links to other plans"),
        ];
        if let Some((_, what)) = what.iter().find(|(differs, _)| *differs) {
            return Some(format!("a change in {what} of '{}'", t.name));
        }
        // Microsoft Project makes no task like this, and does not let one that has begun be made inactive.
        let progress = |t: &Task| (t.percent_complete, t.actual_start, t.actual_finish, t.active);
        let dates = |t: &Task| (t.calc.start, t.calc.finish);
        let same = |was: &&Task| progress(was) == progress(t) && (dates(was) == dates(t) || !after.properties.schedule_from_finish);
        if !t.calc.summary && known.get(&t.uid).is_none_or(|was| !same(was)) {
            let begun = t.percent_complete > 0.0 || t.actual_start.is_some() || t.actual_finish.is_some();
            let odd = [
                (begun && !t.active, "which is inactive"),
                (t.actual_finish.is_some() && t.percent_complete < 100.0, "which has ended without being complete"),
                // It moves what is left as far back as it can, and makes a break in the task.
                (
                    begun && t.percent_complete < 100.0 && after.properties.schedule_from_finish,
                    "in a plan that is scheduled from its finish",
                ),
                (t.actual_start.is_some_and(|d| d != t.calc.start), "which began at another time than it starts"),
                (t.actual_finish.is_some_and(|d| d != t.calc.finish), "which ended at another time than it finishes"),
            ];
            if let Some((_, why)) = odd.iter().find(|(odd, _)| *odd) {
                return Some(format!("the progress of '{}', {why}", t.name));
            }
        }
        // There it takes such a wait away.
        let delays = |p: &Project| {
            let own: Vec<_> = p.assignments_of(t.uid).filter(|a| a.wait() > 0).map(|a| (a.uid, a.delay, a.leveling_delay)).collect();
            (p.task(t.uid).map_or(0, |t| t.leveling_delay), own)
        };
        if after.properties.schedule_from_finish && delays(after) != delays(before) && delays(after) != (0, vec![]) {
            return Some(format!("a delay of '{}', or of somebody on it, in a plan that is scheduled from its finish", t.name));
        }
        // Here such a task goes on without a wait, there it does not.
        if t.live_splits().next().is_some() && waits(after, t) {
            return Some(format!("'{}', which has breaks while somebody on it begins later", t.name));
        }
        if t.task_type == TaskType::FixedDuration && waits(after, t) && !lasts_as_its_work(after, t) {
            return Some(format!("the length of '{}', a fixed one that is not that of its work, while somebody on it begins later", t.name));
        }
        // A plan in this program can hold these; a file has no room for them.
        let dates = [t.constraint_date, t.deadline, Some(t.calc.start), Some(t.calc.finish)];
        if dates.into_iter().flatten().any(|d| !fits(d)) {
            return Some(format!("a date of '{}' before 1984 or after 2149", t.name));
        }
    }
    baselines::unwritable(after).or_else(|| calendars::unwritable(before, after)).or_else(|| settings::unwritable(after))
}

/// Whether somebody on a task begins later than it.
fn waits(p: &Project, t: &Task) -> bool {
    p.assignments_of(t.uid).any(|a| a.wait() > 0)
}

/// Whether somebody on a task has work for all of its length, which is no longer than what the days of the plan have for it.
fn lasts_as_its_work(p: &Project, t: &Task) -> bool {
    let work = |a: &core_model::Assignment| (a.work - a.overtime_work) as f64 / a.pace();
    let mut people = p.assignments_of(t.uid).filter(|a| a.work > 0 && a.pace() > 0.0);
    t.calc.duration + 1 >= t.duration.minutes && people.any(|a| work(a) + 1.0 >= t.duration.minutes as f64)
}

/// Whether the dates and the work of a task can be written: those of another plan are its own.
fn is_plain(t: &Task) -> bool {
    t.subproject.is_none()
}

/// What moves the work of a task: everything worked out for it but its slack, its number and its codes.
fn placed(t: &Task) -> TaskCalc {
    let c = t.calc.clone();
    TaskCalc {
        id: 0,
        outline: String::new(),
        wbs: String::new(),
        late_start: c.start,
        late_finish: c.start,
        total_slack: 0,
        free_slack: 0,
        critical: false,
        early_start: c.start,
        early_finish: c.start,
        deadline_missed: false,
        conflict: false,
        overallocated: false,
        milestone: false,
        start_variance: 0,
        finish_variance: 0,
        duration_variance: 0,
        work_variance: 0,
        cost_variance: 0.0,
        // A fixed cost has nothing to do with who does the work.
        fixed_cost: 0.0,
        cost: c.cost - c.fixed_cost,
        remaining_cost: c.remaining_cost - c.fixed_cost,
        ..c
    }
}

/// The same without what it costs.
fn timed(t: &Task) -> TaskCalc {
    TaskCalc { cost: 0.0, actual_cost: 0.0, remaining_cost: 0.0, ..placed(t) }
}

/// The file `original` with `plan` in it. `now` is when new tasks were made.
pub fn changed(original: &Original, plan: &Project, now: NaiveDateTime) -> Result<Written, WriteError> {
    let mut before = original.read()?.project.clone();
    let mut after = plan.clone();
    scheduler::schedule(&mut before)?;
    scheduler::schedule(&mut after)?;
    let mut file = Package::open(original.bytes())?;
    let mut tables = Tables::read(&file)?;
    let own = tables.own_calendars();
    if let Some(what) = unwritable(&before, &after) {
        return not_yet(what);
    }
    let mut calendars = calendar_ids(&file);
    for c in after.calendars.iter().filter(|c| c.base_uid.is_none()) {
        if own.contains(&c.uid) || !calendars.contains_key(&c.uid) {
            calendars.insert(c.uid, new_id());
        }
    }
    let (was, is) = (Plan::new(&before, &calendars)?, Plan::new(&after, &calendars)?);
    let old: HashMap<Uid, usize> = before.tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).collect();
    let new: HashMap<Uid, usize> = after.tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).collect();
    let mut notes = calendars::notes(&before, &after, &own);

    // --- which tasks there are, and their order ---
    let strangers = tables.linked_to_strangers(&old);
    let gone: HashSet<Uid> = old.keys().copied().filter(|u| !new.contains_key(u)).collect();
    if let Some(t) = before.tasks.iter().find(|t| gone.contains(&t.uid) && strangers.contains(&t.uid)) {
        return not_yet(format!("deleting '{}', which has links to other plans", t.name));
    }
    tables.delete(&gone);
    for t in after.tasks.iter().filter(|t| !old.contains_key(&t.uid)) {
        if tables.taken(t.uid) {
            return not_yet(format!(
                "'{}', whose number is that of an empty row or of a task of another plan in this file",
                t.name
            ));
        }
        tables.add(t.uid, now)?;
    }
    let tree = |p: &Project| p.tasks.iter().map(|t| (t.uid, t.outline_level)).collect::<Vec<_>>();
    if tree(&before) != tree(&after) {
        tables.order(&before, &after)?;
    }

    // A summary has no work of its own.
    let full: HashSet<Uid> = after.tasks.iter().filter(|t| t.calc.summary).map(|t| t.uid).collect();
    if full.iter().any(|u| tables.nobody.contains_key(u)) {
        tables
            .drop_work(|r| u32_at(&r.data, 8) == Some(NOBODY) && u32_at(&r.data, 4).is_some_and(|u| full.contains(&u)));
        tables.find();
    }

    // --- the calendars, then who there is, and who works no more ---
    tables.arrange(&before, &after, &calendars)?;
    notes.extend(tables.staff((&was, &is), &calendars, now)?);
    tables.dismiss(&was, &is)?;

    // --- what each of them says ---
    let mut rounded = 0;
    for (i, t) in after.tasks.iter().enumerate() {
        let from = old.get(&t.uid).copied();
        let row = tables.row(t.uid)?;
        let was_summary = from.is_some_and(|k| before.tasks[k].calc.summary);
        let moves = from.is_none_or(|k| placed(&before.tasks[k]) != placed(t));
        let broken = !is_plain(t) || from.is_some_and(|k| !is_plain(&before.tasks[k]));
        if broken {
            let k = from.filter(|k| {
                before.tasks[*k].active == t.active
                    && before.tasks[*k].mode == t.mode
                    && before.tasks[*k].calendar_uid == t.calendar_uid
            });
            let moves = from.is_none_or(|k| timed(&before.tasks[k]) != timed(t));
            if t.calc.summary != was_summary || !t.calc.summary && (moves || k.is_none()) {
                return not_yet(format!(
                    "other dates, work, progress or length for '{}', which stands for another plan",
                    t.name
                ));
            }
        }
        if t.mode == TaskMode::Manual
            && from.is_some_and(|k| moves || before.tasks[k].mode != t.mode)
            && tables.has_words(t.uid)
        {
            return not_yet(format!("another date or length for '{}', which has words in their place", t.name));
        }
        // Such a task stands at the start of the plan.
        let begins = |p: &Project| (p.properties.start, p.properties.schedule_from_finish);
        if t.mode == TaskMode::Manual && from.is_some() && begins(&before) != begins(&after) && tables.has_words(t.uid) {
            return not_yet(format!("another start of the plan while '{}' has words in place of its dates", t.name));
        }
        if let Some(code) = is.lost_code(i) {
            return not_yet(format!(
                "the WBS code '{code}' of '{}', which does not begin with the code of the task above it",
                t.name
            ));
        }

        let says = is.task(i)?;
        let said = from.map(|k| was.task(k)).transpose()?;
        put::apply(said.as_deref(), &says, &mut tables.tasks, &tables.task, row, t.uid)?;
        put::all_dates(said.as_deref(), &says, &field::DATES, &mut tables.tasks, &tables.task, row)?;
        let said = from.map(|k| was.measured(k));
        put::apply(said.as_deref(), &is.measured(i), &mut tables.tasks, &tables.task, row, t.uid)?;
        if from.and_then(|k| before.tasks[k].physical_percent) != t.physical_percent {
            put::apply(None, &is.physical(i), &mut tables.tasks, &tables.task, row, t.uid)?;
        }
        rounded += usize::from(!t.calc.summary && t.percent_complete != f64::from(task::percent(t.percent_complete)));
        // Notes and a hyperlink have more to them than the plan here knows, so they are only touched when changed.
        let earlier = from.map(|k| &before.tasks[k]);
        let link = tables.tasks.get(t.uid, beside::HYPERLINK).map(<[u8]>::to_vec);
        let [words, address] = is.words(i, link.as_deref());
        if earlier.map_or("", |e| &e.notes) != t.notes {
            if tables.tasks.get(t.uid, beside::NOTES).is_some_and(rtf::formatted) {
                notes.push(format!(
                    "The formatting of the notes of '{}' is gone: this program writes notes as plain words.",
                    t.name
                ));
            }
            put::apply(None, &words, &mut tables.tasks, &tables.task, row, t.uid)?;
        }
        if earlier.map_or("", |e| &e.hyperlink) != t.hyperlink {
            put::apply(None, &address, &mut tables.tasks, &tables.task, row, t.uid)?;
        }

        // The task above it.
        let above = |p: &Project, a: Option<usize>| a.map_or(0, |a| p.tasks[a].uid);
        let parent = above(&after, is.above[i]);
        if from.is_none_or(|k| above(&before, was.above[k]) != parent) {
            let id = tables.guid(parent)?;
            let r = &mut tables.tasks.rows[row];
            tables.task.put(r, field::PARENT, &parent.to_le_bytes())?;
            tables.task.put(r, field::PARENT_GUID, &id)?;
        }

        if t.unassigned_work > 0 && (is.staffed.contains(&t.uid) || t.calc.summary) {
            return not_yet(format!("work on '{}' that is given to nobody, beside that of the people on it", t.name));
        }
        // What it would be to somebody who is assigned to it.
        if is_plain(t) && !is.staffed.contains(&t.uid) {
            match (t.calc.summary, tables.nobody.get(&t.uid).copied()) {
                (true, _) => {}
                (false, at) => {
                    let (at, fresh) = match at {
                        Some(at) => (at, false),
                        None => (tables.add_nobody(t.uid, now)?, true),
                    };
                    let said = from.filter(|k| !fresh && !before.tasks[*k].calc.summary).map(|k| was.nobody(k));
                    let number = u32_at(&tables.work.rows[at].data, 0).unwrap_or(0);
                    let says = is.nobody(i);
                    if let Some(said) = said.as_deref().filter(|said| *said != says) {
                        tables.understood(at, number, said, &says, &format!("'{}'", t.name))?;
                    }
                    put::apply(said.as_deref(), &says, &mut tables.work, &tables.assignment, at, number)?;
                    put::all_dates(said.as_deref(), &says, &work::DATES, &mut tables.work, &tables.assignment, at)?;
                }
            }
        }
    }

    if tree(&before) != tree(&after) {
        tables.level_strangers(&tree(&after))?;
    }
    tables.employ(&was, &is, now)?;
    tables.keep_baselines(&was, &is, &mut file, now)?;

    // --- custom fields ---
    notes.extend(tables.fill_in(&before, &after, &mut file)?);

    // --- links ---
    notes.extend(tables.link(&was, &is, &old, &new)?);

    // --- the plan as a whole ---
    let (said, says) = (was.whole()?, is.whole()?);
    let row = tables.row(0)?;
    put::apply(Some(&said), &says, &mut tables.tasks, &tables.task, row, 0)?;
    settings::write(&mut file, &before, &after, &mut notes)?;
    notes.extend(settings::notes(&after));
    tables.write(&mut file)?;
    let own = after.tasks.iter().filter(|t| t.bar_color.is_some() || t.timeline || !t.formats.is_empty()).count();
    if own > 0 {
        notes.push(format!(
            "The colour of the bar, the formatting of cells and the place on the timeline of {own} {} not kept in an .mpp file.",
            if own == 1 { "task are" } else { "tasks are" }
        ));
    }
    if rounded > 0 {
        let tasks = if rounded == 1 { "task is" } else { "tasks are" };
        notes.push(format!("The progress of {rounded} {tasks} rounded to a whole percentage."));
    }
    Ok(Written { bytes: file.bytes()?, notes })
}

/// The ids of the calendars, by number.
fn calendar_ids(file: &Package) -> HashMap<Uid, [u8; 16]> {
    let [meta, data, meta2, data2] =
        ["FixedMeta", "FixedData", "Fixed2Meta", "Fixed2Data"].map(|p| file.plan(&format!("TBkndCal/{p}")));
    let second = crate::container::records("TBkndCal/Fixed2Meta", meta2, data2);
    let second: HashMap<usize, [u8; 16]> =
        second.filter_map(|r| Some((r.number, *data2[r.at].first_chunk()?))).collect();
    let first = crate::container::records("TBkndCal/FixedMeta", meta, data).filter(|r| r.flags & 6 == 0);
    first.filter_map(|r| Some((u32_at(&data[r.at], 8)?, *second.get(&r.number)?))).collect()
}

struct Tables {
    /// The hours of a base calendar on days that it does not mention.
    usual_week: [Option<DayHours>; 7],
    tasks: Table,
    resources: Table,
    calendars: Table,
    work: Table,
    links: Table,
    task: Fields,
    resource: Fields,
    assignment: Fields,
    /// Where the record of each task stands, also of those of other plans; 0 is the whole plan.
    row: HashMap<Uid, usize>,
    /// Where the record stands that holds the work of a task that nobody does yet, by the task.
    nobody: HashMap<Uid, usize>,
    /// Where the record of each resource stands, and of the work of each assignment.
    person: HashMap<Uid, usize>,
    does: HashMap<Uid, usize>,
    /// Those of nobody once more, by the number of the record, and the highest number of all.
    holders: HashMap<Uid, usize>,
    last_work: Uid,
}

/// Records of rows that are there. The first of a table are no rows at all.
fn live(r: &Row) -> bool {
    u32_at(&r.entry, 0).is_some_and(|f| f & 6 == 0)
}
fn is_blank(r: &Row) -> bool {
    u32_at(&r.entry, 0).is_some_and(|f| f & 6 == 4) && r.data.get(2..4) != Some(&[0xff, 0xff])
}
/// The mark of nobody, in place of a resource.
const NOBODY: u32 = 0xffff_0001;

impl Tables {
    fn read(file: &Package) -> Result<Self, WriteError> {
        let list = properties(file.plan("Props"));
        let of = |key| Fields::read(list.get(&key).copied().unwrap_or_default());
        let mut out = Self {
            usual_week: usual_week(list.get(&USUAL_WEEK).copied().unwrap_or_default()),
            tasks: Table::read(file, Table::TASKS)?,
            resources: Table::read(file, Table::RESOURCES)?,
            calendars: Table::read(file, Table::CALENDARS)?,
            work: Table::read(file, Table::ASSIGNMENTS)?,
            links: Table::read(file, Table::LINKS)?,
            task: of(TASK_FIELDS),
            resource: of(RESOURCE_FIELDS),
            assignment: of(ASSIGNMENT_FIELDS),
            row: HashMap::new(),
            nobody: HashMap::new(),
            person: HashMap::new(),
            does: HashMap::new(),
            holders: HashMap::new(),
            last_work: 0,
        };
        out.find();
        Ok(out)
    }

    fn write(self, file: &mut Package) -> Result<(), WriteError> {
        self.tasks.write(file)?;
        self.resources.write(file)?;
        self.calendars.write(file)?;
        self.work.write(file)?;
        self.links.write(file)?;
        Ok(())
    }

    fn find(&mut self) {
        let rows = self.tasks.rows.iter().enumerate().filter(|(_, r)| live(r));
        self.row = rows.filter_map(|(i, r)| Some((u32_at(&r.data, 4)?, i))).collect();
        let rows = self.resources.rows.iter().enumerate().filter(|(_, r)| live(r));
        self.person = rows.filter_map(|(i, r)| Some((u32_at(&r.data, 4)?, i))).collect();
        (self.nobody, self.does, self.holders) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (i, r) in self.work.rows.iter().enumerate().filter(|(_, r)| live(r)) {
            let (Some(uid), Some(task), Some(who)) = (u32_at(&r.data, 0), u32_at(&r.data, 4), u32_at(&r.data, 8)) else {
                continue;
            };
            self.last_work = self.last_work.max(uid);
            if who == NOBODY {
                self.nobody.insert(task, i);
                self.holders.insert(uid, i);
            } else {
                self.does.insert(uid, i);
            }
        }
    }

    fn row(&self, uid: Uid) -> Result<usize, WriteError> {
        Ok(self.row.get(&uid).copied().ok_or_else(|| MppError::Damaged(format!("task {uid} has no record")))?)
    }

    /// The units that the rates of a resource were typed in.
    fn rate_units(&mut self, row: usize) -> [u16; 2] {
        let r = &mut self.resources.rows[row];
        [people::field::RATE_UNIT, people::field::OVERTIME_RATE_UNIT]
            .map(|f| self.resource.bytes(r, f, 2).ok().and_then(|b| crate::container::u16_at(b, 0)).unwrap_or(2))
    }

    fn guid(&self, uid: Uid) -> Result<[u8; 16], WriteError> {
        let id = self.tasks.rows[self.row(uid)?].data2.first_chunk().copied();
        Ok(id.ok_or_else(|| MppError::Damaged(format!("task {uid} has no id")))?)
    }

    /// Whether a number is in use by a row that the plan here does not have.
    fn taken(&self, uid: Uid) -> bool {
        self.row.contains_key(&uid) || self.tasks.rows.iter().any(|r| is_blank(r) && u32_at(&r.data, 0) == Some(uid))
    }

    /// The tasks with a link from or to a task that the plan here does not have, which is one of another plan.
    fn linked_to_strangers(&self, known: &HashMap<Uid, usize>) -> HashSet<Uid> {
        let ends = self
            .links
            .rows
            .iter()
            .filter(|r| live(r))
            .map(|r| [link::FROM_AT, link::TO_AT].map(|at| u32_at(&r.data, at)));
        let strange = ends.filter(|e| e.iter().any(|u| u.is_none_or(|u| !known.contains_key(&u))));
        strange.flatten().flatten().collect()
    }

    /// Whether a task has words in place of a start, a finish or a duration.
    fn has_words(&mut self, uid: Uid) -> bool {
        crate::tables::WORDS.iter().any(|w| self.tasks.get(uid, *w).is_some())
    }

    fn delete(&mut self, gone: &HashSet<Uid>) {
        if gone.is_empty() {
            return;
        }
        let of = |b: &[u8], at| u32_at(b, at).is_some_and(|u| gone.contains(&u));
        self.tasks.rows.retain(|r| !(live(r) && of(&r.data, 4)));
        self.tasks.take_out(|v| gone.contains(&v.uid));
        self.drop_work(|r| of(&r.data, 4));
        self.links.rows.retain(|r| !(live(r) && (of(&r.data, 4) || of(&r.data, link::TO_AT))));
        self.find();
    }

    /// A number that no assignment has.
    fn next_work(&mut self) -> Uid {
        self.last_work += 1;
        self.last_work
    }

    fn drop_work(&mut self, goes: impl Fn(&Row) -> bool) {
        let mut works = HashSet::new();
        self.work.rows.retain(|r| {
            let goes = live(r) && goes(r);
            works.extend(u32_at(&r.data, 0).filter(|_| goes));
            !goes
        });
        self.work.take_out(|v| works.contains(&v.uid));
    }

    fn add_nobody(&mut self, uid: Uid, now: NaiveDateTime) -> Result<usize, WriteError> {
        let id = self.guid(uid)?;
        let number = self.next_work();
        let mut row = task::new_work();
        let f = &self.assignment;
        f.put(&mut row, work::UID, &number.to_le_bytes())?;
        f.put(&mut row, work::TASK, &uid.to_le_bytes())?;
        f.put(&mut row, work::GUID, &new_id())?;
        f.put(&mut row, work::TASK_GUID, &id)?;
        self.work.rows.push(row);
        self.work.set(number, 0x27a, date(Some(now)));
        self.work.set(number, 0x299, vec![0; 16]);
        self.nobody.insert(uid, self.work.rows.len() - 1);
        self.holders.insert(number, self.work.rows.len() - 1);
        Ok(self.work.rows.len() - 1)
    }

    fn add(&mut self, uid: Uid, now: NaiveDateTime) -> Result<(), WriteError> {
        let mut row = task::new_task();
        self.task.put(&mut row, field::UID, &uid.to_le_bytes())?;
        self.task.put(&mut row, field::CREATED, &date(Some(now)))?;
        self.task.put(&mut row, field::GUID, &new_id())?;
        self.tasks.rows.push(row);
        self.row.insert(uid, self.tasks.rows.len() - 1);
        task::usual().for_each(|(field, value)| self.tasks.set(uid, field, value));
        Ok(())
    }

    /// The records of all tasks, also those of other plans, in the order of the sheet.
    fn sheet(&self) -> Vec<(usize, Uid)> {
        let mut rows: Vec<_> = self.row.iter().filter(|(uid, _)| **uid != 0).map(|(uid, i)| (*i, *uid)).collect();
        rows.sort_by(|a, b| {
            let order = |i: usize| self.task.order(&self.tasks.rows[i]).unwrap_or(f64::MAX);
            order(a.0).total_cmp(&order(b.0)).then(a.0.cmp(&b.0))
        });
        rows
    }

    /// Each task with the one above it, as the order and the levels of all rows say. 0 is the plan itself.
    fn tree(&self) -> Vec<(Uid, Uid)> {
        let mut open: Vec<(u32, Uid)> = vec![];
        let mut out = vec![];
        for (i, uid) in self.sheet() {
            let level = self.task.level(&self.tasks.rows[i]).unwrap_or(1);
            open.retain(|(l, _)| *l < level);
            out.push((uid, open.last().map_or(0, |(_, above)| *above)));
            open.push((level, uid));
        }
        out
    }

    /// Gives the tasks of other plans a level that leaves the tasks of this one, given with theirs, under the right one.
    fn level_strangers(&mut self, tasks: &[(Uid, u32)]) -> Result<(), WriteError> {
        let known: HashMap<Uid, u32> = tasks.iter().copied().collect();
        let sheet = self.sheet();
        let mut strange = HashSet::new();
        let mut before = None;
        for (n, (i, uid)) in sheet.iter().enumerate() {
            if let Some(level) = known.get(uid) {
                before = Some(*level);
                continue;
            }
            let after = sheet[n..].iter().find_map(|(_, u)| known.get(u)).copied();
            let own = self.task.level(&self.tasks.rows[*i]).unwrap_or(1);
            let level = match (before, after) {
                // Below a summary, and above the first task in it.
                (Some(b), Some(a)) if a > b => a,
                (Some(b), Some(a)) => own.clamp(a, b),
                (Some(b), None) => own.min(b),
                (None, Some(a)) => a,
                (None, None) => own,
            };
            self.task.put(&mut self.tasks.rows[*i], field::LEVEL, &(level as u16).to_le_bytes())?;
            strange.insert(*uid);
        }
        for (uid, above) in self.tree().into_iter().filter(|(uid, _)| strange.contains(uid)) {
            let (row, id) = (self.row(uid)?, self.guid(above)?);
            self.task.put(&mut self.tasks.rows[row], field::PARENT, &above.to_le_bytes())?;
            self.task.put(&mut self.tasks.rows[row], field::PARENT_GUID, &id)?;
        }
        Ok(())
    }

    /// The tasks that a task of another plan has a link with.
    fn linked_with(&self, stranger: Uid) -> HashSet<Uid> {
        let ends = self.links.rows.iter().filter(|r| live(r));
        let ends = ends.filter_map(|r| Some((u32_at(&r.data, link::FROM_AT)?, u32_at(&r.data, link::TO_AT)?)));
        ends.filter_map(|(a, b)| if a == stranger { Some(b) } else { (b == stranger).then_some(a) }).collect()
    }

    /// Gives every row its number and its place in the order. Empty rows stay under the task they were under, and
    /// tasks of other plans above the one that waits for them, but never under a summary they have a link with.
    fn order(&mut self, before: &Project, after: &Project) -> Result<(), WriteError> {
        let still: HashSet<Uid> = after.tasks.iter().map(|t| t.uid).collect();
        let known: HashSet<Uid> = before.tasks.iter().map(|t| t.uid).collect();
        // All rows that were there, in their order, but for those that were deleted.
        let mut rows = vec![];
        for (i, r) in self.tasks.rows.iter().enumerate() {
            let uid = u32_at(&r.data, 4);
            if is_blank(r) {
                rows.push((f64_at(&r.data, 8).unwrap_or(f64::MAX), i, None));
            } else if live(r) && uid != Some(0) && uid.is_none_or(|u| known.contains(&u) || !still.contains(&u)) {
                rows.push((self.task.order(r).unwrap_or(f64::MAX), i, uid.filter(|u| still.contains(u))));
            }
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut under: HashMap<Option<Uid>, Vec<usize>> = HashMap::new();
        let mut over: HashMap<Uid, Vec<usize>> = HashMap::new();
        let (mut last, mut waiting) = (None, vec![]);
        for (_, i, uid) in rows {
            match uid {
                Some(uid) => {
                    over.entry(uid).or_default().append(&mut waiting);
                    last = Some(uid);
                }
                None if is_blank(&self.tasks.rows[i]) => under.entry(last).or_default().push(i),
                None => waiting.push(i),
            }
        }
        let parents = after.parents();
        for (k, t) in after.tasks.iter().enumerate().skip(1) {
            // Only the first task of a summary has rows above it that are in that summary.
            if t.outline_level <= after.tasks[k - 1].outline_level {
                continue;
            }
            for i in over.remove(&t.uid).unwrap_or_default() {
                let friends = u32_at(&self.tasks.rows[i].data, 4).map(|u| self.linked_with(u)).unwrap_or_default();
                let above = std::iter::successors(parents[k], |a| parents[*a]).map(|a| after.tasks[a].uid);
                let place = above.filter(|a| friends.contains(a)).last().unwrap_or(t.uid);
                over.entry(place).or_default().push(i);
            }
        }
        let mut order = under.remove(&None).unwrap_or_default();
        for t in &after.tasks {
            order.extend(over.remove(&t.uid).unwrap_or_default());
            order.push(self.row(t.uid)?);
            order.extend(under.remove(&Some(t.uid)).unwrap_or_default());
        }
        order.extend(waiting);
        for (n, i) in (1u32..).zip(order) {
            let row = &mut self.tasks.rows[i];
            let place = f64::from(n) + 1.0;
            if is_blank(row) {
                row.data[4..8].copy_from_slice(&n.to_le_bytes());
                row.data[8..16].copy_from_slice(&place.to_le_bytes());
            } else {
                self.task.put(row, field::ID, &n.to_le_bytes())?;
                self.task.put(row, field::ORDER, &place.to_le_bytes())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::FieldOwner;
    use put::Put;

    /// Large amounts too are the same after they were in a file.
    #[test]
    fn money_comes_back_from_hundredths() {
        for x in [0.0, 1.0 / 3.0, 5_698_947_916.666667, -123_456_789_012.345_67, 9_999_999.999_999_9, 1e15 / 7.0] {
            assert_eq!(money(x), money(f64::from_le_bytes(task::amount(x).try_into().unwrap()) / 100.0), "{x}");
        }
        assert_eq!(money(12.3456784), 12.345678);
    }

    /// Where Microsoft Project wrote something else for the same task, and why that is no mistake here. By the start of
    /// "kind field: plan/task".
    const EXPLAINED: [(&str, &str); 56] = [
        // Whether the percentage was typed, or the dates.
        ("busy task bits c9 9000", "progress/"),
        // Set on tasks on which something was typed, begun or not. Microsoft Project leaves them as they are written here.
        ("busy task mark First 17 4", ""),
        ("busy task mark First 18 20", ""),
        // Plans inside a plan, which are summaries in the file.
        ("busy task", "master"),
        // Work that the plan here does not know in full, and that is never changed: see `understood`. Uneven days, and a
        // material that is used by the day.
        ("work of Work beside 31", "by-day/Uneven"),
        ("work of Material field 7", "work-mix/Eats sand"),
        // Rounding of the parts of a contour.
        ("", "contours/Turtle"),
        ("", "worn-contours/Turtle"),
        // A delay that leveling gave to the people on the task, and not to it.
        ("task", "leveled/"),
        // There, how many there are stands in a list of its own.
        ("resource field 4", "availability"),
        // Marks of what was once there.
        ("resource mark First 12 14", "resources/Idle"),
        ("resource mark First 13 1", "worn-contours/Back"),
        // How long a task was before it was made or when it was typed last: what happened, not what is.
        ("task field 508", ""),
        ("summary field 508", ""),
        ("task field 4e7", ""),
        ("task field 4e2", "backwards/"),
        // The list of first tasks as it was before a change of the plan's direction, and before a task was deleted.
        ("plan beside 4e4", "backwards/"),
        ("plan beside 4e4", "worn-contours/"),
        ("plan beside 4e4", "different-days/"),
        // Whether the length was ever typed, or came from somewhere else.
        ("task mark First 17 4", ""),
        ("task mark First 18 20", ""),
        // Dates that this program comes to in another way: see `OTHER_DATES` in tests/same_plan.rs.
        ("", "inactive/"),
        ("", "constraints/"),
        ("", "manual/"),
        // Links to and from other plans, which are not in the plan here.
        ("", "linked-two/"),
        ("task", "linked/Waits"),
        ("task", "master-two/After"),
        // Why it starts when it does, which Microsoft Project works out again as soon as it opens the file.
        ("task", "links/Two"),
        // Around summaries scheduled by hand Microsoft Project counts slack in a way of its own: it takes some of them for critical
        // that have time to spare. That, and why a task starts when it does, it works out again.
        ("plan field 27", "manual-summary/"),
        ("summary field 15", "manual-summary/"),
        ("summary field 1b6", "manual-summary/"),
        ("summary field 27", "manual-summary/"),
        ("summary mark First 9 40", "manual-summary/"),
        ("task", "manual-summary/Lead"),
        ("task field 2", "manual-summary/By hand early"),
        ("summary field 4e2", "manual-summary/"),
        ("summary beside 4e", "manual-summary/"),
        ("summary mark Second 95", "manual-summary/"),
        ("task field 4e2", "manual-summary/"),
        ("task", "manual-summary/With the end"),
        // What waits for its summary: see `OTHER_SLACK` in tests/same_plan.rs.
        ("task field 15", "summary-work/Empty"),
        // From an evening on it is as long as was typed, and not as long as there is work in it.
        ("summary field 1f", "manual-summary/Evening"),
        // A length that was typed before there was anything under it.
        ("summary field b5", "manual-summary/Once a task"),
        // The parts of a recurring task have marks of their own.
        ("task", "recurring/Meeting"),
        // A task of no length that was told not to be a milestone.
        ("task mark First 10 2", "milestones/Not marked"),
        // Done work, which this program and Microsoft Project add up in other ways.
        ("", "worn-house/"),
        // How it adds up overtime: the tasks under a summary count again with every level above it.
        ("plan beside a", "work-mix/"),
        ("plan beside a5", "overtime/"),
        // Days that were typed one by one, of which the last ends later than its work needs.
        ("work of Work field 15", "by-day/Uneven"),
        // Where the task stopped: between two people with different days Microsoft Project gives the evening before.
        ("busy task", "different-days/Half done"),
        ("task mark First 9 40", "settings/By hand"),
        // A duration that is rolled up has no unit of its own there.
        ("custom beside 152", "custom-formulas/"),
        // One that was chosen from a list has bytes there that mean nothing.
        ("custom beside b7", "custom-listed/One"),
        // A value from before the field had its list, which Microsoft Project does not show.
        ("custom beside 33", "custom-listed/Two"),
        ("custom mark First 21 20", "custom-listed/Two"),
        // Nor is there a value here when it comes to 0.
        ("custom of plan", "custom-formulas/"),
    ];

    /// Microsoft Project says once that a task starts before the project, and marks it. Without the mark it says so whenever
    /// the file is opened: seen on 2026-12-30 with a new file of this plan.
    #[test]
    fn a_task_before_the_project_is_marked_as_one_that_was_told_of() {
        let marked = |bytes: &[u8]| -> Vec<String> {
            let file = Package::open(bytes).unwrap();
            let mut tables = Tables::read(&file).unwrap();
            let p = crate::from_mpp(bytes).unwrap().project;
            let mark = Put::mark(put::Half::First, 15, 0x08, true);
            let on = |t: &&Task| {
                let row = tables.row(t.uid).unwrap();
                mark.stands(&mut tables.tasks, &tables.task, row, t.uid).unwrap()
            };
            p.tasks.iter().filter(on).map(|t| t.name.clone()).collect()
        };
        let now = NaiveDateTime::default() + chrono::TimeDelta::days(20_000);
        let theirs = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp/opx-manual-summary.mpp")).unwrap();
        let mut p = crate::from_mpp(&theirs).unwrap().project;
        scheduler::schedule(&mut p).unwrap();
        let new = crate::save::new_file(&p, now).unwrap().0;
        // Not the summary above it, which is scheduled by hand and starts as early.
        assert_eq!(marked(&theirs), ["Before one"]);
        assert_eq!(marked(&new), ["Before one"]);
        // With a later project there are more, one of them scheduled by hand.
        p.properties.start = "2026-01-09T08:00:00".parse().unwrap();
        let later = crate::save::proven(&new, &p, now).unwrap().0;
        assert_eq!(marked(&later), ["By hand early", "Waits one", "Before one", "Not held one"]);
        // A project that starts as early as the task has nothing to tell of.
        p.properties.start = p.tasks.iter().find(|t| t.name == "Before one").unwrap().calc.start;
        let moved = crate::save::proven(&new, &p, now).unwrap().0;
        assert_eq!(marked(&moved), [""; 0]);
    }

    /// Every record that Microsoft Project wrote for the test plans is what this program would write for the same
    /// task. This is what the places and the meaning of all that is written were found and are proven by.
    #[test]
    fn records_say_what_microsoft_project_says() {
        let own = std::env::var("MPP_PLANS").is_err();
        let folder =
            std::env::var("MPP_PLANS").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp").into());
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|f| f.extension().is_some_and(|e| e == "mpp"))
            .collect();
        files.sort();
        let mut wrong: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        let mut right = 0;
        for f in files {
            let name = f.file_stem().unwrap().to_string_lossy()[4..].to_owned();
            let bytes = std::fs::read(&f).unwrap();
            let mut p = crate::from_mpp(&bytes).unwrap().project;
            scheduler::schedule(&mut p).unwrap();
            let file = Package::open(&bytes).unwrap();
            let ids = calendar_ids(&file);
            let (plan, mut tables) = (Plan::new(&p, &ids).unwrap(), Tables::read(&file).unwrap());
            for (key, value) in settings::values(&p).into_iter().chain([settings::mask(&p, &file)]) {
                match file.property(key) == value {
                    true => right += 1,
                    false => wrong.entry(format!("setting {key:x}")).or_default().push(format!("{name}/: {value:?} there {:?}", file.property(key))),
                }
            }
            let mut look = |what: &str, puts: Vec<Put>, table: &mut Table, fields: &Fields, row, uid, task: &str| {
                for put in puts {
                    let found = put.there(table, fields, row, uid).unwrap();
                    if put.stands(table, fields, row, uid).unwrap() || baselines::same_spread(&put, &found) {
                        right += 1;
                        continue;
                    }
                    let key = match &put {
                        Put::Field(f, _) => format!("{what} field {f:x}"),
                        Put::Bits(f, b, _) => format!("{what} bits {f:x} {b:x}"),
                        Put::Mark(h, at, b, _) => format!("{what} mark {h:?} {at} {b:x}"),
                        Put::Beside(f, _) => format!("{what} beside {f:x}"),
                    };
                    wrong.entry(key).or_default().push(format!("{name}/{task}: {put:?} there {found:?}"));
                }
            };
            let choices = match p.properties.custom_fields.iter().any(|f| !f.list.is_empty()) {
                true => custom::Fields::read(&file).unwrap().choices(&p),
                false => custom::Choices::default(),
            };
            let all = |owner, values: &core_model::CustomValues| -> Vec<Put> {
                let formulas = custom::worked_out(&p);
                let of = |key| choices.puts(owner, key, values.get(&key).filter(|_| !formulas.contains(&(owner, key))));
                core_model::FieldKey::all().flat_map(|key| of(key).unwrap()).collect()
            };
            for (i, t) in p.tasks.iter().enumerate() {
                let row = tables.row(t.uid).unwrap();
                let kind = if t.calc.summary {
                    "summary"
                } else if is_plain(t) && t.percent_complete == 0.0 && t.actual_start.is_none() {
                    "task"
                } else {
                    "busy task"
                };
                look(kind, plan.task(i).unwrap(), &mut tables.tasks, &tables.task, row, t.uid, &t.name);
                if !t.calc.summary {
                    look(kind, plan.measured(i), &mut tables.tasks, &tables.task, row, t.uid, &t.name);
                }
                look("custom", all(FieldOwner::Task, &t.custom), &mut tables.tasks, &tables.task, row, t.uid, &t.name);
                if t.physical_percent.is_some() {
                    look("physical", plan.physical(i), &mut tables.tasks, &tables.task, row, t.uid, &t.name);
                }
                if let Some(at) = tables.nobody.get(&t.uid).copied().filter(|_| !t.calc.summary && !plan.staffed.contains(&t.uid)) {
                    let number = u32_at(&tables.work.rows[at].data, 0).unwrap();
                    let what = if kind == "task" { "nobody" } else { "busy nobody" };
                    look(what, plan.nobody(i), &mut tables.work, &tables.assignment, at, number, &t.name);
                }
            }
            for (j, r) in p.resources.iter().enumerate() {
                let row = tables.person[&r.uid];
                let units = tables.rate_units(row);
                look("resource", plan.resource(j, units), &mut tables.resources, &tables.resource, row, r.uid, &r.name);
                look("person's custom", all(FieldOwner::Resource, &r.custom), &mut tables.resources, &tables.resource, row, r.uid, &r.name);
            }
            for (k, a) in p.assignments.iter().enumerate() {
                let row = tables.does[&a.uid];
                let says = plan.assignment(k).unwrap();
                let (t, r) = (p.task(a.task_uid).unwrap(), p.resource(a.resource_uid).unwrap());
                let on = format!("{} ({})", t.name, r.name);
                let busy = if t.calc.summary { "phase" } else if t.percent_complete > 0.0 { "begun" } else { "work" };
                for (what, puts) in [("", says.work), (" cost", says.cost), (" marks", says.marks)] {
                    let what = format!("{busy} of {:?}{what}", r.kind);
                    look(&what, puts, &mut tables.work, &tables.assignment, row, a.uid, &on);
                }
            }
            let says = baselines::Baselines::new(&plan);
            let numbers: std::collections::BTreeSet<u8> = p.tasks.iter().flat_map(|t| &t.baselines).map(|b| b.number).collect();
            for n in numbers {
                for (i, t) in p.tasks.iter().enumerate().filter(|(_, t)| t.baseline(n).is_some()) {
                    let (row, at) = (tables.row(t.uid).unwrap(), format!("{}:{n}", t.name));
                    look("baseline of task", says.task(i, n).unwrap(), &mut tables.tasks, &tables.task, row, t.uid, &at);
                    if let Some(k) = tables.nobody.get(&t.uid).copied().filter(|_| !plan.staffed.contains(&t.uid)) {
                        let number = u32_at(&tables.work.rows[k].data, 0).unwrap();
                        look("baseline of nobody", says.nobody(i, n), &mut tables.work, &tables.assignment, k, number, &at);
                    }
                }
                for (k, a) in p.assignments.iter().enumerate().filter(|(_, a)| a.baselines.iter().any(|b| b.number == n)) {
                    let at = format!("{} ({}):{n}", p.task(a.task_uid).unwrap().name, p.resource(a.resource_uid).unwrap().name);
                    look("baseline of work", says.work(k, n), &mut tables.work, &tables.assignment, tables.does[&a.uid], a.uid, &at);
                }
                for (j, r) in p.resources.iter().enumerate() {
                    if p.assignments.iter().any(|a| a.resource_uid == r.uid && a.baselines.iter().any(|b| b.number == n)) {
                        let at = format!("{}:{n}", r.name);
                        let row = tables.person[&r.uid];
                        look("baseline of resource", says.resource(j, n), &mut tables.resources, &tables.resource, row, r.uid, &at);
                    }
                }
                let row = tables.row(0).unwrap();
                look("baseline of plan", says.whole(n).unwrap(), &mut tables.tasks, &tables.task, row, 0, &format!("{n}"));
            }
            let row = tables.row(0).unwrap();
            look("plan", plan.whole().unwrap(), &mut tables.tasks, &tables.task, row, 0, "-");
            for f in p.properties.custom_fields.iter().filter(|f| f.rollup.is_some()) {
                let says = custom::value(f.owner, f.key, scheduler::formula::whole(&p, f).as_ref()).unwrap();
                look("custom of plan", says, &mut tables.tasks, &tables.task, row, 0, &f.key.label());
            }
        }
        let mut left = vec![];
        let mut needed = HashSet::new();
        for (key, list) in &wrong {
            for at in list {
                match EXPLAINED.iter().find(|(k, place)| key.starts_with(k) && at.starts_with(place)) {
                    Some(why) => _ = needed.insert(why),
                    None => left.push(format!("{key}: {at}")),
                }
            }
        }
        println!("{right} values as Microsoft Project wrote them");
        // With MPP_LIST=begun, all that is different and explained for those.
        if let Ok(which) = std::env::var("MPP_LIST") {
            for (key, list) in wrong.iter().filter(|(k, _)| k.contains(&which)) {
                list.iter().for_each(|at| println!("{key}: {at}"));
            }
        }
        assert!(left.is_empty(), "{} others\n{}", left.len(), left.join("\n"));
        assert!(!own || right > 470_000, "only {right}");
        let idle: Vec<_> = EXPLAINED.iter().filter(|e| !needed.contains(e)).collect();
        assert!(!own || idle.is_empty(), "nothing to explain: {idle:?}");
    }
}
