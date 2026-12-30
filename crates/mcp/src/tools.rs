//! The tools: what an assistant may ask of a plan, and how each is answered.

use app_core::App;
use chrono::{Datelike, NaiveDate};
use core_model::{Assignment, Duration, Project, Task, TaskMode, Uid};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

type Answer = Result<Value, String>;

/// Commands of the application that `run_command` passes on. Files, the safety copy and the
/// window's own questions are not among them.
const PASSED_ON: [&str; 24] = [
    "respectLinks",
    "reschedule",
    "shiftTasks",
    "moveToStatus",
    "setWbsCode",
    "putResource",
    "copyTasks",
    "collapse",
    "setLink",
    "removeLink",
    "markOnTrack",
    "moveProject",
    "setCustomFields",
    "assign",
    "unassign",
    "reassign",
    "setAssignment",
    "newCalendar",
    "putCalendar",
    "deleteCalendar",
    "splitTask",
    "moveSplit",
    "joinTask",
    "calculate",
];

/// The starter plans `new_plan` can begin with, by the application's names for them.
const TEMPLATES: [&str; 3] = ["software", "construction", "event"];

/// The most periods `work_over_time` answers with; more than that is too long to read.
const MOST_PERIODS: usize = 2000;

const TASK_FIELDS: &str = "Fields of a task: name; duration ('3d', '2w', '4h', '1.5d', '2ed' for elapsed days, \
'0d' makes a milestone); start and finish (a date such as '2026-01-05', optionally with a time '2026-01-05 13:00'; \
on an automatic task a typed start becomes a start-no-earlier-than constraint); percentComplete (0 to 100); \
predecessors (row ids with an optional link type and lag: '3', '3SS', '3FS+2d,5FF-1d'; empty removes them); \
resourceNames ('Ann,Bob[50%],Paint[3]'; unknown names become new resources; empty removes them); work ('16h'); \
mode ('auto' or 'manual'); constraint (ASAP, ALAP, MSO, MFO, SNET, SNLT, FNET, FNLT) and constraintDate; deadline; \
priority (0 to 1000); milestone, active, effortDriven, timeline, estimated (true or false); taskType (fixedUnits, \
fixedDuration, fixedWork); fixedCost and fixedCostAccrual ('start', 'prorated' or 'end'); wbs; notes; hyperlink; \
calendar (a calendar uid from list_calendars, or null) and ignoreResourceCalendar (true or false); actualStart; \
actualFinish; physicalPercent (0 to 100, or empty); levelingDelay; barColor ('#2f6fde', or empty); and custom \
fields by key, such as text1, number3, flag2, date1.";

const RESOURCE_FIELDS: &str = "Fields of a resource: name; kind ('work', 'material' or 'cost'); maxUnits ('100%', \
'50%'); standardRate and overtimeRate (an amount per hour such as '40' or '40/h', or per unit of a material); \
perUse; initials; group; code; email; materialLabel; notes; calendar (a calendar uid or null); accrueAt ('start', \
'prorated' or 'end').";

/// What a tool does to the plan and to files, for the hints a client goes by.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    /// Only reads.
    Reads,
    /// Changes the plan in memory, where undo takes it back.
    Changes,
    /// Can take away what undo does not bring back (a file, a plan with unsaved changes), or deletes.
    Removes,
}
use Does::{Changes, Reads, Removes};

fn tool(name: &str, title: &str, description: &str, properties: Value, required: &[&str], does: Does) -> Value {
    let mut annotations = json!({"title": title, "readOnlyHint": does == Reads, "openWorldHint": false});
    if does != Reads {
        // Left out, a client takes every tool that changes something for one that destroys.
        annotations["destructiveHint"] = json!(does == Removes);
    }
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
        "annotations": annotations,
    })
}

