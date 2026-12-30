use crate::MspdiError;
use core_model::{duration::format_amount, CustomValue, FieldKey, FieldKind, FieldOwner, Project, TimeUnit};
use std::collections::BTreeSet;

pub fn to_json(p: &Project) -> Result<String, MspdiError> {
    Ok(serde_json::to_string_pretty(p)?)
}

pub fn from_json(text: &str) -> Result<Project, MspdiError> {
    let p: Project = serde_json::from_str(text)?;
    p.validate()?;
    Ok(p)
}

fn field(s: &str) -> String {
    // A leading = + - or @ would run as a formula when the file is opened in a spreadsheet.
    let risky = s.starts_with(['=', '+', '-', '@']) && s.parse::<f64>().is_err();
    let s = if risky { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// One row per task, for spreadsheets. The custom fields that hold a value somewhere each get a
/// column at the end, under the name the plan gave them.
pub fn to_csv(p: &Project) -> String {
    let custom: BTreeSet<FieldKey> = p.tasks.iter().flat_map(|t| t.custom.keys().copied()).collect();
    let mut out = String::from(
        "ID,WBS,Outline Level,Task Name,Duration,Start,Finish,Predecessors,Resource Names,% Complete,Total Slack,Critical,Work (h),Cost",
    );
    for key in &custom {
        out.push(',');
        out.push_str(&field(&p.field_name(FieldOwner::Task, *key)));
    }
    out.push_str("\r\n");
    for t in &p.tasks {
        let c = &t.calc;
        let time = &p.properties.time;
        let duration = if c.summary {
            format_amount(c.duration, TimeUnit::Day, false, time)
        } else {
            t.duration.format(time)
        };
        let row = [
            c.id.to_string(),
            c.wbs.clone(),
            t.outline_level.to_string(),
            t.name.clone(),
            duration,
            c.start.format("%Y-%m-%d %H:%M").to_string(),
            c.finish.format("%Y-%m-%d %H:%M").to_string(),
            p.format_predecessors(t),
            p.format_resources(t.uid),
            c.percent_complete.round().to_string(),
            format_amount(c.total_slack, TimeUnit::Day, t.duration.elapsed && !c.summary, time),
            if c.critical { "Yes" } else { "No" }.to_string(),
            format!("{:.2}", c.work as f64 / 60.0),
            format!("{:.2}", c.cost),
        ];
        out.push_str(&row.iter().map(|f| field(f)).collect::<Vec<_>>().join(","));
        for key in &custom {
            out.push(',');
            out.push_str(&field(&match t.custom.get(key) {
                Some(CustomValue::Text(text)) => text.clone(),
                Some(CustomValue::Number(n)) if key.kind == FieldKind::Cost => format!("{n:.2}"),
                Some(CustomValue::Number(n)) => n.to_string(),
                Some(CustomValue::Date(d)) => d.format("%Y-%m-%d %H:%M").to_string(),
                Some(CustomValue::Flag(_)) => "Yes".into(),
                Some(CustomValue::Duration(d)) => d.format(time),
                None => String::new(),
            }));
        }
        out.push_str("\r\n");
    }
    out
}
