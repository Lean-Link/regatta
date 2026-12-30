use crate::codes;
use chrono::{Duration as Span, NaiveDate, NaiveDateTime, NaiveTime};
use core_model::{
    Calendar, Contour, CustomValue, CustomValues, FieldKey, FieldKind, FieldOwner, Project, Recurrence,
    ResourceKind, Shift, Task, TaskMode, Uid,
};
use scheduler::Stretch;
use exchange::fields;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Display;

/// Writes elements in the order the MSPDI schema requires.
struct Xml {
    out: String,
    depth: usize,
}

impl Xml {
    fn open(&mut self, tag: &str) {
        self.line(&format!("<{tag}>"));
        self.depth += 1;
    }
    fn close(&mut self, tag: &str) {
        self.depth -= 1;
        self.line(&format!("</{tag}>"));
    }
    fn line(&mut self, text: &str) {
        self.out.extend(std::iter::repeat_n('\t', self.depth));
        self.out.push_str(text);
        self.out.push('\n');
    }
    fn put(&mut self, tag: &str, value: impl Display) {
        let value = escape(&value.to_string());
        self.line(&format!("<{tag}>{value}</{tag}>"));
    }
    fn flag(&mut self, tag: &str, on: bool) {
        self.put(tag, u8::from(on));
    }
    fn text(&mut self, tag: &str, value: &str) {
        if !value.is_empty() {
            self.put(tag, value);
        }
    }
    fn date(&mut self, tag: &str, t: NaiveDateTime) {
        self.put(tag, codes::date(t));
    }
    fn maybe(&mut self, tag: &str, t: Option<NaiveDateTime>) {
        if let Some(t) = t {
            self.date(tag, t);
        }
    }
}

/// Escapes markup and drops characters XML cannot hold.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            '\t' | '\n' => out.push(c),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

fn clock(minute: u32) -> String {
    format!("{:02}:{:02}:00", (minute / 60) % 24, minute % 60)
}

fn working_times(x: &mut Xml, shifts: &[Shift]) {
    if shifts.is_empty() {
        return;
    }
    x.open("WorkingTimes");
    for s in shifts {
        x.open("WorkingTime");
        x.put("FromTime", clock(s.start));
        x.put("ToTime", clock(s.end));
        x.close("WorkingTime");
    }
    x.close("WorkingTimes");
}

fn period(x: &mut Xml, from: NaiveDate, to: NaiveDate) {
    x.open("TimePeriod");
    x.date("FromDate", from.and_time(NaiveTime::MIN));
    x.date("ToDate", to.and_time(NaiveTime::MIN) + Span::minutes(1439));
    x.close("TimePeriod");
}

/// MSPDI counts days from Sunday = 1; the model from Monday = 0.
fn week_days(x: &mut Xml, week: &[Option<Vec<Shift>>; 7]) {
    if week.iter().all(Option::is_none) {
        return;
    }
    x.open("WeekDays");
    for day in 1..=7usize {
        if let Some(shifts) = &week[(day + 5) % 7] {
            x.open("WeekDay");
            x.put("DayType", day);
            x.flag("DayWorking", !shifts.is_empty());
            working_times(x, shifts);
            x.close("WeekDay");
        }
    }
    x.close("WeekDays");
}

fn calendar(x: &mut Xml, c: &Calendar) {
    x.open("Calendar");
    x.put("UID", c.uid);
    x.put("Name", &c.name);
    x.flag("IsBaseCalendar", c.base_uid.is_none());
    x.flag("IsBaselineCalendar", false);
    x.put("BaseCalendarUID", c.base_uid.map_or(-1, i64::from));
    week_days(x, &c.week);
    if !c.exceptions.is_empty() {
        x.open("Exceptions");
        for e in &c.exceptions {
            x.open("Exception");
            x.flag("EnteredByOccurrences", false);
            period(x, e.from, e.to);
            let days = (e.to - e.from).num_days() + 1;
            let occurrences = match &e.recurrence {
                Recurrence::Daily => days,
                _ => e.from.iter_days().take(days.max(0) as usize).filter(|d| e.applies(*d)).count()
                    as i64,
            };
            x.put("Occurrences", occurrences);
            x.put("Name", &e.name);
            match &e.recurrence {
                Recurrence::Daily => x.put("Type", 1),
                Recurrence::Yearly => {
                    use chrono::Datelike;
                    x.put("Type", 2);
                    x.put("Month", e.from.month0());
                    x.put("MonthDay", e.from.day());
                }
                Recurrence::Weekly { days } => {
                    x.put("Type", 6);
                    x.put("Period", 1);
                    let mask: u32 = days.iter().map(|d| 1 << ((u32::from(*d) + 1) % 7)).sum();
                    x.put("DaysOfWeek", mask);
                }
            }
            x.flag("DayWorking", !e.shifts.is_empty());
            working_times(x, &e.shifts);
            x.close("Exception");
        }
        x.close("Exceptions");
    }
    if !c.work_weeks.is_empty() {
        x.open("WorkWeeks");
        for w in &c.work_weeks {
            x.open("WorkWeek");
            period(x, w.from, w.to);
            x.put("Name", &w.name);
            week_days(x, &w.week);
            x.close("WorkWeek");
        }
        x.close("WorkWeeks");
    }
    x.close("Calendar");
}