pub(crate) fn list() -> Vec<Value> {
    let uids = |what: &str| json!({"type": "array", "items": {"type": "integer"}, "minItems": 1, "description": what});
    let uid = |what: &str| json!({"type": "integer", "description": what});
    let discard = json!({"type": "boolean", "description": "Give up the unsaved changes of the plan now in memory."});
    let overwrite = json!({"type": "boolean", "description": "Replace the file that is at the path already. Only when the \
        user asked for that: undo does not bring it back."});
    vec![
        tool("open_plan", "Open a plan",
            "Opens a plan file and makes it the plan in memory: a Regatta file (.regatta), a Microsoft \
             Project file (.mpp, from Project 2010 or newer), Microsoft Project XML (.xml) or Regatta JSON \
             (.json). Answers with a summary; for Microsoft Project's formats also with notes on what could not be kept. Refused while the plan in memory has unsaved changes, unless discard is true.",
            json!({"path": {"type": "string", "description": "Absolute path of the file."}, "discard": discard}),
            &["path"], Removes),
        tool("new_plan", "New plan",
            "Starts a plan in memory: an empty one, or one of the starter templates with its tasks, links and people. \
             Refused while the plan in memory has unsaved changes, unless discard is true.",
            json!({
                "start": {"type": "string", "description": "Start date of the project, such as 2026-01-05. Today if left out."},
                "template": {"type": "string", "enum": TEMPLATES, "description": "A starter plan: a software product release, a house construction or a conference. Left out: an empty plan."},
                "discard": discard,
            }),
            &[], Removes),
        tool("save_plan", "Save the plan",
            "Writes the plan to a Regatta file (.regatta) or a Microsoft Project file (.mpp). Without a path it goes to \
             the file it was opened from or last saved to, also when that is an .mpp: the first time, the file as it was is \
             kept beside it. A plan opened from XML or JSON has no such file yet and needs a path. Another file \
             that is there already is not replaced without overwrite: true, and an .mpp of another plan never. What cannot be written to an .mpp is refused with no file changed; what it has no place for is \
             in the notes.",
            json!({"path": {"type": "string", "description": "Absolute path ending in .regatta or .mpp."}, "overwrite": overwrite}), &[], Removes),
        tool("export_plan", "Export the plan",
            "Writes the plan in another format to the path given: xml (Microsoft Project XML), mpp (a Microsoft Project \
             file, only under a new name), csv, json, svg or pdf (the Gantt chart). The file's extension must be that \
             format's. A file that is there already is not replaced without overwrite: true, and an .mpp never. The plan goes \
             on in the file it has; use save_plan to go on in the new one.",
            json!({
                "kind": {"type": "string", "enum": ["xml", "mpp", "csv", "json", "svg", "pdf"]},
                "path": {"type": "string", "description": "Absolute path with the format's extension."},
                "critical": {"type": "boolean", "description": "Mark critical tasks in the chart (svg, pdf)."},
                "baseline": {"type": "boolean", "description": "Draw the baseline in the chart (svg, pdf)."},
                "overwrite": overwrite,
            }), &["kind", "path"], Removes),
        tool("plan_summary", "Plan summary",
            "The plan in memory at a glance: title, file, whether it has unsaved changes, start and finish, counts, \
             total work and cost, who is overallocated, scheduling warnings, what undo and redo would do, and the \
             project's properties, with the custom fields it has named and its WBS code mask.",
            json!({}), &[], Reads),
        tool("list_tasks", "List tasks",
            "The tasks in row order, one short record each: id (row number), uid, level (outline level), name, \
             duration, start, finish, percentComplete, predecessors, resources, and the flags that are true (summary, \
             milestone, critical, manual, inactive, overallocated, conflict, deadlineMissed, timeline).",
            json!({
                "offset": {"type": "integer", "minimum": 0, "description": "Rows to skip. 0 if left out."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "Rows to give. 200 if left out."},
            }), &[], Reads),
        tool("get_task", "Get a task",
            "Everything about one task: its stored fields, its calculated dates, slack, work and cost (under calc; \
             durations and work are in minutes), its predecessors and resources as text, its assignments and the ids \
             of its successors.",
            json!({"uid": uid("The task's uid.")}), &["uid"], Reads),
        tool("inspect_task", "Why a task is where it is",
            "What decides one task's dates and what is wrong with it. factors: the predecessors that decide its \
             start, a date constraint, a summary above it, the project start, a leveling delay, nonworking days \
             passed over, an actual start, or dates typed for a manually scheduled task. others: its predecessors \
             that do not decide. problems: it starts before its links allow, misses its deadline, or its people \
             are overallocated. repairs: what can be done. respectLinks and reschedule are commands of run_command: \
             respectLinks {tasks: [uid]} moves a manually scheduled task to where its links put it, reschedule {uid} \
             makes the task wait until its people are free. autoSchedule is setting mode to 'auto' with \
             set_task_fields. teamPlanner is a view of the window and has nothing to call here; use level_plan.",
            json!({"uid": uid("The task's uid.")}), &["uid"], Reads),
        tool("list_resources", "List resources",
            "The resources: uid, name, kind, maxUnits (1 is 100%), rates, how many assignments, work in hours, cost, \
             and whether they are overallocated.",
            json!({}), &[], Reads),
        tool("list_assignments", "List assignments",
            "Who works on what: assignment uid, task, resource, units (1 is 100%), work in hours and cost. Can be \
             kept to one task or one resource.",
            json!({"task": uid("Only this task's assignments."), "resource": uid("Only this resource's assignments.")}),
            &[], Reads),
        tool("get_resource", "Get a resource",
            "Everything about one resource: its fields, its five rate tables (A to E, each a list of rates with the \
             moment they count from), its calendar, its custom fields and its assignments. To change what \
             set_resource has no field for, send it back changed with run_command putResource.",
            json!({"uid": uid("The resource's uid.")}), &["uid"], Reads),
        tool("list_calendars", "List calendars",
            "The calendars of the plan, and which one the project goes by: uid, name, the calendar it is based on, \
             the hours of each day of the week from Monday (null: as the base calendar has it; an empty list: no \
             work), the exceptions (holidays and days with other hours) and the work weeks that hold for a time. \
             This is the shape run_command putCalendar takes.",
            json!({}), &[], Reads),
        tool("task_path", "Task path",
            "The tasks one task hangs together with through links: every task it comes after (predecessors) and \
             those of them that decide its start (driving), every task that comes after it (successors) and those \
             whose start it decides (driven). Each with its id, uid and name.",
            json!({"uid": uid("The task's uid.")}), &["uid"], Reads),
        tool("work_over_time", "Work over time",
            "The work of each assignment by day, week or month: hours, hours done and cost, with the stretches in \
             which somebody has too much to do. Can be kept to one task, one resource and a span of dates. Refused \
             when it would be too long to read: ask for longer periods or less of the plan.",
            json!({
                "by": {"type": "string", "enum": ["day", "week", "month"], "description": "The length of a period; a week begins on Monday. 'week' if left out."},
                "task": uid("Only this task's assignments."),
                "resource": uid("Only this resource's assignments."),
                "from": {"type": "string", "description": "Only work on or after this date, such as 2026-01-05."},
                "to": {"type": "string", "description": "Only work on or before this date."},
            }), &[], Reads),
        tool("reports", "Report figures",
            "The figures behind the reports: progress, cost, earned value, work burndown, milestones, late tasks and \
             work by resource.",
            json!({}), &[], Reads),
        tool("add_task", "Add a task",
            &format!("Adds a task and answers with its uid. It lands at the end unless index says before which row \
             (0 is the top). A new task is one day long until told otherwise. Fields can be set in the same call. {TASK_FIELDS}"),
            json!({
                "name": {"type": "string"},
                "index": {"type": "integer", "minimum": 0, "description": "Row position, counted from 0. The end if left out."},
                "level": {"type": "integer", "minimum": 1, "description": "Outline level; 1 is the top. The level of its neighbour if left out."},
                "kind": {"type": "string", "enum": ["task", "milestone", "summary"], "description": "A summary comes with one subtask."},
                "fields": {"type": "object", "description": "Fields to set on the new task, by name."},
            }), &["name"], Changes),
        tool("set_task_fields", "Change tasks",
            &format!("Sets fields on one or more tasks, as one step to undo. If any field is refused, nothing changes. {TASK_FIELDS}"),
            json!({"uids": uids("The tasks to change."), "fields": {"type": "object", "description": "Field names with their new values."}}),
            &["uids", "fields"], Changes),
        tool("delete_tasks", "Delete tasks", "Deletes tasks; a summary task goes with its subtasks. Can be undone.",
            json!({"uids": uids("The tasks to delete.")}), &["uids"], Removes),
        tool("indent_tasks", "Indent or outdent tasks",
            "Moves tasks one outline level in, making the task above them their summary, or one level out with outdent.",
            json!({"uids": uids("The tasks to move."), "outdent": {"type": "boolean"}}), &["uids"], Changes),
        tool("move_tasks", "Move rows",
            "Moves tasks, with their subtasks, to before the row at index (0 is the top; the number of tasks is the end).",
            json!({"uids": uids("The tasks to move, kept in their order."), "index": {"type": "integer", "minimum": 0}}),
            &["uids", "index"], Changes),
        tool("link_tasks", "Link tasks",
            "Links the tasks finish-to-start in the order given: each one starts when the one before it finishes. For \
             other link types and lag, set the predecessors field with set_task_fields.",
            json!({"uids": uids("Two or more tasks, in order.")}), &["uids"], Changes),
        tool("unlink_tasks", "Unlink tasks", "Removes the links among the tasks given; with one task, all of its links.",
            json!({"uids": uids("The tasks to unlink.")}), &["uids"], Changes),
        tool("set_resource", "Add or change a resource",
            &format!("Sets fields of a resource, or adds a new one when no uid is given (then name it). Each field is \
             its own step to undo; if one is refused, none is kept. {RESOURCE_FIELDS} To put a resource on a task, set \
             the task's resourceNames with set_task_fields."),
            json!({"uid": uid("The resource to change. Left out: a new resource."), "fields": {"type": "object", "description": "Field names with their new values."}}),
            &["fields"], Changes),
        tool("delete_resource", "Delete a resource", "Deletes a resource and its assignments. Can be undone.",
            json!({"uid": uid("The resource's uid.")}), &["uid"], Removes),
        tool("level_plan", "Level resources",
            "Resolves overallocations by delaying tasks, or stopping one that is under way: for the whole plan, only \
             for the people given, or only among the tasks given (two or more; other tasks neither move nor count). \
             Answers with how many tasks were moved and split and how many overallocations are left.",
            json!({
                "resources": uids("Only these people are leveled."),
                "tasks": uids("Only these tasks are leveled, among themselves."),
                "options": {"type": "object", "description": "Leveling options, all optional: order ('priorityStandard', 'standard' or 'idOnly'), from and to (dates), clearFirst (true), withinSlack (false), tolerance (minutes of overlap to ignore; 1440 is day by day), split (true), assignments (true: on a task with several people only the one with too much work waits, and the task ends when they are done), manual (true: manually scheduled tasks may be moved too)."},
            }), &[], Changes),
        tool("share_resources", "Share resources from a pool",
            "Makes another plan file (.regatta) this plan's resource pool, or goes back to the plan's own resources. \
             The pool's resources come in, matched by name, and the work that other plans sharing the same pool have \
             given them counts here: toward who is overallocated, and as time leveling works around. Saving the plan \
             tells the pool about this plan's work; ownResources takes the plan out of the pool's file at once. Left without 'pool', it reads the pool again. Answers with the \
             pool and the work in other plans.",
            json!({
                "pool": {"type": "string", "description": "Path of the pool's .regatta file. Left out: the pool the plan already shares from is read again."},
                "poolWins": {"type": "boolean", "description": "When plan and pool describe a resource differently, the pool's description counts (the default) or the plan's."},
                "ownResources": {"type": "boolean", "description": "True: stop sharing. The plan keeps the resources it uses and the pool forgets the plan."},
            }), &[], Changes),
        tool("other_plans", "Subprojects and links to other plans",
            "Brings another plan's file (.regatta, .mpp or .xml) into this plan; that file is read, never written. \
             insert: the other plan as one task that takes its dates, cost and progress from the file, and can be \
             linked like any task; answers with its uid under 'inserted'. copy: the other plan's tasks, people and \
             work come in as this plan's own. link: the task given waits for the task in row id of the other plan. \
             unlink: takes that link away. update: reads the files of all subprojects and linked tasks again, as \
             opening the plan does.",
            json!({
                "action": {"type": "string", "enum": ["insert", "copy", "link", "unlink", "update"]},
                "path": {"type": "string", "description": "Absolute path of the other plan's file (insert, copy, link)."},
                "index": {"type": "integer", "minimum": 0, "description": "Row position of what is inserted, counted from 0. The end if left out (insert, copy)."},
                "level": {"type": "integer", "minimum": 1, "description": "Outline level of what is inserted (insert, copy)."},
                "uid": uid("The task of this plan that waits (link, unlink)."),
                "id": {"type": "integer", "minimum": 1, "description": "Row number of the task in the other plan (link)."},
                "kind": {"type": "string", "enum": ["FS", "SS", "FF", "SF"], "description": "Link type; FS if left out (link)."},
                "lag": {"type": "integer", "description": "Lag in working minutes; 480 is a day (link)."},
                "link": {"type": "integer", "minimum": 0, "description": "Which of the task's links to other plans, counted from 0 as get_task lists them under 'outside' (unlink)."},
            }), &["action"], Changes),
        tool("clear_leveling", "Clear leveling",
            "Takes back every delay and split that leveling made: for the whole plan, or only for the tasks given and the tasks under them.",
            json!({"tasks": uids("Only for these tasks. Left out: the whole plan.")}), &[], Changes),
        tool("set_baseline", "Set or clear a baseline",
            "Remembers the current dates, work and cost as a baseline to compare against later, or clears one.",
            json!({
                "number": {"type": "integer", "minimum": 0, "maximum": 10, "description": "Which baseline; 0 if left out."},
                "uids": uids("Only these tasks. The whole plan if left out."),
                "clear": {"type": "boolean", "description": "Clear the baseline instead of setting it."},
            }), &[], Changes),
        tool("set_properties", "Change project properties",
            "Sets properties of the project: title, author, manager, company, start, finish and scheduleFromFinish, \
             statusDate (a date, or null), currencySymbol, newTasksManual, criticalSlackLimit (minutes), calendarUid.",
            json!({"properties": {"type": "object", "description": "Property names with their new values."}}), &["properties"], Changes),
        tool("undo", "Undo", "Takes back the last change, or the last few.",
            json!({"steps": {"type": "integer", "minimum": 1, "maximum": 100}}), &[], Changes),
        tool("redo", "Redo", "Makes the change that was last undone again, or the last few.",
            json!({"steps": {"type": "integer", "minimum": 1, "maximum": 100}}), &[], Changes),
        tool("run_command", "Other changes",
            "The less common changes, by the application's own command names. Dates are text such as '2026-01-05'. \
             respectLinks {tasks: [uid]}: manually scheduled tasks go where their links put them. reschedule {uid}: \
             the task waits until its people are free. shiftTasks {uids, days}: the tasks begin so many working days \
             later, or earlier with a number below zero; of a task under way only the work that is left moves. \
             moveToStatus {uids, part: 'incomplete'|'completed'}: work not done goes on at the status date, or work \
             done ends at it. \
             splitTask {uid, at, resume}: work stops at one date and goes on at the other. joinTask {uid, part?}: \
             removes the break before part n (the second part is 1), or all breaks. moveSplit {uid, part, date}. \
             setLink {predecessor, successor, kind?: 'FS'|'SS'|'FF'|'SF', lag?: '2d'} and removeLink {predecessor, \
             successor}, by task uid. assign {task, resource, units?: 1 is 100%}; unassign {uid: assignment}; \
             setAssignment {uid: assignment, field: 'units'|'work'|'contour' (flat, backLoaded, frontLoaded, doublePeak, earlyPeak, latePeak, bell, turtle)|'costAmount'|'overtimeWork'|'rateTable', value}; \
             reassign {task, from, to, date?}: hands a task from one resource uid to another (null is nobody). \
             markOnTrack {uids}: progress up to the status date. moveProject {start}. copyTasks {uids, index}. \
             collapse {on, uids?}. setCustomFields {fields: [{owner: 'task'|'resource', key: 'text1', name?, \
             formula?, summaryFormula?, list?: [{value, description?}], allowOther?}]}: names custom fields, gives one a \
             formula that works its value out (written as in Microsoft Project, such as \
             IIf([Finish] > [Deadline], \"Late\", \"On time\"); durations and work count in minutes; null takes \
             it away; a formula that cannot work is refused with the reason) or a list of the values it may hold. newCalendar {name, copyOf?, base?}, putCalendar {calendar: as list_calendars gives it}, deleteCalendar {uid}. \
             putResource {resource: as get_resource gives it under 'resource', changed}: for what set_resource has no \
             field for, such as rate tables B to E and a rate that counts from a date. \
             setWbsCode {code: {prefix?, levels: [{sequence: 'numbers'|'upper'|'lower'|'characters', length: 0 for any, \
             separator: '.'}]}}: the mask the WBS codes are made by, a level of the outline each; null takes it away. \
             calculate {}.",
            json!({
                "command": {"type": "string", "enum": PASSED_ON},
                "args": {"type": "object", "description": "The command's arguments."},
            }), &["command"], Removes),
    ]
}

