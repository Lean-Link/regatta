use crate::custom::CustomValues;
use crate::Uid;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResourceKind {
    #[default]
    Work,
    Material,
    Cost,
}

/// One row of a rate table. `from: None` applies from the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostRate {
    #[serde(default)]
    pub from: Option<NaiveDateTime>,
    /// Per hour for work resources, per unit for material.
    pub standard: f64,
    #[serde(default)]
    pub overtime: f64,
    #[serde(default)]
    pub per_use: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    pub uid: Uid,
    pub name: String,
    #[serde(default)]
    pub kind: ResourceKind,
    #[serde(default)]
    pub initials: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub material_label: String,
    /// 1.0 = 100%.
    pub max_units: f64,
    /// Rate tables A to E; each is ordered by effective date and has at least one row.
    pub rate_tables: [Vec<CostRate>; 5],
    #[serde(default)]
    pub accrue_at: Accrual,
    #[serde(default)]
    pub calendar_uid: Option<Uid>,
    #[serde(default)]
    pub notes: String,
    /// Custom field values, such as `text1`.
    #[serde(default, skip_serializing_if = "CustomValues::is_empty")]
    pub custom: CustomValues,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accrual {
    Start,
    #[default]
    Prorated,
    End,
}

impl Resource {
    pub fn new(uid: Uid, name: &str, kind: ResourceKind) -> Self {
        Self {
            uid,
            name: name.into(),
            kind,
            initials: name.chars().next().map(|c| c.to_string()).unwrap_or_default(),
            group: String::new(),
            code: String::new(),
            email: String::new(),
            material_label: String::new(),
            max_units: 1.0,
            rate_tables: std::array::from_fn(|_| vec![CostRate::default()]),
            accrue_at: Accrual::Prorated,
            calendar_uid: None,
            notes: String::new(),
            custom: CustomValues::new(),
        }
    }

    pub fn work(uid: Uid, name: &str, rate: f64) -> Self {
        let mut r = Self::new(uid, name, ResourceKind::Work);
        r.rate_tables[0][0].standard = rate;
        r
    }

    /// The rate in force at `at` in table `table` (0 = A).
    pub fn rate_at(&self, table: u8, at: NaiveDateTime) -> CostRate {
        let rows = &self.rate_tables[usize::from(table).min(4)];
        rows.iter()
            .rev()
            .find(|r| r.from.is_none_or(|f| f <= at))
            .or(rows.first())
            .copied()
            .unwrap_or_default()
    }

    pub fn is_work(&self) -> bool {
        self.kind == ResourceKind::Work
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentBaseline {
    pub number: u8,
    pub work: i64,
    pub cost: f64,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
}

/// How an assignment's work is spread over its time: evenly, or rising and falling in ten equal
/// steps of that time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Contour {
    #[default]
    Flat,
    BackLoaded,
    FrontLoaded,
    DoublePeak,
    EarlyPeak,
    LatePeak,
    Bell,
    Turtle,
}

impl Contour {
    pub const ALL: [Contour; 8] = [
        Contour::Flat,
        Contour::BackLoaded,
        Contour::FrontLoaded,
        Contour::DoublePeak,
        Contour::EarlyPeak,
        Contour::LatePeak,
        Contour::Bell,
        Contour::Turtle,
    ];

    /// The share of the assignment's units worked in each tenth of its time, in percent.
    pub fn steps(self) -> [u8; 10] {
        match self {
            Contour::Flat => [100; 10],
            Contour::BackLoaded => [10, 15, 25, 50, 50, 75, 75, 100, 100, 100],
            Contour::FrontLoaded => [100, 100, 100, 75, 75, 50, 50, 25, 15, 10],
            Contour::DoublePeak => [25, 50, 100, 50, 25, 25, 50, 100, 50, 25],
            Contour::EarlyPeak => [25, 50, 100, 100, 75, 50, 50, 25, 15, 10],
            Contour::LatePeak => [10, 15, 25, 50, 50, 75, 100, 100, 50, 25],
            Contour::Bell => [10, 20, 40, 80, 100, 100, 80, 40, 20, 10],
            Contour::Turtle => [25, 50, 75, 100, 100, 100, 100, 75, 50, 25],
        }
    }

    /// The part of full-time work that gets done over the whole time: 1 when flat, 0.6 when back
    /// loaded, and so on.
    pub fn share(self) -> f64 {
        self.steps().iter().map(|s| f64::from(*s)).sum::<f64>() / 1000.0
    }

