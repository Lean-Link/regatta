//! From what is in the file to an `Exchange`.

use crate::container::Container;
use crate::tables::{Extras, Planned, Stretch};
use crate::{rtf, tables, MppError};
use chrono::{NaiveDate, NaiveDateTime, TimeDelta};
use core_model::resource::Accrual;
use core_model::{
    custom, project::Properties, Assignment, AssignmentBaseline, Baseline, Calendar, ConstraintType, CostRate, CustomValue,
    CustomValues, DayHours, Dependency, Duration, FieldKey, FieldOwner, FieldKind, Lag, LagKind, LinkType, OutsideLink, Project, Resource,
    ResourceKind, Shift, Task, TaskMode, TaskType, TimeSettings, TimeUnit, Uid, WorkWeek,
};
use exchange::{AssignmentRow, Exchange, Imported, Listed, On, Repeats, ResourceRow, TaskRow};
use mpp_reader as mr;
use scheduler::WorkTime;
use std::collections::HashMap;

/// The first bytes of a compound file.
/// How a file in Microsoft's container begins.
pub const COMPOUND: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

pub fn plan(bytes: &[u8]) -> Result<Imported, MppError> {
    if !bytes.starts_with(&COMPOUND) {
        return Err(MppError::NotAnMpp);
    }
    let mut c = Container::open(bytes)?;
    if c.is_protected() {
        return Err(MppError::Protected);
    }
    c.drop_leftovers();
    let (blank_tasks, blank_resources) = (c.turn_empty_rows("TBkndTask"), c.turn_empty_rows("TBkndRsc"));
    let extras = tables::read(&mut c);
    let mut file = mr::read(&c.into_bytes()).map_err(refusal)?.project;
    // Rows that stand for tasks of other plans are no tasks here, but they say when those tasks are.
    let outside: Vec<mr::Task>;
    (outside, file.tasks) = file.tasks.into_iter().partition(|t| extras.elsewhere.outside.contains_key(&t.id.0.into()));
    file.tasks.retain(|t| t.outline_level != Some(0) && !blank_tasks.contains(&t.id.0.into()));
    file.tasks.sort_by_key(|t| t.display_id.unwrap_or(i32::MAX));
    file.resources.retain(|r| r.id.0 != 0 && !blank_resources.contains(&r.id.0.into()));
    file.resources.sort_by_key(|r| r.display_id.unwrap_or(i32::MAX));
    let highest = extras.highest_task;
    let mut out = exchange(&file, &outside, extras).into_project()?;
    // A new task must not get the number of a row that the plan here does not have.
    out.project.keep_uids_above(highest);
    Ok(out)
}

fn refusal(e: mr::ReadError) -> MppError {
    match e {
        mr::ReadError::NotAContainer => MppError::NotAnMpp,
        mr::ReadError::PasswordProtected => MppError::Protected,
        // "MSProject.MPP9", "MSProject.MPP12": 2000 to 2007. The numbers after 14 never came.
        mr::ReadError::UnsupportedFormat { identity: Some(i) } if i.to_uppercase().contains("MPP") => MppError::TooOld,
        mr::ReadError::UnsupportedFormat { .. } => MppError::Unknown,
        mr::ReadError::Malformed { message, .. } => MppError::Damaged(message),
        other => MppError::Damaged(other.to_string()),
    }
}

fn uid(id: i32) -> Option<Uid> {
    Uid::try_from(id).ok()
}

fn when(d: Option<mr::DateTime>) -> Option<NaiveDateTime> {
    let d = d?;
    NaiveDate::from_ymd_opt(d.year, d.month.into(), d.day.into())?.and_hms_opt(d.hour.into(), d.minute.into(), d.second.into())
}

fn whole(minutes: f64) -> i64 {
    // Nothing in a plan lasts longer than two million years.
    if minutes.is_finite() { minutes.clamp(-1.0e12, 1.0e12).round() as i64 } else { 0 }
}
fn work(w: Option<mr::Work>) -> i64 {
    w.map_or(0, |w| whole(w.as_minutes()))
}
fn money(c: Option<mr::Cost>) -> f64 {
    c.map(|c| c.as_major_units()).filter(|c| c.is_finite()).unwrap_or(0.0)
}
fn note(n: &Option<mr::Notes>) -> String {
    n.as_ref().map(|n| n.text.clone().unwrap_or_else(|| rtf::plain(&n.raw))).unwrap_or_default()
}