/// A task in one short record.
fn row(p: &Project, t: &Task, ids: &HashMap<Uid, usize>) -> Value {
    let time = &p.properties.time;
    let length = if t.calc.summary { Duration::working(t.calc.duration).format(time) } else { t.duration.format(time) };
    let mut r = json!({
        "id": t.calc.id, "uid": t.uid, "level": t.outline_level, "name": t.name, "duration": length,
        "start": t.calc.start, "finish": t.calc.finish, "percentComplete": t.calc.percent_complete.round(),
    });
    let links = p.format_links(t, ids);
    if !links.is_empty() {
        r["predecessors"] = json!(links);
    }
    if p.assignments_of(t.uid).next().is_some() {
        r["resources"] = json!(p.format_resources(t.uid));
    }
    let flags = [
        ("summary", t.calc.summary),
        ("milestone", t.calc.milestone),
        ("critical", t.calc.critical),
        ("manual", t.mode == TaskMode::Manual),
        ("inactive", !t.active),
        ("overallocated", t.calc.overallocated),
        ("conflict", t.calc.conflict),
        ("deadlineMissed", t.calc.deadline_missed),
        ("timeline", t.timeline),
    ];
    for (name, _) in flags.iter().filter(|f| f.1) {
        r[*name] = json!(true);
    }
    r
}