/// The whole project as a Microsoft Project XML document.
pub fn to_xml(p: &Project) -> String {
    let mut x = Xml {
        out: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".into(),
        depth: 0,
    };
    let props = &p.properties;
    let finish = p.tasks.iter().map(|t| t.calc.finish).max().unwrap_or(props.start);
    x.line("<Project xmlns=\"http://schemas.microsoft.com/project\">");
    x.depth = 1;
    x.put("SaveVersion", 14);
    x.put("Name", format!("{}.xml", props.title));
    x.put("Title", &props.title);
    x.text("Company", &props.company);
    x.text("Manager", &props.manager);
    x.text("Author", &props.author);
    x.flag("ScheduleFromStart", !props.schedule_from_finish);
    x.date("StartDate", props.start);
    x.date("FinishDate", props.finish.filter(|_| props.schedule_from_finish).unwrap_or(finish));
    x.put("FYStartDate", 1);
    x.put("CriticalSlackLimit", props.critical_slack_limit / props.time.minutes_per_day.max(1));
    x.put("CurrencyDigits", 2);
    x.put("CurrencySymbol", &props.currency_symbol);
    x.put("CurrencySymbolPosition", 0);
    x.put("CalendarUID", props.calendar_uid);
    x.put("DefaultStartTime", props.start.format("%H:%M:%S"));
    x.put("DefaultFinishTime", "17:00:00");
    x.put("MinutesPerDay", props.time.minutes_per_day);
    x.put("MinutesPerWeek", props.time.minutes_per_week);
    x.put("DaysPerMonth", props.time.days_per_month);
    x.put("DefaultTaskType", 0);
    x.put("DefaultFixedCostAccrual", 3);
    x.put("DurationFormat", 7);
    x.put("WorkFormat", 2);
    // The file's word is the other way round from the option's: a plan saved by Microsoft Project
    // with "Tasks will always honor their constraint dates" on says 0, and a file that says 1 is
    // opened with the option off (seen on 2026-12-24). Constraint dates are always kept here.
    x.flag("HonorConstraints", false);
    // Microsoft Project's own default; without it an inserted plan is calculated apart.
    x.flag("InsertedProjectsLikeSummary", true);
    x.maybe("StatusDate", props.status_date);
    x.flag("NewTasksAreManual", props.new_tasks_manual);
    // Without this Microsoft Project takes the file as edited by hand and works the progress out
    // again from the totals: work that is done lands where the rest goes on, and breaks are lost.
    x.flag("ProjectExternallyEdited", false);

    wbs_mask(&mut x, p);
    custom_fields(&mut x, p);
    x.open("Calendars");
    for c in &p.calendars {
        calendar(&mut x, c);
    }
    x.close("Calendars");
    tasks(&mut x, p);
    resources(&mut x, p);
    assignments(&mut x, p);
    x.depth = 0;
    x.line("</Project>");
    x.out
}

/// The WBS code mask, when the plan has one. Microsoft Project writes the levels in a list of their own,
/// `Masks`, but does not read them from there: only when they stand here like this.
fn wbs_mask(x: &mut Xml, p: &Project) {
    let Some(mask) = &p.properties.wbs_code else { return };
    x.open("WBSMasks");
    x.flag("VerifyUniqueCodes", true);
    x.flag("GenerateCodes", true);
    x.text("Prefix", &mask.prefix);
    for (i, l) in mask.levels.iter().enumerate() {
        x.open("WBSMask");
        x.put("Level", i + 1);
        x.put("Type", core_model::wbs::SEQUENCES.iter().position(|s| *s == l.sequence).unwrap_or(0));
        x.put("Length", if l.length == 0 { "Any".to_string() } else { l.length.to_string() });
        x.put("Separator", &l.separator);
        x.close("WBSMask");
    }
    x.close("WBSMasks");
}