fn unit(u: mr::Unit) -> TimeUnit {
    match u.base {
        mr::BaseUnit::Minutes => TimeUnit::Minute,
        mr::BaseUnit::Hours => TimeUnit::Hour,
        mr::BaseUnit::Weeks => TimeUnit::Week,
        mr::BaseUnit::Months => TimeUnit::Month,
        _ => TimeUnit::Day,
    }
}

fn duration(d: mr::Duration) -> Duration {
    Duration { minutes: whole(d.as_minutes()), elapsed: d.unit.elapsed, unit: unit(d.unit), estimated: d.estimated }
}

fn accrual(a: Option<mr::Accrual>) -> Accrual {
    match a {
        Some(mr::Accrual::Start) => Accrual::Start,
        Some(mr::Accrual::End) => Accrual::End,
        _ => Accrual::Prorated,
    }
}

/// The value of a field the library has no name for.
fn numbered(e: &mr::Extended, id: u32) -> Option<&mr::Value> {
    e.get(&mr::FieldKey::Native { format: mr::FormatId::Mpp14, id })
}
fn number_of(e: &mr::Extended, id: u32) -> Option<f64> {
    use mr::Value::*;
    match numbered(e, id)? {
        Integer(n) => Some(*n as f64),
        Number(n) => Some(*n),
        Duration(d) => Some(d.as_minutes()),
        Work(w) => Some(w.as_minutes()),
        Cost(c) => Some(c.as_major_units()),
        Binary(b) if b.len() == 8 => Some(f64::from_le_bytes(b[..].try_into().ok()?)),
        Binary(b) if b.len() <= 4 => Some(f64::from(b.iter().rev().fold(0u32, |n, b| n << 8 | u32::from(*b)))),
        _ => None,
    }
    .filter(|n| n.is_finite())
}
fn date_of(e: &mr::Extended, id: u32) -> Option<NaiveDateTime> {
    match numbered(e, id)? {
        mr::Value::Date(d) => when(Some(*d)),
        _ => None,
    }
}

const TASK: u32 = 0x0b40_0000;
const ASSIGNMENT: u32 = 0x0f40_0000;

/// The numbers of a task's baselines: start, finish, duration, work and cost.
fn task_baseline(n: u32) -> [u32; 5] {
    if n == 0 {
        return [0x2b, 0x2c, 0x1b, 0x01, 0x06];
    }
    // Eleven apart, with a gap of seven between the fifth and the sixth.
    let first = 0x1e2 + 11 * (n - 1) + if n > 5 { 7 } else { 0 };
    [first, first + 1, first + 5, first + 3, first + 2]
}
/// The same of an assignment, which has no duration.
fn assignment_baseline(n: u32) -> [u32; 4] {
    if n == 0 {
        return [0x92, 0x93, 0x10, 0x20];
    }
    let first = 0x121 + 9 * (n - 1);
    [first + 6, first + 7, first, first + 1]
}

