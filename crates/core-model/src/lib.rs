//! Domain model for Regatta.
//!
//! Tasks are kept in one ordered list with outline levels, resources, assignments and calendars
//! in flat lists keyed by stable `uid`s. All mutation goes through [`command::Command`] so every
//! change has an exact inverse.

pub mod calendar;
pub mod command;
pub mod custom;
pub mod drawing;
pub mod duration;
pub mod macros;
pub mod pool;
pub mod project;
pub mod report;
pub mod resource;
pub mod style;
pub mod task;
pub mod wbs;
pub mod workrules;

pub use calendar::{Calendar, CalendarException, DayHours, Recurrence, Shift, WorkWeek};
pub use command::{Command, History};
pub use custom::{CustomField, ListItem, CustomValue, CustomValues, FieldKey, FieldKind, FieldOwner, Indicator, IndicatorTest, Rollup, INDICATOR_IMAGES};
pub use drawing::Drawing;
pub use wbs::{WbsCode, WbsLevel};
pub use duration::{Duration, TimeSettings, TimeUnit};
pub use pool::{OutsideWork, PoolLink, SharedWork, Sharer};
pub use project::{ModelError, Project};
pub use report::{PartData, PartKind, Report, ReportPart};
pub use style::{BarStyle, Layout, Line, Styles, TextStyle};
pub use resource::{Assignment, AssignmentBaseline, Contour, CostRate, Resource, ResourceKind};
pub use task::OutsideLink;
pub use task::{
    Baseline, ConstraintType, Dependency, Lag, LagKind, LinkType, Part, Split, Subproject, Task,
    TaskCalc, TaskMode, TaskType,
};

pub use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

/// Stable identifier of a task, resource, assignment or calendar. Never reused in a project.
pub type Uid = u32;