/// Describes every custom field the plan has named or put a value in.
fn custom_fields(x: &mut Xml, p: &Project) {
    let mut used: BTreeSet<(FieldOwner, FieldKey)> =
        p.properties.custom_fields.iter().map(|f| (f.owner, f.key)).collect();
    used.extend(p.tasks.iter().flat_map(|t| t.custom.keys()).map(|k| (FieldOwner::Task, *k)));
    used.extend(p.resources.iter().flat_map(|r| r.custom.keys()).map(|k| (FieldOwner::Resource, *k)));
    if used.is_empty() {
        return;
    }
    lookup_tables(x, p);
    x.open("ExtendedAttributes");
    for (owner, key) in used {
        x.open("ExtendedAttribute");
        x.put("FieldID", fields::id(owner, key));
        x.put("FieldName", key.label());
        let name = p.field_name(owner, key);
        if name != key.label() {
            x.put("Alias", name);
        }
        if let Some(f) = p.custom_field(owner, key) {
            // 1: summary rows are rolled up from the tasks under them.
            if let Some(how) = f.rollup {
                x.put("RollupType", how.code());
                x.put("CalculationType", 1);
            }
            if let Some(formula) = &f.formula {
                // 2: summary rows use the formula too.
                if f.summary_formula {
                    x.put("CalculationType", 2);
                }
                x.put("Formula", scheduler::formula::portable(p, owner, formula));
            }
            if !f.list.is_empty() {
                if in_lookup_table(key) {
                    x.put("Ltuid", table_guid(owner, key));
                }
                x.flag("RestrictValues", !f.allow_other);
                x.open("ValueList");
                for (i, item) in f.list.iter().enumerate() {
                    x.open("Value");
                    x.put("ID", i + 1);
                    custom_value(x, key, &item.value);
                    if !item.description.is_empty() {
                        x.put("Description", &item.description);
                    }
                    x.close("Value");
                }
                x.close("ValueList");
            }
        }
        x.close("ExtendedAttribute");
    }
    x.close("ExtendedAttributes");
}

/// The lists of values that Microsoft Project reads: it keeps each as a lookup table of its own,
/// which the field points to, and passes over a list written inside the field (compared on
/// 2026-12-23). Lists of texts, numbers and costs; how it writes a date or a duration in such a
/// table is not known.
fn lookup_tables(x: &mut Xml, p: &Project) {
    let listed: Vec<&core_model::CustomField> =
        p.properties.custom_fields.iter().filter(|f| !f.list.is_empty() && in_lookup_table(f.key)).collect();
    if listed.is_empty() {
        return;
    }
    x.open("OutlineCodes");
    for f in listed {
        // The kinds as Microsoft Project numbers them, for the table and for each value.
        let (mask, kind) = match f.key.kind {
            FieldKind::Number => (7, 15),
            FieldKind::Cost => (5, 9),
            _ => (3, 21),
        };
        x.open("OutlineCode");
        x.put("Guid", table_guid(f.owner, f.key));
        x.flag("Enterprise", false);
        x.flag("ShowIndent", true);
        x.flag("ResourceSubstitutionEnabled", false);
        x.flag("LeafOnly", false);
        x.flag("AllLevelsRequired", false);
        x.flag("OnlyTableValuesAllowed", !f.allow_other);
        x.open("Masks");
        x.open("Mask");
        x.put("Level", 1);
        x.put("Type", mask);
        x.put("Length", 0);
        x.put("Separator", ".");
        x.close("Mask");
        x.close("Masks");
        x.open("Values");
        for (i, item) in f.list.iter().enumerate() {
            x.open("Value");
            x.put("ValueID", i + 1);
            x.put("FieldGUID", value_guid(f.owner, f.key, i));
            x.put("ParentValueID", 0);
            x.put("Type", kind);
            x.flag("IsCollapsed", false);
            custom_value(x, f.key, &item.value);
            if !item.description.is_empty() {
                x.put("Description", &item.description);
            }
            x.close("Value");
        }
        x.close("Values");
        x.close("OutlineCode");
    }
    x.close("OutlineCodes");
}

fn in_lookup_table(key: FieldKey) -> bool {
    matches!(key.kind, FieldKind::Text | FieldKind::Number | FieldKind::Cost)
}

/// The name a field's lookup table goes by in the file. Always the same for the same field, so
/// that a plan written twice gives the same file.
fn table_guid(owner: FieldOwner, key: FieldKey) -> String {
    format!("4F50584C-0000-4000-8000-{:012X}", fields::id(owner, key))
}

