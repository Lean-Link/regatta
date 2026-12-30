use serde_json::Value;

/// Where an `.mpp` says more than the XML of the same plan, by the place of the value. What it says there is
/// held to what `plans.ps1` put in, in `what_only_the_mpp_says`.
const MORE: [&str; 14] = [
    // That lists of values are there which are not in use.
    "opx-custom-named: notes",
    "opx-custom-lists: notes",
    "opx-custom-lists-two: notes",
    // Lists of dates and of durations.
    "opx-custom-listed: PLAN.properties.customFields.task-date1",
    "opx-custom-listed: PLAN.properties.customFields.task-duration1",
    "opx-custom-listed: notes",
    // Pictures shown in place of a value.
    "opx-indicators: PLAN.properties.customFields",
    "opx-indicators: notes",
    // A formula with a date of which the day or the month may come first.
    "opx-custom-formulas: PLAN.properties.customFields.task-date4",
    "opx-custom-formulas: PLAN.tasks[N].custom.date4",
    "opx-custom-formulas: notes",
    // The name and the dates of a task of another plan.
    "opx-linked: PLAN.tasks[N].outside[N].",
    "opx-linked-two: PLAN.tasks[N].outside[N].",
    "opx-master-two: PLAN.tasks[N].outside[N].",
];

/// A difference stands at this place. `PLAN` is the plan before or after the scheduler, `N` any number.
fn is_at(difference: &str, place: &str) -> bool {
    let place = place.replace("PLAN", "read");
    let found = difference.replacen(": scheduled", ": read", 1);
    let mut rest = found.as_str();
    place.split("[N]").enumerate().all(|(i, part)| {
        if i > 0 {
            let Some((number, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) else { return false };
            if number.parse::<usize>().is_err() {
                return false;
            }
            rest = after;
        }
        rest.strip_prefix(part).map(|r| rest = r).is_some()
    })
}

/// Whether a difference is one of those.
pub fn known(difference: &str) -> bool {
    // Only the `.mpp` says which summary tasks are folded in the sheet, and which numbers rows have that are not in the
    // plan here, so that no new task gets one of them.
    let (place, values) = difference.rsplit_once(": ").unwrap_or_default();
    let number = |n: &str| n.parse::<u32>().ok();
    let folded = place.ends_with(".collapsed") && values == "true / false";
    let taken = place.ends_with(".nextUid") && values.split_once(" / ").is_some_and(|(a, b)| number(a) > number(b));
    folded || taken || MORE.iter().any(|m| is_at(difference, m))
}

/// A plan as data, with each custom field under its name, so that one more field moves no other.
pub fn as_json(p: &core_model::Project) -> Value {
    let mut out = serde_json::to_value(p).unwrap();
    if let Some(Value::Array(fields)) = out["properties"].get_mut("customFields").map(Value::take) {
        let name = |f: &Value| format!("{}-{}", f["owner"].as_str().unwrap(), f["key"].as_str().unwrap());
        out["properties"]["customFields"] = fields.into_iter().map(|f| (name(&f), f)).collect();
    }
    out
}

/// Every place where two plans differ, as `place: value of the .mpp / value of the XML`.
pub fn differences(place: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                differences(&format!("{place}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                differences(&format!("{place}[{i}]"), x.get(i).unwrap_or(&Value::Null), y.get(i).unwrap_or(&Value::Null), out);
            }
        }
        // The XML rounds money and rates to a hundredth.
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 0.0051 => {}
        _ if a == b => {}
        _ => out.push(format!("{place}: {a} / {b}")),
    }
}

#[allow(dead_code)] // not every test asks for it
/// The tasks of a scheduled plan that add up to other work or cost, all of it or what is done, than its XML says. To the minute
/// and the cent.
pub fn other_totals(p: &core_model::Project, xml: &str) -> Vec<String> {
    let mut out = vec![];
    for part in xml.split("<Task>").skip(1) {
        // What its people do comes after the tasks, but the baselines of a task say work and cost too.
        let part = part.split("<Baseline>").next().unwrap_or("");
        let says = |k: &str| part.split(&format!("<{k}>")).nth(1).and_then(|r| r.split('<').next()).unwrap_or("").to_owned();
        let Some(t) = says("UID").parse().ok().and_then(|uid| p.task(uid)) else { continue };
        let minutes = |k| {
            let text = says(k);
            let part = |from: char, to| text.split(from).nth(1).and_then(|r: &str| r.split(to).next()).and_then(|n| n.parse::<f64>().ok());
            part('T', 'H').unwrap_or(0.0) * 60.0 + part('H', 'M').unwrap_or(0.0) + part('M', 'S').unwrap_or(0.0) / 60.0
        };
        let money = |k| says(k).parse::<f64>().unwrap_or(0.0) / 100.0;
        let there = [minutes("Work"), minutes("ActualWork"), money("Cost"), money("ActualCost")];
        let c = &t.calc;
        let here = [c.work as f64, c.actual_work as f64, c.cost, c.actual_cost];
        if here.iter().zip(there).any(|(a, b)| (a - b).abs() > 1.0) {
            out.push(format!("{}: {here:?}, there {there:?}", t.name));
        }
    }
    out
}

/// The tasks of a scheduled plan that have another total or free slack than its XML says, or that are critical in only one of
/// the two. Of a finished or an inactive task slack says nothing.
pub fn other_slack(p: &core_model::Project, xml: &str) -> Vec<String> {
    let mut out = vec![];
    let says = |t: &str, k: &str| t.split(&format!("<{k}>")).nth(1).and_then(|r| r.split('<').next()).unwrap_or("").to_owned();
    for part in xml.split("<Task>").skip(1) {
        let Some(t) = says(part, "UID").parse().ok().and_then(|uid| p.task(uid)) else { continue };
        if t.calc.summary || !t.active || t.percent_complete >= 100.0 {
            continue;
        }
        let minutes = |k| says(part, k).parse::<i64>().unwrap_or(0) / 10;
        let there = (minutes("TotalSlack"), minutes("FreeSlack"), says(part, "Critical") == "1");
        let here = (t.calc.total_slack, t.calc.free_slack, t.calc.critical);
        if here != there {
            out.push(format!("{}: {here:?}, there {there:?}", t.name));
        }
    }
    out
}
