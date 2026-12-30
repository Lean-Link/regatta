use crate::custom::{self, CustomField, FieldKey, FieldOwner};
use crate::duration::TimeSettings;
use crate::pool::{PoolLink, Sharer};
use crate::resource::{Assignment, Resource};
use crate::task::{Dependency, Lag, LinkType, Split, Task};
use crate::{Calendar, Uid};
use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ModelError {
    #[error("{0}")]
    Invalid(String),
    #[error("task {0} does not exist")]
    NoTask(Uid),
    #[error("resource {0} does not exist")]
    NoResource(Uid),
    #[error("assignment {0} does not exist")]
    NoAssignment(Uid),
    #[error("calendar {0} does not exist")]
    NoCalendar(Uid),
}

/// Project-wide settings (the Project Information dialog and schedule options).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Properties {
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub manager: String,
    #[serde(default)]
    pub company: String,
    pub start: NaiveDateTime,
    /// The fixed end when `schedule_from_finish`.
    #[serde(default)]
    pub finish: Option<NaiveDateTime>,
    #[serde(default)]
    pub schedule_from_finish: bool,
    #[serde(default)]
    pub status_date: Option<NaiveDateTime>,
    pub calendar_uid: Uid,
    #[serde(default)]
    pub time: TimeSettings,
    #[serde(default = "dollar")]
    pub currency_symbol: String,
    /// Tasks with this much total slack or less are critical, in minutes.
    #[serde(default)]
    pub critical_slack_limit: i64,
    #[serde(default)]
    pub new_tasks_manual: bool,
    /// The custom fields this plan has given a name of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_fields: Vec<CustomField>,
    /// The resource pool this plan shares its resources from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<PoolLink>,
    /// The plans that share this plan's resources, when it is a pool.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharers: Vec<Sharer>,
    /// Text styles of the sheet and bar styles of the chart.
    #[serde(default, skip_serializing_if = "crate::style::Styles::is_empty")]
    pub styles: crate::style::Styles,
    /// The reports the user has put together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<crate::report::Report>,
    /// Shapes and text boxes drawn on the Gantt chart.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawings: Vec<crate::drawing::Drawing>,
    /// The macros recorded in this plan.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<crate::macros::Macro>,
    /// The WBS code mask; without one a task's code is its outline number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wbs_code: Option<crate::wbs::WbsCode>,
}

fn dollar() -> String {
    "$".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub properties: Properties,
    pub calendars: Vec<Calendar>,
    /// In display order; hierarchy comes from `outline_level`.
    pub tasks: Vec<Task>,
    pub resources: Vec<Resource>,
    pub assignments: Vec<Assignment>,
    next_uid: Uid,
}

impl Project {
    /// An empty project with the three stock calendars, starting on `start` at 08:00.
    pub fn new(title: &str, start: NaiveDate) -> Self {
        Self {
            properties: Properties {
                title: title.into(),
                author: String::new(),
                manager: String::new(),
                company: String::new(),
                start: start.and_hms_opt(8, 0, 0).unwrap_or_default(),
                finish: None,
                schedule_from_finish: false,
                status_date: None,
                calendar_uid: 1,
                time: TimeSettings::default(),
                currency_symbol: dollar(),
                critical_slack_limit: 0,
                new_tasks_manual: false,
                custom_fields: vec![],
                pool: None,
                sharers: vec![],
                styles: Default::default(),
                reports: vec![],
                drawings: vec![],
                macros: vec![],
                wbs_code: None,
            },
            calendars: vec![
                Calendar::standard(1),
                Calendar::twenty_four_hours(2),
                Calendar::night_shift(3),
            ],
            tasks: vec![],
            resources: vec![],
            assignments: vec![],
            next_uid: 4,
        }
    }

    /// Rebuilds a project from parts (import, load), repairing the uid counter and hierarchy.
    pub fn from_parts(
        properties: Properties,
        calendars: Vec<Calendar>,
        tasks: Vec<Task>,
        resources: Vec<Resource>,
        assignments: Vec<Assignment>,
    ) -> Self {
        let mut p = Self { properties, calendars, tasks, resources, assignments, next_uid: 1 };
        p.next_uid = p.highest_uid() + 1;
        p.normalize_outline();
        p
    }