fn value_guid(owner: FieldOwner, key: FieldKey, index: usize) -> String {
    format!("4F505856-{:04X}-4000-8000-{:012X}", index + 1, fields::id(owner, key))
}

/// The custom values of one task or resource.
fn custom_values(x: &mut Xml, p: &Project, owner: FieldOwner, values: &CustomValues) {
    for (key, value) in values {
        x.open("ExtendedAttribute");
        x.put("FieldID", fields::id(owner, *key));
        custom_value(x, *key, value);
        // Microsoft Project keeps a value of a field with a lookup table only when the file
        // says which line of the table it is.
        let line = p
            .custom_field(owner, *key)
            .filter(|_| in_lookup_table(*key))
            .and_then(|f| f.list.iter().position(|i| core_model::custom::same(&i.value, value)));
        if let Some(i) = line {
            x.put("ValueGUID", value_guid(owner, *key, i));
        }
        x.close("ExtendedAttribute");
    }
}

fn custom_value(x: &mut Xml, key: FieldKey, value: &CustomValue) {
    match value {
        CustomValue::Text(t) => x.put("Value", t),
        // Money is written in hundredths, like every other amount in the file.
        CustomValue::Number(n) if key.kind == FieldKind::Cost => x.put("Value", codes::money(*n)),
        CustomValue::Number(n) => x.put("Value", codes::number(*n)),
        CustomValue::Flag(on) => x.flag("Value", *on),
        CustomValue::Date(d) => x.date("Value", *d),
        CustomValue::Duration(d) => {
            x.put("Value", codes::span(d.minutes));
            x.put("DurationFormat", codes::duration_format(d.unit, d.elapsed, d.estimated));
        }
    }
}