fn custom_values(e: &mr::Extended, picked: Option<&Vec<(FieldKey, Option<CustomValue>)>>) -> CustomValues {
    let mut values = CustomValues::new();
    for (key, value) in e.iter() {
        let mr::FieldKey::Shared(slot) = key else { continue };
        let kind = match slot.kind {
            mr::CustomKind::Text => FieldKind::Text,
            mr::CustomKind::Number => FieldKind::Number,
            mr::CustomKind::Cost => FieldKind::Cost,
            mr::CustomKind::Duration => FieldKind::Duration,
            mr::CustomKind::Start => FieldKind::Start,
            mr::CustomKind::Finish => FieldKind::Finish,
            mr::CustomKind::Date => FieldKind::Date,
            mr::CustomKind::Flag => FieldKind::Flag,
            _ => continue,
        };
        let Some(key) = u8::try_from(slot.index).ok().and_then(|n| FieldKey::new(kind, n)) else { continue };
        let value = match (kind, value) {
            (FieldKind::Text, mr::Value::Text(t)) => Some(CustomValue::Text(t.clone())),
            (FieldKind::Number, mr::Value::Number(n)) => Some(*n).filter(|n| n.is_finite()).map(CustomValue::Number),
            (FieldKind::Cost, mr::Value::Cost(c)) => Some(CustomValue::Number(money(Some(*c)))),
            (FieldKind::Duration, mr::Value::Duration(d)) => Some(CustomValue::Duration(duration(*d))),
            (FieldKind::Flag, mr::Value::Flag(on)) => Some(CustomValue::Flag(*on)),
            (FieldKind::Start | FieldKind::Finish | FieldKind::Date, mr::Value::Date(d)) => when(Some(*d)).map(CustomValue::Date),
            _ => None,
        };
        custom::put(&mut values, key, value);
    }
    for (key, value) in picked.into_iter().flatten() {
        custom::put(&mut values, *key, value.clone());
    }
    values
}

/// Monday is the first day of a week here, and Sunday in the file.
fn week_day(d: mr::Weekday) -> usize {
    (mr::Weekday::WEEK.iter().position(|w| *w == d).unwrap_or(0) + 6) % 7
}

fn hours(working: bool, periods: &[mr::WorkPeriod]) -> DayHours {
    if !working {
        return vec![];
    }
    let shifts: Vec<Shift> = periods
        .iter()
        .map(|p| {
            let from = u32::from(p.from.hour) * 60 + u32::from(p.from.minute);
            Shift::new(from, (i64::from(from) + whole(p.duration.as_minutes())).clamp(0, 1440) as u32)
        })
        .collect();
    if shifts.is_empty() {
        vec![Shift::hours(8, 12), Shift::hours(13, 17)]
    } else {
        Calendar::normalize_shifts(&shifts)
    }
}

/// `usual` is what a base calendar has on a day that it does not mention.
fn week(days: &[mr::CalendarDay], usual: Option<&[Option<DayHours>; 7]>) -> [Option<DayHours>; 7] {
    let mut week = usual.cloned().unwrap_or_default();
    for d in days.iter().filter(|d| !d.inherited) {
        week[week_day(d.weekday)] = Some(hours(d.working, &d.periods));
    }
    week
}

fn calendar(c: &mr::Calendar, file: &mr::ProjectFile, usual: &[Option<DayHours>; 7], notes: &mut Vec<String>) -> Option<Calendar> {
    let own = || c.resource.and_then(|r| file.resource(r)).and_then(|r| r.name.clone());
    let name = c.name.clone().filter(|n| !n.is_empty()).or_else(own).unwrap_or_default();
    let mut all = vec![];
    for x in &c.exceptions {
        let (Some(from), Some(to)) = (when(Some(x.from)), when(Some(x.to))) else { continue };
        let day = |d: &mr::Weekday| week_day(*d) as u8;
        let nth = |ordinal: u8, weekday| On::Nth { nth: ordinal.into(), days: vec![day(weekday)] };
        let repeats = match &x.recurrence {
            None => Repeats::Daily,
            Some(mr::Recurrence::Daily { frequency }) => Repeats::EveryDays(*frequency),
            Some(mr::Recurrence::Weekly { frequency, weekdays }) => {
                let mut days: Vec<u8> = weekdays.iter().map(day).collect();
                days.sort_unstable();
                Repeats::Weekly { days, every: *frequency }
            }
            Some(mr::Recurrence::MonthlyDay { frequency, day }) => {
                Repeats::Monthly { every: *frequency, on: On::Day((*day).into()) }
            }
            Some(mr::Recurrence::MonthlyPosition { frequency, ordinal, weekday }) => {
                Repeats::Monthly { every: *frequency, on: nth(*ordinal, weekday) }
            }
            Some(mr::Recurrence::YearlyDay { month, day }) => {
                Repeats::Yearly { month: (*month).into(), on: On::Day((*day).into()) }
            }
            Some(mr::Recurrence::YearlyPosition { month, ordinal, weekday }) => {
                Repeats::Yearly { month: (*month).into(), on: nth(*ordinal, weekday) }
            }
            Some(_) => Repeats::Unknown,
        };
        let title = x.name.clone().unwrap_or_default();
        all.push(exchange::Except { name: title, from: from.date(), to: to.date(), shifts: hours(x.working, &x.periods), repeats });
    }
    let exceptions = exchange::exceptions(&name, &all, notes).concat();
    let work_weeks = c.work_weeks.iter().filter_map(|w| {
        let (from, to) = (when(Some(w.from))?.date(), when(Some(w.to))?.date());
        Some(WorkWeek { name: w.name.clone().unwrap_or_default(), from, to: to.max(from), week: week(&w.week, None) })
    });
    let base_uid = c.base.filter(|b| *b != c.id).and_then(|b| uid(b.0));
    Some(Calendar {
        uid: uid(c.id.0)?,
        base_uid,
        week: week(&c.week, base_uid.is_none().then_some(usual)),
        exceptions,
        work_weeks: work_weeks.collect(),
        name,
    })
}

