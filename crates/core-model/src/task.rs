use crate::custom::CustomValues;
use crate::duration::{format_amount, parse_amount, Duration, TimeSettings, TimeUnit};
use crate::project::ModelError;
use crate::resource::Accrual;
use crate::Uid;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskMode {
    #[default]
    Auto,
    /// Dates are whatever the person typed; links do not move the task.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskType {
    #[default]
    FixedUnits,
    FixedDuration,
    FixedWork,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ConstraintType {
    #[default]
    Asap,
    Alap,
    Mso,
    Mfo,
    Snet,
    Snlt,
    Fnet,
    Fnlt,
}

impl ConstraintType {
    pub const ALL: [Self; 8] = [
        Self::Asap,
        Self::Alap,
        Self::Mso,
        Self::Mfo,
        Self::Snet,
        Self::Snlt,
        Self::Fnet,
        Self::Fnlt,
    ];
    pub fn needs_date(self) -> bool {
        !matches!(self, Self::Asap | Self::Alap)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LinkType {
    #[default]
    Fs,
    Ss,
    Ff,
    Sf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LagKind {
    #[default]
    Working,
    Elapsed,
    /// `value` is a percentage of the predecessor's duration.
    Percent,
}

/// Lag (positive) or lead (negative) on a dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lag {
    /// Minutes, or a percentage for [`LagKind::Percent`].
    pub value: i64,
    #[serde(default)]
    pub kind: LagKind,
    #[serde(default)]
    pub unit: TimeUnit,
}

impl Lag {
    pub const NONE: Self = Self { value: 0, kind: LagKind::Working, unit: TimeUnit::Day };

    pub fn working(minutes: i64) -> Self {
        Self { value: minutes, ..Self::NONE }
    }
    pub fn elapsed(minutes: i64) -> Self {
        Self { value: minutes, kind: LagKind::Elapsed, unit: TimeUnit::Day }
    }
    pub fn percent(percent: i64) -> Self {
        Self { value: percent, kind: LagKind::Percent, unit: TimeUnit::Day }
    }

    /// `+2d`, `-1ew`, `+50%`.
    pub fn parse(text: &str, settings: &TimeSettings) -> Result<Self, ModelError> {
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        if text.is_empty() {
            return Ok(Self::NONE);
        }
        if let Some(p) = text.strip_suffix('%') {
            return p
                .parse::<f64>()
                .ok()
                .filter(|v| v.abs() < 1.0e6)
                .map(|v| Self::percent(v.round() as i64))
                .ok_or_else(|| ModelError::Invalid(format!("'{text}' is not a valid lag")));
        }
        let (value, unit, elapsed, _) = parse_amount(&text, TimeUnit::Day)?;
        Ok(Self {
            value: (value * settings.unit_minutes(unit, elapsed) as f64).round() as i64,
            kind: if elapsed { LagKind::Elapsed } else { LagKind::Working },
            unit,
        })
    }

    pub fn format(&self, settings: &TimeSettings) -> String {
        if self.value == 0 {
            return String::new();
        }
        let sign = if self.value > 0 { "+" } else { "" };
        match self.kind {
            LagKind::Percent => format!("{sign}{}%", self.value),
            kind => {
                let elapsed = kind == LagKind::Elapsed;
                format!("{sign}{}", format_amount(self.value, self.unit, elapsed, settings))
            }
        }
    }
}

/// A link to a predecessor, stored on the successor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub predecessor: Uid,
    #[serde(default)]
    pub kind: LinkType,
    #[serde(default)]
    pub lag: Lag,
}

impl Dependency {
    pub fn fs(predecessor: Uid) -> Self {
        Self { predecessor, kind: LinkType::Fs, lag: Lag::NONE }
    }
    pub fn new(predecessor: Uid, kind: LinkType, lag: Lag) -> Self {
        Self { predecessor, kind, lag }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Baseline {
    /// 0 to 10.
    pub number: u8,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub duration: i64,
    pub work: i64,
    pub cost: f64,
}

/// A break in a task: after `after` minutes of the task's work it stops, and goes on `gap` minutes
/// later. Both are working minutes on the task's calendar (calendar minutes for a task with an
/// elapsed duration), so the break moves with the task and keeps its length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub after: i64,
    pub gap: i64,
    /// Made by resource leveling, and taken away again when leveling is cleared.
    #[serde(default, skip_serializing_if = "is_false")]
    pub leveled: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Split {
    pub fn new(after: i64, gap: i64) -> Self {
        Self { after, gap, leveled: false }
    }
}

/// One stretch of a task that is split, as scheduled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
}

/// Everything the scheduler calculates. Never edited directly and never part of an undo step's
/// meaning: rescheduling the same inputs always gives the same values.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskCalc {
    pub id: u32,
    /// The outline number, such as 1.2.3.
    pub outline: String,
    /// The WBS code: typed for the task, made by the plan's mask, or the outline number.
    pub wbs: String,
    pub summary: bool,
    pub milestone: bool,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub early_start: NaiveDateTime,
    pub early_finish: NaiveDateTime,
    pub late_start: NaiveDateTime,
    pub late_finish: NaiveDateTime,
    pub duration: i64,
    pub actual_duration: i64,
    pub remaining_duration: i64,
    pub total_slack: i64,
    pub free_slack: i64,
    pub critical: bool,
    pub percent_complete: f64,
    pub percent_work_complete: f64,
    pub work: i64,
    pub actual_work: i64,
    pub remaining_work: i64,
    pub cost: f64,
    pub actual_cost: f64,
    pub remaining_cost: f64,
    pub fixed_cost: f64,
    pub start_variance: i64,
    pub finish_variance: i64,
    pub duration_variance: i64,
    pub work_variance: i64,
    pub cost_variance: f64,
    pub deadline_missed: bool,
    pub overallocated: bool,
    /// The dates break a link or constraint.
    pub conflict: bool,
    /// The stretches of a task that is split, first to last. Empty for a task in one piece.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub uid: Uid,
    pub name: String,
    /// 1 = top level.
    pub outline_level: u32,
    #[serde(default)]
    pub mode: TaskMode,
    #[serde(default)]
    pub task_type: TaskType,
    #[serde(default)]
    pub effort_driven: bool,
    pub duration: Duration,
    /// Shown as a milestone even when the duration is not zero.
    #[serde(default)]
    pub milestone: bool,
    #[serde(default = "yes")]
    pub active: bool,
    #[serde(default)]
    pub constraint: ConstraintType,
    #[serde(default)]
    pub constraint_date: Option<NaiveDateTime>,
    #[serde(default)]
    pub deadline: Option<NaiveDateTime>,
    #[serde(default)]
    pub calendar_uid: Option<Uid>,
    #[serde(default)]
    pub ignore_resource_calendar: bool,
    /// 0 to 1000; 1000 is never leveled.
    #[serde(default = "default_priority")]
    pub priority: u32,
    #[serde(default)]
    pub percent_complete: f64,
    /// Used for earned value instead of `percent_complete` when set.
    #[serde(default)]
    pub physical_percent: Option<f64>,
    #[serde(default)]
    pub actual_start: Option<NaiveDateTime>,
    #[serde(default)]
    pub actual_finish: Option<NaiveDateTime>,
    #[serde(default)]
    pub manual_start: Option<NaiveDateTime>,
    #[serde(default)]
    pub manual_finish: Option<NaiveDateTime>,
    /// Calendar minutes added by resource leveling.
    #[serde(default)]
    pub leveling_delay: i64,
    /// Where the task is split, in order. A split at or past the end of the work does nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<Split>,
    #[serde(default)]
    pub predecessors: Vec<Dependency>,
    #[serde(default)]
    pub baselines: Vec<Baseline>,
    #[serde(default)]
    pub fixed_cost: f64,
    #[serde(default)]
    pub fixed_cost_accrual: Accrual,
    /// Work without any resource assigned, in minutes.
    #[serde(default)]
    pub unassigned_work: i64,
    #[serde(default)]
    pub wbs: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub hyperlink: String,
    /// Bar colour override as `#rrggbb`.
    #[serde(default)]
    pub bar_color: Option<String>,
    /// How single cells of this task's row are written, by the column they stand in.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub formats: std::collections::BTreeMap<String, crate::style::TextStyle>,
    #[serde(default)]
    pub collapsed: bool,
    /// Shown on the timeline above the chart.
    #[serde(default, skip_serializing_if = "is_false")]
    pub timeline: bool,
    /// Custom field values, such as `text1`.
    #[serde(default, skip_serializing_if = "CustomValues::is_empty")]
    pub custom: CustomValues,
    /// The other plan this task stands for, if it is a subproject.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subproject: Option<Subproject>,
    /// Predecessors that are tasks of other plans.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<OutsideLink>,
    #[serde(default)]
    pub calc: TaskCalc,
}

/// Another plan that a task of this plan stands for, with what was read from it last: the task takes
/// its length, its start, its cost and its progress from these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subproject {
    /// Where the other plan's file is.
    pub path: String,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    /// How many tasks it has, summaries included.
    pub tasks: usize,
    /// Its work, in minutes.
    pub work: i64,
}

/// A predecessor in another plan's file, with what was read of it last: this task waits for it as
/// for a predecessor of its own, by the dates the other plan gave it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutsideLink {
    /// Where the other plan's file is.
    pub path: String,
    /// The other task's row number in its plan, and its name as last read.
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub kind: LinkType,
    #[serde(default)]
    pub lag: Lag,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
}