fn tasks(x: &mut Xml, p: &Project) {
    let outline = p.outline_numbers();
    let wbs = p.wbs_codes();
    let under = scheduler::under(p);
    x.open("Tasks");
    for (i, t) in p.tasks.iter().enumerate() {
        let c = &t.calc;
        x.open("Task");
        x.put("UID", t.uid);
        x.put("ID", i + 1);
        x.put("Name", &t.name);
        x.flag("Active", t.active);
        x.flag("Manual", t.mode == TaskMode::Manual);
        // A task whose only resources are cost resources is written with a fixed duration:
        // otherwise Microsoft Project, finding no work on it, opens it with no length at all
        // (seen on 2026-12-24). Nothing depends on the type while nobody works on the task.
        let mut on_it = p.assignments.iter().filter(|a| a.task_uid == t.uid).map(|a| p.resource(a.resource_uid).map(|r| r.kind));
        let amounts_only = on_it.clone().next().is_some() && on_it.all(|k| k == Some(ResourceKind::Cost));
        x.put("Type", if amounts_only { 1 } else { codes::task_type(t.task_type) });
        x.flag("IsNull", false);
        x.put("WBS", &wbs[i]);
        x.put("OutlineNumber", &outline[i]);
        x.put("OutlineLevel", t.outline_level);
        x.put("Priority", t.priority);
        x.date("Start", c.start);
        x.date("Finish", c.finish);
        let (unit, elapsed) = (t.duration.unit, t.duration.elapsed);
        // A length in days of the clock has no working time to tell a break from: Microsoft
        // Project counts the breaks of such a task into its length, and so does the file. The same goes for a fixed one.
        let breaks: i64 =
            if (elapsed || t.task_type == core_model::TaskType::FixedDuration) && !c.summary && c.parts.len() > 1 { t.live_splits().map(|s| s.gap).sum() } else { 0 };
        // Where leveling made somebody wait, or people have different days, Microsoft Project gives
        // the time somebody works on the task as its duration.
        let staggered = t.mode == TaskMode::Auto
            && t.actual_finish.is_none()
            && c.parts.len() <= 1
            && c.duration > t.duration.minutes;
        let minutes = if c.summary || staggered { c.duration } else { t.duration.minutes + breaks };
        // Where the work on a split task has got to.
        let pause = stop_and_resume(p, t, &days(p, t));
        // And so its progress runs over the breaks as well: up to where the work has got to.
        let (actual, percent) = match pause {
            Some((stop, _)) if breaks > 0 => {
                let actual = scheduler::Gaps::new(p).map_or(0, |g| g.between(p, t, c.start, stop));
                (actual, actual as f64 * 100.0 / minutes as f64)
            }
            _ if breaks > 0 && c.percent_complete >= 100.0 => (minutes, 100.0),
            _ if breaks > 0 => (0, 0.0),
            _ => (c.actual_duration, c.percent_complete),
        };
        let remaining = if breaks > 0 { minutes - actual } else { c.remaining_duration };
        let format = codes::duration_format(unit, elapsed, t.duration.estimated);
        x.put("Duration", codes::span(under[i].map_or(minutes, |u| u.2)));
        // Microsoft Project gives a manually scheduled task that leveling moved its moved dates
        // here, next to the delay.
        if t.mode == TaskMode::Manual && t.leveling_delay > 0 {
            x.date("ManualStart", c.start);
            x.date("ManualFinish", c.finish);
        } else {
            x.maybe("ManualStart", t.manual_start);
            x.maybe("ManualFinish", t.manual_finish);
        }
        if t.mode == TaskMode::Manual {
            x.put("ManualDuration", codes::span(minutes));
        }
        x.put("DurationFormat", format);
        x.put("Work", codes::span(c.work));
        if let Some((stop, resume)) = pause {
            x.date("Stop", stop);
            x.date("Resume", resume);
        }
        x.flag("ResumeValid", false);
        x.flag("EffortDriven", t.effort_driven);
        x.flag("Recurring", false);
        x.flag("OverAllocated", c.overallocated);
        x.flag("Estimated", t.duration.estimated);
        x.flag("Milestone", t.is_milestone() && !c.summary);
        x.flag("Summary", c.summary);
        x.flag("DisplayAsSummary", false);
        x.flag("Critical", c.critical);
        // A task that stands for another plan names that plan's file, as an inserted project does.
        x.flag("IsSubproject", t.subproject.is_some());
        if let Some(link) = &t.subproject {
            x.flag("IsSubprojectReadOnly", true);
            x.text("SubprojectName", &link.path);
        }
        x.date("EarlyStart", c.early_start);
        x.date("EarlyFinish", c.early_finish);
        x.date("LateStart", c.late_start);
        x.date("LateFinish", c.late_finish);
        x.put("StartVariance", c.start_variance * 10);
        x.put("FinishVariance", c.finish_variance * 10);
        x.put("WorkVariance", c.work_variance * 10);
        x.put("FreeSlack", c.free_slack * 10);
        x.put("TotalSlack", c.total_slack * 10);
        x.put("FixedCost", codes::money(t.fixed_cost));
        x.put("FixedCostAccrual", codes::accrual(t.fixed_cost_accrual));
        x.put("PercentComplete", percent.round());
        x.put("PercentWorkComplete", c.percent_work_complete.round());
        x.put("Cost", codes::money(c.cost));
        // Overtime is a part of the work; the rest is the regular work. Written only where there is some.
        let overtime: i64 = p.assignments_of(t.uid).map(|a| a.overtime_work).sum();
        if overtime > 0 {
            x.put("OvertimeWork", codes::span(overtime));
        }
        x.maybe("ActualStart", t.actual_start);
        x.maybe("ActualFinish", t.actual_finish);
        x.put("ActualDuration", codes::span(actual));
        x.put("ActualCost", codes::money(c.actual_cost));
        x.put("ActualWork", codes::span(c.actual_work));
        if overtime > 0 {
            x.put("RegularWork", codes::span((c.work - overtime).max(0)));
        }
        x.put("RemainingDuration", codes::span(remaining));
        x.put("RemainingCost", codes::money(c.remaining_cost));
        x.put("RemainingWork", codes::span(c.remaining_work));
        x.put("ConstraintType", codes::constraint(t.constraint));
        x.put("CalendarUID", t.calendar_uid.map_or(-1, i64::from));
        x.maybe("ConstraintDate", t.constraint_date);
        x.maybe("Deadline", t.deadline);
        x.flag("LevelAssignments", true);
        x.flag("LevelingCanSplit", true);
        x.put("LevelingDelay", t.leveling_delay * 10);
        x.put("LevelingDelayFormat", 8);
        x.flag("IgnoreResourceCalendar", t.ignore_resource_calendar);
        x.text("Notes", &t.notes);
        x.flag("HideBar", false);
        x.flag("Rollup", false);
        x.text("HyperlinkAddress", &t.hyperlink);
        x.put("PhysicalPercentComplete", t.physical_percent.unwrap_or(0.0).round());
        x.flag("EarnedValueMethod", t.physical_percent.is_some());
        for d in &t.predecessors {
            let (lag, format) = codes::lag(d.lag);
            x.open("PredecessorLink");
            x.put("PredecessorUID", d.predecessor);
            x.put("Type", codes::link(d.kind));
            x.flag("CrossProject", false);
            x.put("LinkLag", lag);
            x.put("LagFormat", format);
            x.close("PredecessorLink");
        }
        // A link to a task of another plan, as Microsoft Project writes one it made itself (seen
        // on 2026-12-24): a number no task of the file has, and the file's path with the row.
        for (n, l) in t.outside.iter().enumerate() {
            let (lag, format) = codes::lag(l.lag);
            x.open("PredecessorLink");
            x.put("PredecessorUID", p.highest_uid() + 1 + n as u32);
            x.put("Type", codes::link(l.kind));
            x.flag("CrossProject", true);
            x.text("CrossProjectName", &format!("{}\\{}", l.path, l.id));
            x.put("LinkLag", lag);
            x.put("LagFormat", format);
            x.close("PredecessorLink");
        }
        custom_values(x, p, FieldOwner::Task, &t.custom);
        for b in &t.baselines {
            x.open("Baseline");
            x.put("Number", b.number);
            x.flag("Interim", false);
            x.date("Start", b.start);
            x.date("Finish", b.finish);
            x.put("Duration", codes::span(b.duration));
            x.put("DurationFormat", codes::duration_format(unit, elapsed, false));
            x.flag("EstimatedDuration", false);
            x.put("Work", codes::span(b.work));
            x.put("Cost", codes::money(b.cost));
            x.close("Baseline");
        }
        x.close("Task");
    }
    x.close("Tasks");
}