/// What a task waits for.
#[derive(Default)]
struct Waits {
    predecessors: Vec<Dependency>,
    /// Tasks of other plans.
    outside: Vec<OutsideLink>,
    /// The predecessors whose lag is a percentage on the clock.
    clock_percent: Vec<Uid>,
}
type Links = HashMap<i32, Waits>;

/// The whole WBS code of each task that has one unlike its outline number. The file has only the part of its
/// own of each; the rest is its summary task's code, and the mask says what stands between them.
///
/// Microsoft Project ends a code at 255 letters. Without an end, long parts of tasks many levels deep would fill
/// the memory.
fn wbs_codes(tasks: impl Iterator<Item = (i32, usize)>, x: &Extras) -> HashMap<i32, String> {
    let mask = x.wbs_mask.clone().unwrap_or_default();
    let (mut above, mut out): (Vec<(u32, String, String)>, _) = (vec![], HashMap::new());
    for (id, level) in tasks {
        let level = level.max(1).min(above.len() + 1);
        let place = above.get(level - 1).map_or(1, |a| a.0 + 1);
        above.truncate(level - 1);
        let (number, code) = match above.last() {
            Some((_, number, code)) => {
                let between = mask.levels.get(level - 2).or(mask.levels.last()).map_or(".", |l| l.separator.as_str());
                (format!("{number}.{place}"), format!("{code}{between}"))
            }
            None => (place.to_string(), mask.prefix.clone()),
        };
        let part = x.wbs_parts.get(&id.into()).filter(|p| !p.is_empty()).cloned();
        let code = code + &part.unwrap_or_else(|| place.to_string());
        let [number, code] = [number, code].map(|c| if c.len() > 255 { c.chars().take(255).collect() } else { c });
        if code != number {
            out.insert(id, code.clone());
        }
        above.push((place, number, code));
    }
    out
}

fn dependency(r: &mr::Relation) -> Option<Dependency> {
    let kind = match r.kind {
        mr::RelationKind::FinishToFinish => LinkType::Ff,
        mr::RelationKind::StartToFinish => LinkType::Sf,
        mr::RelationKind::StartToStart => LinkType::Ss,
        _ => LinkType::Fs,
    };
    let lag = match r.lag.unit.base {
        mr::BaseUnit::Percent => Lag::percent(r.lag.raw.clamp(-1_000_000, 1_000_000)),
        _ => {
            let kind = if r.lag.unit.elapsed { LagKind::Elapsed } else { LagKind::Working };
            Lag { value: whole(r.lag.as_minutes()), kind, unit: unit(r.lag.unit) }
        }
    };
    Some(Dependency { predecessor: uid(r.from.0)?, kind, lag })
}