impl OutsideLink {
    /// As the Predecessors column writes it: the file's name, a backslash and the row number.
    /// Microsoft Project writes a link to another project the same way, with the file's whole path.
    pub fn text(&self, time: &crate::TimeSettings) -> String {
        let file = self.path.rsplit(['\\', '/']).next().unwrap_or(&self.path);
        let lag = self.lag.format(time);
        let kind = if self.kind == LinkType::Fs && lag.is_empty() { "" } else { crate::project::link_code(self.kind) };
        format!("{file}\\{}{kind}{lag}", self.id)
    }
}

fn yes() -> bool {
    true
}
fn default_priority() -> u32 {
    500
}

impl Task {
    pub fn new(uid: Uid, name: &str, duration: Duration) -> Self {
        Self {
            uid,
            name: name.into(),
            outline_level: 1,
            mode: TaskMode::Auto,
            task_type: TaskType::FixedUnits,
            effort_driven: false,
            duration,
            milestone: false,
            active: true,
            constraint: ConstraintType::Asap,
            constraint_date: None,
            deadline: None,
            calendar_uid: None,
            ignore_resource_calendar: false,
            priority: 500,
            percent_complete: 0.0,
            physical_percent: None,
            actual_start: None,
            actual_finish: None,
            manual_start: None,
            manual_finish: None,
            leveling_delay: 0,
            splits: vec![],
            predecessors: vec![],
            baselines: vec![],
            fixed_cost: 0.0,
            fixed_cost_accrual: Accrual::Prorated,
            unassigned_work: 0,
            wbs: None,
            notes: String::new(),
            hyperlink: String::new(),
            bar_color: None,
            formats: Default::default(),
            collapsed: false,
            timeline: false,
            custom: CustomValues::new(),
            subproject: None,
            outside: vec![],
            calc: TaskCalc::default(),
        }
    }

    pub fn baseline(&self, number: u8) -> Option<&Baseline> {
        self.baselines.iter().find(|b| b.number == number)
    }

    pub fn is_milestone(&self) -> bool {
        self.milestone || self.duration.minutes == 0
    }

    /// The splits that fall inside the task's work.
    pub fn live_splits(&self) -> impl Iterator<Item = &Split> {
        let end = self.duration.minutes;
        self.splits.iter().filter(move |s| s.after < end)
    }

    /// The stretches the task is worked in, as scheduled: one for a task in one piece.
    pub fn parts(&self) -> Vec<Part> {
        if self.calc.parts.is_empty() {
            vec![Part { start: self.calc.start, finish: self.calc.finish }]
        } else {
            self.calc.parts.clone()
        }
    }

    /// Takes away the splits that no longer fall inside the task's work.
    pub fn trim_splits(&mut self) {
        let end = self.duration.minutes;
        self.splits.retain(|s| s.after < end);
    }
}