fn resources(x: &mut Xml, p: &Project) {
    x.open("Resources");
    for (i, r) in p.resources.iter().enumerate() {
        let first = r.rate_at(0, p.properties.start);
        x.open("Resource");
        x.put("UID", r.uid);
        x.put("ID", i + 1);
        x.put("Name", &r.name);
        x.put("Type", u8::from(r.is_work()));
        x.flag("IsNull", false);
        x.text("Initials", &r.initials);
        x.text("Group", &r.group);
        x.text("Code", &r.code);
        x.text("EmailAddress", &r.email);
        x.text("MaterialLabel", &r.material_label);
        // Per hour, or per unit of material.
        let format = if r.kind == ResourceKind::Material { 8 } else { 2 };
        x.put("MaxUnits", codes::number(r.max_units));
        x.put("AccrueAt", codes::accrual(r.accrue_at));
        x.put("StandardRate", codes::number(first.standard));
        x.put("StandardRateFormat", format);
        x.put("OvertimeRate", codes::number(first.overtime));
        x.put("OvertimeRateFormat", format);
        x.put("CostPerUse", codes::money(first.per_use));
        x.put("CalendarUID", r.calendar_uid.map_or(-1, i64::from));
        x.text("Notes", &r.notes);
        x.flag("IsCostResource", r.kind == ResourceKind::Cost);
        custom_values(x, p, FieldOwner::Resource, &r.custom);
        x.open("Rates");
        for (table, rows) in r.rate_tables.iter().enumerate() {
            for (k, row) in rows.iter().enumerate() {
                let far = |y: i32| NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or_default();
                let start = row.from.unwrap_or(far(1984).and_time(NaiveTime::MIN));
                let end = rows
                    .get(k + 1)
                    .and_then(|n| n.from)
                    .unwrap_or(far(2049).and_time(NaiveTime::MIN));
                x.open("Rate");
                x.date("RatesFrom", start);
                x.date("RatesTo", end);
                x.put("RateTable", table);
                x.put("StandardRate", codes::number(row.standard));
                x.put("StandardRateFormat", format);
                x.put("OvertimeRate", codes::number(row.overtime));
                x.put("OvertimeRateFormat", format);
                x.put("CostPerUse", codes::money(row.per_use));
                x.close("Rate");
            }
        }
        x.close("Rates");
        x.close("Resource");
    }
    x.close("Resources");
}

/// The resource uid that stands for "nobody".
pub(crate) const NOBODY: i64 = -65535;

/// The work contour Microsoft Project gives an assignment whose days it must read from the file:
/// with any other it spreads the work by itself and the breaks are lost.
pub(crate) const CONTOURED: u32 = 8;

/// The work of a split task day by day; nothing for a task in one piece, whose work Microsoft
/// Project spreads by itself.
fn days(p: &Project, t: &Task) -> Vec<Stretch> {
    if t.calc.parts.len() < 2 {
        return vec![];
    }
    scheduler::stretches(p, t).unwrap_or_default()
}