fn task(t: &mr::Task, x: &Extras, time: &TimeSettings, links: &mut Links, codes: &mut HashMap<i32, String>) -> Option<TaskRow> {
    let id = i64::from(t.id.0);
    let mut out = Task::new(uid(t.id.0)?, t.name.as_deref().unwrap_or_default(), Duration::working(time.minutes_per_day));
    if let Some(d) = t.duration {
        out.duration = Duration { minutes: whole(d.as_minutes()).max(0), ..duration(d) };
    }
    out.outline_level = t.outline_level.unwrap_or(1).into();
    out.active = t.active != Some(false);
    if t.scheduling == Some(mr::Scheduling::Manual) {
        out.mode = TaskMode::Manual;
    }
    out.task_type = match t.task_type {
        Some(mr::TaskType::FixedDuration) => TaskType::FixedDuration,
        Some(mr::TaskType::FixedWork) => TaskType::FixedWork,
        _ => TaskType::FixedUnits,
    };
    out.effort_driven = t.effort_driven == Some(true);
    out.milestone = t.milestone == Some(true);
    out.priority = t.priority.as_ref().map_or(500, |p| p.raw.max(0) as u32);
    out.fixed_cost = money(t.fixed_cost);
    out.fixed_cost_accrual = accrual(t.fixed_cost_accrual);
    out.percent_complete = t.percent_complete.map_or(0.0, |p| p.as_f64());
    // The dates typed for a task scheduled by hand are its dates, in every file seen; Microsoft Project's
    // XML repeats them for every task.
    out.manual_start = when(t.start);
    out.manual_finish = when(t.finish);
    out.actual_start = when(t.actual_start);
    out.actual_finish = when(t.actual_finish);
    if let Some(c) = &t.constraint {
        out.constraint = match c.kind {
            mr::ConstraintKind::AsLateAsPossible => ConstraintType::Alap,
            mr::ConstraintKind::MustStartOn | mr::ConstraintKind::StartOn => ConstraintType::Mso,
            mr::ConstraintKind::MustFinishOn | mr::ConstraintKind::FinishOn => ConstraintType::Mfo,
            mr::ConstraintKind::StartNoEarlierThan => ConstraintType::Snet,
            mr::ConstraintKind::StartNoLaterThan => ConstraintType::Snlt,
            mr::ConstraintKind::FinishNoEarlierThan => ConstraintType::Fnet,
            mr::ConstraintKind::FinishNoLaterThan => ConstraintType::Fnlt,
            _ => ConstraintType::Asap,
        };
        out.constraint_date = when(c.date);
    }
    out.calendar_uid = t.calendar.and_then(|c| uid(c.0));
    out.deadline = when(t.deadline);
    out.leveling_delay = t.leveling_delay.map_or(0, |d| d.raw / 10);
    out.ignore_resource_calendar = x.ignores_people.contains(&id);
    out.notes = note(&t.notes);
    let hyperlink = x.hyperlinks.get(&id);
    out.hyperlink = hyperlink.map(|h| h.address().to_string()).unwrap_or_default();
    if x.measured.contains(&id) {
        out.physical_percent = Some(number_of(&t.extended, TASK | 0x45f).unwrap_or(0.0));
    }
    out.wbs = codes.remove(&t.id.0).or_else(|| x.wbs_typed.get(&id).filter(|c| !c.is_empty()).cloned());
    out.collapsed = x.collapsed.contains(&id);
    let waits = links.remove(&t.id.0).unwrap_or_default();
    (out.predecessors, out.outside) = (waits.predecessors, waits.outside);
    let inserted = x.elsewhere.inserted.get(&id);
    for number in 0..=10u8 {
        let [start, finish, length, work, cost] = task_baseline(number.into()).map(|n| TASK | n);
        if let (Some(start), Some(finish)) = (date_of(&t.extended, start), date_of(&t.extended, finish)) {
            let minutes = |id| whole(number_of(&t.extended, id).unwrap_or(0.0));
            let cost = number_of(&t.extended, cost).unwrap_or(0.0);
            out.baselines.push(Baseline { number, start, finish, duration: minutes(length), work: minutes(work), cost });
        }
    }
    out.custom = custom_values(&t.extended, x.picked.get(&(FieldOwner::Task, t.id.0.into())));
    Some(TaskRow {
        task: out,
        start: when(t.start),
        finish: when(t.finish),
        stop: date_of(&t.extended, TASK | 0x64),
        resume: date_of(&t.extended, TASK | 0x63),
        no_work: t.work.is_some_and(|w| w.raw == 0.0),
        inserted: inserted.is_some(),
        inserted_path: inserted.cloned().flatten(),
        clock_percent: waits.clock_percent,
        recurring: x.recurring.contains(&id),
        partial_hyperlink: hyperlink.is_some_and(|h| h.partial()),
        contact: x.contacts.contains(&id),
        words_for_dates: x.words_for_dates.contains(&id),
    })
}