/// An assignment in one short record.
fn assignment(p: &Project, a: &Assignment) -> Value {
    json!({
        "uid": a.uid, "task": a.task_uid, "taskName": p.task(a.task_uid).map(|t| &t.name),
        "resource": a.resource_uid, "resourceName": p.resource(a.resource_uid).map(|r| &r.name),
        "units": a.units, "workHours": hours(a.work), "cost": a.cost,
    })
}

/// The first day of the period a day falls in.
fn period(day: NaiveDate, by: &str) -> NaiveDate {
    match by {
        "week" => day - chrono::Duration::days(i64::from(day.weekday().num_days_from_monday())),
        "month" => day.with_day(1).unwrap_or(day),
        _ => day,
    }
}

/// The work of each assignment, added up by period.
fn work_over_time(app: &mut App, args: &Value) -> Answer {
    let by = args.get("by").and_then(Value::as_str).unwrap_or("week");
    if !["day", "week", "month"].contains(&by) {
        return Err("by: 'day', 'week' or 'month'".into());
    }
    let date = |name: &str| -> Result<Option<NaiveDate>, String> {
        let Some(text) = args.get(name).and_then(Value::as_str).filter(|t| !t.is_empty()) else { return Ok(None) };
        text.parse().map(Some).map_err(|_| format!("{name}: a date such as 2026-01-05"))
    };
    let (from, to) = (date("from")?, date("to")?);
    let only = |n: &str| args.get(n).and_then(Value::as_u64);
    let (task, resource) = (only("task"), only("resource"));
    let usage = app.call("usage", &json!({})).map_err(|e| e.to_string())?;
    let p = app.project();
    let (mut rows, mut periods) = (vec![], 0);
    for a in &p.assignments {
        if task.is_some_and(|t| t != u64::from(a.task_uid)) || resource.is_some_and(|r| r != u64::from(a.resource_uid)) {
            continue;
        }
        // Minutes, minutes done and cost of each period, earliest first.
        let mut sums: BTreeMap<NaiveDate, (f64, f64, f64)> = BTreeMap::new();
        for day in usage["work"][a.uid.to_string()].as_array().into_iter().flatten() {
            let Some(on) = day[0].as_str().and_then(|d| d.parse::<NaiveDate>().ok()) else { continue };
            if from.is_some_and(|f| on < f) || to.is_some_and(|t| on > t) {
                continue;
            }
            let sum = sums.entry(period(on, by)).or_default();
            let number = |i: usize| day[i].as_f64().unwrap_or(0.0);
            *sum = (sum.0 + number(1), sum.1 + number(2), sum.2 + number(3));
        }
        if sums.is_empty() {
            continue;
        }
        periods += sums.len();
        let cents = |amount: f64| (amount * 100.0).round() / 100.0;
        let mut row = assignment(p, a);
        row["periods"] = sums
            .iter()
            .map(|(start, (work, done, cost))| {
                json!({"from": start, "hours": hours(work.round() as i64), "hoursDone": hours(done.round() as i64), "cost": cents(*cost)})
            })
            .collect();
        rows.push(row);
    }
    if periods > MOST_PERIODS {
        return Err(format!(
            "that is {periods} periods of {} assignments, too many to read: ask by week or month, for one task or \
             resource, or for a span of dates with from and to",
            rows.len()
        ));
    }
    let over: Vec<Value> = usage["overallocations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| resource.is_none_or(|r| o["resource"].as_u64() == Some(r)))
        .map(|o| {
            let mut o = o.clone();
            let who = o["resource"].as_u64().and_then(|u| p.resource(u as Uid));
            o["resourceName"] = json!(who.map(|r| &r.name));
            o
        })
        .collect();
    Ok(json!({"by": by, "assignments": rows, "overallocations": over}))
}

fn hours(minutes: i64) -> f64 {
    (minutes as f64 / 60.0 * 100.0).round() / 100.0
}

fn summary(app: &mut App) -> Answer {
    let view = app.call("state", &json!({})).map_err(|e| e.to_string())?;
    let p = app.project();
    let top: Vec<&Task> = p.tasks.iter().filter(|t| t.outline_level == 1 && t.active).collect();
    let over: Vec<&str> = view["overallocated"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| p.resource(u.as_u64()? as Uid))
        .map(|r| r.name.as_str())
        .collect();
    let warnings = view["warnings"].as_array().cloned().unwrap_or_default();
    Ok(json!({
        "title": p.properties.title,
        "path": view["path"],
        "unsavedChanges": view["dirty"],
        "start": view["start"],
        "finish": view["finish"],
        "statusDate": p.properties.status_date,
        "tasks": p.tasks.len(),
        "resources": p.resources.len(),
        "assignments": p.assignments.len(),
        "workHours": hours(top.iter().map(|t| t.calc.work).sum()),
        // An empty sum is minus zero, which reads oddly.
        "cost": top.iter().map(|t| t.calc.cost).sum::<f64>() + 0.0,
        "overallocated": over,
        "warningCount": warnings.len(),
        "warnings": warnings.iter().take(20).collect::<Vec<_>>(),
        "undo": view["undo"],
        "redo": view["redo"],
        "properties": p.properties,
    }))
}

/// What a change did: the tasks that are different now, and where the plan stands.
fn outcome(app: &mut App, before: &[Task], view: &Value) -> Value {
    const SHOWN: usize = 40;
    let p = app.project();
    let old: HashMap<Uid, &Task> = before.iter().map(|t| (t.uid, t)).collect();
    let ids = p.row_numbers();
    let changed: Vec<&Task> = p.tasks.iter().filter(|t| old.get(&t.uid) != Some(t)).collect();
    let now: HashSet<Uid> = p.tasks.iter().map(|t| t.uid).collect();
    let mut out = json!({
        "undo": view["undo"],
        "finish": view["finish"],
        "unsavedChanges": view["dirty"],
        "changedTasks": changed.len(),
        "changed": changed.iter().take(SHOWN).map(|t| row(p, t, &ids)).collect::<Vec<_>>(),
    });
    if changed.len() > SHOWN {
        out["note"] = json!(format!("only the first {SHOWN} changed tasks are listed; list_tasks has them all"));
    }
    let removed = before.iter().filter(|t| !now.contains(&t.uid)).count();
    if removed > 0 {
        out["removedTasks"] = json!(removed);
    }
    for extra in ["leveling", "droppedLinks", "notes", "inserted", "subprojects"] {
        if let Some(v) = view.get(extra).filter(|v| !v.is_null()) {
            out[extra] = v.clone();
        }
    }
    out
}

/// Runs one command of the application that changes the plan.
fn change(app: &mut App, command: &str, args: &Value) -> Answer {
    let before = app.project().tasks.clone();
    let view = app.call(command, args).map_err(|e| e.to_string())?;
    Ok(outcome(app, &before, &view))
}

/// Takes back the last `steps` changes after one of several could not be made.
fn take_back(app: &mut App, steps: usize) {
    for _ in 0..steps {
        // Each of these was made a moment ago, so it is there to undo.
        let _ = app.call("undo", &json!({}));
    }
}

fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn text<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args.get(name).and_then(Value::as_str).filter(|t| !t.is_empty()).ok_or_else(|| format!("{name} is needed"))
}