    /// The part of the work that is done when the task is `percent` complete. Percent complete
    /// counts time, so with a contour the work done is what the contour puts into that time, as
    /// in Microsoft Project: a bell that is 40% complete has 30% of its work done.
    pub fn done(self, percent: f64) -> f64 {
        match self {
            Contour::Flat => percent / 100.0,
            c => c.between(0.0, (percent / 100.0).clamp(0.0, 1.0)),
        }
    }

    /// The part of the work that falls between two points of the time, each from 0 to 1.
    pub fn between(self, from: f64, to: f64) -> f64 {
        let steps = self.steps();
        let mut sum = 0.0;
        for (i, s) in steps.iter().enumerate() {
            let (a, b) = (i as f64 / 10.0, (i + 1) as f64 / 10.0);
            let over = (to.min(b) - from.max(a)).max(0.0);
            sum += over * f64::from(*s);
        }
        sum / (self.share() * 100.0)
    }

    /// The pieces of a stretch of `len` minutes that begins `at` minutes into a time of `total`
    /// minutes, each with where it begins and ends within the stretch and the part of the units
    /// worked in it.
    pub fn pieces(self, total: f64, at: f64, len: f64) -> Vec<(f64, f64, f64)> {
        if self == Contour::Flat || total <= 0.0 {
            return vec![(0.0, len, 1.0)];
        }
        let step = total / 10.0;
        let mut out: Vec<(f64, f64, f64)> = vec![];
        for (i, s) in self.steps().iter().enumerate() {
            let last = i == 9;
            let from = (i as f64 * step).max(at);
            let to = if last { at + len } else { ((i + 1) as f64 * step).min(at + len) };
            if to - from > 1e-9 {
                out.push((from - at, to - at, f64::from(*s) / 100.0));
            }
        }
        out
    }

    fn is_flat(&self) -> bool {
        *self == Contour::Flat
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub uid: Uid,
    pub task_uid: Uid,
    pub resource_uid: Uid,
    /// 1.0 = 100% for work resources; the quantity for material.
    pub units: f64,
    /// Work in minutes (work resources only).
    #[serde(default)]
    pub work: i64,
    #[serde(default)]
    pub overtime_work: i64,
    /// Rate table index, 0 = A.
    #[serde(default)]
    pub rate_table: u8,
    /// Amount entered for a cost resource.
    #[serde(default)]
    pub cost_amount: f64,
    /// Calculated total cost.
    #[serde(default)]
    pub cost: f64,
    #[serde(default)]
    pub baselines: Vec<AssignmentBaseline>,
    /// Working minutes, on this person's calendar, that they begin after the task does (plain
    /// minutes for a task with an elapsed duration). Put there by resource leveling when only
    /// they have too much work. The task ends when its last person does.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub leveling_delay: i64,
    /// The same, typed by hand in Microsoft Project; leveling leaves it alone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay: i64,
    /// How the work is spread over the assignment's time.
    #[serde(default, skip_serializing_if = "Contour::is_flat")]
    pub contour: Contour,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl Assignment {
    pub fn new(uid: Uid, task_uid: Uid, resource_uid: Uid, units: f64) -> Self {
        Self {
            uid,
            task_uid,
            resource_uid,
            units,
            work: 0,
            overtime_work: 0,
            rate_table: 0,
            cost_amount: 0.0,
            cost: 0.0,
            baselines: vec![],
            leveling_delay: 0,
            delay: 0,
            contour: Contour::Flat,
        }
    }

    /// The units worked on average over the assignment's time: its units, less what its contour
    /// holds back.
    pub fn pace(&self) -> f64 {
        self.units * self.contour.share()
    }

    /// How much later than the task they begin, for whatever reason.
    pub fn wait(&self) -> i64 {
        self.leveling_delay.max(0).saturating_add(self.delay.max(0))
    }

    /// The part of the work that is done when so much of the time is, of 1. Overtime is worked along with the time, whatever
    /// the contour of the rest, as in Microsoft Project.
    pub fn done(&self, part: f64) -> f64 {
        if self.contour == Contour::Flat || self.overtime_work <= 0 || self.work <= 0 {
            return self.contour.done(part * 100.0);
        }
        let overtime = (self.overtime_work as f64 / self.work as f64).min(1.0);
        self.contour.done(part * 100.0) * (1.0 - overtime) + part * overtime
    }
}