fn resource(r: &mr::Resource, x: &Extras) -> Option<ResourceRow> {
    let (id, name) = (i64::from(r.id.0), r.name.as_deref().unwrap_or_default());
    let kind = match r.kind {
        Some(mr::ResourceKind::Cost) => ResourceKind::Cost,
        _ if x.cost_resources.contains(&id) => ResourceKind::Cost,
        Some(mr::ResourceKind::Material) => ResourceKind::Material,
        _ => ResourceKind::Work,
    };
    let mut out = Resource::new(uid(r.id.0)?, name, kind);
    out.initials = r.initials.clone().unwrap_or_default();
    out.group = r.group.clone().unwrap_or_default();
    out.code = r.code.clone().unwrap_or_default();
    out.email = r.email.clone().unwrap_or_default();
    out.material_label = r.material_label.clone().unwrap_or_default();
    out.max_units = r.max_units.map(|u| u.as_fraction()).filter(|u| u.is_finite() && *u >= 0.0).unwrap_or(1.0);
    out.accrue_at = accrual(r.accrue_at);
    out.calendar_uid = r.calendar.and_then(|c| uid(c.0));
    out.notes = note(&r.notes);
    let amount = |x: Option<mr::Rate>| x.map(|x| x.amount()).filter(|x| x.is_finite()).unwrap_or(0.0);
    out.rate_tables = Default::default();
    for table in &r.rate_tables {
        let n = match table.id {
            mr::CostRateTableId::A => 0,
            mr::CostRateTableId::B => 1,
            mr::CostRateTableId::C => 2,
            mr::CostRateTableId::D => 3,
            mr::CostRateTableId::E => 4,
            _ => continue,
        };
        out.rate_tables[n].extend(table.rates.iter().map(|x| CostRate {
            from: when(x.from),
            standard: amount(x.standard_rate),
            overtime: amount(x.overtime_rate),
            per_use: money(x.cost_per_use),
        }));
    }
    out.custom = custom_values(&r.extended, x.picked.get(&(FieldOwner::Resource, r.id.0.into())));
    // The library knows some of a resource's flags, and not all.
    for (n, on) in (1..).zip(x.resource_flags.get(&id).copied().unwrap_or_default()) {
        if let Some(key) = FieldKey::new(FieldKind::Flag, n) {
            custom::put(&mut out.custom, key, Some(CustomValue::Flag(on)));
        }
    }
    let most = x.changing.get(&id);
    if let Some(most) = most {
        out.max_units = *most;
    }
    let rate =
        CostRate { from: None, standard: amount(r.standard_rate), overtime: amount(r.overtime_rate), per_use: money(r.cost_per_use) };
    Some(ResourceRow { resource: out, rate, changing: most.is_some(), budget: x.budget_resources.contains(&id), hyperlink: x.resource_hyperlinks.contains(&id) })
}

/// When somebody works on a task, to turn the file's working minutes into dates.
struct Clock<'a> {
    calendars: &'a [Calendar],
    of_plan: Option<Uid>,
    known: HashMap<Uid, Option<WorkTime>>,
}

impl Clock<'_> {
    fn time(&mut self, calendar: Option<Uid>) -> Option<WorkTime> {
        let uid = calendar?;
        self.known.entry(uid).or_insert_with(|| WorkTime::new(self.calendars, uid)).clone()
    }

    fn of(&mut self, t: &Task, r: Option<&Resource>) -> Option<WorkTime> {
        let person = r.filter(|r| r.kind == ResourceKind::Work).and_then(|r| r.calendar_uid);
        let own = self.time(person).or_else(|| self.time(self.of_plan));
        match self.time(t.calendar_uid) {
            None => own,
            Some(time) if t.ignore_resource_calendar || person.is_none() => Some(time),
            Some(time) => own.and_then(|own| time.clone().intersect(&own)).or(Some(time)),
        }
    }
}