fn unsaved(app: &App, args: &Value) -> Result<(), String> {
    if app.is_dirty() && args.get("discard").and_then(Value::as_bool) != Some(true) {
        return Err("the plan in memory has changes that are not saved: use save_plan first, or pass discard: true \
                    to give them up"
            .into());
    }
    Ok(())
}

/// Refuses a path where another file is, unless the call says that it may go. In the program, Windows asks the user.
fn occupied(app: &App, args: &Value, path: &str) -> Result<(), String> {
    let there = Path::new(path);
    if !there.exists() || app.has_file(there) || args.get("overwrite").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    Err(format!(
        "there is a file at {path} already, and nothing was written. Choose another name, or, if the user wants that \
         file replaced, pass overwrite: true"
    ))
}

fn fields(args: &Value) -> Result<&Map<String, Value>, String> {
    args.get("fields").and_then(Value::as_object).filter(|f| !f.is_empty()).ok_or_else(|| "fields is needed".to_string())
}

/// Answers a tool call; `None` when there is no such tool.
pub(crate) fn call(app: &mut App, name: &str, args: &Value) -> Option<Answer> {
    let pick = |names: &[&str]| -> Value {
        Value::Object(names.iter().filter_map(|n| Some(((*n).to_string(), args.get(*n)?.clone()))).collect())
    };
    Some(match name {
        "open_plan" => (|| {
            unsaved(app, args)?;
            let view = app.call("open", &json!({"path": text(args, "path")?})).map_err(|e| e.to_string())?;
            let mut out = summary(app)?;
            if view["notes"].as_array().is_some_and(|n| !n.is_empty()) {
                out["notes"] = view["notes"].clone();
            }
            Ok(out)
        })(),
        "new_plan" => (|| {
            unsaved(app, args)?;
            app.call("new", &pick(&["start", "template"])).map_err(|e| e.to_string())?;
            summary(app)
        })(),
        "save_plan" => (|| {
            if let Some(path) = args.get("path").and_then(Value::as_str) {
                let mpp = has_extension(path, "mpp");
                if !mpp && !has_extension(path, "regatta") {
                    return Err("a plan is saved as .regatta or .mpp; for other formats use export_plan".into());
                }
                // Nobody is asked here, as in the program, whether that plan may go.
                if mpp && Path::new(path).exists() && !app.has_file(Path::new(path)) {
                    return Err(format!("there is another plan in {path}; choose another name"));
                }
                occupied(app, args, path)?;
            }
            let view = app.call("save", &pick(&["path"])).map_err(|e| e.to_string())?;
            let mut done = json!({"saved": view["path"], "title": view["properties"]["title"]});
            // A plan that shares resources tells its pool; what went wrong with that is said here.
            if let Some(notes) = view.get("notes") {
                done["notes"] = notes.clone();
            }
            Ok(done)
        })(),
        "export_plan" => (|| {
            let (kind, path) = (text(args, "kind")?, text(args, "path")?);
            if !has_extension(path, kind) {
                return Err(format!("the path of a {kind} export has to end in .{kind}"));
            }
            // An .mpp is refused by the program itself, whatever the call says.
            if kind != "mpp" {
                occupied(app, args, path)?;
            }
            let done = app.call("export", &pick(&["kind", "path", "critical", "baseline"])).map_err(|e| e.to_string())?;
            let mut out = json!({"exported": done["path"], "kind": kind});
            if done["notes"].as_array().is_some_and(|n| !n.is_empty()) {
                out["notes"] = done["notes"].clone();
            }
            Ok(out)
        })(),
        "plan_summary" => summary(app),
        "share_resources" => (|| {
            let view = if args.get("ownResources").and_then(Value::as_bool) == Some(true) {
                app.call("unsharePool", &json!({}))
            } else if let Some(path) = args.get("pool").and_then(Value::as_str) {
                app.call("sharePool", &json!({"path": path, "poolWins": args.get("poolWins")}))
            } else {
                app.call("refreshPool", &json!({}))
            }
            .map_err(|e| e.to_string())?;
            let p = app.project();
            let names = |uids: &Value| -> Vec<&str> {
                let uids = uids.as_array().into_iter().flatten();
                uids.filter_map(|u| p.resource(u.as_u64()? as Uid)).map(|r| r.name.as_str()).collect()
            };
            Ok(match &p.properties.pool {
                None => json!({"sharing": false, "resources": p.resources.len()}),
                Some(link) => json!({
                    "sharing": true,
                    "pool": link.path,
                    "poolWins": link.pool_wins,
                    "changed": view["pool"]["changed"],
                    "resources": p.resources.len(),
                    "workInOtherPlans": link.outside.iter().map(|o| json!({
                        "resource": p.resource(o.resource).map(|r| r.name.as_str()),
                        "plan": o.project, "task": o.task, "start": o.start, "finish": o.finish, "units": o.units,
                    })).collect::<Vec<_>>(),
                    "overallocated": names(&view["overallocated"]),
                }),
            })
        })(),
        "list_tasks" => {
            let number = |n: &str, default: usize| args.get(n).and_then(Value::as_u64).map_or(default, |v| v as usize);
            let (offset, limit) = (number("offset", 0), number("limit", 200).clamp(1, 1000));
            let p = app.project();
            let ids = p.row_numbers();
            let rows: Vec<Value> = p.tasks.iter().skip(offset).take(limit).map(|t| row(p, t, &ids)).collect();
            Ok(json!({"total": p.tasks.len(), "offset": offset, "tasks": rows}))
        }
        "inspect_task" => app.call("inspect", &pick(&["uid"])).map_err(|e| e.to_string()),
        "get_task" => (|| {
            let p = app.project();
            let uid = args.get("uid").and_then(Value::as_u64).ok_or("uid is needed")? as Uid;
            let t = p.task(uid).ok_or("that task does not exist")?;
            let ids = p.row_numbers();
            let mut out = json!(t);
            out["predecessorsText"] = json!(p.format_links(t, &ids));
            out["resourceNames"] = json!(p.format_resources(uid));
            out["assignments"] = json!(p.assignments_of(uid).collect::<Vec<_>>());
            let after = p.tasks.iter().filter(|s| s.predecessors.iter().any(|d| d.predecessor == uid));
            out["successorIds"] = json!(after.map(|s| s.calc.id).collect::<Vec<_>>());
            Ok(out)
        })(),
        "list_resources" => (|| {
            let view = app.call("state", &json!({})).map_err(|e| e.to_string())?;
            let over: HashSet<u64> = view["overallocated"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            let p = app.project();
            let list: Vec<Value> = p
                .resources
                .iter()
                .map(|r| {
                    let own: Vec<_> = p.assignments.iter().filter(|a| a.resource_uid == r.uid).collect();
                    let rate = r.rate_tables[0].first();
                    json!({
                        "uid": r.uid, "name": r.name, "kind": r.kind, "group": r.group, "maxUnits": r.max_units,
                        "standardRate": rate.map(|c| c.standard), "overtimeRate": rate.map(|c| c.overtime),
                        "perUse": rate.map(|c| c.per_use), "assignments": own.len(),
                        "workHours": hours(own.iter().map(|a| a.work).sum()),
                        "cost": own.iter().map(|a| a.cost).sum::<f64>(),
                        "overallocated": over.contains(&u64::from(r.uid)),
                    })
                })
                .collect();
            Ok(json!({"resources": list}))
        })(),
        "list_assignments" => {
            let p = app.project();
            let only = |n: &str| args.get(n).and_then(Value::as_u64);
            let (task, resource) = (only("task"), only("resource"));
            let list: Vec<Value> = p
                .assignments
                .iter()
                .filter(|a| task.is_none_or(|t| t == u64::from(a.task_uid)))
                .filter(|a| resource.is_none_or(|r| r == u64::from(a.resource_uid)))
                .map(|a| assignment(p, a))
                .collect();
            Ok(json!({"assignments": list}))
        }
        "get_resource" => (|| {
            let p = app.project();
            let uid = args.get("uid").and_then(Value::as_u64).ok_or("uid is needed")? as Uid;
            let r = p.resource(uid).ok_or("that resource does not exist")?;
            let own: Vec<Value> = p.assignments.iter().filter(|a| a.resource_uid == uid).map(|a| assignment(p, a)).collect();
            Ok(json!({"resource": r, "assignments": own}))
        })(),
        "list_calendars" => {
            let p = app.project();
            Ok(json!({"projectCalendar": p.properties.calendar_uid, "calendars": p.calendars}))
        }
        "task_path" => (|| {
            let mut path = app.call("taskPath", &pick(&["uid"])).map_err(|e| e.to_string())?;
            let p = app.project();
            for list in ["predecessors", "driving", "successors", "driven"] {
                let named = |u: &Value| {
                    let t = p.task(u.as_u64()? as Uid)?;
                    Some(json!({"id": t.calc.id, "uid": t.uid, "name": t.name}))
                };
                path[list] = path[list].as_array().into_iter().flatten().filter_map(named).collect();
            }
            Ok(path)
        })(),
        "work_over_time" => work_over_time(app, args),
        "reports" => app.call("reports", &json!({})).map_err(|e| e.to_string()),
        "add_task" => (|| {
            let before = app.project().tasks.clone();
            let known: HashSet<Uid> = before.iter().map(|t| t.uid).collect();
            let mut add = pick(&["name", "index", "level", "kind"]);
            text(args, "name")?;
            if add.get("index").is_none() {
                add["index"] = json!(before.len());
            }
            let mut view = app.call("addTask", &add).map_err(|e| e.to_string())?;
            let uid = app.project().tasks.iter().find(|t| !known.contains(&t.uid)).map(|t| t.uid);
            let uid = uid.ok_or("the task was not added")?;
            if let Some(set) = args.get("fields").filter(|f| f.as_object().is_some_and(|f| !f.is_empty())) {
                match app.call("setFields", &json!({"uids": [uid], "fields": set})) {
                    Ok(v) => view = v,
                    Err(e) => {
                        take_back(app, 1);
                        return Err(format!("{e}; the task was not added"));
                    }
                }
            }
            let mut out = outcome(app, &before, &view);
            out["uid"] = json!(uid);
            Ok(out)
        })(),
        "set_task_fields" => fields(args).and_then(|_| change(app, "setFields", &pick(&["uids", "fields"]))),
        "delete_tasks" => change(app, "deleteTasks", &pick(&["uids"])),
        "indent_tasks" => {
            let out = args.get("outdent").and_then(Value::as_bool) == Some(true);
            change(app, if out { "outdent" } else { "indent" }, &pick(&["uids"]))
        }
        "move_tasks" => change(app, "moveTasks", &pick(&["uids", "index"])),
        "link_tasks" => change(app, "link", &pick(&["uids"])),
        "unlink_tasks" => change(app, "unlink", &pick(&["uids"])),
        "set_resource" => (|| {
            let set = fields(args)?;
            let known: HashSet<Uid> = app.project().resources.iter().map(|r| r.uid).collect();
            let mut uid = args.get("uid").filter(|u| !u.is_null()).cloned();
            for (done, (field, value)) in set.iter().enumerate() {
                let one = json!({"uid": uid, "field": field, "value": value});
                if let Err(e) = app.call("setResourceField", &one) {
                    take_back(app, done);
                    return Err(format!("{field}: {e}; nothing was changed"));
                }
                // The first field of a new resource makes it; the others go to the same one.
                uid = uid.or_else(|| app.project().resources.iter().find(|r| !known.contains(&r.uid)).map(|r| json!(r.uid)));
            }
            let p = app.project();
            let r = uid.and_then(|u| p.resource(u.as_u64()? as Uid)).ok_or("that resource does not exist")?;
            Ok(json!({"resource": r, "added": !known.contains(&r.uid), "unsavedChanges": app.is_dirty()}))
        })(),
        "delete_resource" => change(app, "deleteResource", &pick(&["uid"])),
        "level_plan" => {
            let mut options = args.get("options").filter(|o| o.is_object()).cloned().unwrap_or_else(|| json!({}));
            for part in ["resources", "tasks"] {
                if let Some(v) = args.get(part) {
                    options[part] = v.clone();
                }
            }
            change(app, "level", &json!({"options": options}))
        }
        "other_plans" => match args.get("action").and_then(Value::as_str) {
            Some("insert") => change(app, "insertSubproject", &pick(&["path", "index", "level"])),
            Some("copy") => {
                let mut copy = pick(&["path", "index", "level"]);
                copy["copy"] = json!(true);
                change(app, "insertSubproject", &copy)
            }
            Some("link") => change(app, "linkOutside", &pick(&["uid", "path", "id", "kind", "lag"])),
            Some("unlink") => change(app, "unlinkOutside", &json!({"uid": args.get("uid"), "index": args.get("link")})),
            Some("update") => change(app, "updateSubprojects", &json!({})),
            _ => Err("action: 'insert', 'copy', 'link', 'unlink' or 'update'".into()),
        },
        "clear_leveling" => change(app, "clearLeveling", &pick(&["tasks"])),
        "set_baseline" => {
            let clear = args.get("clear").and_then(Value::as_bool) == Some(true);
            let number = args.get("number").cloned().unwrap_or(json!(0));
            let baseline = json!({"number": number, "uids": args.get("uids")});
            change(app, if clear { "clearBaseline" } else { "setBaseline" }, &baseline)
        }
        "set_properties" => change(app, "setProperties", &pick(&["properties"])),
        "undo" | "redo" => (|| {
            let steps = args.get("steps").and_then(Value::as_u64).unwrap_or(1).clamp(1, 100);
            let before = app.project().tasks.clone();
            let mut done = vec![];
            let mut view = app.call("state", &json!({})).map_err(|e| e.to_string())?;
            for _ in 0..steps {
                let Some(label) = view[name].as_str().map(str::to_string) else { break };
                view = app.call(name, &json!({})).map_err(|e| e.to_string())?;
                done.push(label);
            }
            if done.is_empty() {
                return Err(format!("there is nothing to {name}"));
            }
            let mut out = outcome(app, &before, &view);
            out[if name == "undo" { "undone" } else { "redone" }] = json!(done);
            out["redo"] = view["redo"].clone();
            Ok(out)
        })(),
        "run_command" => (|| {
            let command = text(args, "command")?;
            if !PASSED_ON.contains(&command) {
                return Err(format!("'{command}' is not offered here; the commands are: {}", PASSED_ON.join(", ")));
            }
            let none = json!({});
            change(app, command, args.get("args").filter(|a| a.is_object()).unwrap_or(&none))
        })(),
        _ => return None,
    })
}
