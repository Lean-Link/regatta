use crate::{codes, MspdiError};
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use core_model::{
    custom, project::Properties, Assignment, AssignmentBaseline, Baseline, Calendar, CalendarException, CostRate,
    CustomField, CustomValue, CustomValues, DayHours, Dependency, FieldKind, FieldOwner, LagKind, LinkType, ListItem,
    OutsideLink, Project, Recurrence, Resource, ResourceKind, Shift, Task, TaskMode, TimeSettings, WorkWeek,
};
use exchange::custom::Described;
use exchange::{count, fields, listing, AssignmentRow, Exchange, Imported, Listed, On, Repeats, ResourceRow, TaskRow};
use roxmltree::Node;
use std::collections::HashMap;
use std::str::FromStr;

/// The value a task or resource has in each of its custom fields.
fn custom_values(e: El, owner: FieldOwner) -> CustomValues {
    let mut values = CustomValues::new();
    for x in e.all("ExtendedAttribute") {
        let Some((_, key)) = x.num::<u32>("FieldID").and_then(fields::of).filter(|f| f.0 == owner)
        else {
            continue;
        };
        custom::put(&mut values, key, custom_value(x, key.kind));
    }
    values
}

/// The `Value` written inside `x`, as a field of this kind holds it.
fn custom_value(x: El, kind: FieldKind) -> Option<CustomValue> {
    match kind {
        FieldKind::Text => x.text("Value").map(|t| CustomValue::Text(t.to_string())),
        FieldKind::Number => x.num::<f64>("Value").filter(|n| n.is_finite()).map(CustomValue::Number),
        FieldKind::Cost => x.get("Value").map(|_| CustomValue::Number(x.money("Value"))),
        FieldKind::Flag => Some(CustomValue::Flag(x.flag("Value"))),
        FieldKind::Date | FieldKind::Start | FieldKind::Finish => x.date("Value").map(CustomValue::Date),
        // Below zero too: a formula may give that, as slack can be.
        FieldKind::Duration => x.span("Value").map(|minutes| {
            CustomValue::Duration(codes::duration(minutes, x.num("DurationFormat"), false))
        }),
    }
}