/// The stretches of an assignment as dates.
fn days(p: &Planned, t: &Task, time: Option<&WorkTime>) -> (Vec<Listed>, Vec<(NaiveDateTime, NaiveDateTime)>) {
    let listed = |from: Option<NaiveDateTime>, parts: &[Stretch]| -> Vec<Listed> {
        let Some(from) = from else { return vec![] };
        let at = |minutes: i64, begins: bool| match time.filter(|_| !t.duration.elapsed) {
            // The first begins with the work itself, also when nobody works at that moment.
            Some(_) if begins && minutes == 0 => from,
            Some(time) if begins => time.next_work(time.add_working_duration(from, minutes)),
            Some(time) => time.add_working_duration(from, minutes),
            None => from.checked_add_signed(TimeDelta::minutes(minutes)).unwrap_or(from),
        };
        parts.iter().map(|s| (at(s.from, true), at(s.to, false), s.work)).filter(|(from, to, _)| to > from).collect()
    };
    let mut out = listed(p.start, &p.done);
    let again = p.resume.or(p.start);
    out.extend(listed(again, &p.left));
    let waits: Vec<Stretch> = p.waits.iter().map(|&(from, to)| Stretch { from, to, work: 0 }).collect();
    (out, listed(again, &waits).into_iter().map(|(from, to, _)| (from, to)).collect())
}