/// Where the work that is done ends, and the next moment the task could be worked on: Microsoft
/// Project states that moment even when the task then waits, and lists the wait with the work
/// that is left.
fn stop_and_resume(p: &Project, t: &Task, days: &[Stretch]) -> Option<(NaiveDateTime, NaiveDateTime)> {
    let stop = days.iter().rfind(|d| d.done)?.finish;
    days.iter().find(|d| !d.done)?;
    Some((stop, scheduler::next_work(p, t, stop).ok()?))
}

/// The work of one assignment by the day, the way Microsoft Project lists it: each day up to the
/// same time on the next, and the days off and the breaks of a split task as stretches without
/// work. Work that is done is of type 2, work that is left of type 1. Each day's share of the
/// work follows the work contour.
fn work_by_day(
    x: &mut Xml,
    uid: impl Display + Copy,
    work: i64,
    days: &[Stretch],
    resume: Option<NaiveDateTime>,
    contour: Contour,
) {
    let total: i64 = days.iter().map(|d| d.minutes).sum();
    if total <= 0 {
        return;
    }
    let mut period = |kind: u8, from: NaiveDateTime, to: NaiveDateTime, minutes: i64| {
        x.open("TimephasedData");
        x.put("Type", kind);
        x.put("UID", uid);
        x.date("Start", from);
        x.date("Finish", to);
        x.put("Unit", 1);
        x.put("Value", codes::span(minutes));
        x.close("TimephasedData");
    };
    let (mut before, mut given) = (0, 0);
    for (i, d) in days.iter().enumerate() {
        // Each day gets its share, rounded so that the shares add up to the work.
        before += d.minutes;
        let part = match contour {
            Contour::Flat => before as f64 / total as f64,
            c => c.between(0.0, before as f64 / total as f64),
        };
        let upto = (work as f64 * part).round() as i64;
        let (minutes, kind) = (upto - given, if d.done { 2 } else { 1 });
        given = upto;
        // A wait between the work that is done and the rest belongs to the rest.
        if let Some(resume) = resume.filter(|r| i > 0 && days[i - 1].done && !d.done && *r < d.start) {
            period(1, resume, d.start, 0);
        }
        let next = days.get(i + 1).filter(|n| n.done == d.done).map(|n| n.start);
        let end = match next {
            Some(next) if d.whole => next.min(d.start + Span::days(1)),
            // The last day of its kind, or a day that stops early: up to the moment work stops.
            _ => d.finish,
        };
        period(kind, d.start, end, minutes);
        if let Some(next) = next.filter(|next| *next > end) {
            period(kind, end, next, 0);
        }
    }
}

