//! How the plan looks: text styles for kinds of task in the sheet, bar styles in the chart.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The kinds of text a text style can be given to, in the order of Microsoft Project's list.
pub const TEXT_ITEMS: [&str; 13] = [
    "all", "titles", "critical", "noncritical", "milestone", "summary", "barLeft", "barRight", "barTop", "barBottom",
    "barInside", "inactive", "projectSummary",
];
/// The kinds of bar a bar style can be given to.
pub const BAR_ITEMS: [&str; 7] =
    ["task", "milestone", "summary", "manual", "progress", "manualProgress", "critical"];
/// The shapes a bar can have (Microsoft Project's middle shapes), and the shapes of a milestone.
pub const BAR_SHAPES: [&str; 7] = [
    "rectangle", "rectangleTop", "rectangleMiddle", "rectangleBottom", "lineTop", "lineMiddle", "lineBottom",
];
pub const MILESTONE_SHAPES: [&str; 6] = ["diamond", "circle", "square", "star", "triangleUp", "triangleDown"];

/// The lines of the chart and the sheet that can be changed, and the ways a line is drawn.
pub const LINES: [&str; 9] = [
    "ganttRows", "majorColumns", "minorColumns", "currentDate", "sheetRows", "sheetColumns", "projectStart",
    "projectFinish", "statusDate",
];
pub const LINE_KINDS: [&str; 5] = ["none", "solid", "dashed", "dotted", "dashDot"];
/// How link lines are drawn, the heights a task bar can have, and the ways a date beside a bar is written.
pub const LINK_SHAPES: [&str; 3] = ["none", "elbow", "straight"];
pub const BAR_HEIGHTS: [u8; 7] = [6, 8, 10, 12, 14, 18, 24];
pub const DATE_FORMATS: [&str; 21] = [
    "dmy", "dmY", "dMonthY", "dMonY", "dMonth", "dMon", "wdmy", "wdMonY", "wdMon", "wdm", "wd", "dm", "d",
    // With the time of day, and by the day of the week and the number of the week, as Microsoft Project has them.
    "dmyHm", "dMonthYHm", "dMonHm", "wdmyHm", "wHm", "Hm", "dayWeek", "dayWeekYHm",
];
/// The rows between two lines drawn their own way ("at interval"): from every second row on.
pub const INTERVALS: (u8, u8) = (2, 99);

/// How one line is drawn. Nothing set leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Line {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// At interval: every so many rows the line is drawn in a kind and colour of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_color: Option<String>,
}

/// The layout of the chart. Nothing set leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar_height: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
    /// Whether the parts of a split task are drawn apart; they are unless this says no.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splits: Option<bool>,
    /// Round bars to whole days: a bar fills the days it touches while days are narrow. It does unless this says no.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<bool>,
}

/// The smallest and largest text size in points; the rows of the sheet grow with the largest in use.
pub const SIZES: (u8, u8) = (6, 72);

/// How one kind of text is written. Nothing set leaves the text as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextStyle {
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    /// `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// The name of the font, such as `Georgia`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// The size of the text in points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u8>,
}

impl TextStyle {
    /// Says what is wrong with the style, if anything.
    pub fn check(&self) -> Result<(), String> {
        color(&self.color)?;
        color(&self.background)?;
        if let Some(f) = &self.font {
            let plain = |c: char| c.is_alphanumeric() || c == ' ' || c == '-';
            if f.trim().is_empty() || f.len() > 60 || !f.chars().all(plain) {
                return Err(format!("'{f}' is not the name of a font"));
            }
        }
        match self.size {
            Some(s) if !(SIZES.0..=SIZES.1).contains(&s) => {
                Err(format!("a text size is between {} and {} points", SIZES.0, SIZES.1))
            }
            _ => Ok(()),
        }
    }
}

/// How one kind of bar is drawn. Nothing set leaves the bar as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BarStyle {
    /// `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    /// The column whose text stands left of the bar; an empty name means none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
    /// The column whose text stands above and below the bar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Styles {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub text: BTreeMap<String, TextStyle>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bars: BTreeMap<String, BarStyle>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub gridlines: BTreeMap<String, Line>,
    #[serde(skip_serializing_if = "is_usual")]
    pub layout: Layout,
}

fn is_usual(l: &Layout) -> bool {
    *l == Layout::default()
}

fn is_false(b: &bool) -> bool {
    !*b
}

pub(crate) fn color(c: &Option<String>) -> Result<(), String> {
    match c {
        Some(c) if !(c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())) => {
            Err(format!("'{c}' is not a colour (use #rrggbb)"))
        }
        _ => Ok(()),
    }
}

impl Styles {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.bars.is_empty() && self.gridlines.is_empty() && is_usual(&self.layout)
    }

    /// Drops styles that set nothing, and says what is wrong with the rest.
    pub fn checked(mut self) -> Result<Self, String> {
        self.text.retain(|_, s| *s != TextStyle::default());
        self.bars.retain(|_, s| *s != BarStyle::default());
        self.gridlines.retain(|_, s| *s != Line::default());
        for (line, s) in &self.gridlines {
            if !LINES.contains(&line.as_str()) {
                return Err(format!("no line called '{line}'"));
            }
            color(&s.color)?;
            color(&s.interval_color)?;
            for kind in [&s.kind, &s.interval_kind] {
                if kind.as_deref().is_some_and(|k| !LINE_KINDS.contains(&k)) {
                    return Err(format!("a line cannot be '{}'", kind.as_deref().unwrap_or_default()));
                }
            }
            if s.interval.is_some_and(|n| !(INTERVALS.0..=INTERVALS.1).contains(&n)) {
                return Err(format!("a line at interval comes every {} to {} rows", INTERVALS.0, INTERVALS.1));
            }
            if s.interval.is_some() && !["ganttRows", "sheetRows"].contains(&line.as_str()) {
                return Err("only the rows of the chart and of the sheet have a line at interval".into());
            }
        }
        let l = &self.layout;
        if l.links.as_deref().is_some_and(|k| !LINK_SHAPES.contains(&k)) {
            return Err(format!("links cannot be drawn '{}'", l.links.as_deref().unwrap_or_default()));
        }
        if l.bar_height.is_some_and(|h| !BAR_HEIGHTS.contains(&h)) {
            return Err(format!("a bar can be {BAR_HEIGHTS:?} high"));
        }
        if l.date_format.as_deref().is_some_and(|k| !DATE_FORMATS.contains(&k)) {
            return Err(format!("no date format '{}'", l.date_format.as_deref().unwrap_or_default()));
        }
        for (item, s) in &self.text {
            if !TEXT_ITEMS.contains(&item.as_str()) {
                return Err(format!("no text style for '{item}'"));
            }
            color(&s.color)?;
            color(&s.background)?;
        }
        for (item, s) in &self.bars {
            if !BAR_ITEMS.contains(&item.as_str()) {
                return Err(format!("no bar style for '{item}'"));
            }
            color(&s.color)?;
            let shapes: &[&str] = match item.as_str() {
                "milestone" => &MILESTONE_SHAPES,
                "task" | "critical" | "manual" => &BAR_SHAPES,
                _ => &[],
            };
            if let Some(shape) = &s.shape {
                if !shapes.contains(&shape.as_str()) {
                    return Err(format!("a {item} bar has no shape '{shape}'"));
                }
            }
        }
        Ok(self)
    }
}