/// What the file says about its custom fields: names, formulas and lists of values. And notes
/// on what could not be kept: fields of a kind there is no place for, formulas that read
/// something there is no name for here, and outline codes.
fn custom_fields(root: El, notes: &mut Vec<String>) -> Vec<CustomField> {
    let mut described: Vec<Described> = vec![];
    // The fields the file describes that have no place here, by their number.
    let mut strange: HashMap<u32, &str> = HashMap::new();
    // Microsoft Project keeps a list of values as a lookup table of its own, which the field
    // points to by the table's name.
    let tables: HashMap<String, El> = root
        .list("OutlineCodes", "OutlineCode")
        .filter_map(|t| Some((t.text("Guid")?.trim().to_uppercase(), t)))
        .collect();
    let mut unread = vec![];
    for d in root.list("ExtendedAttributes", "ExtendedAttribute") {
        let Some(number) = d.num::<u32>("FieldID") else { continue };
        let name = d.text("Alias").or(d.text("FieldName")).map(str::trim).filter(|n| !n.is_empty());
        let Some((owner, key)) = fields::of(number) else {
            strange.insert(number, name.unwrap_or("a field without a name"));
            continue;
        };
        let mut field = Described::new(owner, key);
        field.alias = d.text("Alias").map(|a| a.trim().to_string()).filter(|a| !a.is_empty());
        let table = d.text("Ltuid").and_then(|g| tables.get(&g.trim().to_uppercase()));
        let lines = match table {
            // How it writes a date or a duration in a lookup table is not known.
            Some(_) if !matches!(key.kind, FieldKind::Text | FieldKind::Number | FieldKind::Cost) => {
                unread.push(name.unwrap_or_default().to_string());
                None
            }
            Some(t) => t.get("Values"),
            None => d.get("ValueList"),
        };
        for item in lines.into_iter().flat_map(|l| l.all("Value")) {
            let Some(value) = custom_value(item, key.kind) else { continue };
            let description = item.text("Description").unwrap_or_default().trim().to_string();
            field.list.push(ListItem { value, description });
        }
        // Without a word about it, a list takes nothing else: that is how Microsoft Project
        // makes one.
        field.allow_other = match table {
            Some(t) => t.get("OnlyTableValuesAllowed").is_some() && !t.flag("OnlyTableValuesAllowed"),
            None => d.get("RestrictValues").is_some() && !d.flag("RestrictValues"),
        };
        field.rollup = d.num::<u32>("RollupType").filter(|_| d.num::<u32>("CalculationType") == Some(1));
        // A formula that is switched off stays in the file. Microsoft Project gives a field it works out a
        // table name, and one it does not work out none.
        let off = d.get("Guid").is_some() && d.get("Ltuid").is_none();
        field.formula = d.text("Formula").filter(|_| !off).map(str::to_string);
        field.summary_formula = d.num::<u32>("CalculationType") == Some(2);
        described.push(field);
    }

    let (mut used, mut values, mut codes) = (Vec::<&str>::new(), 0, 0);
    for (list, item) in [("Tasks", "Task"), ("Resources", "Resource"), ("Assignments", "Assignment")] {
        for e in root.list(list, item) {
            codes += e.all("OutlineCode").count();
            for x in e.all("ExtendedAttribute") {
                // Microsoft Project also keeps values of its own here, under numbers the file
                // does not describe; those are passed over.
                let Some(name) = x.num::<u32>("FieldID").and_then(|n| strange.get(&n)) else { continue };
                values += 1;
                if !used.contains(name) {
                    used.push(name);
                }
            }
        }
    }
    if values > 0 {
        notes.push(format!(
            "Some custom fields are of a kind that is not kept: {} ({}).",
            listing(&used),
            count(values, "value", "values")
        ));
    }
    let named = exchange::custom::custom_fields(described, notes);
    if !unread.is_empty() {
        notes.push(format!(
            "The list of values of {} is not kept: only lists of texts, numbers and costs can be read.",
            listing(&unread)
        ));
    }
    notes.extend(exchange::no_outline_codes(codes));
    named
}