fn exchange(file: &mr::ProjectFile, outside: &[mr::Task], x: Extras) -> Exchange {
    let mut notes = vec![];
    let p = &file.properties;
    let positive = |v: Option<f64>, usual: i64| v.map(whole).filter(|v| *v > 0).unwrap_or(usual);
    let time = TimeSettings {
        minutes_per_day: positive(p.minutes_per_day, 480),
        minutes_per_week: positive(p.minutes_per_week, 2400),
        days_per_month: positive(p.days_per_month, 20),
    };
    // Calendars without a name whose person is not in the plan are left over from people taken out of it.
    let lives = |c: &&mr::Calendar| {
        c.name.as_ref().is_some_and(|n| !n.is_empty()) || c.resource.is_some_and(|r| file.resource(r).is_some())
    };
    let calendars: Vec<Calendar> = file.calendars.iter().filter(lives).filter_map(|c| calendar(c, file, &x.usual_week, &mut notes)).collect();
    let mut links = Links::new();
    for r in &file.relations {
        let of = links.entry(r.to.0).or_default();
        let Some(d) = dependency(r) else { continue };
        let other = || {
            let (path, id) = x.elsewhere.outside.get(&r.from.0.into())?.clone()?;
            let t = outside.iter().find(|t| t.id == r.from)?;
            let (name, start, finish) = (t.name.clone().unwrap_or_default(), when(t.start)?, when(t.finish)?);
            Some(OutsideLink { path, id, name, kind: d.kind, lag: d.lag, start, finish })
        };
        match other() {
            Some(link) => of.outside.push(link),
            // A link to nothing, which the shared rules drop with a note.
            _ => {
                if r.lag.unit.base == mr::BaseUnit::Percent && r.lag.unit.elapsed {
                    of.clock_percent.push(d.predecessor);
                }
                of.predecessors.push(d);
            }
        }
    }
    let mut codes = wbs_codes(file.tasks.iter().map(|t| (t.id.0, t.outline_level.unwrap_or(1).into())), &x);
    let tasks: Vec<TaskRow> = file.tasks.iter().filter_map(|t| task(t, &x, &time, &mut links, &mut codes)).collect();
    let resources: Vec<ResourceRow> = file.resources.iter().filter_map(|r| resource(r, &x)).collect();
    let calendar_uid = p.calendar.and_then(|c| uid(c.0));

    let custom_fields = exchange::custom::custom_fields(x.described, &mut notes);
    notes.extend(x.notes);
    notes.extend(exchange::no_outline_codes(x.outline_codes));

    let mut clock = Clock { calendars: &calendars, of_plan: calendar_uid, known: HashMap::new() };
    let task_of: HashMap<i64, &Task> = tasks.iter().map(|t| (t.task.uid.into(), &t.task)).collect();
    let resource_of: HashMap<i64, &Resource> = resources.iter().map(|r| (r.resource.uid.into(), &r.resource)).collect();
    let given: HashMap<i64, &mr::Assignment> = file.assignments.iter().map(|a| (a.id.0.into(), a)).collect();
    let mut assignments = vec![];
    for p in &x.assignments {
        let (Some(id), Some(t)) = (Uid::try_from(p.uid).ok(), task_of.get(&p.task)) else { continue };
        let who = resource_of.get(&p.resource).copied();
        let mut a = Assignment::new(id, t.uid, 0, 1.0);
        a.work = whole(p.work);
        if let Some(g) = given.get(&p.uid) {
            // For a cost the file keeps the amount here.
            a.units = g.units.filter(|_| who.is_none_or(|r| r.kind != ResourceKind::Cost)).map_or(1.0, |u| u.as_fraction());
            a.work = work(g.work);
            a.overtime_work = work(g.overtime_work);
            a.rate_table = match g.rate_table {
                Some(mr::CostRateTableId::B) => 1,
                Some(mr::CostRateTableId::C) => 2,
                Some(mr::CostRateTableId::D) => 3,
                Some(mr::CostRateTableId::E) => 4,
                _ => 0,
            };
            a.leveling_delay = g.leveling_delay.map_or(0, |d| d.raw / 10);
            a.cost = money(g.cost);
            a.delay = g.delay.map_or(0, |d| d.raw / 10);
            for number in 0..=10u8 {
                let [start, finish, work, cost] = assignment_baseline(number.into()).map(|n| ASSIGNMENT | n);
                if let (Some(start), Some(finish)) = (date_of(&g.extended, start), date_of(&g.extended, finish)) {
                    let work = whole(number_of(&g.extended, work).unwrap_or(0.0));
                    let cost = number_of(&g.extended, cost).unwrap_or(0.0);
                    a.baselines.push(AssignmentBaseline { number, work, cost, start, finish });
                }
            }
        }
        let (days, leveled) = days(p, t, clock.of(t, who).as_ref());
        // How a material or a cost is spread is no work contour.
        let contour = if who.is_none_or(Resource::is_work) { p.contour } else { 0 };
        assignments.push(AssignmentRow { assignment: a, resource_uid: who.map(|r| r.uid), contour, days, leveled, by_time: p.by_time, notes: p.notes });
    }

    let earliest = tasks.iter().filter_map(|t| t.start).min();
    let start = when(p.start).or(earliest).unwrap_or_default();
    // The title that Microsoft Project shows; the one of the document only repeats it.
    let title = Some(x.name.trim()).filter(|t| !t.is_empty()).or(p.title.as_deref()).filter(|t| !t.is_empty()).unwrap_or("Project");
    let text = |t: &Option<String>| t.clone().unwrap_or_default();
    let properties = Properties {
        author: text(&p.author),
        manager: text(&p.manager),
        company: text(&p.company),
        start,
        finish: when(p.finish),
        schedule_from_finish: p.schedule_from == Some(mr::ScheduleFrom::Finish),
        status_date: x.status_date,
        time,
        currency_symbol: x.currency.clone().unwrap_or_else(|| "$".into()),
        critical_slack_limit: x.critical_slack.saturating_mul(time.minutes_per_day),
        new_tasks_manual: x.new_tasks_manual,
        custom_fields,
        wbs_code: x.wbs_mask,
        ..Project::new(title, start.date()).properties
    };
    Exchange { properties, calendar_uid, calendars, tasks, resources, assignments, notes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_wbs_codes_of_tasks_many_levels_deep_do_not_fill_the_memory() {
        let mut x = Extras::default();
        x.wbs_parts.insert(1, "x".repeat(1 << 20));
        let codes = wbs_codes((1..=5000).map(|n| (n, n as usize)), &x);
        assert_eq!((codes.len(), codes[&1].len(), codes[&5000].len()), (5000, 255, 255));
        // Without parts of their own, the codes are the outline numbers.
        assert!(wbs_codes([(1, 1), (2, 2), (3, 2), (4, 1)].into_iter(), &Extras::default()).is_empty());
    }
}