fn assignments(x: &mut Xml, p: &Project) {
    x.open("Assignments");
    let split: HashMap<Uid, Vec<Stretch>> = p
        .tasks
        .iter()
        .map(|t| (t.uid, days(p, t)))
        .filter(|(_, days)| !days.is_empty())
        .collect();
    let pauses: HashMap<Uid, (NaiveDateTime, NaiveDateTime)> = p
        .tasks
        .iter()
        .filter_map(|t| Some((t.uid, stop_and_resume(p, t, split.get(&t.uid)?)?)))
        .collect();
    // The split tasks whose days are listed with somebody's work.
    let mut listed: HashSet<Uid> = HashSet::new();
    for a in &p.assignments {
        let Some(t) = p.task(a.task_uid) else { continue };
        let is_work = p.resource(a.resource_uid).is_some_and(|r| r.is_work());
        let named = Contour::ALL.iter().position(|c| *c == a.contour).filter(|n| *n > 0 && is_work);
        // The days of a split task, and those of work with a contour: without its days in the
        // file, Microsoft Project halves the work of a bell on a task of fixed duration.
        let own = match named {
            Some(_) if !split.contains_key(&t.uid) => scheduler::stretches(p, t).unwrap_or_default(),
            _ => vec![],
        };
        let days = split.get(&t.uid).filter(|_| is_work).or(Some(&own).filter(|o| !o.is_empty()));
        let pause = days.and_then(|_| pauses.get(&t.uid)).copied();
        x.open("Assignment");
        x.put("UID", a.uid);
        x.put("TaskUID", a.task_uid);
        x.put("ResourceUID", a.resource_uid);
        // A quantity of material is written as if it were hours of work: Microsoft Project reads it
        // from there and not from Units. PercentWorkComplete is left out on purpose: with it,
        // Microsoft Project drops the progress of a task that is partly done.
        let kind = p.resource(a.resource_uid).map(|r| r.kind);
        let material = kind == Some(ResourceKind::Material);
        let quantity = (a.units * 60.0).round() as i64;
        let work = if material { quantity } else { a.work };
        let done = (work as f64 * a.done(t.percent_complete / 100.0)).round() as i64;
        // When this person works: with the task, or after the others if leveling made them wait.
        let turn = scheduler::assignment_parts(p, t, a).ok().filter(|x| !x.is_empty());
        let begins = turn.as_ref().map_or(t.calc.start, |x| x[0].start);
        let ends = turn.as_ref().map_or(t.calc.finish, |x| x[x.len() - 1].finish);
        // An amount of a cost resource: Microsoft Project keeps it only when the assignment is
        // written the way it writes one itself, without a length (it finishes when it starts),
        // without units and with the cost that is left (found on 2026-12-24 by typing an amount
        // there; five other ways of writing it all came back as 0).
        let amount = kind == Some(ResourceKind::Cost);
        let ends = if amount { begins } else { ends };
        if amount {
            let spent = (a.cost * t.percent_complete / 100.0 * 100.0).round() / 100.0;
            x.put("ActualCost", codes::money(spent));
        }
        if t.percent_complete >= 100.0 {
            x.date("ActualFinish", ends);
        }
        if t.percent_complete > 0.0 {
            x.date("ActualStart", begins);
        }
        x.put("ActualWork", codes::span(done));
        x.put("Cost", codes::money(a.cost));
        x.put("CostRateTable", a.rate_table);
        if a.delay > 0 {
            // In tenths of a minute of working time.
            x.put("Delay", a.delay * 10);
        }
        x.date("Finish", ends);
        x.flag("FixedMaterial", material);
        if a.leveling_delay > 0 {
            // In tenths of a minute of working time; 39 is the format Microsoft Project gives it.
            x.put("LevelingDelay", a.leveling_delay * 10);
            x.put("LevelingDelayFormat", 39);
        }
        x.put("OvertimeWork", codes::span(a.overtime_work));
        if a.overtime_work > 0 {
            x.put("RegularWork", codes::span((work - a.overtime_work).max(0)));
        }
        if amount {
            let spent = (a.cost * t.percent_complete / 100.0 * 100.0).round() / 100.0;
            x.put("RemainingCost", codes::money(a.cost - spent));
        }
        x.put("RemainingWork", codes::span(work - done));
        x.date("Start", begins);
        if let Some((stop, resume)) = pause {
            x.date("Stop", stop);
            x.date("Resume", resume);
        }
        if !amount {
            x.put("Units", codes::number(a.units));
        }
        x.put("Work", codes::span(work));
        match named {
            // A contour with a name on a task in one piece, with Microsoft Project's number.
            Some(n) if !split.contains_key(&t.uid) => x.put("WorkContour", n),
            _ if days.is_some() => x.put("WorkContour", CONTOURED),
            _ => {}
        }
        for b in &a.baselines {
            x.open("Baseline");
            x.put("Number", b.number);
            x.date("Start", b.start);
            x.date("Finish", b.finish);
            x.put("Work", codes::span(if material { quantity } else { b.work }));
            x.put("Cost", codes::money(b.cost));
            x.close("Baseline");
        }
        if let Some(days) = days {
            work_by_day(x, a.uid, work, days, pause.map(|p| p.1), a.contour);
            if split.contains_key(&t.uid) {
                listed.insert(t.uid);
            }
        }
        x.close("Assignment");
    }
    // Work that nobody has been given yet. A split task without anybody's work gets this entry
    // too, as long as the task itself, so that its days can be listed: Microsoft Project writes
    // one like it for every task without people.
    let mut uid = p.assignments.iter().map(|a| a.uid).max().unwrap_or(0);
    for t in &p.tasks {
        let days = split.get(&t.uid).filter(|_| t.unassigned_work > 0 || !listed.contains(&t.uid));
        if t.unassigned_work <= 0 && days.is_none() {
            continue;
        }
        let work = if t.unassigned_work > 0 { t.unassigned_work } else { t.duration.minutes };
        uid += 1;
        x.open("Assignment");
        x.put("UID", uid);
        x.put("TaskUID", t.uid);
        x.put("ResourceUID", NOBODY);
        x.date("Finish", t.calc.finish);
        x.date("Start", t.calc.start);
        let pause = days.and_then(|_| pauses.get(&t.uid)).copied();
        if let Some((stop, resume)) = pause {
            x.date("Stop", stop);
            x.date("Resume", resume);
        }
        x.put("Units", 1);
        x.put("Work", codes::span(work));
        if let Some(days) = days {
            x.put("WorkContour", CONTOURED);
            work_by_day(x, uid, work, days, pause.map(|p| p.1), Contour::Flat);
        }
        x.close("Assignment");
    }
    x.close("Assignments");
}