/// The stretches for which the file lists work of an assignment, and how much.
fn busy(a: El<'_>) -> impl Iterator<Item = Listed> + '_ {
    // 1 is work still to do, 2 is work done. That of a cost is a few seconds a day, and no break for it.
    let any = |d: &El| d.text("Value").is_some_and(|v| v.contains(|c| matches!(c, '1'..='9')));
    a.all("TimephasedData")
        .filter(move |d| matches!(d.num::<u32>("Type"), Some(1 | 2)) && any(d))
        .filter_map(|d| Some((d.date("Start")?, d.date("Finish")?, d.span("Value")?)))
        .filter(|(from, to, _)| to > from)
}

#[derive(Clone, Copy)]
struct El<'a>(Node<'a, 'a>);

impl<'a> El<'a> {
    fn all(self, tag: &'static str) -> impl Iterator<Item = El<'a>> {
        self.0.children().filter(move |n| n.tag_name().name() == tag).map(El)
    }
    fn get(self, tag: &'static str) -> Option<El<'a>> {
        self.all(tag).next()
    }
    /// The items of a list element: `list("Tasks", "Task")`.
    fn list(self, list: &'static str, item: &'static str) -> impl Iterator<Item = El<'a>> {
        self.get(list).into_iter().flat_map(move |l| l.all(item))
    }
    fn text(self, tag: &'static str) -> Option<&'a str> {
        self.get(tag).and_then(|n| n.0.text())
    }
    fn string(self, tag: &'static str) -> String {
        self.text(tag).unwrap_or_default().to_string()
    }
    fn num<T: FromStr>(self, tag: &'static str) -> Option<T> {
        self.text(tag)?.trim().parse().ok()
    }
    fn real(self, tag: &'static str) -> f64 {
        self.num::<f64>(tag).filter(|v| v.is_finite()).unwrap_or(0.0)
    }
    fn money(self, tag: &'static str) -> f64 {
        self.real(tag) / 100.0
    }
    fn flag(self, tag: &'static str) -> bool {
        matches!(self.text(tag).map(str::trim), Some("1" | "true"))
    }
    fn date(self, tag: &'static str) -> Option<NaiveDateTime> {
        codes::parse_date(self.text(tag)?)
    }
    fn span(self, tag: &'static str) -> Option<i64> {
        codes::parse_span(self.text(tag)?)
    }
    fn uid(self, tag: &'static str) -> Option<u32> {
        self.num::<i64>(tag).and_then(|v| u32::try_from(v).ok())
    }
}

fn shifts(e: El) -> DayHours {
    let minute = |text: &str| {
        let mut parts = text.trim().split(':').map(|p| p.parse::<u32>().unwrap_or(0));
        parts.next().unwrap_or(0) * 60 + parts.next().unwrap_or(0)
    };
    let all: Vec<Shift> = e
        .list("WorkingTimes", "WorkingTime")
        .filter_map(|w| {
            let (from, to) = (minute(w.text("FromTime")?), minute(w.text("ToTime")?));
            // An end of 00:00 means midnight at the end of the day.
            Some(Shift::new(from, if to == 0 { 1440 } else { to }))
        })
        .collect();
    Calendar::normalize_shifts(&all)
}

/// `DayWorking` without times means the default working day.
fn day_hours(e: El) -> DayHours {
    let hours = shifts(e);
    if e.flag("DayWorking") && hours.is_empty() {
        vec![Shift::hours(8, 12), Shift::hours(13, 17)]
    } else if e.flag("DayWorking") {
        hours
    } else {
        vec![]
    }
}

fn period(e: El) -> Option<(NaiveDate, NaiveDate)> {
    let t = e.get("TimePeriod")?;
    let (from, to) = (t.date("FromDate")?.date(), t.date("ToDate")?.date());
    Some((from, to.max(from)))
}

fn week(e: El) -> [Option<DayHours>; 7] {
    let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| None);
    for d in e.list("WeekDays", "WeekDay") {
        if let Some(day @ 1..=7) = d.num::<usize>("DayType") {
            week[(day + 5) % 7] = Some(day_hours(d));
        }
    }
    week
}

fn calendar(e: El, notes: &mut Vec<String>) -> Option<Calendar> {
    let name = e.string("Name");
    let mut all = vec![];
    for x in e.list("Exceptions", "Exception") {
        let Some((from, to)) = period(x) else { continue };
        let title = x.string("Name");
        let every = x.num("Period").unwrap_or(1);
        let on_day = || x.num("MonthDay").map(On::Day);
        let on_nth = || {
            let days = match x.num::<u8>("MonthItem")? {
                0 => (0..7).collect(),
                1 => (0..5).collect(),
                2 => vec![5, 6],
                // Sunday comes first.
                n @ 3..=9 => vec![(n + 3) % 7],
                _ => return None,
            };
            Some(On::Nth { nth: x.num::<u32>("MonthPosition")?.min(4) + 1, days })
        };
        let yearly = |on: Option<On>| Some(Repeats::Yearly { month: x.num::<u32>("Month")?.min(11) + 1, on: on? });
        let monthly = |on: Option<On>| Some(Repeats::Monthly { every, on: on? });
        let repeats = match x.num::<u32>("Type").unwrap_or(1) {
            1 | 9 => Some(Repeats::Daily),
            2 => yearly(on_day()).or_else(|| Some(Repeats::Yearly { month: from.month(), on: On::Day(from.day()) })),
            3 => yearly(on_nth()),
            4 => monthly(on_day()),
            5 => monthly(on_nth()),
            6 => {
                let mask = x.num::<u32>("DaysOfWeek").unwrap_or(0);
                let days = (0..7u8).filter(|d| mask & (1 << ((u32::from(*d) + 1) % 7)) != 0).collect();
                Some(Repeats::Weekly { days, every })
            }
            7 => Some(Repeats::EveryDays(every)),
            _ => None,
        };
        let repeats = repeats.unwrap_or(Repeats::Unknown);
        all.push(exchange::Except { name: title, from, to, shifts: day_hours(x), repeats });
    }
    let mut exceptions = exchange::exceptions(&name, &all, notes).concat();
    // Files from Project 2003 keep exceptions among the week days, as day type 0.
    if exceptions.is_empty() {
        for d in e.list("WeekDays", "WeekDay").filter(|d| d.num::<u32>("DayType") == Some(0)) {
            if let Some((from, to)) = period(d) {
                exceptions.push(CalendarException {
                    name: "Exception".into(),
                    from,
                    to,
                    shifts: day_hours(d),
                    recurrence: Recurrence::Daily,
                });
            }
        }
    }
    let work_weeks = e
        .list("WorkWeeks", "WorkWeek")
        .filter_map(|w| {
            let (from, to) = period(w)?;
            Some(WorkWeek { name: w.string("Name"), from, to, week: week(w) })
        })
        .collect();
    let base_uid = e.uid("BaseCalendarUID").filter(|b| Some(*b) != e.uid("UID"));
    let mut week = week(e);
    if base_uid.is_none() {
        for day in &mut week {
            day.get_or_insert_with(Vec::new);
        }
    }
    Some(Calendar { uid: e.uid("UID")?, name, base_uid, week, exceptions, work_weeks })
}

/// The WBS code mask of the file, if it names any level or a prefix.
fn wbs_mask(root: El) -> Option<core_model::WbsCode> {
    let masks = root.get("WBSMasks")?;
    // Microsoft Project writes the levels in a list of their own, and reads them when they stand without it.
    let levels: Vec<core_model::WbsLevel> = masks
        .list("Masks", "WBSMask")
        .chain(masks.all("WBSMask"))
        .map(|m| core_model::WbsLevel {
            sequence: core_model::wbs::SEQUENCES[m.num::<usize>("Type").unwrap_or(0).min(3)].to_string(),
            length: m.num::<u8>("Length").unwrap_or(0).min(core_model::wbs::MOST.1),
            separator: m.text("Separator").filter(|s| core_model::wbs::SEPARATORS.contains(s)).unwrap_or(".").to_string(),
        })
        .take(core_model::wbs::MOST.0)
        .collect();
    let prefix = masks.string("Prefix");
    (!levels.is_empty() || !prefix.trim().is_empty()).then(|| core_model::WbsCode { prefix, levels }.checked().ok()).flatten()
}

fn task(e: El, time: &TimeSettings) -> Option<TaskRow> {
    let estimated = e.flag("Estimated");
    // Of a summary scheduled by hand that is how long what is under it takes; its own length stands beside it.
    let own = e.span("ManualDuration").filter(|_| e.flag("Manual") && e.flag("Summary"));
    let minutes = own.or(e.span("Duration")).unwrap_or(time.minutes_per_day).max(0);
    let duration = codes::duration(minutes, e.num("DurationFormat"), estimated);
    let mut t = Task::new(e.uid("UID")?, &e.string("Name"), duration);
    t.outline_level = e.num("OutlineLevel").unwrap_or(1);
    t.active = e.get("Active").is_none() || e.flag("Active");
    if e.flag("Manual") {
        t.mode = TaskMode::Manual;
    }
    t.manual_start = e.date("ManualStart");
    t.manual_finish = e.date("ManualFinish");
    t.task_type = codes::parse_task_type(e.num("Type").unwrap_or(0));
    t.effort_driven = e.flag("EffortDriven");
    t.milestone = e.flag("Milestone");
    t.priority = e.num::<u32>("Priority").unwrap_or(500);
    t.fixed_cost = e.money("FixedCost");
    t.fixed_cost_accrual = codes::parse_accrual(e.num("FixedCostAccrual").unwrap_or(3));
    t.percent_complete = e.real("PercentComplete");
    t.actual_start = e.date("ActualStart");
    t.actual_finish = e.date("ActualFinish");
    t.constraint_date = e.date("ConstraintDate");
    t.constraint = codes::parse_constraint(e.num("ConstraintType").unwrap_or(0));
    t.calendar_uid = e.uid("CalendarUID");
    t.deadline = e.date("Deadline");
    t.leveling_delay = e.num::<i64>("LevelingDelay").unwrap_or(0) / 10;
    t.ignore_resource_calendar = e.flag("IgnoreResourceCalendar");
    t.notes = e.string("Notes");
    t.hyperlink = e.string("HyperlinkAddress");
    if e.flag("EarnedValueMethod") {
        t.physical_percent = Some(e.real("PhysicalPercentComplete"));
    }
    t.wbs = e
        .text("WBS")
        .filter(|w| Some(*w) != e.text("OutlineNumber") && !w.is_empty())
        .map(str::to_string);
    let mut clock_percent = vec![];
    for l in e.all("PredecessorLink") {
        let lag =
            codes::parse_lag(l.num("LinkLag").unwrap_or(0), l.num("LagFormat").unwrap_or(7));
        let kind = codes::parse_link(l.num("Type").unwrap_or(1));
        if l.flag("CrossProject") {
            // A task of another plan: the file's path, a backslash and the row. Until that plan
            // is read again, the link holds the task where the file has it.
            let name = l.string("CrossProjectName");
            let Some((path, id)) = name.rsplit_once('\\').and_then(|(f, n)| Some((f, n.parse().ok()?))) else { continue };
            let at = match kind {
                LinkType::Fs | LinkType::Ss => e.date("Start"),
                LinkType::Ff | LinkType::Sf => e.date("Finish"),
            };
            let Some(at) = at else { continue };
            t.outside.push(OutsideLink { path: path.to_string(), id, name: String::new(), kind, lag, start: at, finish: at });
            continue;
        }
        let Some(predecessor) = l.uid("PredecessorUID") else { continue };
        if matches!(l.num::<u32>("LagFormat"), Some(20 | 52)) {
            clock_percent.push(predecessor);
        }
        t.predecessors.push(Dependency { predecessor, kind, lag });
    }
    for b in e.all("Baseline") {
        if let (Some(number @ 0..=10), Some(start), Some(finish)) =
            (b.num::<u8>("Number"), b.date("Start"), b.date("Finish"))
        {
            t.baselines.push(Baseline {
                number,
                start,
                finish,
                duration: b.span("Duration").unwrap_or(0),
                work: b.span("Work").unwrap_or(0),
                cost: b.money("Cost"),
            });
        }
    }
    t.custom = custom_values(e, FieldOwner::Task);
    Some(TaskRow {
        task: t,
        start: e.date("Start"),
        finish: e.date("Finish"),
        stop: e.date("Stop"),
        resume: e.date("Resume"),
        no_work: e.span("Work") == Some(0),
        inserted: e.flag("IsSubproject"),
        inserted_path: e.text("SubprojectName").map(str::trim).filter(|p| !p.is_empty()).map(str::to_string),
        clock_percent,
        recurring: e.flag("Recurring"),
        partial_hyperlink: partial_hyperlink(e),
        words_for_dates: ["StartText", "FinishText", "DurationText"].iter().any(|n| !e.string(n).trim().is_empty()),
        contact: e.text("Contact").is_some_and(|c| !c.trim().is_empty()),
    })
}

/// Of a hyperlink only the address is kept. The file always gives it a name too: the address, unless another was typed.
fn partial_hyperlink(e: El) -> bool {
    let (name, address) = (e.string("Hyperlink"), e.string("HyperlinkAddress"));
    !address.contains(name.trim()) || !e.string("HyperlinkSubAddress").trim().is_empty()
}

fn resource(e: El) -> Option<ResourceRow> {
    let kind = if e.flag("IsCostResource") {
        ResourceKind::Cost
    } else if e.num::<u32>("Type") == Some(0) {
        ResourceKind::Material
    } else {
        ResourceKind::Work
    };
    let mut r = Resource::new(e.uid("UID")?, &e.string("Name"), kind);
    if let Some(i) = e.text("Initials") {
        r.initials = i.into();
    }
    r.group = e.string("Group");
    r.code = e.string("Code");
    r.email = e.string("EmailAddress");
    r.material_label = e.string("MaterialLabel");
    r.max_units = e.num::<f64>("MaxUnits").filter(|u| u.is_finite() && *u >= 0.0).unwrap_or(1.0);
    // One stretch without limits is no more than the maximum written above. That maximum is the one of the day
    // the file was saved, so where it changes the most there ever is stands for it.
    let stretches = || e.list("AvailabilityPeriods", "AvailabilityPeriod");
    let limits = |p: El| [p.date("AvailableFrom"), p.date("AvailableTo")].into_iter().flatten().any(|d| (1985..2049).contains(&d.year()));
    let changing = stretches().any(limits);
    if changing {
        r.max_units = stretches().filter_map(|p| p.num("AvailableUnits")).filter(|u: &f64| u.is_finite()).fold(0.0, f64::max);
    }
    r.accrue_at = codes::parse_accrual(e.num("AccrueAt").unwrap_or(3));
    r.calendar_uid = e.uid("CalendarUID");
    r.notes = e.string("Notes");
    // Always per hour, or per unit of material: the format beside a rate only says how it is shown.
    let rate = |e: El, from| CostRate {
        from,
        standard: e.real("StandardRate"),
        overtime: e.real("OvertimeRate"),
        per_use: e.money("CostPerUse"),
    };
    r.rate_tables = Default::default();
    for row in e.list("Rates", "Rate") {
        if let Some(table @ 0..=4) = row.num::<usize>("RateTable") {
            r.rate_tables[table].push(rate(row, row.date("RatesFrom")));
        }
    }
    r.custom = custom_values(e, FieldOwner::Resource);
    Some(ResourceRow {
        rate: rate(e, None),
        changing,
        budget: e.flag("IsBudget"),
        hyperlink: partial_hyperlink(e) || e.text("HyperlinkAddress").is_some_and(|a| !a.is_empty()),
        resource: r,
    })
}

fn assignment(e: El) -> Option<AssignmentRow> {
    let mut a = Assignment::new(e.uid("UID")?, e.uid("TaskUID")?, 0, e.num("Units").unwrap_or(1.0));
    a.work = e.span("Work").unwrap_or(0);
    a.overtime_work = e.span("OvertimeWork").unwrap_or(0);
    a.rate_table = e.num::<u8>("CostRateTable").unwrap_or(0);
    // In tenths of a minute of working time.
    a.leveling_delay = e.num::<i64>("LevelingDelay").unwrap_or(0) / 10;
    a.delay = e.num::<i64>("Delay").unwrap_or(0) / 10;
    a.cost = e.money("Cost");
    for b in e.all("Baseline") {
        if let (Some(number @ 0..=10), Some(start), Some(finish)) =
            (b.num::<u8>("Number"), b.date("Start"), b.date("Finish"))
        {
            let (work, cost) = (b.span("Work").unwrap_or(0), b.money("Cost"));
            a.baselines.push(AssignmentBaseline { number, work, cost, start, finish });
        }
    }
    Some(AssignmentRow {
        assignment: a,
        resource_uid: e.uid("ResourceUID"),
        contour: e.num("WorkContour").unwrap_or(0),
        days: busy(e).collect(),
        leveled: vec![],
        by_time: e.num::<i64>("RateScale").unwrap_or(0) > 0,
        notes: e.text("Notes").is_some_and(|n| !n.trim().is_empty()),
    })
}

/// The file does not say when a task of another plan is, only when the task that waits for it is. That is after
/// the lag of the link, which the scheduler will add again.
fn before_the_lag(p: &mut Project) {
    let time = scheduler::WorkTime::new(&p.calendars, p.properties.calendar_uid);
    for l in p.tasks.iter_mut().flat_map(|t| &mut t.outside) {
        let (at, lag) = (l.start, l.lag.value);
        let before = match (l.lag.kind, &time) {
            (LagKind::Elapsed, _) => at.checked_sub_signed(chrono::TimeDelta::try_minutes(lag).unwrap_or_default()),
            (LagKind::Working, Some(time)) => Some(time.subtract_working_duration(at, lag)),
            // A percentage of a length that nobody here knows.
            _ => None,
        };
        (l.start, l.finish) = (before.unwrap_or(at), before.unwrap_or(at));
    }
}

/// Reads a Microsoft Project XML document. Dates are recalculated by the scheduler afterwards.
pub fn from_xml(text: &str) -> Result<Imported, MspdiError> {
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))?;
    let root = El(doc.root_element());
    if root.0.tag_name().name() != "Project" {
        return Err(MspdiError::NotAProject);
    }
    let mut notes = vec![];
    let positive = |tag, default| root.num::<i64>(tag).filter(|v| *v > 0).unwrap_or(default);
    let time = TimeSettings {
        minutes_per_day: positive("MinutesPerDay", 480),
        minutes_per_week: positive("MinutesPerWeek", 2400),
        days_per_month: positive("DaysPerMonth", 20),
    };

    let calendars: Vec<Calendar> = root.list("Calendars", "Calendar").filter_map(|c| calendar(c, &mut notes)).collect();
    let tasks: Vec<TaskRow> = root
        .list("Tasks", "Task")
        // Blank rows, and row 0, which stands for the project itself.
        .filter(|t| !t.flag("IsNull") && t.num::<u32>("OutlineLevel") != Some(0))
        .filter_map(|t| task(t, &time))
        .collect();
    let resources = root
        .list("Resources", "Resource")
        .filter(|r| !r.flag("IsNull") && r.uid("UID") != Some(0))
        .filter_map(resource)
        .collect();
    let earliest = root.list("Tasks", "Task").filter_map(|t| t.date("Start")).min();
    let title = root
        .text("Title")
        .map(str::to_string)
        .or_else(|| root.text("Name").map(|n| n.trim_end_matches(".xml").to_string()))
        .unwrap_or_else(|| "Project".into());
    let start = root.date("StartDate").or(earliest).unwrap_or_default();
    let properties = Properties {
        author: root.string("Author"),
        manager: root.string("Manager"),
        company: root.string("Company"),
        start,
        finish: root.date("FinishDate"),
        schedule_from_finish: root.text("ScheduleFromStart").map(str::trim) == Some("0"),
        status_date: root.date("StatusDate"),
        time,
        // Microsoft Project leaves out a sign that is empty, and nothing else about the currency.
        currency_symbol: match (root.get("CurrencySymbol"), root.get("CurrencyDigits")) {
            (Some(sign), _) => sign.0.text().unwrap_or_default().into(),
            (None, Some(_)) => String::new(),
            _ => "$".into(),
        },
        critical_slack_limit: root.num::<i64>("CriticalSlackLimit").unwrap_or(0) * time.minutes_per_day,
        new_tasks_manual: root.flag("NewTasksAreManual"),
        custom_fields: custom_fields(root, &mut notes),
        wbs_code: wbs_mask(root),
        ..Project::new(&title, start.date()).properties
    };
    let exchange = Exchange {
        properties,
        calendar_uid: root.uid("CalendarUID"),
        calendars,
        tasks,
        resources,
        assignments: root.list("Assignments", "Assignment").filter_map(assignment).collect(),
        notes,
    };
    let mut out = exchange.into_project()?;
    before_the_lag(&mut out.project);
    // A task with nothing but cost resources is written with a fixed duration, so that
    // Microsoft Project keeps its length; read back, it is the usual kind of task again.
    for i in 0..out.project.tasks.len() {
        let uid = out.project.tasks[i].uid;
        let mut kinds =
            out.project.assignments.iter().filter(|a| a.task_uid == uid).map(|a| out.project.resource(a.resource_uid).map(|r| r.kind));
        if kinds.clone().next().is_some() && kinds.all(|k| k == Some(ResourceKind::Cost)) {
            out.project.tasks[i].task_type = core_model::TaskType::default();
        }
    }
    Ok(out)
}
