//! Reports the user puts together: a named page of charts, tables and notes.

use serde::{Deserialize, Serialize};

/// What one part of a report shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    #[default]
    Table,
    Chart,
    Text,
}

/// What the rows of a chart or table are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartData {
    #[default]
    Tasks,
    Resources,
}

/// One chart, table or note of a report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportPart {
    pub title: String,
    pub kind: PartKind,
    pub data: PartData,
    /// The fields shown: the columns of a table, the bars of a chart.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    /// The filter of the tasks or resources by its name in the interface; nothing shows all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// Tasks down to this outline level only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// The field the rows are sorted by; nothing keeps the order of the plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
    /// Only the first so many rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<u16>,
    /// How a chart is drawn: "line" or "pie", or "area" or "column" over time; nothing is bars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<String>,
    /// What a chart runs along: "time" for the days of the plan; nothing is the tasks or resources.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The length of a step of a chart over time: "day", "week" or "month"; nothing is a week.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Group By: the field whose values the rows are put together by, with their numbers added up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The words of a note.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// A report of the user's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Report {
    pub name: String,
    pub parts: Vec<ReportPart>,
}

/// The most reports a plan keeps, parts a report has and fields a part shows.
pub const MOST: (usize, usize, usize) = (40, 12, 12);

/// Tidies a plan's reports and says what is wrong with them, if anything.
pub fn checked(mut reports: Vec<Report>) -> Result<Vec<Report>, String> {
    if reports.len() > MOST.0 {
        return Err(format!("a plan keeps at most {} reports", MOST.0));
    }
    let short = |s: &str| !s.is_empty() && s.len() <= 60;
    for r in &mut reports {
        r.name = r.name.trim().to_string();
        if r.name.is_empty() || r.name.len() > 80 {
            return Err("give the report a name of up to 80 letters".into());
        }
        if r.parts.len() > MOST.1 {
            return Err(format!("a report has at most {} parts", MOST.1));
        }
        for p in &mut r.parts {
            p.title = p.title.trim().to_string();
            if p.title.len() > 120 || p.text.len() > 4000 {
                return Err("that title or note is too long".into());
            }
            if p.kind == PartKind::Text {
                *p = ReportPart { title: p.title.clone(), kind: p.kind, text: p.text.clone(), ..Default::default() };
                continue;
            }
            p.text.clear();
            if p.fields.is_empty() {
                return Err(format!("choose what '{}' shows", if p.title.is_empty() { &r.name } else { &p.title }));
            }
            if p.fields.len() > MOST.2 {
                return Err(format!("a chart or table shows at most {} fields", MOST.2));
            }
            // Only a chart has a kind of chart, and bars are the usual one.
            if p.kind != PartKind::Chart || p.chart.as_deref() == Some("bar") {
                p.chart = None;
            }
            // Only a chart runs over time; then it has no rows to group, sort or cut short, and
            // it is a line, an area or columns.
            if p.kind != PartKind::Chart {
                p.category = None;
            }
            if p.category.as_deref().is_some_and(|c| c != "time") {
                return Err("a chart runs along its tasks or resources, or along time".into());
            }
            if p.category.is_some() {
                (p.group, p.sort, p.top, p.level, p.descending) = (None, None, None, None, false);
                if p.unit.as_deref().is_some_and(|u| !["day", "week", "month"].contains(&u)) {
                    return Err("a chart over time goes by days, weeks or months".into());
                }
                if !p.chart.as_deref().is_some_and(|c| ["line", "area", "column"].contains(&c)) {
                    return Err("a chart over time is drawn as a line, an area or columns".into());
                }
            } else {
                p.unit = None;
                if p.chart.as_deref().is_some_and(|c| !["line", "pie"].contains(&c)) {
                    return Err("a chart is drawn as bars, a line or a pie".into());
                }
            }
            let named = p.fields.iter().chain(&p.sort).chain(&p.filter).chain(&p.group);
            if !named.clone().all(|f| short(f)) {
                return Err("a field or filter of the report has no proper name".into());
            }
            // Resources have filters of their own and no outline.
            if p.data == PartData::Resources {
                p.level = None;
            }
            if p.level == Some(0) || p.top == Some(0) {
                return Err("an outline level or a number of rows starts at 1".into());
            }
        }
    }
    let mut names: Vec<String> = reports.iter().map(|r| r.name.to_lowercase()).collect();
    names.sort();
    if names.windows(2).any(|w| w[0] == w[1]) {
        return Err("two reports cannot have the same name".into());
    }
    Ok(reports)
}