    pub fn highest_uid(&self) -> Uid {
        let tasks = self.tasks.iter().map(|t| t.uid);
        let others = self.resources.iter().map(|r| r.uid);
        let assigns = self.assignments.iter().map(|a| a.uid);
        let cals = self.calendars.iter().map(|c| c.uid);
        tasks.chain(others).chain(assigns).chain(cals).max().unwrap_or(0)
    }

    /// Takes a fresh uid. Not undone, so a uid is never handed out twice.
    pub fn alloc_uid(&mut self) -> Uid {
        let uid = self.next_uid;
        self.next_uid += 1;
        uid
    }

    /// Hands out no uid up to and including this one: the file the plan is from uses it for something the plan lacks.
    pub fn keep_uids_above(&mut self, taken: Uid) {
        self.next_uid = self.next_uid.max(taken.saturating_add(1));
    }

    pub fn index_of(&self, uid: Uid) -> Option<usize> {
        self.tasks.iter().position(|t| t.uid == uid)
    }
    pub fn task(&self, uid: Uid) -> Option<&Task> {
        self.tasks.iter().find(|t| t.uid == uid)
    }
    pub fn task_mut(&mut self, uid: Uid) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.uid == uid)
    }
    pub fn resource(&self, uid: Uid) -> Option<&Resource> {
        self.resources.iter().find(|r| r.uid == uid)
    }
    pub fn calendar(&self, uid: Uid) -> Option<&Calendar> {
        self.calendars.iter().find(|c| c.uid == uid)
    }
    pub fn assignments_of(&self, task: Uid) -> impl Iterator<Item = &Assignment> {
        self.assignments.iter().filter(move |a| a.task_uid == task)
    }

    pub fn is_summary(&self, index: usize) -> bool {
        match (self.tasks.get(index), self.tasks.get(index + 1)) {
            (Some(a), Some(b)) => b.outline_level > a.outline_level,
            _ => false,
        }
    }

    /// The task at `index` and everything nested under it.
    pub fn subtree(&self, index: usize) -> Range<usize> {
        let Some(root) = self.tasks.get(index) else { return index..index };
        let end = self.tasks[index + 1..]
            .iter()
            .position(|t| t.outline_level <= root.outline_level)
            .map_or(self.tasks.len(), |n| index + 1 + n);
        index..end
    }

    /// The parent index of every task.
    pub fn parents(&self) -> Vec<Option<usize>> {
        let mut stack: Vec<usize> = vec![];
        self.tasks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                while stack.last().is_some_and(|&s| self.tasks[s].outline_level >= t.outline_level)
                {
                    stack.pop();
                }
                let parent = stack.last().copied();
                stack.push(i);
                parent
            })
            .collect()
    }

    /// `1`, `1.1`, `1.2`, `2`...
    pub fn outline_numbers(&self) -> Vec<String> {
        let mut counters: Vec<u32> = vec![];
        self.tasks
            .iter()
            .map(|t| {
                let level = t.outline_level.max(1) as usize;
                counters.resize(level, 0);
                counters[level - 1] += 1;
                counters.iter().map(u32::to_string).collect::<Vec<_>>().join(".")
            })
            .collect()
    }

    /// The WBS code of every task: the one typed for it, else the one the plan's mask makes from
    /// its place in the outline, else its outline number.
    pub fn wbs_codes(&self) -> Vec<String> {
        let mask = self.properties.wbs_code.clone().unwrap_or_default();
        let mut counters: Vec<u32> = vec![];
        self.tasks
            .iter()
            .map(|t| {
                let level = t.outline_level.max(1) as usize;
                counters.resize(level, 0);
                counters[level - 1] += 1;
                t.wbs.clone().unwrap_or_else(|| mask.code(&counters))
            })
            .collect()
    }

    /// Makes levels valid: the first task is level 1 and no task is more than one level deeper
    /// than the one above it. Every task keeps its parent, so tasks side by side stay so.
    pub fn normalize_outline(&mut self) {
        for t in &mut self.tasks {
            t.outline_level = t.outline_level.max(1);
        }
        for (i, parent) in self.parents().into_iter().enumerate() {
            self.tasks[i].outline_level = parent.map_or(1, |p| self.tasks[p].outline_level + 1);
        }
    }

    /// Drops links and assignments that point at things which no longer exist.
    pub fn drop_dangling(&mut self) {
        let tasks: HashSet<Uid> = self.tasks.iter().map(|t| t.uid).collect();
        let resources: HashSet<Uid> = self.resources.iter().map(|r| r.uid).collect();
        for t in &mut self.tasks {
            t.predecessors.retain(|d| tasks.contains(&d.predecessor));
        }
        self.assignments
            .retain(|a| tasks.contains(&a.task_uid) && resources.contains(&a.resource_uid));
    }

    /// Checks references, ranges and structure. The scheduler reports cycles.
    pub fn validate(&self) -> Result<(), ModelError> {
        let bad = |m: String| Err(ModelError::Invalid(m));
        let mut seen = HashSet::new();
        for t in &self.tasks {
            if !seen.insert(t.uid) {
                return bad(format!("task uid {} is used twice", t.uid));
            }
        }
        let mut previous = 0;
        for t in &self.tasks {
            if t.outline_level == 0 || t.outline_level > previous + 1 {
                return bad(format!("'{}' has an impossible outline level", t.name));
            }
            previous = t.outline_level;
            self.validate_task(t)?;
            for d in &t.predecessors {
                if !seen.contains(&d.predecessor) {
                    return Err(ModelError::NoTask(d.predecessor));
                }
            }
        }
        for a in &self.assignments {
            if !seen.contains(&a.task_uid) {
                return Err(ModelError::NoTask(a.task_uid));
            }
            if self.resource(a.resource_uid).is_none() {
                return Err(ModelError::NoResource(a.resource_uid));
            }
        }
        if self.calendar(self.properties.calendar_uid).is_none() {
            return Err(ModelError::NoCalendar(self.properties.calendar_uid));
        }
        for r in &self.resources {
            if let Some(key) = custom::misfit(&r.custom) {
                return bad(format!("'{}' has a value that does not fit {}", r.name, key.label()));
            }
        }
        let mut named = HashSet::new();
        for f in &self.properties.custom_fields {
            if f.is_plain() || !named.insert((f.owner, f.key)) {
                return bad(format!("{} is described twice or says nothing", f.key.label()));
            }
            if f.formula.is_some() && !f.list.is_empty() {
                return bad(format!("{} has both a formula and a list", f.key.label()));
            }
            if f.list.iter().any(|i| !i.value.fits(f.key.kind) || i.value.is_blank()) {
                return bad(format!("the list of {} holds a value that does not fit it", f.key.label()));
            }
        }
        Ok(())
    }

    /// What a custom field is called: the name the plan gave it, or `Text1`.
    pub fn field_name(&self, owner: FieldOwner, key: FieldKey) -> String {
        let named = self.custom_field(owner, key).filter(|f| !f.name.is_empty());
        named.map_or_else(|| key.label(), |f| f.name.clone())
    }

    /// What the plan says about a custom field, if anything.
    pub fn custom_field(&self, owner: FieldOwner, key: FieldKey) -> Option<&CustomField> {
        self.properties.custom_fields.iter().find(|f| f.owner == owner && f.key == key)
    }

    pub(crate) fn validate_task(&self, t: &Task) -> Result<(), ModelError> {
        let bad = |m: String| Err(ModelError::Invalid(m));
        if t.duration.minutes < 0 {
            return bad(format!("'{}' has a negative duration", t.name));
        }
        if !(0.0..=100.0).contains(&t.percent_complete) {
            return bad("percent complete must be between 0 and 100".into());
        }
        if t.priority > 1000 {
            return bad("priority must be between 0 and 1000".into());
        }
        if t.constraint.needs_date() && t.constraint_date.is_none() {
            return bad(format!("'{}' needs a constraint date", t.name));
        }
        if let Some(c) = t.calendar_uid {
            if self.calendar(c).is_none() {
                return Err(ModelError::NoCalendar(c));
            }
        }
        if let Some(key) = custom::misfit(&t.custom) {
            return bad(format!("'{}' has a value that does not fit {}", t.name, key.label()));
        }
        Self::check_splits(&t.name, &t.splits)
    }

    /// Splits come in order, each after some work and with a break that has a length.
    pub(crate) fn check_splits(name: &str, splits: &[Split]) -> Result<(), ModelError> {
        let mut last = 0;
        for s in splits {
            if s.after <= last || s.gap <= 0 {
                return Err(ModelError::Invalid(format!("'{name}' has a split that is out of place")));
            }
            last = s.after;
        }
        Ok(())
    }

    /// Checks one new link; returns why it is not allowed.
    pub fn check_link(&self, predecessor: Uid, successor: Uid) -> Result<(), ModelError> {
        let p = self.index_of(predecessor).ok_or(ModelError::NoTask(predecessor))?;
        let s = self.index_of(successor).ok_or(ModelError::NoTask(successor))?;
        if p == s {
            return Err(ModelError::Invalid("a task cannot be linked to itself".into()));
        }
        if self.subtree(p).contains(&s) || self.subtree(s).contains(&p) {
            return Err(ModelError::Invalid(
                "a summary task cannot be linked to one of its own subtasks".into(),
            ));
        }
        Ok(())
    }

    /// `3FS+2 days,5SS`, using row numbers. Plain FS without lag is just the number.
    pub fn format_predecessors(&self, task: &Task) -> String {
        self.format_links(task, &self.row_numbers())
    }

    /// Row number (from 1) by uid.
    pub fn row_numbers(&self) -> HashMap<Uid, usize> {
        self.tasks.iter().enumerate().map(|(i, t)| (t.uid, i + 1)).collect()
    }

    /// [`Self::format_predecessors`] with the row numbers worked out once for many tasks.
    pub fn format_links(&self, task: &Task, ids: &HashMap<Uid, usize>) -> String {
        let mut links: Vec<(usize, &Dependency)> = task
            .predecessors
            .iter()
            .filter_map(|d| ids.get(&d.predecessor).map(|&id| (id, d)))
            .collect();
        links.sort_by_key(|(id, _)| *id);
        links
            .into_iter()
            .map(|(id, d)| {
                let lag = d.lag.format(&self.properties.time);
                if d.kind == LinkType::Fs && lag.is_empty() {
                    id.to_string()
                } else {
                    format!("{id}{}{lag}", link_code(d.kind))
                }
            })
            // Then the predecessors in other plans, by their file and row number.
            .chain(task.outside.iter().map(|l| l.text(&self.properties.time)))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn parse_predecessors(&self, text: &str) -> Result<Vec<Dependency>, ModelError> {
        let mut out: Vec<Dependency> = vec![];
        // A part with a backslash names a task of another plan: those links are kept apart and stay as they are.
        for part in text.split([',', ';']).map(str::trim).filter(|p| !p.is_empty() && !p.contains('\\')) {
            let bad = || ModelError::Invalid(format!("'{part}' is not a valid predecessor"));
            let digits = part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len());
            let id: usize = part[..digits].parse().map_err(|_| bad())?;
            let rest = part[digits..].trim();
            let head = rest.get(..2).map(str::to_ascii_uppercase);
            let (kind, lag) = match head.as_deref() {
                Some("FS") => (LinkType::Fs, &rest[2..]),
                Some("SS") => (LinkType::Ss, &rest[2..]),
                Some("FF") => (LinkType::Ff, &rest[2..]),
                Some("SF") => (LinkType::Sf, &rest[2..]),
                _ if rest.is_empty() || rest.starts_with(['+', '-']) => (LinkType::Fs, rest),
                _ => return Err(bad()),
            };
            let predecessor = id
                .checked_sub(1)
                .and_then(|i| self.tasks.get(i))
                .map(|t| t.uid)
                .ok_or_else(|| ModelError::Invalid(format!("there is no task {id}")))?;
            if out.iter().any(|d| d.predecessor == predecessor) {
                return Err(ModelError::Invalid(format!("task {id} is listed twice")));
            }
            out.push(Dependency { predecessor, kind, lag: Lag::parse(lag, &self.properties.time)? });
        }
        Ok(out)
    }

    /// `Ana,Ben[50%],Paint[3 l]`.
    pub fn format_resources(&self, task: Uid) -> String {
        self.assignments_of(task)
            .filter_map(|a| self.resource(a.resource_uid).map(|r| (a, r)))
            .map(|(a, r)| {
                if r.is_work() {
                    if (a.units - 1.0).abs() < 1e-9 {
                        r.name.clone()
                    } else {
                        format!("{}[{}%]", r.name, (a.units * 100.0).round())
                    }
                } else if r.kind == crate::ResourceKind::Material {
                    format!("{}[{}]", r.name, format!("{} {}", a.units, r.material_label).trim())
                } else {
                    format!("{}[{}{}]", r.name, self.properties.currency_symbol, a.cost_amount)
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

pub fn link_code(kind: LinkType) -> &'static str {
    match kind {
        LinkType::Fs => "FS",
        LinkType::Ss => "SS",
        LinkType::Ff => "FF",
        LinkType::Sf => "SF",
    }
}
