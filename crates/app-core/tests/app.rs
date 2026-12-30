use app_core::{gantt_pdf, gantt_svg, template, App, Marks, TEMPLATES};
use core_model::{ConstraintType, NaiveDate, TaskMode, Uid};
use serde_json::{json, Value};

fn app() -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new(dir.path().join("data"));
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    (a, dir)
}

fn add(a: &mut App, names: &[&str]) -> Vec<Uid> {
    for n in names {
        let index = a.project().tasks.len();
        a.call("addTask", &json!({"index": index, "name": n, "level": 1})).unwrap();
    }
    a.project().tasks.iter().map(|t| t.uid).collect()
}

fn set(a: &mut App, uid: Uid, field: &str, value: impl Into<Value>) {
    a.call("setField", &json!({"uid": uid, "field": field, "value": value.into()})).unwrap();
}

fn fails(a: &mut App, cmd: &str, args: Value) -> String {
    a.call(cmd, &args).unwrap_err().to_string()
}

fn span(a: &App, row: usize) -> String {
    let c = &a.project().tasks[row - 1].calc;
    format!("{} > {}", c.start.format("%m-%d %H:%M"), c.finish.format("%m-%d %H:%M"))
}

#[test]
fn typing_a_small_plan() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C"]);
    set(&mut a, u[0], "duration", "3d");
    set(&mut a, u[1], "predecessors", "1FS+1d");
    set(&mut a, u[2], "predecessors", "2");
    assert_eq!(span(&a, 2), "01-09 08:00 > 01-09 17:00");
    assert_eq!(span(&a, 3), "01-12 08:00 > 01-12 17:00");
}

#[test]
fn a_loop_is_refused_and_leaves_no_trace() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    set(&mut a, u[1], "predecessors", "1");
    let before = a.project().clone();
    let e = fails(&mut a, "setField", json!({"uid": u[0], "field": "predecessors", "value": "2"}));
    assert!(e.contains("loop") && e.contains("A") && e.contains("B"), "{e}");
    assert_eq!(a.project(), &before);
    // The refused edit is not something to undo or redo.
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], "Edit task");
    assert_eq!(a.call("state", &json!({})).unwrap()["redo"], Value::Null);
}

#[test]
fn resource_names_add_people_and_change_units() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A"]);
    set(&mut a, u[0], "duration", "4d");
    set(&mut a, u[0], "resourceNames", "Ana, Ben[50%]");
    let p = a.project();
    assert_eq!((p.resources.len(), p.assignments.len()), (2, 2));
    assert_eq!(p.tasks[0].calc.work, 4 * 480 + 2 * 480);
    set(&mut a, u[0], "resourceNames", "ben[100%]");
    let p = a.project();
    assert_eq!((p.resources.len(), p.assignments.len()), (2, 1));
    assert_eq!(p.format_resources(u[0]), "Ben");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().format_resources(u[0]), "Ana,Ben[50%]");
}

#[test]
fn typed_dates_set_the_usual_constraints() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    set(&mut a, u[0], "start", "Wed 14-01-26");
    assert_eq!(a.project().tasks[0].constraint, ConstraintType::Snet);
    assert_eq!(span(&a, 1), "01-14 08:00 > 01-14 17:00");
    set(&mut a, u[1], "finish", "2026-01-16");
    assert_eq!(a.project().tasks[1].constraint, ConstraintType::Fnet);
    assert_eq!(span(&a, 2), "01-16 08:00 > 01-16 17:00");
    set(&mut a, u[0], "start", "");
    assert_eq!(a.project().tasks[0].constraint, ConstraintType::Asap);
    for bad in ["soon", "31-02-26", "1-1", "99-99-99"] {
        let r = a.call("setField", &json!({"uid": u[0], "field": "deadline", "value": bad}));
        assert_eq!(r.is_ok(), bad == "1-1", "{bad}");
    }
}

#[test]
fn stretching_a_bar_changes_only_the_length() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A"]);
    set(&mut a, u[0], "stretchTo", "2026-01-08T17:00");
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-08 17:00");
    assert_eq!(a.project().tasks[0].duration.minutes, 4 * 480);
}

#[test]
fn progress_sets_and_clears_actual_dates() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["S", "A", "B"]);
    a.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    set(&mut a, u[0], "percentComplete", 100);
    let p = a.project();
    assert!(p.tasks[1].actual_finish.is_some() && p.tasks[2].actual_finish.is_some());
    assert_eq!(p.tasks[0].calc.percent_complete, 100.0);
    set(&mut a, u[1], "percentComplete", "0%");
    assert!(a.project().tasks[1].actual_start.is_none());
    assert!(a.call("setField", &json!({"uid": u[1], "field": "percentComplete", "value": 120})).is_err());
}

#[test]
fn calculated_summary_cells_say_so() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["S", "A"]);
    a.call("indent", &json!({"uids": [u[1]]})).unwrap();
    let e = fails(&mut a, "setField", json!({"uid": u[0], "field": "duration", "value": "3d"}));
    assert!(e.contains("calculated"));
    assert!(fails(&mut a, "setField", json!({"uid": u[0], "field": "resourceNames", "value": "Ana"})).contains("subtasks"));
}

#[test]
fn copying_keeps_inner_links_and_assignments() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["X", "A", "B"]);
    set(&mut a, u[1], "predecessors", "1");
    set(&mut a, u[2], "predecessors", "2");
    set(&mut a, u[1], "resourceNames", "Ana");
    a.call("copyTasks", &json!({"uids": [u[1], u[2]], "index": 3})).unwrap();
    let p = a.project();
    assert_eq!(p.tasks.len(), 5);
    assert!(p.tasks[3].predecessors.is_empty());
    assert_eq!(p.tasks[4].predecessors[0].predecessor, p.tasks[3].uid);
    assert_eq!(p.format_resources(p.tasks[3].uid), "Ana");
    a.call("undo", &json!({})).unwrap();
    assert_eq!((a.project().tasks.len(), a.project().assignments.len()), (3, 1));
}

#[test]
fn manual_mode_freezes_the_dates() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    set(&mut a, u[1], "predecessors", "1");
    set(&mut a, u[1], "mode", "manual");
    set(&mut a, u[0], "duration", "5d");
    assert_eq!(a.project().tasks[1].mode, TaskMode::Manual);
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-06 17:00");
    assert!(a.project().tasks[1].calc.conflict);
}

#[test]
fn a_summary_scheduled_by_hand_has_dates_and_a_length_that_can_be_typed() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Phase", "A", "B"]);
    a.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    set(&mut a, u[2], "predecessors", "2");
    assert!(a.call("setField", &json!({"uid": u[0], "field": "duration", "value": "5d"})).is_err());
    set(&mut a, u[0], "mode", "manual");
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-06 17:00");
    // It stays as long as it is, and what is under it begins no earlier.
    set(&mut a, u[0], "start", "2026-01-12");
    assert_eq!((span(&a, 1), span(&a, 3)), ("01-12 08:00 > 01-13 17:00".into(), "01-13 08:00 > 01-13 17:00".into()));
    set(&mut a, u[0], "duration", "5d");
    assert_eq!((span(&a, 1), span(&a, 3)), ("01-12 08:00 > 01-16 17:00".into(), "01-13 08:00 > 01-13 17:00".into()));
    set(&mut a, u[0], "finish", "2026-01-14");
    assert_eq!((span(&a, 1), a.project().tasks[0].duration.minutes), ("01-12 08:00 > 01-14 17:00".into(), 1440));
    let why = a.call("inspect", &json!({"uid": u[1]})).unwrap();
    assert!(why.to_string().contains("2026-01-12T08:00:00"), "{why}");
    // Given back, it is where the tasks under it are.
    set(&mut a, u[0], "mode", "auto");
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-06 17:00");
}

#[test]
fn several_fields_are_one_undo_step() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    let fields = json!({"name": "New", "duration": "2w", "priority": 700, "resourceNames": "Ana"});
    a.call("setFields", &json!({"uids": [u[0]], "fields": fields})).unwrap();
    assert_eq!(a.project().tasks[0].duration.minutes, 4800);
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().tasks[0].name, "A");
    assert!(a.project().resources.is_empty());
    // One bad field: nothing changes.
    let before = a.project().clone();
    let bad = json!({"name": "Other", "duration": "nope"});
    assert!(a.call("setFields", &json!({"uids": [u[0]], "fields": bad})).is_err());
    assert_eq!(a.project().tasks, before.tasks);
}

#[test]
fn resource_sheet_edits() {
    let (mut a, _d) = app();
    a.call("setResourceField", &json!({"uid": null, "field": "name", "value": "Ana"})).unwrap();
    let uid = a.project().resources[0].uid;
    for (field, value) in [("standardRate", "400/d"), ("maxUnits", "50%"), ("overtimeRate", "$75")] {
        a.call("setResourceField", &json!({"uid": uid, "field": field, "value": value})).unwrap();
    }
    let r = &a.project().resources[0];
    assert_eq!((r.rate_tables[0][0].standard, r.max_units, r.rate_tables[0][0].overtime), (50.0, 0.5, 75.0));
    assert!(fails(&mut a, "setResourceField", json!({"uid": null, "field": "name", "value": "ANA"})).contains("already"));
}

#[test]
fn leveling_is_one_undoable_step() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    for t in &u {
        set(&mut a, *t, "resourceNames", "Ana");
    }
    let v = a.call("level", &json!({})).unwrap();
    assert_eq!((v["leveling"]["moved"].as_u64(), v["leveling"]["unresolved"].as_u64()), (Some(1), Some(0)));
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-06 17:00");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-05 17:00");
}

#[test]
fn only_the_overallocated_person_is_named() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    set(&mut a, u[0], "resourceNames", "Ana,Ben");
    set(&mut a, u[1], "resourceNames", "Ana");
    let v = a.call("state", &json!({})).unwrap();
    assert_eq!(v["overallocated"], json!([a.project().resources[0].uid]));
}

#[test]
fn views_send_only_what_changed() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C"]);
    let full = a.call("state", &json!({})).unwrap();
    assert_eq!((full["full"].as_bool(), full["tasks"].as_array().unwrap().len()), (Some(true), 3));
    let v = a.call("setField", &json!({"uid": u[1], "field": "name", "value": "B2"})).unwrap();
    assert_eq!((v["full"].as_bool(), v["tasks"].as_array().unwrap().len()), (Some(false), 1));
    assert_eq!(v["rows"].as_array().unwrap().len(), 3);
}

#[test]
fn save_open_and_recover() {
    let (mut a, d) = app();
    add(&mut a, &["A"]);
    assert_eq!(a.call("autosave", &json!({})).unwrap()["saved"], true);
    assert_eq!(a.call("autosave", &json!({})).unwrap()["saved"], false);
    // A fresh start finds the copy the crash left behind.
    let mut b = App::new(d.path().join("data"));
    let r = b.call("recovery", &json!({})).unwrap();
    b.call("recover", &r).unwrap();
    assert_eq!(b.project().tasks.len(), 1);
    assert!(b.is_dirty());
    let path = d.path().join("Plan.regatta");
    b.call("save", &json!({"path": path})).unwrap();
    assert!(!b.is_dirty());
    assert_eq!(b.project().properties.title, "Plan");
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(a.project().tasks[0].name, "A");
}

#[test]
fn every_export_is_written() {
    let (mut a, d) = app();
    a.call("new", &json!({"template": "software", "start": "2026-01-05"})).unwrap();
    for kind in ["xml", "csv", "json", "svg", "pdf"] {
        let path = d.path().join(format!("out.{kind}"));
        a.call("export", &json!({"kind": kind, "path": path})).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 500, "{kind}");
    }
    let finish = a.project().tasks.iter().map(|t| t.calc.finish).max();
    a.call("open", &json!({"path": d.path().join("out.xml")})).unwrap();
    assert_eq!(a.project().tasks.iter().map(|t| t.calc.finish).max(), finish);
}

#[test]
fn templates_are_sound() {
    for t in TEMPLATES {
        let mut p = template(t.id, NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()).unwrap();
        let report = scheduler::schedule(&mut p).unwrap();
        assert!(report.warnings.is_empty(), "{}", t.id);
        assert!(p.tasks.len() >= 25 && p.assignments.len() > 15, "{}", t.id);
        // Every row is linked in, apart from the summaries and the very first task.
        let loose = p.tasks.iter().filter(|t| !t.calc.summary && t.predecessors.is_empty()).count();
        assert_eq!(loose, 1, "{}", t.id);
        assert!(p.tasks.iter().any(|t| t.calc.critical));
        let svg = gantt_svg(&p, Marks::default());
        assert!(svg.contains("<polygon") && !svg.contains("NaN"));
        // Red bars appear only when critical tasks are marked, as on screen.
        let marks = Marks { critical: true, baseline: true };
        assert!(!svg.contains("#d45854") && gantt_svg(&p, marks).contains("#d45854"));
        let pdf = gantt_pdf(&p, marks);
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    }
}

#[test]
fn reports_and_usage_answer_for_every_template() {
    let (mut a, _d) = app();
    for t in TEMPLATES {
        a.call("new", &json!({"template": t.id})).unwrap();
        a.call("setBaseline", &json!({"number": 0, "uids": null})).unwrap();
        let r = a.call("reports", &json!({})).unwrap();
        assert!(r["evm"]["bac"].as_f64().unwrap() > 0.0);
        let last = r["burndown"].as_array().unwrap().last().unwrap()["planned"].as_f64().unwrap();
        assert!(last.abs() < 1e-6, "{last}");
        let u = a.call("usage", &json!({})).unwrap();
        assert!(!u["work"].as_object().unwrap().is_empty());
    }
}

#[test]
fn unknown_or_malformed_calls_are_errors() {
    let (mut a, _d) = app();
    for (cmd, args) in [
        ("nope", json!({})),
        ("setField", json!({"uid": 1})),
        ("setField", json!({"uid": 999, "field": "name", "value": "x"})),
        ("indent", json!({"uids": "x"})),
        ("deleteTasks", json!({"uids": []})),
        ("link", json!({"uids": [1]})),
        ("save", json!({})),
    ] {
        assert!(a.call(cmd, &args).is_err(), "{cmd} {args}");
    }
}

#[test]
fn moving_several_rows_keeps_their_order() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C", "D", "E"]);
    let names = |a: &App| a.project().tasks.iter().map(|t| t.name.clone()).collect::<String>();
    a.call("moveTasks", &json!({"uids": [u[3], u[1]], "index": 0})).unwrap();
    assert_eq!(names(&a), "BDACE");
    a.call("undo", &json!({})).unwrap();
    a.call("moveTasks", &json!({"uids": [u[0], u[2]], "index": 5})).unwrap();
    assert_eq!(names(&a), "BDEAC");
    assert!(a.call("moveTasks", &json!({"uids": [u[2]], "index": 5})).is_err());
}

#[test]
fn nesting_a_task_under_its_predecessor_drops_the_link_and_says_so() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C", "D"]);
    a.call("link", &json!({"uids": [u[0], u[1]]})).unwrap();
    let v = a.call("indent", &json!({"uids": [u[1]]})).unwrap();
    assert_eq!(v["droppedLinks"], 1);
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().tasks[1].predecessors.len(), 1);

    // D waits for the group A(B); moving D into that group has the same effect.
    a.call("unlink", &json!({"uids": [u[0], u[1]]})).unwrap();
    a.call("indent", &json!({"uids": [u[1]]})).unwrap();
    a.call("link", &json!({"uids": [u[0], u[3]]})).unwrap();
    let v = a.call("moveTasks", &json!({"uids": [u[3]], "index": 1})).unwrap();
    assert_eq!(v["droppedLinks"], 1);
    assert_eq!(a.project().tasks[1].name, "D");
    assert_eq!(a.project().tasks[1].outline_level, 2);
    let v = a.call("outdent", &json!({"uids": [u[1]]})).unwrap();
    assert_eq!(v["droppedLinks"], 0);
}

#[test]
fn opening_a_microsoft_project_file_says_what_was_not_kept() {
    let (mut a, d) = app();
    let path = d.path().join("split.xml");
    let xml = r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<ExtendedAttributes><ExtendedAttribute><FieldID>188743731</FieldID><FieldName>Text1</FieldName>
<Alias>Trade</Alias></ExtendedAttribute></ExtendedAttributes>
<Tasks><Task><UID>1</UID><ID>1</ID><Name>Sand</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-05T08:00:00</Start><Finish>2026-01-07T17:00:00</Finish><Duration>PT16H0M0S</Duration>
<Stop>2026-01-05T17:00:00</Stop><Resume>2026-01-07T08:00:00</Resume><PercentComplete>50</PercentComplete>
<ActualStart>2026-01-05T08:00:00</ActualStart>
<ExtendedAttribute><FieldID>188743731</FieldID><Value>Finishes</Value></ExtendedAttribute>
<OutlineCode><FieldID>188744096</FieldID><ValueID>2</ValueID></OutlineCode></Task></Tasks></Project>"#;
    std::fs::write(&path, xml).unwrap();
    let view = a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(view["notes"], json!(["Outline codes are not kept (1 value)."]));
    assert_eq!(a.project().tasks[0].custom.len(), 1);
    // The stop on Tuesday is kept as a split.
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-05 17:00, 01-07 08:00 > 01-07 17:00");
    // A plan of our own has nothing to say.
    let own = d.path().join("own.xml");
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    add(&mut a, &["A", "B"]);
    a.call("export", &json!({"kind": "xml", "path": own})).unwrap();
    assert_eq!(a.call("open", &json!({"path": own})).unwrap()["notes"], json!([]));
    for t in TEMPLATES {
        a.call("new", &json!({"template": t.id, "start": "2026-01-05"})).unwrap();
        a.call("export", &json!({"kind": "xml", "path": own})).unwrap();
        assert_eq!(a.call("open", &json!({"path": own})).unwrap()["notes"], json!([]), "{}", t.id);
    }
}

#[test]
fn custom_fields_are_typed_named_and_undone() {
    use core_model::{CustomValue, FieldKey, TimeUnit};
    let (mut a, d) = app();
    let u = add(&mut a, &["Phase", "Dig"]);
    a.call("indent", &json!({"uids": [u[1]]})).unwrap();
    let key = |k: &str| k.parse::<FieldKey>().unwrap();
    for (field, typed) in [
        ("text1", " Design "), ("number2", "3.5"), ("cost1", "$1,250.50"), ("flag1", "Yes"),
        ("date1", "23-03-26"), ("finish1", "23-03-26"), ("start1", "Mon 23-03-26 10:30"), ("duration1", "2w"),
    ] {
        set(&mut a, u[1], field, typed);
    }
    let day = |h: u32, m: u32| NaiveDate::from_ymd_opt(2026, 3, 23).unwrap().and_hms_opt(h, m, 0).unwrap();
    let c = a.project().tasks[1].custom.clone();
    assert_eq!(c[&key("text1")], CustomValue::Text("Design".into()));
    assert_eq!((&c[&key("number2")], &c[&key("cost1")]), (&CustomValue::Number(3.5), &CustomValue::Number(1250.5)));
    assert_eq!(c[&key("flag1")], CustomValue::Flag(true));
    // A day alone means its first working moment, or its last for a finish.
    assert_eq!(c[&key("date1")], CustomValue::Date(day(8, 0)));
    assert_eq!((&c[&key("finish1")], &c[&key("start1")]), (&CustomValue::Date(day(17, 0)), &CustomValue::Date(day(10, 30))));
    let CustomValue::Duration(length) = &c[&key("duration1")] else { panic!() };
    assert_eq!((length.minutes, length.unit), (4800, TimeUnit::Week));
    // A phase can hold values of its own, and the interface is sent them.
    let view = a.call("setField", &json!({"uid": u[0], "field": "text1", "value": "Shell"})).unwrap();
    assert_eq!(view["tasks"][0]["custom"], json!({"text1": {"text": "Shell"}}));

    // Nothing, No and zero empty a field.
    for (field, typed) in [("text1", ""), ("flag1", "No"), ("number2", "0"), ("date1", "NA"), ("duration1", "")] {
        set(&mut a, u[1], field, typed);
    }
    let left: Vec<String> = a.project().tasks[1].custom.keys().map(FieldKey::to_string).collect();
    assert_eq!(left, ["cost1", "start1", "finish1"]);
    a.call("undo", &json!({})).unwrap();
    assert!(a.project().tasks[1].custom.contains_key(&key("duration1")));

    assert!(fails(&mut a, "setField", json!({"uid": u[1], "field": "flag1", "value": "maybe"})).contains("Yes or No"));
    assert!(fails(&mut a, "setField", json!({"uid": u[1], "field": "number1", "value": "many"})).contains("not a number"));
    assert!(fails(&mut a, "setField", json!({"uid": u[1], "field": "duration1", "value": "-2d"})).contains("negative"));
    assert!(fails(&mut a, "setField", json!({"uid": u[1], "field": "text31", "value": "x"})).contains("cannot be edited"));

    // Names: one per field, no two alike among a task's fields, none that another field has anyway.
    let name = |a: &mut App, owner: &str, k: &str, name: &str| {
        a.call("setCustomFields", &json!({"fields": [{"owner": owner, "key": k, "name": name}]}))
    };
    name(&mut a, "task", "text1", " Trade ").unwrap();
    name(&mut a, "task", "date1", "Inspection").unwrap();
    name(&mut a, "resource", "text1", "Trade").unwrap();
    assert!(name(&mut a, "task", "text2", "trade").unwrap_err().to_string().contains("already a field"));
    assert!(name(&mut a, "task", "text2", "Number1").unwrap_err().to_string().contains("already a field"));
    name(&mut a, "task", "text1", "Zone").unwrap();
    name(&mut a, "task", "date1", "").unwrap();
    let names: Vec<String> = a.project().properties.custom_fields.iter().map(|f| format!("{:?} {} {}", f.owner, f.key, f.name)).collect();
    assert_eq!(names, ["Task text1 Zone", "Resource text1 Trade"]);
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().properties.custom_fields.len(), 3);
    // Several at once are one step, and swapping two names works.
    let swap = json!({"fields": [{"owner": "task", "key": "text1", "name": "Inspection"}, {"owner": "task", "key": "date1", "name": "Trade"}]});
    assert!(a.call("setCustomFields", &swap).unwrap_err().to_string().contains("already a field"));
    a.call("setCustomFields", &json!({"fields": [
        {"owner": "task", "key": "text1", "name": ""}, {"owner": "task", "key": "date1", "name": "Trade"}, {"owner": "task", "key": "text1", "name": "Inspection"},
    ]})).unwrap();
    assert_eq!(a.project().field_name(core_model::FieldOwner::Task, key("date1")), "Trade");
    a.call("undo", &json!({})).unwrap();

    // Resources: from the sheet, and from the Resource Information window as typed.
    a.call("setResourceField", &json!({"uid": null, "field": "name", "value": "Concrete"})).unwrap();
    let r = a.project().resources[0].clone();
    a.call("setResourceField", &json!({"uid": r.uid, "field": "text1", "value": "Northside"})).unwrap();
    let typed = json!({"resource": a.project().resources[0], "custom": {"flag2": "yes", "date3": "24-03-26", "text1": ""}});
    a.call("putResource", &typed).unwrap();
    let left: Vec<String> = a.project().resources[0].custom.iter().map(|(k, v)| format!("{k} {v:?}")).collect();
    assert_eq!(left, ["date3 Date(2026-03-24T08:00:00)", "flag2 Flag(true)"]);
    let bad = json!({"resource": a.project().resources[0], "custom": {"name": "x"}});
    assert!(fails(&mut a, "putResource", bad).contains("not a custom field"));

    // Saved and opened again, and written for Microsoft Project and read back.
    let before = (a.project().tasks[1].custom.clone(), a.project().resources[0].custom.clone(), a.project().properties.custom_fields.clone());
    for (kind, file) in [("save", "plan.regatta"), ("export", "plan.xml")] {
        let path = d.path().join(file);
        a.call(kind, &json!({"kind": "xml", "path": path})).unwrap();
        let view = a.call("open", &json!({"path": path})).unwrap();
        assert_eq!(view["notes"], json!([]), "{file}");
        let p = a.project();
        assert_eq!((p.tasks[1].custom.clone(), p.resources[0].custom.clone(), p.properties.custom_fields.clone()), before, "{file}");
    }
}

fn parts(a: &App, row: usize) -> String {
    let shown: Vec<String> = a.project().tasks[row - 1]
        .parts()
        .iter()
        .map(|x| format!("{} > {}", x.start.format("%m-%d %H:%M"), x.finish.format("%m-%d %H:%M")))
        .collect();
    shown.join(", ")
}

#[test]
fn a_task_is_split_moved_and_joined() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig", "Pour", "Phase", "Inside"]);
    a.call("indent", &json!({"uids": [u[3]]})).unwrap();
    set(&mut a, u[0], "duration", "5d");
    a.call("link", &json!({"uids": [u[0], u[1]]})).unwrap();

    // Stop on Tuesday evening, go on Thursday morning.
    let view = a.call("splitTask", &json!({"uid": u[0], "at": "2026-01-06", "resume": "2026-01-08"})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-12 17:00");
    assert_eq!(span(&a, 2), "01-13 08:00 > 01-13 17:00");
    // The interface gets the parts to draw.
    assert_eq!(view["tasks"][0]["calc"]["parts"][1]["start"], "2026-01-08T08:00:00");
    assert_eq!(view["tasks"][0]["splits"], json!([{"after": 960, "gap": 480}]));
    assert_eq!(view["tasks"][1]["calc"].get("parts"), None);
    assert_eq!(view["undo"], "Split task");

    // A second break, at midday on Friday until Monday midday.
    a.call("splitTask", &json!({"uid": u[0], "at": "2026-01-09 12:00", "resume": "2026-01-12 12:00"})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-09 12:00, 01-12 13:00 > 01-13 17:00");
    // Splitting inside a break makes that break longer or shorter.
    a.call("splitTask", &json!({"uid": u[0], "at": "2026-01-07", "resume": "2026-01-09"})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-09 08:00 > 01-12 12:00, 01-13 13:00 > 01-14 17:00");
    a.call("undo", &json!({})).unwrap();

    // Dragging the last part to Wednesday the 14th; dragging the second back onto the first joins them.
    a.call("moveSplit", &json!({"uid": u[0], "part": 2, "date": "2026-01-14"})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-09 12:00, 01-14 08:00 > 01-15 12:00");
    a.call("moveSplit", &json!({"uid": u[0], "part": 1, "date": "2026-01-05"})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-08 12:00, 01-13 08:00 > 01-14 12:00");
    a.call("joinTask", &json!({"uid": u[0], "part": 1})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-09 17:00");
    for _ in 0..3 {
        a.call("undo", &json!({})).unwrap();
    }
    assert_eq!(a.project().tasks[0].splits.len(), 2);
    a.call("joinTask", &json!({"uid": u[0]})).unwrap();
    assert!(a.project().tasks[0].splits.is_empty());
    a.call("undo", &json!({})).unwrap();

    // What cannot be split, and where.
    let split = |at: &str, resume: &str, uid: Uid| json!({"uid": uid, "at": at, "resume": resume});
    assert!(fails(&mut a, "splitTask", split("2026-01-02", "2026-01-08", u[0])).contains("has not begun"));
    assert!(fails(&mut a, "splitTask", split("2026-01-20", "2026-01-22", u[0])).contains("is finished"));
    assert!(fails(&mut a, "splitTask", split("2026-01-06 12:00", "2026-01-06 12:00", u[0])).contains("later than it stops"));
    assert!(fails(&mut a, "splitTask", split("2026-01-06", "", u[0])).contains("goes on"));
    assert!(fails(&mut a, "splitTask", split("2026-01-06", "2026-01-08", u[2])).contains("summary"));
    assert!(fails(&mut a, "moveSplit", json!({"uid": u[0], "part": 3, "date": "2026-01-20"})).contains("does not exist"));
    assert!(fails(&mut a, "joinTask", json!({"uid": u[0], "part": 3})).contains("does not exist"));

    // Saved and opened again.
    let before = (a.project().tasks[0].splits.clone(), parts(&a, 1));
    let path = d.path().join("split.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!((a.project().tasks[0].splits.clone(), parts(&a, 1)), before);

    // A shorter task loses the breaks that are past its end; dragging its end keeps the others.
    set(&mut a, u[0], "duration", "3d");
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-08 17:00");
    set(&mut a, u[0], "stretchTo", "2026-01-13");
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-13 17:00");
    assert_eq!(a.project().tasks[0].duration.minutes, 6 * 480);
    set(&mut a, u[0], "duration", "2d");
    assert!(a.project().tasks[0].splits.is_empty());
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00");
}

#[test]
fn leveling_moves_one_person_or_a_manual_task_and_clears_a_selection() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig", "Pour", "By hand"]);
    set(&mut a, u[0], "duration", "2d");
    set(&mut a, u[1], "duration", "2d");
    set(&mut a, u[0], "resourceNames", "Ana");
    set(&mut a, u[1], "resourceNames", "Ana,Ben");
    set(&mut a, u[2], "mode", "manual");
    set(&mut a, u[2], "resourceNames", "Ben");
    // As in Microsoft Project: the task by hand stays, so Ben pours from Tuesday, and Ana,
    // who digs until then, from Wednesday. One task is touched.
    let view = a.call("level", &json!({})).unwrap();
    assert_eq!(view["leveling"], json!({"moved": 1, "split": 0, "unresolved": 0}));
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-08 17:00");
    assert_eq!(span(&a, 3), "01-05 08:00 > 01-05 17:00");
    assert_eq!(a.project().assignments.iter().filter(|x| x.leveling_delay > 0).count(), 1);
    // The Team Planner shows each of the two on the pour at their own time.
    let team = a.call("team", &json!({})).unwrap();
    let turn = |row: usize| {
        let item = team["rows"][row]["items"].as_array().unwrap().iter().find(|i| i["task"] == json!(u[1])).unwrap().clone();
        format!("{} > {}", item["start"].as_str().unwrap_or("-"), item["finish"].as_str().unwrap_or("-"))
    };
    assert_eq!(turn(0), "2026-01-07T08:00:00 > 2026-01-08T17:00:00");
    assert_eq!(turn(1), "2026-01-06T08:00:00 > 2026-01-07T17:00:00");

    // Clear Leveling for the dig only changes nothing; for the pour it puts the pour back.
    a.call("clearLeveling", &json!({"tasks": [u[0]]})).unwrap();
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-08 17:00");
    let view = a.call("clearLeveling", &json!({"tasks": [u[1]]})).unwrap();
    assert_eq!(view["undo"], "Clear leveling of selection");
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-06 17:00");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-08 17:00");
    // For everything, and in one step back.
    a.call("clearLeveling", &json!({})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-06 17:00");
    a.call("undo", &json!({})).unwrap();
    a.call("undo", &json!({})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-06 17:00");

    // Without single people the pour, which has two people, goes first as a whole: the dig
    // and the task scheduled by hand wait for it, as in Microsoft Project (decision 184).
    let view = a.call("level", &json!({"options": {"assignments": false}})).unwrap();
    assert_eq!(view["leveling"], json!({"moved": 2, "split": 0, "unresolved": 0}));
    assert_eq!(span(&a, 1), "01-07 08:00 > 01-08 17:00");
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-06 17:00");
    assert_eq!(span(&a, 3), "01-07 08:00 > 01-07 17:00");
    assert!(a.call("clearLeveling", &json!({"tasks": [99999]})).is_err());
}

#[test]
fn leveling_splits_and_clears_in_one_step_each() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Long job", "Urgent"]);
    set(&mut a, u[0], "duration", "5d");
    set(&mut a, u[1], "duration", "2d");
    set(&mut a, u[1], "start", "2026-01-07");
    set(&mut a, u[1], "priority", 800);
    for t in &u {
        set(&mut a, *t, "resourceNames", "Ana");
    }
    // In the Standard order, which is the one to start with, the task that begins later waits,
    // however important it is.
    let view = a.call("level", &json!({})).unwrap();
    assert_eq!(view["leveling"], json!({"moved": 1, "split": 0, "unresolved": 0}));
    assert_eq!(span(&a, 2), "01-12 08:00 > 01-13 17:00");
    a.call("undo", &json!({})).unwrap();
    // With priority first the long job stops for the urgent one.
    let view = a.call("level", &json!({"options": {"order": "priorityStandard"}})).unwrap();
    assert_eq!(view["leveling"], json!({"moved": 0, "split": 1, "unresolved": 0}));
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-06 17:00, 01-09 08:00 > 01-13 17:00");
    assert_eq!(view["undo"], "Level resources");
    a.call("clearLeveling", &json!({})).unwrap();
    assert_eq!(parts(&a, 1), "01-05 08:00 > 01-09 17:00");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().tasks[0].splits.len(), 1);
    a.call("undo", &json!({})).unwrap();
    assert!(a.project().tasks[0].splits.is_empty());
    // Without splitting, the long job waits as a whole.
    let view = a.call("level", &json!({"options": {"split": false, "order": "priorityStandard"}})).unwrap();
    assert_eq!(view["leveling"], json!({"moved": 1, "split": 0, "unresolved": 0}));
    assert_eq!(span(&a, 1), "01-09 08:00 > 01-15 17:00");
}

#[test]
fn the_printed_chart_draws_a_split_task_in_parts() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig"]);
    set(&mut a, u[0], "duration", "5d");
    set(&mut a, u[0], "percentComplete", 60);
    // Bars are #5b8dc9 and the done part of a bar #265491; the line over a break is in the bar's colour.
    let count = |a: &App, what: &str| gantt_svg(a.project(), Marks::default()).matches(what).count();
    assert_eq!((count(&a, "fill=\"#5b8dc9\""), count(&a, "fill=\"#265491\"")), (1, 1));
    assert_eq!(count(&a, "stroke=\"#5b8dc9\""), 0);
    // Two days, a break, three days: the three done days reach into the second part.
    a.call("splitTask", &json!({"uid": u[0], "at": "2026-01-06", "resume": "2026-01-08"})).unwrap();
    assert_eq!((count(&a, "fill=\"#5b8dc9\""), count(&a, "fill=\"#265491\"")), (2, 2));
    assert_eq!(count(&a, "stroke=\"#5b8dc9\""), 1);
    let pdf = gantt_pdf(a.project(), Marks::default());
    assert!(pdf.starts_with(b"%PDF-1.4"));
}

/// The planner's rows as text: `Ann[2]: A@0 B@1 | too much from 2026-01-05T08:00:00`.
fn planner(a: &mut App) -> Vec<String> {
    let team = a.call("team", &json!({})).unwrap();
    let name = |uid: &Value| {
        let uid = uid.as_u64().unwrap() as Uid;
        a.project().tasks.iter().find(|t| t.uid == uid).unwrap().name.clone()
    };
    let items = |v: &Value| {
        let list: Vec<String> = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| format!("{}@{}", name(&i["task"]), i["lane"]))
            .collect();
        format!("[{}]: {}", v["lanes"], list.join(" "))
    };
    let mut out: Vec<String> = team["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let uid = r["resource"].as_u64().unwrap() as Uid;
            let who = &a.project().resources.iter().find(|x| x.uid == uid).unwrap().name;
            let over = match r["over"].as_array().unwrap().first() {
                Some(first) => format!("too much from {}", first[0].as_str().unwrap()),
                None => "fine".to_string(),
            };
            format!("{who}{} | {over}", items(r))
        })
        .collect();
    out.push(format!("nobody{}", items(&team["unassigned"])));
    out
}

fn resource(a: &App, name: &str) -> Uid {
    a.project().resources.iter().find(|r| r.name == name).unwrap().uid
}

#[test]
fn the_team_planner_puts_each_persons_tasks_in_lanes() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C", "D", "Phase", "E", "Off", "Paint it"]);
    a.call("indent", &json!({"uids": [u[5]]})).unwrap();
    set(&mut a, u[0], "duration", "2d");
    set(&mut a, u[1], "duration", "3d");
    set(&mut a, u[2], "predecessors", "1");
    set(&mut a, u[0], "resourceNames", "Ann");
    set(&mut a, u[1], "resourceNames", "Ann,Bob");
    set(&mut a, u[2], "resourceNames", "Ann");
    set(&mut a, u[5], "resourceNames", "Bob");
    set(&mut a, u[6], "resourceNames", "Bob");
    set(&mut a, u[6], "active", false);
    // Paint is a material: it is not a row, and a task with nothing but paint has nobody.
    set(&mut a, u[7], "resourceNames", "Paint");
    let paint = resource(&a, "Paint");
    a.call("setResourceField", &json!({"uid": paint, "field": "kind", "value": "material"})).unwrap();

    // A and B are under way together, so B drops a lane; C follows A on the top lane. The
    // summary and the inactive task are left out. Bob's B and E start together.
    assert_eq!(
        planner(&mut a),
        [
            "Ann[2]: A@0 B@1 C@0 | too much from 2026-01-05T08:00:00",
            "Bob[2]: B@0 E@1 | too much from 2026-01-05T08:00:00",
            "nobody[2]: D@0 Paint it@1"
        ]
    );
}

#[test]
fn the_team_planner_gives_a_milestone_room_of_its_own() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Build", "Done", "Train", "Later"]);
    set(&mut a, u[1], "duration", "0d");
    set(&mut a, u[1], "predecessors", "1");
    set(&mut a, u[2], "predecessors", "2");
    set(&mut a, u[3], "predecessors", "3");
    // The mark of Done sits where Build ends and Train begins, so it takes a line of its own;
    // Later, a day on, is clear of it.
    assert_eq!(planner(&mut a), ["nobody[2]: Build@0 Done@1 Train@0 Later@0"]);
}

#[test]
fn the_team_planner_moves_a_task_to_someone_else() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B"]);
    set(&mut a, u[0], "duration", "4d");
    set(&mut a, u[0], "resourceNames", "Ann[50%]");
    set(&mut a, u[1], "resourceNames", "Bob,Paint");
    let (ann, bob, paint) = (resource(&a, "Ann"), resource(&a, "Bob"), resource(&a, "Paint"));
    a.call("setResourceField", &json!({"uid": paint, "field": "kind", "value": "material"})).unwrap();
    let before = a.project().clone();
    let one = |a: &App| a.project().assignments_of(u[0]).next().cloned().unwrap();
    let was = one(&a);
    assert_eq!((was.units, was.work), (0.5, 960));

    // From Ann to Bob: the same assignment with the same work and units, now Bob's.
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": bob})).unwrap();
    let now = one(&a);
    assert_eq!((now.uid, now.resource_uid, now.units, now.work), (was.uid, bob, 0.5, 960));
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-08 17:00");
    // Half of Bob's time on A and all of it on B is more than he has.
    assert_eq!(
        planner(&mut a),
        ["Ann[0]:  | fine", "Bob[2]: A@0 B@1 | too much from 2026-01-05T08:00:00", "nobody[0]: "]
    );
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], "Reassign task");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project(), &before);

    // To somebody else and to another day in one step, which one undo takes back.
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": bob, "date": "2026-01-07"})).unwrap();
    assert_eq!(one(&a).resource_uid, bob);
    assert_eq!(a.project().tasks[0].constraint, ConstraintType::Snet);
    assert_eq!(span(&a, 1), "01-07 08:00 > 01-12 17:00");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project(), &before);

    // Along the same row only the start changes.
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": ann, "date": "2026-01-06"})).unwrap();
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], "Move task");
    assert_eq!((one(&a).resource_uid, span(&a, 1).as_str()), (ann, "01-06 08:00 > 01-09 17:00"));
    a.call("undo", &json!({})).unwrap();

    // Down to nobody, and from nobody to a person at full time.
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": null})).unwrap();
    assert_eq!(a.project().assignments_of(u[0]).count(), 0);
    assert_eq!(planner(&mut a)[2], "nobody[1]: A@0");
    a.call("reassign", &json!({"task": u[0], "from": null, "to": bob})).unwrap();
    assert_eq!((one(&a).resource_uid, one(&a).units), (bob, 1.0));
    // The paint on B stays when Bob hands B to Ann.
    a.call("reassign", &json!({"task": u[1], "from": bob, "to": ann})).unwrap();
    let on_b: Vec<Uid> = a.project().assignments_of(u[1]).map(|x| x.resource_uid).collect();
    assert!(on_b.contains(&ann) && on_b.contains(&paint) && !on_b.contains(&bob), "{on_b:?}");
}

#[test]
fn the_team_planner_refuses_moves_that_make_no_sense() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Phase", "A", "B"]);
    a.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    set(&mut a, u[1], "resourceNames", "Ann,Bob");
    set(&mut a, u[2], "resourceNames", "Paint");
    let (ann, bob, paint) = (resource(&a, "Ann"), resource(&a, "Bob"), resource(&a, "Paint"));
    a.call("setResourceField", &json!({"uid": paint, "field": "kind", "value": "material"})).unwrap();
    let before = a.project().clone();
    let e = fails(&mut a, "reassign", json!({"task": u[1], "from": ann, "to": bob}));
    assert_eq!(e, "Bob is already assigned to this task");
    let e = fails(&mut a, "reassign", json!({"task": u[2], "from": null, "to": paint}));
    assert!(e.contains("only people and equipment"), "{e}");
    let e = fails(&mut a, "reassign", json!({"task": u[0], "from": null, "to": ann}));
    assert!(e.contains("subtasks"), "{e}");
    let e = fails(&mut a, "reassign", json!({"task": u[2], "from": ann, "to": bob}));
    assert_eq!(e, "that assignment does not exist");
    let e = fails(&mut a, "reassign", json!({"task": u[1], "from": ann, "to": ann}));
    assert_eq!(e, "the task is already there");
    assert_eq!(a.project(), &before);
}

#[test]
fn leveling_can_be_kept_to_chosen_people() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C", "D"]);
    for (t, who) in u.iter().zip(["Ana", "Ana", "Ben", "Ben,Glue"]) {
        set(&mut a, *t, "resourceNames", who);
    }
    let (ana, glue) = (resource(&a, "Ana"), resource(&a, "Glue"));
    a.call("setResourceField", &json!({"uid": glue, "field": "kind", "value": "material"})).unwrap();
    let v = a.call("level", &json!({"options": {"resources": [ana]}})).unwrap();
    // Ben still has two tasks at once, but he was not the one to level.
    assert_eq!(v["leveling"], json!({"moved": 1, "split": 0, "unresolved": 0}));
    assert_eq!(v["undo"], "Level resource");
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-06 17:00");
    assert_eq!(span(&a, 4), "01-05 08:00 > 01-05 17:00");
    assert_eq!(v["overallocated"], json!([resource(&a, "Ben")]));
    a.call("undo", &json!({})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-05 17:00");
    assert!(fails(&mut a, "level", json!({"options": {"resources": [glue]}})).contains("only people and equipment"));
    assert!(fails(&mut a, "level", json!({"options": {"resources": [9999]}})).contains("does not exist"));
}

/// As seen in Microsoft Project on 2026-12-22.
#[test]
fn level_selection_levels_the_chosen_tasks_among_themselves() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Phase", "A", "B", "C"]);
    a.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    for t in &u[1..] {
        set(&mut a, *t, "resourceNames", "Ana");
    }
    // B waits for A. C was not chosen: it stays, and its work on the same day is not counted.
    let v = a.call("level", &json!({"options": {"tasks": [u[1], u[2]]}})).unwrap();
    assert_eq!(v["leveling"], json!({"moved": 1, "split": 0, "unresolved": 0}));
    assert_eq!(v["undo"], "Level selection");
    assert_eq!(
        [span(&a, 2), span(&a, 3), span(&a, 4)],
        ["01-05 08:00 > 01-05 17:00", "01-06 08:00 > 01-06 17:00", "01-05 08:00 > 01-05 17:00"]
    );
    assert_eq!(v["overallocated"], json!([resource(&a, "Ana")]));
    a.call("undo", &json!({})).unwrap();
    // A summary task does not stand for the tasks under it, and one task has nothing to wait for.
    let v = a.call("level", &json!({"options": {"tasks": [u[0], u[3]]}})).unwrap();
    assert_eq!(v["leveling"], json!({"moved": 0, "split": 0, "unresolved": 0}));
    assert!(fails(&mut a, "level", json!({"options": {"tasks": [u[1]]}})).contains("two or more tasks"));
    assert!(fails(&mut a, "level", json!({"options": {"tasks": [u[1], 9999]}})).contains("does not exist"));
}

/// As seen in Microsoft Project on 2026-12-22: with the switch on, the plan is leveled afresh
/// after every move.
#[test]
fn the_team_planner_levels_after_a_move_when_asked_to() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["A", "B", "C", "D"]);
    for (t, who) in u.iter().zip(["Ann", "Bob", "Carl", "Carl"]) {
        set(&mut a, *t, "duration", "2d");
        set(&mut a, *t, "resourceNames", who);
    }
    let (ann, bob) = (resource(&a, "Ann"), resource(&a, "Bob"));
    let before = a.project().clone();

    // Not asked: Ann now has two tasks at once.
    a.call("reassign", &json!({"task": u[1], "from": bob, "to": ann})).unwrap();
    assert_eq!(planner(&mut a)[0], "Ann[2]: A@0 B@1 | too much from 2026-01-05T08:00:00");
    a.call("undo", &json!({})).unwrap();

    // Asked: of two tasks that begin together the lower one in the list waits, here the one
    // that was brought. Carl, who was not touched, is leveled as well.
    let v = a.call("reassign", &json!({"task": u[1], "from": bob, "to": ann, "level": true})).unwrap();
    assert_eq!(
        [span(&a, 1), span(&a, 2), span(&a, 3), span(&a, 4)],
        ["01-05 08:00 > 01-06 17:00", "01-07 08:00 > 01-08 17:00", "01-05 08:00 > 01-06 17:00", "01-07 08:00 > 01-08 17:00"]
    );
    assert_eq!(v["overallocated"], json!([]));
    // One step, which one undo takes back whole.
    assert_eq!(v["undo"], "Reassign task");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project(), &before);

    // The task that begins later waits, whether it is the one that was moved or not.
    a.call("reassign", &json!({"task": u[1], "from": bob, "to": ann, "date": "2026-01-12", "level": true})).unwrap();
    assert_eq!(span(&a, 2), "01-12 08:00 > 01-13 17:00");
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": ann, "date": "2026-01-13", "level": true})).unwrap();
    assert_eq!((span(&a, 2).as_str(), span(&a, 1).as_str()), ("01-12 08:00 > 01-13 17:00", "01-14 08:00 > 01-15 17:00"));
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": ann, "date": "2026-01-09", "level": true})).unwrap();
    // A moved in front of B and overlaps it: now B is the later one. Its earlier wait is gone
    // first, since every leveling starts afresh.
    assert_eq!((span(&a, 1).as_str(), span(&a, 2).as_str()), ("01-09 08:00 > 01-12 17:00", "01-13 08:00 > 01-14 17:00"));
    assert_eq!(planner(&mut a)[0], "Ann[1]: A@0 B@0 | fine");

    // The leveling options go along, but not a range or a part of the plan.
    let options = json!({"order": "idOnly", "resources": [bob], "tasks": [u[0]], "from": "2027-01-01T00:00:00", "clearFirst": false});
    a.call("reassign", &json!({"task": u[1], "from": ann, "to": ann, "date": "2026-01-08", "level": options})).unwrap();
    // By place in the list alone: B, lower down, gives way although it now begins first. It
    // has begun by then, so it stops for A and goes on afterwards.
    assert_eq!(span(&a, 1), "01-09 08:00 > 01-12 17:00");
    assert_eq!(parts(&a, 2), "01-08 08:00 > 01-08 17:00, 01-13 08:00 > 01-13 17:00");

    // Taking a task away from everybody is a move like any other.
    a.call("reassign", &json!({"task": u[0], "from": ann, "to": null, "level": true})).unwrap();
    assert_eq!(a.project().assignments_of(u[0]).count(), 0);
    assert_eq!(span(&a, 2), "01-08 08:00 > 01-09 17:00");
}

#[test]
fn a_task_is_put_on_the_timeline_and_taken_off_again() {
    let (mut a, d) = app();
    let u = add(&mut a, &["A", "B", "C"]);
    let on = |a: &App| a.project().tasks.iter().filter(|t| t.timeline).map(|t| t.uid).collect::<Vec<_>>();
    // Several tasks at once are one step to undo.
    let v = a.call("setFields", &json!({"uids": [u[0], u[2]], "fields": {"timeline": true}})).unwrap();
    assert_eq!(on(&a), [u[0], u[2]]);
    // The interface is told, and only for the tasks that are on it.
    let sent: Vec<bool> = v["tasks"].as_array().unwrap().iter().map(|t| t["timeline"] == true).collect();
    assert_eq!(sent, [true, true]);
    set(&mut a, u[0], "timeline", false);
    assert_eq!(on(&a), [u[2]]);
    a.call("undo", &json!({})).unwrap();
    a.call("undo", &json!({})).unwrap();
    assert!(on(&a).is_empty());
    a.call("redo", &json!({})).unwrap();
    assert_eq!(on(&a), [u[0], u[2]]);
    // Being on the timeline changes no date.
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-05 17:00");
    // It is kept in the project's own file.
    let path = d.path().join("Timeline.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(on(&a), [u[0], u[2]]);
    // Microsoft Project XML has no place for it: the tasks come back off the timeline.
    let xml = d.path().join("Timeline.xml");
    a.call("export", &json!({"kind": "xml", "path": xml})).unwrap();
    a.call("open", &json!({"path": xml})).unwrap();
    assert_eq!(a.project().tasks.len(), 3);
    assert!(on(&a).is_empty());
    assert!(fails(&mut a, "setField", json!({"uid": u[0], "field": "timeline", "value": "maybe"})).len() > 1);
}

#[test]
fn a_custom_field_is_rolled_up_to_summary_tasks() {
    use core_model::{CustomValue, FieldKey};
    let (mut a, _d) = app();
    // Phase > (Dig, Group > (Pour, Cure)), then a task outside.
    let u = add(&mut a, &["Phase", "Dig", "Group", "Pour", "Cure", "Outside"]);
    a.call("indent", &json!({"uids": [u[1], u[2], u[3], u[4]]})).unwrap();
    a.call("indent", &json!({"uids": [u[3], u[4]]})).unwrap();
    for (task, number) in [(u[1], "10"), (u[3], "2"), (u[4], "6"), (u[5], "100")] {
        set(&mut a, task, "number1", number);
    }
    let key = |k: &str| k.parse::<FieldKey>().unwrap();
    let at = |a: &App, row: usize, k: &str| match a.project().tasks[row].custom.get(&key(k)) {
        Some(CustomValue::Number(n)) => n.to_string(),
        Some(CustomValue::Flag(f)) => f.to_string(),
        Some(CustomValue::Duration(d)) => format!("{}m", d.minutes),
        Some(CustomValue::Date(d)) => d.format("%m-%d").to_string(),
        Some(other) => format!("{other:?}"),
        None => "-".into(),
    };
    let roll = |a: &mut App, k: &str, how: &str| a.call("setCustomFields", &json!({"fields": [{"owner": "task", "key": k, "rollup": how}]}));
    // Each way, for the phase and for the group inside it. The average of the first level reads the group's own average.
    for (how, phase, group) in [
        ("sum", "18", "8"), ("maximum", "10", "6"), ("minimum", "2", "2"), ("average", "6", "4"), ("averageFirst", "7", "4"),
        ("countAll", "4", "2"), ("countFirst", "2", "2"), ("countLeaves", "3", "2"),
    ] {
        roll(&mut a, "number1", how).unwrap();
        assert_eq!((at(&a, 0, "number1"), at(&a, 2, "number1")), (phase.to_string(), group.to_string()), "{how}");
    }
    roll(&mut a, "number1", "sum").unwrap();
    // The sum follows the tasks, and the task outside is not counted.
    set(&mut a, u[3], "number1", "12");
    assert_eq!((at(&a, 0, "number1"), at(&a, 5, "number1")), ("28".to_string(), "100".to_string()));
    let view = a.call("undo", &json!({})).unwrap();
    assert_eq!(at(&a, 0, "number1"), "18");
    assert_eq!(view["properties"]["customFields"][0]["rollup"], "sum");
    // Without the roll-up the summary tasks keep the value they had and take what is typed.
    roll(&mut a, "number1", "").unwrap();
    assert!(a.project().properties.custom_fields.is_empty());
    assert_eq!(at(&a, 0, "number1"), "18");
    a.call("undo", &json!({})).unwrap();
    // Taking every roll-up back brings what the summary tasks held before: nothing.
    for _ in 0..9 {
        a.call("undo", &json!({})).unwrap();
    }
    assert!(a.project().properties.custom_fields.is_empty());
    assert_eq!((at(&a, 0, "number1"), at(&a, 2, "number1"), at(&a, 1, "number1")), ("-".to_string(), "-".to_string(), "10".to_string()));

    // A flag is Yes with any task (maximum) or only with all (minimum); a date is the latest
    // or the earliest; a duration is added up.
    set(&mut a, u[3], "flag1", "Yes");
    set(&mut a, u[3], "date1", "2026-02-10");
    set(&mut a, u[4], "date1", "2026-03-01");
    set(&mut a, u[3], "duration1", "2d");
    set(&mut a, u[4], "duration1", "3d");
    roll(&mut a, "flag1", "maximum").unwrap();
    assert_eq!((at(&a, 0, "flag1"), at(&a, 2, "flag1")), ("true".to_string(), "true".to_string()));
    roll(&mut a, "flag1", "minimum").unwrap();
    assert_eq!(at(&a, 2, "flag1"), "-");
    set(&mut a, u[4], "flag1", "Yes");
    assert_eq!((at(&a, 0, "flag1"), at(&a, 2, "flag1")), ("-".to_string(), "true".to_string()));
    roll(&mut a, "date1", "maximum").unwrap();
    assert_eq!(at(&a, 0, "date1"), "03-01");
    roll(&mut a, "date1", "minimum").unwrap();
    assert_eq!(at(&a, 0, "date1"), "02-10");
    roll(&mut a, "duration1", "sum").unwrap();
    assert_eq!(at(&a, 0, "duration1"), "2400m");

    // What cannot be rolled up is refused: a text, a date added up, a field of resources.
    for (field, why) in [
        (json!({"owner": "task", "key": "text1", "rollup": "maximum"}), "Text1 cannot be rolled up"),
        (json!({"owner": "task", "key": "date1", "rollup": "sum"}), "Date1 cannot be rolled up"),
        (json!({"owner": "resource", "key": "number1", "rollup": "sum"}), "Number1 cannot be rolled up"),
        (json!({"owner": "task", "key": "number1", "rollup": "median"}), "no way to roll a field up"),
    ] {
        assert!(fails(&mut a, "setCustomFields", json!({"fields": [field]})).contains(why), "{why}");
    }
    // Summary tasks use a formula or a roll-up, not both.
    a.call("setCustomFields", &json!({"fields": [{"owner": "task", "key": "number2", "formula": "[Duration] / 480", "summaryFormula": true}]})).unwrap();
    roll(&mut a, "number2", "maximum").unwrap();
    let fields = a.project().properties.custom_fields.clone();
    let two = fields.iter().find(|f| f.key == key("number2")).unwrap();
    assert!(two.rollup.is_some() && !two.summary_formula);
}

#[test]
fn a_custom_field_keeps_its_graphical_indicators() {
    let (mut a, _d) = app();
    add(&mut a, &["Dig"]);
    let define = |a: &mut App, fields: Value| a.call("setCustomFields", &json!({"fields": fields}));
    // The values are kept as the field keeps its own: a number, a date, a length; a nought and a No count.
    let view = define(&mut a, json!([
        {"owner": "task", "key": "number1", "indicators": [
            {"test": "greater", "values": ["10"], "image": "circle-red"},
            {"test": "within", "values": ["0", "10"], "image": "circle-yellow"},
            {"test": "any", "values": ["ignored"], "image": "circle-green"},
        ]},
        {"owner": "task", "key": "flag1", "indicators": [{"test": "equals", "values": ["No"], "image": "cross-red"}]},
        {"owner": "task", "key": "duration1", "indicators": [{"test": "lessOrEqual", "values": ["2d"], "image": "check-green"}]},
        {"owner": "resource", "key": "text1", "indicators": [{"test": "contains", "values": ["crew"], "image": "flag-blue"}]},
    ])).unwrap();
    let fields = view["properties"]["customFields"].clone();
    assert_eq!(fields[0]["indicators"], json!([
        {"test": "greater", "values": [{"number": 10.0}], "image": "circle-red"},
        {"test": "within", "values": [{"number": 0.0}, {"number": 10.0}], "image": "circle-yellow"},
        {"test": "any", "image": "circle-green"},
    ]));
    let flag = fields.as_array().unwrap().iter().find(|f| f["key"] == "flag1").unwrap();
    assert_eq!(flag["indicators"][0]["values"], json!([{"flag": false}]));
    let length = fields.as_array().unwrap().iter().find(|f| f["key"] == "duration1").unwrap();
    assert_eq!(length["indicators"][0]["values"][0]["duration"]["minutes"], 960);
    // An empty list takes them away, and undo brings them back.
    define(&mut a, json!([{"owner": "task", "key": "number1", "indicators": []}])).unwrap();
    assert!(!a.project().properties.custom_fields.iter().any(|f| f.key.to_string() == "number1"));
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().properties.custom_fields.iter().find(|f| f.key.to_string() == "number1").unwrap().indicators.len(), 3);
    // What makes no sense is refused with the reason.
    for (rule, why) in [
        (json!({"test": "greater", "values": ["10"], "image": "star"}), "choose a picture"),
        (json!({"test": "greater", "values": [], "image": "circle-red"}), "say what value"),
        (json!({"test": "within", "values": ["1"], "image": "circle-red"}), "say what value"),
        (json!({"test": "contains", "values": ["1"], "image": "circle-red"}), "only a text"),
        (json!({"test": "greater", "values": ["many"], "image": "circle-red"}), "number"),
    ] {
        let err = fails(&mut a, "setCustomFields", json!({"fields": [{"owner": "task", "key": "number2", "indicators": [rule]}]}));
        assert!(err.contains(why), "{why}: {err}");
    }
}

#[test]
fn a_custom_field_can_be_worked_out_by_a_formula() {
    use core_model::{CustomValue, FieldKey, FieldOwner};
    let (mut a, _d) = app();
    let u = add(&mut a, &["Phase", "Dig", "Pour"]);
    a.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    set(&mut a, u[1], "duration", "5d");
    set(&mut a, u[2], "duration", "2d");
    set(&mut a, u[1], "text1", "typed by hand");
    set(&mut a, u[1], "number1", "7");
    let key = |k: &str| k.parse::<FieldKey>().unwrap();
    let text = |a: &App, row: usize, k: &str| match a.project().tasks[row].custom.get(&key(k)) {
        Some(CustomValue::Text(t)) => t.clone(),
        Some(CustomValue::Number(n)) => n.to_string(),
        Some(other) => format!("{other:?}"),
        None => "-".into(),
    };
    let define = |a: &mut App, fields: Value| a.call("setCustomFields", &json!({"fields": fields}));

    // A name and a formula at once; another field reads it by that name.
    let view = define(&mut a, json!([
        {"owner": "task", "key": "number2", "name": "Days", "formula": "[Duration] / 480"},
        {"owner": "task", "key": "text1", "formula": "=IIf([Days] > 3, \"Long\", \"Short\") & \" \" & [Name]"},
    ])).unwrap();
    assert_eq!([text(&a, 1, "text1"), text(&a, 2, "text1"), text(&a, 1, "number2")], ["Long Dig", "Short Pour", "5"]);
    // The summary stays empty until the field says otherwise.
    assert_eq!(text(&a, 0, "text1"), "-");
    let dig = view["tasks"].as_array().unwrap().iter().find(|t| t["uid"] == json!(u[1])).unwrap();
    assert_eq!(dig["custom"]["text1"], json!({"text": "Long Dig"}));
    assert_eq!(view["properties"]["customFields"][1]["formula"], "[Duration] / 480");
    define(&mut a, json!([{"owner": "task", "key": "text1", "summaryFormula": true}])).unwrap();
    assert_eq!(text(&a, 0, "text1"), "Long Phase");
    // The values follow the plan.
    set(&mut a, u[1], "duration", "1d");
    assert_eq!(text(&a, 1, "text1"), "Short Dig");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(text(&a, 1, "text1"), "Long Dig");

    // Nothing can be typed into it, in the sheet or in Task Information.
    let said = fails(&mut a, "setField", json!({"uid": u[1], "field": "text1", "value": "mine"}));
    assert_eq!(said, "Text1 is worked out by a formula and cannot be typed in");
    assert!(fails(&mut a, "setField", json!({"uid": u[1], "field": "number2", "value": "9"})).contains("Days is worked out"));

    // A formula that cannot work is refused, and says why.
    for (formula, why) in [
        ("[Durration] * 2", "the formula of Number3: there is no field called [Durration]"),
        ("Left([Name]", "the formula of Number3: left( is missing a comma or its closing bracket"),
        ("[Number3] + 1", "the formula of Number3: Number3 would be worked out from itself"),
        ("Len([Text1]) + [Days]", ""),
    ] {
        let r = define(&mut a, json!([{"owner": "task", "key": "number3", "formula": formula}]));
        assert_eq!(r.map(|_| String::new()).unwrap_or_else(|e| e.to_string()), why, "{formula}");
    }
    // Two fields cannot be worked out from each other, however the circle is closed.
    let said = define(&mut a, json!([{"owner": "task", "key": "number2", "formula": "[Number3]"}])).unwrap_err().to_string();
    assert_eq!(said, "the formula of Days: Days would be worked out from itself");
    // When a field gets another name, the formulas that read it follow.
    let formula = |a: &App, k: &str| a.project().custom_field(FieldOwner::Task, key(k)).unwrap().formula.clone().unwrap();
    define(&mut a, json!([{"owner": "task", "key": "number2", "name": "Working days"}])).unwrap();
    assert_eq!(formula(&a, "text1"), "=IIf([Working days] > 3, \"Long\", \"Short\") & \" \" & [Name]");
    assert_eq!(formula(&a, "number3"), "Len([Text1]) + [Working days]");
    define(&mut a, json!([{"owner": "task", "key": "number2", "name": ""}])).unwrap();
    assert_eq!(formula(&a, "number3"), "Len([Text1]) + [Number2]");
    assert_eq!(text(&a, 1, "text1"), "Long Dig");
    a.call("undo", &json!({})).unwrap();
    a.call("undo", &json!({})).unwrap();
    assert_eq!(formula(&a, "number3"), "Len([Text1]) + [Days]");


    // Taking the formula away leaves the last values, and they can be typed over again.
    define(&mut a, json!([{"owner": "task", "key": "number3", "formula": null}])).unwrap();
    assert_eq!(a.project().custom_field(FieldOwner::Task, key("number3")), None);
    assert_eq!(text(&a, 1, "number3"), "13");
    set(&mut a, u[1], "number3", "2");
    // Giving a field a formula is one step: undone, the values typed before are back.
    define(&mut a, json!([{"owner": "task", "key": "number1", "formula": "[% Complete]"}])).unwrap();
    assert_eq!(text(&a, 1, "number1"), "-");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(text(&a, 1, "number1"), "7");
    a.call("redo", &json!({})).unwrap();
    assert_eq!(text(&a, 1, "number1"), "-");

    // Resources have formulas of their own, over their own fields.
    a.call("setResourceField", &json!({"field": "name", "value": "Ann"})).unwrap();
    let ann = a.project().resources[0].uid;
    a.call("setResourceField", &json!({"uid": ann, "field": "standardRate", "value": "50"})).unwrap();
    define(&mut a, json!([{"owner": "resource", "key": "cost1", "name": "Day rate", "formula": "[Standard Rate] * 8"}])).unwrap();
    assert_eq!(a.project().resources[0].custom[&key("cost1")], CustomValue::Number(400.0));
    let said = define(&mut a, json!([{"owner": "resource", "key": "text1", "formula": "[Duration]"}])).unwrap_err().to_string();
    assert_eq!(said, "the formula of Text1: there is no field called [Duration]");

    // The interface can ask what a formula may name.
    let help = a.call("formulaHelp", &json!({})).unwrap();
    assert!(help["task"].as_array().unwrap().contains(&json!("Finish Variance")));
    assert!(help["resource"].as_array().unwrap().contains(&json!("Standard Rate")));
    assert!(help["functions"].as_array().unwrap().contains(&json!("ProjDateDiff")));
}

#[test]
fn a_custom_field_can_have_a_list_of_values() {
    use core_model::{CustomValue, FieldKey};
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig", "Pour"]);
    let key = |k: &str| k.parse::<FieldKey>().unwrap();
    let define = |a: &mut App, fields: Value| a.call("setCustomFields", &json!({"fields": fields}));
    set(&mut a, u[0], "text1", "north");
    set(&mut a, u[1], "text1", "Elsewhere");

    // Values are typed as in the sheet; one given twice or left empty is passed over. Making
    // the list empties the fields that hold something it rules out, in the same step.
    let view = define(&mut a, json!([{"owner": "task", "key": "text1", "name": "Area", "list": [
        {"value": "North", "description": "Beyond the river"}, {"value": " South "}, {"value": "north"}, {"value": ""},
    ]}])).unwrap();
    assert_eq!(view["properties"]["customFields"][0]["list"], json!([
        {"value": {"text": "North"}, "description": "Beyond the river"}, {"value": {"text": "South"}},
    ]));
    assert_eq!(a.project().tasks[0].custom.get(&key("text1")), Some(&CustomValue::Text("north".into())));
    assert_eq!(a.project().tasks[1].custom.get(&key("text1")), None);
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().tasks[1].custom.get(&key("text1")), Some(&CustomValue::Text("Elsewhere".into())));
    assert!(a.project().properties.custom_fields.is_empty());
    a.call("redo", &json!({})).unwrap();

    // Only what the list has can be typed, and it is kept as the list spells it.
    set(&mut a, u[1], "text1", "SOUTH");
    assert_eq!(a.project().tasks[1].custom[&key("text1")], CustomValue::Text("South".into()));
    let said = fails(&mut a, "setField", json!({"uid": u[1], "field": "text1", "value": "West"}));
    assert_eq!(said, "Area takes only the values of its list");
    set(&mut a, u[1], "text1", "");
    assert_eq!(a.project().tasks[1].custom.get(&key("text1")), None);
    // Unless the field allows other values.
    define(&mut a, json!([{"owner": "task", "key": "text1", "allowOther": true}])).unwrap();
    set(&mut a, u[1], "text1", "West");
    assert_eq!(a.project().tasks[1].custom[&key("text1")], CustomValue::Text("West".into()));

    // Lists of numbers, money, dates and durations hold values of their kind.
    define(&mut a, json!([
        {"owner": "task", "key": "number1", "list": [{"value": "1"}, {"value": "2.5"}]},
        {"owner": "task", "key": "cost1", "list": [{"value": "$1,250.50"}]},
        {"owner": "task", "key": "duration1", "list": [{"value": "2w", "description": "A fortnight"}]},
        {"owner": "task", "key": "date1", "list": [{"value": "23-03-26"}]},
    ])).unwrap();
    set(&mut a, u[0], "number1", "2.50");
    set(&mut a, u[0], "duration1", "10d");
    set(&mut a, u[0], "cost1", "1250.5");
    assert!(fails(&mut a, "setField", json!({"uid": u[0], "field": "number1", "value": "3"})).contains("only the values of its list"));
    assert!(fails(&mut a, "setField", json!({"uid": u[0], "field": "duration1", "value": "3d"})).contains("only the values"));
    let said = define(&mut a, json!([{"owner": "task", "key": "number2", "list": [{"value": "many"}]}])).unwrap_err().to_string();
    assert!(said.contains("not a number"), "{said}");

    // A field has a formula or a list: the one given last stays.
    define(&mut a, json!([{"owner": "task", "key": "number1", "formula": "[Duration] / 480"}])).unwrap();
    let f = a.project().properties.custom_fields.iter().find(|f| f.key == key("number1")).unwrap().clone();
    assert!(f.list.is_empty() && f.formula.is_some());
    define(&mut a, json!([{"owner": "task", "key": "number1", "list": [{"value": "4"}]}])).unwrap();
    let f = a.project().properties.custom_fields.iter().find(|f| f.key == key("number1")).unwrap().clone();
    assert!(f.formula.is_none() && f.list.len() == 1);
    // An empty list takes the list away.
    define(&mut a, json!([{"owner": "task", "key": "number1", "list": []}])).unwrap();
    assert!(!a.project().properties.custom_fields.iter().any(|f| f.key == key("number1")));

    // Resources too, and all of it is saved with the plan and written to Project XML.
    a.call("setResourceField", &json!({"field": "name", "value": "Ann"})).unwrap();
    define(&mut a, json!([{"owner": "resource", "key": "text2", "name": "Crew", "list": [{"value": "Red"}, {"value": "Blue"}]}])).unwrap();
    let ann = a.project().resources[0].uid;
    a.call("setResourceField", &json!({"uid": ann, "field": "text2", "value": "blue"})).unwrap();
    assert!(a.call("setResourceField", &json!({"uid": ann, "field": "text2", "value": "Green"})).is_err());
    let before = a.project().properties.custom_fields.clone();
    for name in ["plan.regatta", "plan.xml"] {
        let path = d.path().join(name);
        if name.ends_with("xml") {
            a.call("export", &json!({"kind": "xml", "path": path})).unwrap();
        } else {
            a.call("save", &json!({"path": path})).unwrap();
        }
        let view = a.call("open", &json!({"path": path})).unwrap();
        assert_eq!(view["notes"], json!([]), "{name}");
        assert_eq!(a.project().properties.custom_fields, before, "{name}");
        assert_eq!(a.project().resources[0].custom[&key("text2")], CustomValue::Text("Blue".into()));
    }
}

#[test]
fn the_inspector_says_why_and_repairs() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig", "Pour", "Paint", "Roof"]);
    for (i, d) in ["2d", "2d", "1d", "2d"].iter().enumerate() {
        set(&mut a, u[i], "duration", *d);
    }
    set(&mut a, u[1], "predecessors", "1");
    set(&mut a, u[2], "predecessors", "2");
    let kinds = |v: &Value, list: &str| -> Vec<String> {
        v[list].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap().to_string()).collect()
    };

    // The first task starts with the project; the second is held by the first.
    let v = a.call("inspect", &json!({"uid": u[0]})).unwrap();
    assert_eq!(kinds(&v, "factors"), ["projectStart"]);
    assert_eq!(v["problems"], json!([]));
    let v = a.call("inspect", &json!({"uid": u[1]})).unwrap();
    assert_eq!(v["factors"][0]["links"][0]["name"], "Dig");
    assert_eq!(v["factors"][0]["links"][0]["id"], 1);
    // As in Microsoft Project (2026-12-23): Dig ends in the evening and Pour begins the next
    // morning, so the calendar that moved it on is named: the project's, or the people's.
    assert_eq!(kinds(&v, "factors"), ["predecessors", "calendar"]);
    assert_eq!((v["factors"][1]["source"].clone(), v["factors"][1]["names"].clone()), (json!("project"), json!(["Standard"])));
    set(&mut a, u[1], "resourceNames", "Ben");
    let v = a.call("inspect", &json!({"uid": u[1]})).unwrap();
    assert_eq!((v["factors"][1]["source"].clone(), v["factors"][1]["names"].clone()), (json!("resource"), json!(["Ben"])));
    set(&mut a, u[1], "resourceNames", "");
    // A start that a date gives exactly was not moved: no calendar.

    // A typed start later than the link: the constraint decides, the link is listed apart.
    set(&mut a, u[2], "start", "2026-01-14");
    let v = a.call("inspect", &json!({"uid": u[2]})).unwrap();
    assert_eq!(kinds(&v, "factors"), ["constraint"]);
    assert_eq!(v["others"][0]["name"], "Pour");
    set(&mut a, u[2], "start", Value::Null);

    // A task scheduled by hand that sits before its link: a problem, and two ways out.
    set(&mut a, u[2], "mode", "manual");
    set(&mut a, u[2], "start", "2026-01-05");
    let v = a.call("inspect", &json!({"uid": u[2]})).unwrap();
    assert_eq!(kinds(&v, "problems"), ["links"]);
    assert_eq!(v["problems"][0]["allowed"], "2026-01-09T08:00:00");
    // Four working days later, as Microsoft Project words it.
    assert_eq!(v["problems"][0]["later"], 4 * 480);
    assert_eq!(v["repairs"], json!(["respectLinks", "autoSchedule"]));
    // The link that would decide is told for a task set by hand as well.
    assert_eq!(kinds(&v, "factors"), ["manual", "predecessors", "calendar"]);
    assert_eq!(v["others"], json!([]));
    // Respect Links moves it to where the link puts it; it stays manual and as long as it was.
    let view = a.call("respectLinks", &json!({"tasks": [u[2]]})).unwrap();
    assert_eq!(view["undo"], "Respect links");
    assert_eq!(span(&a, 3), "01-09 08:00 > 01-09 17:00");
    assert_eq!(a.project().tasks[2].mode, TaskMode::Manual);
    let v = a.call("inspect", &json!({"uid": u[2]})).unwrap();
    // In place, it can still be handed back to its links.
    assert_eq!((v["problems"].clone(), v["repairs"].clone()), (json!([]), json!(["autoSchedule"])));
    // Nothing more to move; tasks that set their own dates are not touched.
    assert!(fails(&mut a, "respectLinks", json!({"tasks": [u[2], u[1]]})).contains("Nothing to move"));
    a.call("undo", &json!({})).unwrap();
    assert_eq!(span(&a, 3), "01-05 08:00 > 01-05 17:00");

    // Two tasks for one person at once: the Inspector names her and offers a free date.
    set(&mut a, u[0], "resourceNames", "Ana");
    set(&mut a, u[3], "resourceNames", "Ana");
    let v = a.call("inspect", &json!({"uid": u[3]})).unwrap();
    assert_eq!(kinds(&v, "problems"), ["overallocated"]);
    assert_eq!(v["problems"][0]["resources"], json!(["Ana"]));
    assert_eq!(v["repairs"], json!(["reschedule", "teamPlanner"]));
    let view = a.call("reschedule", &json!({"uid": u[3]})).unwrap();
    assert_eq!(view["undo"], "Reschedule to available date");
    assert_eq!(span(&a, 4), "01-07 08:00 > 01-08 17:00");
    assert_eq!(a.project().tasks[3].leveling_delay, 2 * 1440);
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-06 17:00");
    let v = a.call("inspect", &json!({"uid": u[3]})).unwrap();
    assert_eq!(v["problems"], json!([]));
    assert_eq!(kinds(&v, "factors"), ["projectStart", "leveling"]);
    // Clear Leveling takes the wait back.
    a.call("clearLeveling", &json!({})).unwrap();
    assert_eq!(span(&a, 4), "01-05 08:00 > 01-06 17:00");
    assert!(fails(&mut a, "inspect", json!({"uid": 99999})).contains("does not exist"));

    // A deadline that is missed; a summary starts with its first subtask.
    set(&mut a, u[1], "deadline", "2026-01-07");
    let v = a.call("inspect", &json!({"uid": u[1]})).unwrap();
    assert_eq!(kinds(&v, "problems"), ["deadline"]);
    a.call("indent", &json!({"uids": [u[1]]})).unwrap();
    let v = a.call("inspect", &json!({"uid": u[0]})).unwrap();
    assert_eq!(kinds(&v, "factors"), ["subtasks"]);
    assert_eq!(v["factors"][0]["tasks"][0]["name"], "Pour");
    // A link on the summary is the summary's predecessor; for the task under it, it is the
    // summary that holds it.
    set(&mut a, u[0], "predecessors", "4");
    let v = a.call("inspect", &json!({"uid": u[0]})).unwrap();
    assert_eq!(kinds(&v, "factors"), ["predecessors", "subtasks"]);
    assert_eq!(v["factors"][0]["links"][0]["name"], "Roof");
    let v = a.call("inspect", &json!({"uid": u[1]})).unwrap();
    assert_eq!(kinds(&v, "factors"), ["calendar", "summary"]);
    assert_eq!((v["factors"][1]["summary"]["name"].clone(), v["factors"][1]["link"]["name"].clone()), (json!("Dig"), json!("Roof")));
}

#[test]
fn the_move_menu_shifts_tasks_and_follows_the_status_date() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig", "Pour", "Paint", "Phase", "Inside"]);
    for (i, d) in ["2d", "4d", "1d", "1d", "3d"].iter().enumerate() {
        set(&mut a, u[i], "duration", *d);
    }
    a.call("indent", &json!({"uids": [u[4]]})).unwrap();
    set(&mut a, u[2], "mode", "manual");

    // Forward by working days: an automatic task gets "start no earlier than", a manual one
    // moves and keeps its length; a summary stays, as in Microsoft Project. One step back.
    let view = a.call("shiftTasks", &json!({"uids": [u[0], u[2], u[3]], "days": 1})).unwrap();
    assert_eq!(view["undo"], "Move task forward");
    assert_eq!(span(&a, 1), "01-06 08:00 > 01-07 17:00");
    assert_eq!(a.project().tasks[0].constraint, ConstraintType::Snet);
    assert_eq!(span(&a, 3), "01-06 08:00 > 01-06 17:00");
    assert_eq!(span(&a, 5), "01-05 08:00 > 01-07 17:00");
    assert!(fails(&mut a, "shiftTasks", json!({"uids": [u[3]], "days": 1})).contains("Nothing to move"));
    a.call("undo", &json!({})).unwrap();
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-06 17:00");
    // A week is five working days, over the weekend; back goes the same way.
    a.call("shiftTasks", &json!({"uids": [u[0]], "days": 5})).unwrap();
    assert_eq!(span(&a, 1), "01-12 08:00 > 01-13 17:00");
    let view = a.call("shiftTasks", &json!({"uids": [u[0]], "days": -1})).unwrap();
    assert_eq!(view["undo"], "Move task back");
    assert_eq!(span(&a, 1), "01-09 08:00 > 01-12 17:00");
    a.call("shiftTasks", &json!({"uids": [u[0]], "days": -4})).unwrap();
    assert_eq!(span(&a, 1), "01-05 08:00 > 01-06 17:00");
    // Of a task under way only the work that is left moves, and never back past what is done.
    set(&mut a, u[1], "percentComplete", 50);
    a.call("shiftTasks", &json!({"uids": [u[1]], "days": 1})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-09 17:00");
    a.call("shiftTasks", &json!({"uids": [u[1]], "days": 5})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-16 17:00");
    a.call("shiftTasks", &json!({"uids": [u[1]], "days": -6})).unwrap();
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-08 17:00");
    assert!(a.project().tasks[1].live_splits().next().is_none());
    assert!(fails(&mut a, "shiftTasks", json!({"uids": [u[1]], "days": -1})).contains("Nothing to move"));
    assert!(fails(&mut a, "shiftTasks", json!({"uids": [u[0]], "days": 0})).contains("how far"));

    // Fill Down is the same value typed into several tasks, as one step with its own name.
    let view = a.call("setFields", &json!({"uids": [u[2], u[4]], "fields": {"duration": "2 days"}, "label": "Fill down"})).unwrap();
    assert_eq!(view["undo"], "Fill down");
    assert_eq!((a.project().tasks[2].duration.minutes, a.project().tasks[4].duration.minutes), (960, 960));
    a.call("undo", &json!({})).unwrap();
    assert_eq!((a.project().tasks[2].duration.minutes, a.project().tasks[4].duration.minutes), (480, 1440));

    // Status on Thursday evening. Pour is half done (Monday and Tuesday): the rest goes on
    // after the status date, as a second part. Dig has not begun: it starts after it.
    a.call("setProperties", &json!({"properties": {"statusDate": "2026-01-08"}})).unwrap();
    let view = a.call("moveToStatus", &json!({"uids": [u[0], u[1]], "part": "incomplete"})).unwrap();
    assert_eq!(view["undo"], "Move incomplete parts to status date");
    assert_eq!(span(&a, 1), "01-09 08:00 > 01-12 17:00");
    // The constraint date is the status date itself.
    assert_eq!(a.project().tasks[0].constraint_date.unwrap().format("%m-%d %H:%M").to_string(), "01-08 17:00");
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-12 17:00");
    let parts: Vec<String> =
        a.project().tasks[1].calc.parts.iter().map(|x| format!("{} > {}", x.start.format("%d"), x.finish.format("%d"))).collect();
    assert_eq!(parts, ["05 > 06", "09 > 12"]);
    // Done once, there is nothing more to move.
    assert!(fails(&mut a, "moveToStatus", json!({"uids": [u[0], u[1]], "part": "incomplete"})).contains("Nothing to move"));

    // Paint is reported half done although it lies after the status date: its finished part is
    // brought back to end at the status date.
    set(&mut a, u[2], "start", "2026-01-13");
    set(&mut a, u[2], "percentComplete", 50);
    assert!(a.project().tasks[2].calc.start > a.project().properties.status_date.unwrap());
    let view = a.call("moveToStatus", &json!({"uids": [u[2]], "part": "completed"})).unwrap();
    assert_eq!(view["undo"], "Move completed parts to status date");
    assert_eq!(a.project().tasks[2].actual_start.unwrap().format("%m-%d %H:%M").to_string(), "01-08 13:00");
    // The work that is left stays where it was.
    assert_eq!(span(&a, 3), "01-08 13:00 > 01-13 17:00");
    assert!(fails(&mut a, "moveToStatus", json!({"uids": [u[0]], "part": "completed"})).contains("Nothing to move"));
    assert!(fails(&mut a, "moveToStatus", json!({"uids": [u[0]], "part": "x"})).contains("part:"));
}

#[test]
fn text_and_bar_styles_are_kept_with_the_plan() {
    let (mut a, d) = app();
    add(&mut a, &["Dig"]);
    // A style that sets nothing is dropped; the rest is kept as given.
    let view = a
        .call("setStyles", &json!({"text": {"critical": {"bold": true, "color": "#C0392B"}, "summary": {}}}))
        .unwrap();
    assert_eq!(view["undo"], "Text styles");
    assert_eq!(view["properties"]["styles"]["text"], json!({"critical": {"bold": true, "color": "#C0392B"}}));
    let view = a
        .call("setStyles", &json!({"bars": {"task": {"color": "#336699", "shape": "rectangleMiddle", "left": "name", "right": ""}, "milestone": {"shape": "circle"}}}))
        .unwrap();
    assert_eq!(view["undo"], "Bar styles");
    assert_eq!(view["properties"]["styles"]["bars"]["task"], json!({"color": "#336699", "shape": "rectangleMiddle", "left": "name", "right": ""}));
    // Bar styles left the text styles alone.
    assert!(a.project().properties.styles.text["critical"].bold);

    // What cannot be drawn is refused, and so is a change that changes nothing.
    assert!(fails(&mut a, "setStyles", json!({"text": {"critical": {"color": "red"}}})).contains("not a colour"));
    assert!(fails(&mut a, "setStyles", json!({"text": {"nothing": {"bold": true}}})).contains("no text style"));
    // The kinds and shapes are Microsoft Project's: text beside a bar has a style per side.
    a.call("setStyles", &json!({"text": {"barLeft": {"italic": true}, "inactive": {"strike": true}}})).unwrap();
    a.call("undo", &json!({})).unwrap();
    assert!(fails(&mut a, "setStyles", json!({"bars": {"milestone": {"shape": "lineMiddle"}}})).contains("no shape"));
    assert!(fails(&mut a, "setStyles", json!({"bars": {"summary": {"shape": "rectangleMiddle"}}})).contains("no shape"));
    assert!(fails(&mut a, "setStyles", json!({"bars": {"task": {"shape": "circle"}}})).contains("no shape"));
    // The progress of manual tasks has a colour of its own, and no shape.
    assert!(fails(&mut a, "setStyles", json!({"bars": {"manualProgress": {"shape": "rectangle"}}})).contains("no shape"));
    assert!(fails(&mut a, "setStyles", json!({"bars": {"rollup": {"color": "#112233"}}})).contains("no bar style"));
    assert!(fails(&mut a, "setStyles", json!({"bars": {"task": {"color": "#336699", "shape": "rectangleMiddle", "left": "name", "right": ""}, "milestone": {"shape": "circle"}}})).contains("Nothing changed"));
    let view = a.call("setStyles", &json!({"bars": {"manualProgress": {"color": "#112233"}}})).unwrap();
    assert_eq!(view["properties"]["styles"]["bars"]["manualProgress"], json!({"color": "#112233"}));
    a.call("undo", &json!({})).unwrap();

    // Saved with the plan, and undone as one step.
    let path = d.path().join("styled.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    assert!(a.project().properties.styles.is_empty());
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(a.project().properties.styles.bars["milestone"].shape.as_deref(), Some("circle"));
    assert!(a.project().properties.styles.text["critical"].bold);
    a.call("setStyles", &json!({"text": {}})).unwrap();
    assert!(a.project().properties.styles.text.is_empty());
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().properties.styles.text["critical"].color.as_deref(), Some("#C0392B"));
}

#[test]
fn gridlines_and_layout_are_kept_with_the_plan() {
    let (mut a, d) = app();
    add(&mut a, &["Dig"]);
    let view = a
        .call("setStyles", &json!({"gridlines": {"ganttRows": {"kind": "none"}, "projectStart": {"kind": "dashed", "color": "#336699"}, "sheetRows": {}}}))
        .unwrap();
    assert_eq!(view["undo"], "Gridlines");
    assert_eq!(view["properties"]["styles"]["gridlines"], json!({"ganttRows": {"kind": "none"}, "projectStart": {"kind": "dashed", "color": "#336699"}}));
    let view = a.call("setStyles", &json!({"layout": {"links": "straight", "barHeight": 18, "dateFormat": "dMon", "splits": false}})).unwrap();
    assert_eq!(view["undo"], "Layout");
    assert_eq!(view["properties"]["styles"]["layout"], json!({"links": "straight", "barHeight": 18, "dateFormat": "dMon", "splits": false}));
    assert_eq!(a.project().properties.styles.gridlines.len(), 2);

    assert!(fails(&mut a, "setStyles", json!({"gridlines": {"pageBreaks": {"kind": "solid"}}})).contains("no line"));
    assert!(fails(&mut a, "setStyles", json!({"gridlines": {"ganttRows": {"kind": "wavy"}}})).contains("cannot be"));
    assert!(fails(&mut a, "setStyles", json!({"layout": {"links": "curved"}})).contains("links cannot"));
    assert!(fails(&mut a, "setStyles", json!({"layout": {"barHeight": 13}})).contains("high"));
    assert!(fails(&mut a, "setStyles", json!({"layout": {"dateFormat": "iso"}})).contains("no date format"));

    let path = d.path().join("lines.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(a.project().properties.styles.layout.bar_height, Some(18));
    assert_eq!(a.project().properties.styles.gridlines["projectStart"].kind.as_deref(), Some("dashed"));
    // A dash-dot line and a date with the month written out are known too.
    a.call("setStyles", &json!({"gridlines": {"statusDate": {"kind": "dashDot"}}, "layout": {"dateFormat": "dMonthY", "splits": false}})).unwrap();
    assert_eq!(a.project().properties.styles.gridlines["statusDate"].kind.as_deref(), Some("dashDot"));
    a.call("undo", &json!({})).unwrap();
    // A line at interval for the rows, bars rounded to whole days, dates with a time or a week, text above a bar.
    a.call("setStyles", &json!({
        "gridlines": {"ganttRows": {"interval": 3, "intervalKind": "dashed", "intervalColor": "#336699"}},
        "layout": {"round": false, "dateFormat": "dayWeek"},
        "bars": {"task": {"top": "name", "bottom": "start"}},
        "text": {"barTop": {"bold": true}},
    })).unwrap();
    let s = a.project().properties.styles.clone();
    assert_eq!((s.gridlines["ganttRows"].interval, s.layout.round, s.bars["task"].top.as_deref()), (Some(3), Some(false), Some("name")));
    assert!(s.text.contains_key("barTop"));
    assert!(fails(&mut a, "setStyles", json!({"gridlines": {"ganttRows": {"interval": 1}}})).contains("every 2 to 99"));
    assert!(fails(&mut a, "setStyles", json!({"gridlines": {"currentDate": {"interval": 3}}})).contains("only the rows"));
    assert!(fails(&mut a, "setStyles", json!({"gridlines": {"ganttRows": {"interval": 3, "intervalKind": "wavy"}}})).contains("cannot be"));
    a.call("undo", &json!({})).unwrap();
    // The usual layout is no setting at all.
    a.call("setStyles", &json!({"layout": {}})).unwrap();
    assert!(a.project().properties.styles.layout.links.is_none());
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().properties.styles.layout.splits, Some(false));
}

/// Compared with Microsoft Project on 2026-12-24: a task that must start before its predecessor
/// ends keeps its date and gets the overlap as slack below zero; a task that is late against
/// its deadline has no free slack, however far the end of the plan is.
#[test]
fn slack_of_a_conflicting_task_and_of_a_late_one() {
    let (mut a, _d) = app();
    add(&mut a, &["A", "B", "Lead", "Late", "Long"]);
    let uid: Vec<_> = a.project().tasks.iter().map(|t| t.uid).collect();
    set(&mut a, uid[0], "duration", "3d");
    set(&mut a, uid[1], "duration", "2d");
    set(&mut a, uid[1], "predecessors", "1");
    set(&mut a, uid[1], "constraint", "MSO");
    let start = a.project().tasks[0].calc.start.date() + chrono::Duration::days(2);
    set(&mut a, uid[1], "constraintDate", "2026-01-07");
    set(&mut a, uid[2], "duration", "3d");
    set(&mut a, uid[3], "duration", "4d");
    set(&mut a, uid[3], "predecessors", "3");
    set(&mut a, uid[3], "deadline", "2026-01-08");
    set(&mut a, uid[4], "duration", "12d");
    let t = &a.project().tasks;
    assert!(t[1].calc.conflict);
    assert_eq!(t[1].calc.start.date(), start);
    assert_eq!((t[0].calc.total_slack, t[1].calc.total_slack), (-480, -480));
    assert!(t[3].calc.deadline_missed);
    assert_eq!((t[3].calc.total_slack, t[3].calc.free_slack), (-1440, 0));
    assert_eq!(t[4].calc.free_slack, 0);
}

/// Percent complete counts time. With a bell, the first 40% of the time holds 30% of the work,
/// which is what Microsoft Project calls done (compared on 2026-12-24).
#[test]
fn work_done_on_a_task_with_a_contour_follows_the_contour() {
    let (mut a, _d) = app();
    add(&mut a, &["Done"]);
    let task = a.project().tasks[0].uid;
    a.call("setField", &json!({"uid": task, "field": "duration", "value": "5d"})).unwrap();
    let view = a.call("setField", &json!({"uid": task, "field": "resourceNames", "value": "Ana"})).unwrap();
    let uid = view["assignments"][0]["uid"].as_u64().unwrap();
    a.call("setAssignment", &json!({"uid": uid, "field": "contour", "value": "bell"})).unwrap();
    let view = a.call("setField", &json!({"uid": task, "field": "percentComplete", "value": 40})).unwrap();
    let c = &view["tasks"][0]["calc"];
    assert_eq!((c["work"].as_i64(), c["actualWork"].as_i64(), c["remainingWork"].as_i64()), (Some(2400), Some(720), Some(1680)));
    assert_eq!(c["percentWorkComplete"].as_f64().map(f64::round), Some(30.0));
    assert_eq!(c["percentComplete"], 40.0);
    // Flat work is done by the share of the time, as before.
    a.call("setAssignment", &json!({"uid": uid, "field": "contour", "value": "flat"})).unwrap();
    let view = a.call("state", &json!({})).unwrap();
    assert_eq!(view["tasks"][0]["calc"]["actualWork"], 960);
}

#[test]
fn a_work_contour_is_set_on_an_assignment_and_kept() {
    let (mut a, d) = app();
    add(&mut a, &["Dig"]);
    let dig = a.project().tasks[0].uid;
    set(&mut a, dig, "duration", "5d");
    set(&mut a, dig, "resourceNames", "Ana");
    let uid = a.project().assignments[0].uid;
    // Forty hours back loaded take 40 / 0.6 hours of time: eight days and a third.
    let view = a.call("setAssignment", &json!({"uid": uid, "field": "contour", "value": "backLoaded"})).unwrap();
    assert_eq!(view["undo"], "Edit assignment");
    assert_eq!(view["assignments"][0]["contour"], "backLoaded");
    assert_eq!((a.project().tasks[0].duration.minutes, a.project().assignments[0].work), (4000, 2400));
    assert!(fails(&mut a, "setAssignment", json!({"uid": uid, "field": "contour", "value": "backLoaded"})).contains("Nothing changed"));
    assert!(fails(&mut a, "setAssignment", json!({"uid": uid, "field": "contour", "value": "wavy"})).contains("no such work contour"));

    let path = d.path().join("contour.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(a.project().assignments[0].contour, core_model::Contour::BackLoaded);
    // Flat again is the five days, and is not written at all.
    let view = a.call("setAssignment", &json!({"uid": uid, "field": "contour", "value": "flat"})).unwrap();
    assert!(view["assignments"][0].get("contour").is_none());
    assert_eq!(a.project().tasks[0].duration.minutes, 2400);
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().tasks[0].duration.minutes, 4000);
}

#[test]
fn the_task_path_is_told_for_one_task() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig", "Pour", "Cure"]);
    set(&mut a, u[1], "predecessors", "1");
    set(&mut a, u[2], "predecessors", "2");
    let path = a.call("taskPath", &json!({"uid": u[1]})).unwrap();
    assert_eq!(path, json!({"predecessors": [u[0]], "driving": [u[0]], "successors": [u[2]], "driven": [u[2]]}));
    assert!(a.call("taskPath", &json!({"uid": 9999})).is_err());
}

#[test]
fn a_cell_takes_a_format_of_its_own() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig", "Pour"]);
    let formats = |a: &mut App, uid: Uid| {
        let v = a.call("state", &json!({})).unwrap();
        v["tasks"].as_array().unwrap().iter().find(|t| t["uid"] == uid).unwrap()["formats"].clone()
    };
    assert_eq!(formats(&mut a, u[0]), Value::Null);
    set(&mut a, u[0], "format:name", json!({"bold": true, "color": "#ff0000"}));
    set(&mut a, u[0], "format:duration", json!({"background": "#00ff00"}));
    assert_eq!(formats(&mut a, u[0]), json!({"name": {"bold": true, "color": "#ff0000"}, "duration": {"background": "#00ff00"}}));
    assert_eq!(formats(&mut a, u[1]), Value::Null);
    // Several tasks at once, as one step that can be undone.
    a.call("setFields", &json!({"uids": u, "fields": {"format:name": {"italic": true}}})).unwrap();
    assert_eq!(formats(&mut a, u[1]), json!({"name": {"italic": true}}));
    // Only what is named changes: the rest of the cell's format stays.
    assert_eq!(formats(&mut a, u[0])["name"], json!({"bold": true, "italic": true, "color": "#ff0000"}));
    a.call("undo", &json!({})).unwrap();
    assert_eq!(formats(&mut a, u[1]), Value::Null);
    assert_eq!(formats(&mut a, u[0])["name"], json!({"bold": true, "color": "#ff0000"}));
    // Switching everything off, or nothing at all, clears the cell.
    set(&mut a, u[0], "format:name", json!({"bold": false, "color": null}));
    set(&mut a, u[0], "format:duration", Value::Null);
    assert_eq!(formats(&mut a, u[0]), Value::Null);
    // A font and a size of its own.
    set(&mut a, u[0], "format:start", json!({"font": "Georgia", "size": 12}));
    assert_eq!(formats(&mut a, u[0]), json!({"start": {"font": "Georgia", "size": 12}}));
    set(&mut a, u[0], "format:start", json!({"font": null}));
    assert_eq!(formats(&mut a, u[0]), json!({"start": {"size": 12}}));
    // Sizes go up to 72 points, as in Microsoft Project.
    set(&mut a, u[0], "format:start", json!({"size": 72}));
    assert_eq!(formats(&mut a, u[0]), json!({"start": {"size": 72}}));
    for bad in [json!({"size": 73}), json!({"size": 2}), json!({"font": "a;b"}), json!({"font": " "})] {
        assert!(a.call("setField", &json!({"uid": u[0], "field": "format:start", "value": bad})).is_err());
    }
    set(&mut a, u[0], "format:start", Value::Null);
    // What is not a colour or names no column is refused.
    assert!(a.call("setField", &json!({"uid": u[0], "field": "format:name", "value": {"color": "red"}})).is_err());
    assert!(a.call("setField", &json!({"uid": u[0], "field": "format:", "value": {"bold": true}})).is_err());
    // The format is kept with the plan.
    set(&mut a, u[1], "format:name", json!({"underline": true}));
    let path = _d.path().join("f.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(formats(&mut a, u[1]), json!({"name": {"underline": true}}));
}

#[test]
fn the_plan_keeps_reports_of_the_users_own() {
    let (mut a, _d) = app();
    add(&mut a, &["Dig"]);
    let reports = |a: &mut App| a.call("state", &json!({})).unwrap()["properties"]["reports"].clone();
    assert_eq!(reports(&mut a), Value::Null);
    let mine = json!([{"name": " Costs ", "parts": [
        {"title": "Cost by task", "kind": "chart", "data": "tasks", "fields": ["cost", "actualCost"], "filter": "critical", "level": 2, "sort": "cost", "descending": true, "top": 10},
        {"title": "People", "kind": "table", "data": "resources", "fields": ["name", "work"], "filter": "work", "level": 1},
        {"title": "Note", "kind": "text", "text": "Read this first.", "fields": ["cost"]},
    ]}]);
    a.call("setReports", &json!({"reports": mine})).unwrap();
    // Names are trimmed; a resource part has no outline level; a note keeps only its words.
    assert_eq!(reports(&mut a), json!([{"name": "Costs", "parts": [
        {"title": "Cost by task", "kind": "chart", "data": "tasks", "fields": ["cost", "actualCost"], "filter": "critical", "level": 2, "sort": "cost", "descending": true, "top": 10},
        {"title": "People", "kind": "table", "data": "resources", "fields": ["name", "work"], "filter": "work"},
        {"title": "Note", "kind": "text", "data": "tasks", "text": "Read this first."},
    ]}]));
    let kept = reports(&mut a);
    assert!(fails(&mut a, "setReports", json!({"reports": kept})).contains("Nothing changed"));
    // A chart can be a line or a pie, and rows can be grouped; bars are the usual chart, and a table has no kind of chart.
    a.call("setReports", &json!({"reports": [{"name": "Shapes", "parts": [
        {"title": "Pie", "kind": "chart", "fields": ["cost"], "chart": "pie", "group": "resourceNames"},
        {"title": "Bars", "kind": "chart", "fields": ["cost"], "chart": "bar"},
        {"title": "List", "kind": "table", "fields": ["name"], "chart": "line"},
    ]}]})).unwrap();
    let parts = reports(&mut a)[0]["parts"].clone();
    assert_eq!((parts[0]["chart"].clone(), parts[0]["group"].clone()), (json!("pie"), json!("resourceNames")));
    assert_eq!((parts[1]["chart"].clone(), parts[2]["chart"].clone()), (Value::Null, Value::Null));
    a.call("undo", &json!({})).unwrap();
    // A chart can run over time, by days, weeks or months, as a line, an area or columns; it has no
    // rows to group or sort, and a table does not run over time.
    a.call("setReports", &json!({"reports": [{"name": "Time", "parts": [
        {"title": "Work", "kind": "chart", "fields": ["cumulativeWork"], "category": "time", "unit": "month", "chart": "area", "group": "resourceNames", "sort": "work", "top": 3},
        {"title": "List", "kind": "table", "fields": ["name"], "category": "time", "unit": "day"},
    ]}]})).unwrap();
    let parts = reports(&mut a)[0]["parts"].clone();
    assert_eq!(parts[0], json!({"title": "Work", "kind": "chart", "data": "tasks", "fields": ["cumulativeWork"], "category": "time", "unit": "month", "chart": "area"}));
    assert_eq!((parts[1]["category"].clone(), parts[1]["unit"].clone()), (Value::Null, Value::Null));
    a.call("undo", &json!({})).unwrap();
    for (bad, why) in [
        (json!({"category": "id", "chart": "line"}), "along time"),
        (json!({"category": "time", "chart": "pie"}), "a line, an area or columns"),
        (json!({"category": "time", "chart": "line", "unit": "year"}), "days, weeks or months"),
        (json!({"chart": "area"}), "bars, a line or a pie"),
    ] {
        let mut part = json!({"title": "T", "kind": "chart", "fields": ["work"]});
        part.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        assert!(fails(&mut a, "setReports", json!({"reports": [{"name": "A", "parts": [part]}]})).contains(why), "{why}");
    }
    // What cannot be kept is refused with the reason.
    let part = json!({"title": "T", "kind": "table", "fields": ["name"]});
    for (bad, why) in [
        (json!([{"name": "", "parts": []}]), "name"),
        (json!([{"name": "A", "parts": [{"title": "Empty", "kind": "chart"}]}]), "choose what 'Empty' shows"),
        (json!([{"name": "A", "parts": []}, {"name": "a", "parts": []}]), "same name"),
        (json!([{"name": "A", "parts": [{"title": "T", "kind": "table", "fields": ["name"], "top": 0}]}]), "starts at 1"),
        (json!([{"name": "A", "parts": vec![part.clone(); 13]}]), "at most 12 parts"),
        (json!([{"name": "A", "parts": [{"title": "T", "kind": "chart", "fields": ["cost"], "chart": "radar"}]}]), "bars, a line or a pie"),
    ] {
        assert!(fails(&mut a, "setReports", json!({"reports": bad})).contains(why), "{why}");
    }
    // It is one step that can be undone, and it is saved with the plan.
    a.call("undo", &json!({})).unwrap();
    assert_eq!(reports(&mut a), Value::Null);
    a.call("redo", &json!({})).unwrap();
    let path = _d.path().join("r.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(reports(&mut a)[0]["name"], "Costs");
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], Value::Null);
}

#[test]
fn another_plan_is_read_without_opening_it() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig", "Pour"]);
    set(&mut a, u[0], "duration", "3d");
    let (plan, xml) = (d.path().join("old.regatta"), d.path().join("old.xml"));
    a.call("save", &json!({"path": plan})).unwrap();
    a.call("export", &json!({"kind": "xml", "path": xml})).unwrap();
    // The open plan moves on.
    set(&mut a, u[0], "duration", "5d");
    add(&mut a, &["Roof"]);
    let before = a.call("state", &json!({})).unwrap();
    for file in [&plan, &xml] {
        let other = a.call("peek", &json!({"path": file})).unwrap();
        let tasks = other["tasks"].as_array().unwrap();
        assert_eq!(tasks.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Dig", "Pour"]);
        assert_eq!(tasks[0]["calc"]["duration"], 3 * 480);
        assert_eq!(other["rows"].as_array().unwrap().len(), 2);
    }
    // Nothing of the open plan changed: its tasks, its file, what can be undone.
    let after = a.call("state", &json!({})).unwrap();
    for key in ["tasks", "path", "dirty", "undo", "properties"] {
        assert_eq!(before[key], after[key], "{key}");
    }
    assert_eq!(after["tasks"].as_array().unwrap().len(), 3);
    assert!(a.call("peek", &json!({"path": d.path().join("none.regatta")})).is_err());
}

#[test]
fn report_data_is_written_for_a_spreadsheet() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig", "=Pour, late"]);
    set(&mut a, u[0], "duration", "2d");
    set(&mut a, u[1], "duration", "5d");
    set(&mut a, u[1], "predecessors", "1");
    set(&mut a, u[0], "resourceNames", "Ana");
    set(&mut a, u[1], "resourceNames", "Ben");
    let ana = a.project().resources[0].uid;
    a.call("setResourceField", &json!({"uid": ana, "field": "standardRate", "value": "50"})).unwrap();
    a.call("setResourceField", &json!({"uid": null, "field": "name", "value": "Cy"})).unwrap();
    set(&mut a, u[0], "percentComplete", "50");
    let before = a.call("state", &json!({})).unwrap();
    let mut read = |kind: &str, level: &str| {
        let path = d.path().join(format!("{kind}-{level}.csv"));
        let answer = a.call("exportReportData", &json!({"kind": kind, "level": level, "path": path})).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Marked as UTF-8 for spreadsheets, and the answer counts the rows under the titles.
        let text = text.strip_prefix('\u{feff}').expect("a UTF-8 mark").to_string();
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        assert_eq!(answer["rows"], lines.len() - 1, "{kind}");
        lines
    };
    // Dig is Monday and Tuesday; Pour runs from Wednesday into the next week.
    assert_eq!(read("assignmentUsage", "weeks"), [
        "Week,Task,Resource,Work (hours),Actual Work (hours),Cost",
        "2026-01-05,Dig,Ana,16,8,800",
        // A name that a spreadsheet would run as a formula is made plain, and its comma kept in one field.
        "2026-01-05,\"'=Pour, late\",Ben,24,0,0",
        "2026-01-12,\"'=Pour, late\",Ben,16,0,0",
    ]);
    assert_eq!(read("taskUsage", "days").len(), 1 + 7);
    assert_eq!(read("taskUsage", "days")[1], "2026-01-05,Dig,8,8,400");
    assert_eq!(read("resourceUsage", "months"), [
        "Month,Resource,Type,Work (hours),Actual Work (hours),Cost",
        "2026-01,Ana,Work,16,8,800",
        "2026-01,Ben,Work,40,0,0",
    ]);
    assert_eq!(read("resourceUsage", "quarters")[1], "2026 Q1,Ana,Work,16,8,800");
    assert_eq!(read("resourceUsage", "years")[2], "2026,Ben,Work,40,0,0");
    assert_eq!(read("taskSummary", "weeks"), [
        "ID,Task,Outline Level,Summary,Start,Finish,% Complete,Work (hours),Actual Work (hours),Cost",
        "1,Dig,1,No,2026-01-05,2026-01-06,50,16,8,800",
        "2,\"'=Pour, late\",1,No,2026-01-07,2026-01-13,0,40,0,0",
    ]);
    // Someone with no work is still a line of the resource summary.
    assert_eq!(read("resourceSummary", "weeks"), [
        "Resource,Type,Work (hours),Actual Work (hours),Cost",
        "Ana,Work,16,8,800",
        "Ben,Work,40,0,0",
        "Cy,Work,0,0,0",
    ]);
    assert_eq!(read("assignmentSummary", "weeks")[2], "\"'=Pour, late\",Ben,40,0,0");
    // Writing the data changes nothing in the plan.
    let after = a.call("state", &json!({})).unwrap();
    assert_eq!(before["dirty"], after["dirty"]);
    assert_eq!(before["undo"], after["undo"]);
    let path = d.path().join("x.csv");
    assert!(fails(&mut a, "exportReportData", json!({"kind": "cube", "path": path})).contains("no report data"));
    assert!(fails(&mut a, "exportReportData", json!({"kind": "taskUsage", "level": "hours", "path": path})).contains("cannot be summed"));
    assert!(!path.exists());
}

#[test]
fn a_task_can_stand_for_another_plan() {
    let (mut a, d) = app();
    let file = d.path().join("Kitchen.regatta");
    // The other plan: two days and then three, Monday to Friday.
    let change = |days: &str, done: Option<&str>| {
        let (mut b, _keep) = app();
        let u = add(&mut b, &["Strip", "Fit"]);
        set(&mut b, u[0], "duration", days);
        set(&mut b, u[1], "duration", "3d");
        set(&mut b, u[1], "predecessors", "1");
        if let Some(done) = done {
            set(&mut b, u[0], "percentComplete", done);
        }
        b.call("save", &json!({"path": file})).unwrap();
    };
    change("2d", None);

    let u = add(&mut a, &["Prep", "Wrap up"]);
    set(&mut a, u[0], "duration", "1d");
    let view = a.call("insertSubproject", &json!({"index": 1, "path": file})).unwrap();
    let sub = view["inserted"].as_u64().unwrap() as Uid;
    let task = |a: &App| a.project().task(sub).unwrap().clone();
    // It takes its name from the file, its length and start from the plan in it.
    assert_eq!(task(&a).name, "Kitchen");
    assert_eq!(task(&a).duration.minutes, 5 * 480);
    assert_eq!(span(&a, 2), "01-05 08:00 > 01-09 17:00");
    let link = task(&a).subproject.unwrap();
    assert_eq!((link.tasks, link.work), (2, 0));
    assert_eq!(view["undo"], "Insert subproject");
    // Links work as for any task: after Prep it begins a day later, and Wrap up follows it.
    set(&mut a, sub, "predecessors", "1");
    set(&mut a, u[1], "predecessors", "2");
    assert_eq!(span(&a, 2), "01-06 08:00 > 01-12 17:00");
    assert_eq!(span(&a, 3), "01-13 08:00 > 01-13 17:00");

    // The other plan grows and makes progress; nothing changes here until it is read again.
    change("4d", Some("100"));
    assert_eq!(task(&a).duration.minutes, 5 * 480);
    let view = a.call("updateSubprojects", &json!({})).unwrap();
    assert_eq!(view["subprojects"]["updated"], 1);
    assert_eq!(view["undo"], "Update subprojects");
    assert_eq!(task(&a).duration.minutes, 7 * 480);
    assert_eq!(task(&a).percent_complete, 57.0);
    assert_eq!(span(&a, 3), "01-15 08:00 > 01-15 17:00");
    // Reading it again when nothing changed is no step.
    let view = a.call("updateSubprojects", &json!({})).unwrap();
    assert_eq!(view["subprojects"]["updated"], 0);
    a.call("undo", &json!({})).unwrap();
    assert_eq!(task(&a).duration.minutes, 5 * 480);

    // Opening the plan reads its subprojects again, and that is not a change of the person's.
    let plan = d.path().join("House.regatta");
    a.call("save", &json!({"path": plan})).unwrap();
    let view = a.call("open", &json!({"path": plan})).unwrap();
    assert_eq!(task(&a).duration.minutes, 7 * 480);
    assert_eq!(view["dirty"], false);
    assert_eq!(view["notes"], json!([]));
    assert_eq!(a.call("subprojectPath", &json!({"uid": sub})).unwrap()["path"], json!(file));

    // A plan cannot stand for itself, a missing file is said, and the task stays as it was last read.
    assert!(fails(&mut a, "insertSubproject", json!({"path": plan})).contains("its own subproject"));
    assert!(fails(&mut a, "subprojectPath", json!({"uid": u[0]})).contains("not a subproject"));
    std::fs::remove_file(&file).unwrap();
    let view = a.call("updateSubprojects", &json!({})).unwrap();
    assert!(view["notes"][0].as_str().unwrap().contains("Kitchen was not updated"));
    assert_eq!(task(&a).duration.minutes, 7 * 480);
    assert!(a.call("insertSubproject", &json!({"path": file})).is_err());
    let view = a.call("open", &json!({"path": plan})).unwrap();
    assert!(view["notes"][0].as_str().unwrap().contains("was not found"));
    a.call("new", &json!({"start": "2026-01-05"})).unwrap();
    assert!(fails(&mut a, "updateSubprojects", json!({})).contains("no subprojects"));
}

#[test]
fn an_amount_in_brackets_is_negative() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Refund"]);
    for (typed, cost) in [("($410.00)", -410.0), ("-$410", -410.0), ("$410.00", 410.0), ("(1,250.5)", -1250.5)] {
        set(&mut a, u[0], "fixedCost", typed);
        assert_eq!(a.project().tasks[0].fixed_cost, cost, "{typed}");
    }
    assert!(fails(&mut a, "setField", json!({"uid": u[0], "field": "fixedCost", "value": "()"})).contains("not a number"));
}

#[test]
fn the_plan_keeps_drawings() {
    let (mut a, _d) = app();
    add(&mut a, &["Dig"]);
    let drawn = |a: &mut App| a.call("state", &json!({})).unwrap()["properties"]["drawings"].clone();
    assert_eq!(drawn(&mut a), Value::Null);
    let mine = json!([
        {"kind": "text", "start": "2026-01-05T00:00:00", "finish": "2026-01-08T00:00:00", "top": 40, "height": 30, "text": "  Crane on site  ", "fill": "#ffe9a8"},
        {"kind": "arrow", "start": "2026-01-06T00:00:00", "finish": "2026-01-07T00:00:00", "top": 90, "height": -40, "text": "dropped", "color": "#d9534f", "fill": "#ffffff", "back": true},
    ]);
    a.call("setDrawings", &json!({"drawings": mine})).unwrap();
    // The text is trimmed; only a text box keeps words, and an arrow has nothing to fill.
    assert_eq!(drawn(&mut a), json!([
        {"kind": "text", "start": "2026-01-05T00:00:00", "finish": "2026-01-08T00:00:00", "top": 40, "height": 30, "text": "Crane on site", "fill": "#ffe9a8"},
        {"kind": "arrow", "start": "2026-01-06T00:00:00", "finish": "2026-01-07T00:00:00", "top": 90, "height": -40, "color": "#d9534f", "back": true},
    ]));
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], "Draw");
    let kept = drawn(&mut a);
    assert!(fails(&mut a, "setDrawings", json!({"drawings": kept})).contains("Nothing changed"));
    let shape = |change: Value| {
        let mut d = json!({"kind": "rectangle", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": 10, "height": 20});
        for (k, v) in change.as_object().unwrap() {
            d[k] = v.clone();
        }
        json!([d])
    };
    for (bad, why) in [
        (shape(json!({"kind": "cloud"})), "can be drawn as"),
        (shape(json!({"finish": "2026-01-04T00:00:00"})), "ends after it starts"),
        (shape(json!({"height": -20})), "on the chart"),
        (shape(json!({"top": -1})), "on the chart"),
        (shape(json!({"color": "red"})), "#"),
        (shape(json!({"width": 7})), "pixels thick"),
        (shape(json!({"kind": "polygon"})), "corners"),
        (shape(json!({"kind": "polygon", "points": [[0, 0], [1000, 0], [500, 1001]]})), "corners"),
        (shape(json!({"task": 1})), "where the bar was"),
        (shape(json!({"task": 999, "anchor": "2026-01-05T08:00:00"})), "task of this plan"),
    ] {
        assert!(fails(&mut a, "setDrawings", json!({"drawings": bad})).contains(why), "{why}");
    }
    // It is one step that can be undone, and it is saved with the plan.
    a.call("undo", &json!({})).unwrap();
    assert_eq!(drawn(&mut a), Value::Null);
    a.call("redo", &json!({})).unwrap();
    let path = _d.path().join("d.regatta");
    a.call("save", &json!({"path": path})).unwrap();
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(drawn(&mut a)[0]["text"], "Crane on site");
    a.call("setDrawings", &json!({"drawings": []})).unwrap();
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], "Delete drawing");
}

#[test]
fn a_subproject_shows_its_tasks_and_cannot_go_in_a_circle() {
    let (mut a, d) = app();
    let (kitchen, house) = (d.path().join("Kitchen.regatta"), d.path().join("House.regatta"));
    let (mut b, _keep) = app();
    let u = add(&mut b, &["Fit out", "Strip", "Fit"]);
    b.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    set(&mut b, u[1], "duration", "2d");
    set(&mut b, u[2], "duration", "0d");
    set(&mut b, u[2], "predecessors", "2");
    b.call("save", &json!({"path": kitchen})).unwrap();

    add(&mut a, &["Prep"]);
    let sub = a.call("insertSubproject", &json!({"path": kitchen})).unwrap()["inserted"].as_u64().unwrap() as Uid;
    a.call("save", &json!({"path": house})).unwrap();
    // The other plan's tasks, as its file says: for showing, with their place in its outline.
    let shown = a.call("subprojectTasks", &json!({"uid": sub})).unwrap();
    let rows = shown["tasks"].as_array().unwrap();
    let of = |key: &str| rows.iter().map(|r| r[key].clone()).collect::<Vec<_>>();
    assert_eq!(of("name"), [json!("Fit out"), json!("Strip"), json!("Fit")]);
    assert_eq!(of("level"), [json!(1), json!(2), json!(2)]);
    assert_eq!(of("summary"), [json!(true), json!(false), json!(false)]);
    assert_eq!(of("milestone"), [json!(false), json!(false), json!(true)]);
    assert_eq!(rows[1]["duration"], 960);
    assert_eq!(rows[1]["start"], "2026-01-05T08:00:00");
    // Asking changes nothing in this plan.
    assert_eq!(a.call("state", &json!({})).unwrap()["dirty"], false);
    let prep = a.project().tasks[0].uid;
    // Where a link in this plan moves the subproject, its tasks move along: after a day of Prep, a day later.
    set(&mut a, prep, "duration", "1d");
    set(&mut a, sub, "predecessors", "1");
    let later = a.call("subprojectTasks", &json!({"uid": sub})).unwrap();
    assert_eq!(later["tasks"][1]["start"], "2026-01-06T08:00:00");
    assert_eq!(later["tasks"][1]["finish"], "2026-01-07T17:00:00");
    assert_eq!(later["tasks"][2]["start"], later["tasks"][2]["finish"]);
    set(&mut a, sub, "predecessors", "");
    a.call("save", &json!({})).unwrap();
    assert!(fails(&mut a, "subprojectTasks", json!({"uid": prep})).contains("not a subproject"));

    // The kitchen plan cannot take the house in: the house already holds the kitchen.
    b.call("open", &json!({"path": kitchen})).unwrap();
    assert!(fails(&mut b, "insertSubproject", json!({"path": house})).contains("in a circle"));
    // A circle that is already in the files does not hang the program: it is said, and the plan opens.
    // The kitchen takes in a plain plan, whose file is then replaced by a copy of the house.
    let plain = d.path().join("Plain.regatta");
    let (mut c, _keep) = app();
    add(&mut c, &["Anything"]);
    c.call("save", &json!({"path": plain})).unwrap();
    b.call("insertSubproject", &json!({"path": plain})).unwrap();
    b.call("save", &json!({})).unwrap();
    std::fs::copy(&house, &plain).unwrap();
    let opened = a.call("open", &json!({"path": house})).unwrap();
    assert!(opened["notes"].to_string().contains("in a circle"), "{}", opened["notes"]);
    assert_eq!(a.project().tasks.len(), 2);
}

#[test]
fn drawings_can_be_arcs_and_polygons_thick_and_fixed_to_a_task() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Dig"]);
    let drawn = |a: &mut App| a.call("state", &json!({})).unwrap()["properties"]["drawings"].clone();
    let mine = json!([
        // An arc runs corner to corner like a line: it may go up, and has nothing to fill.
        {"kind": "arc", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": 60, "height": -30, "fill": "#ffffff", "width": 3},
        {"kind": "polygon", "start": "2026-01-05T00:00:00", "finish": "2026-01-07T00:00:00", "top": 10, "height": 40, "points": [[0, 1000], [500, 0], [1000, 1000]], "fill": "#cde7c9"},
        // Corners belong to a polygon only; fixed to Dig, it may lie above the task's row.
        {"kind": "rectangle", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": -12, "height": 20, "points": [[0, 0]],
         "task": u[0], "anchor": "2026-01-05T08:00:00", "atEnd": true},
        // Fixed to the end of nothing: that is dropped.
        {"kind": "line", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": 5, "height": 0, "atEnd": true},
    ]);
    a.call("setDrawings", &json!({"drawings": mine})).unwrap();
    assert_eq!(drawn(&mut a), json!([
        {"kind": "arc", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": 60, "height": -30, "width": 3},
        {"kind": "polygon", "start": "2026-01-05T00:00:00", "finish": "2026-01-07T00:00:00", "top": 10, "height": 40, "fill": "#cde7c9", "points": [[0, 1000], [500, 0], [1000, 1000]]},
        {"kind": "rectangle", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": -12, "height": 20, "task": u[0], "anchor": "2026-01-05T08:00:00", "atEnd": true},
        {"kind": "line", "start": "2026-01-05T00:00:00", "finish": "2026-01-06T00:00:00", "top": 5, "height": 0},
    ]));
    // Deleting the task leaves the drawing in the plan, so undoing brings both back; others can still change.
    a.call("deleteTasks", &json!({"uids": [u[0]]})).unwrap();
    let mut kept = drawn(&mut a);
    assert_eq!(kept[2]["task"], u[0]);
    kept[0]["width"] = json!(6);
    a.call("setDrawings", &json!({"drawings": kept})).unwrap();
    assert_eq!(drawn(&mut a)[0]["width"], 6);
}

#[test]
fn a_wbs_code_mask_makes_the_codes() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Design", "Sketches", "Review", "Build", "Frame"]);
    a.call("indent", &json!({"uids": [u[1], u[2], u[4]]})).unwrap();
    let codes = |a: &mut App| {
        let state = a.call("state", &json!({})).unwrap();
        state["tasks"].as_array().unwrap().iter().map(|t| t["calc"]["wbs"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    // Without a mask the code is the outline number.
    assert_eq!(codes(&mut a), ["1", "1.1", "1.2", "2", "2.1"]);
    let mask = json!({"prefix": "HS-", "levels": [{"sequence": "upper", "length": 0, "separator": "."}, {"sequence": "numbers", "length": 2, "separator": "-"}]});
    a.call("setWbsCode", &json!({"code": mask})).unwrap();
    assert_eq!(codes(&mut a), ["HS-A", "HS-A.01", "HS-A.02", "HS-B", "HS-B.01"]);
    assert_eq!(a.call("state", &json!({})).unwrap()["undo"], "Define WBS code");
    assert!(fails(&mut a, "setWbsCode", json!({"code": mask})).contains("Nothing changed"));
    // A code typed for one task stays; the others still follow the mask, and the outline number is not touched.
    set(&mut a, u[2], "wbs", "SPECIAL");
    assert_eq!(codes(&mut a)[2], "SPECIAL");
    assert_eq!(a.project().tasks[2].calc.outline, "1.2");
    // Moving a task gives it the code of its new place.
    a.call("outdent", &json!({"uids": [u[1]]})).unwrap();
    assert_eq!(codes(&mut a), ["HS-A", "HS-B", "SPECIAL", "HS-C", "HS-C.01"]);
    a.call("undo", &json!({})).unwrap();
    // Kept in the plan's file and in Microsoft Project XML; a code that the mask makes is not read back as typed.
    for file in ["w.regatta", "w.xml"] {
        let path = d.path().join(file);
        if file.ends_with("xml") {
            a.call("export", &json!({"kind": "xml", "path": path})).unwrap();
            let xml = std::fs::read_to_string(&path).unwrap();
            assert!(xml.contains("<Prefix>HS-</Prefix>") && xml.contains("<Length>Any</Length>") && xml.contains("<WBS>HS-A.01</WBS>"), "{}", &xml[..600]);
        } else {
            a.call("save", &json!({"path": path})).unwrap();
        }
        a.call("open", &json!({"path": path})).unwrap();
        assert_eq!(codes(&mut a), ["HS-A", "HS-A.01", "SPECIAL", "HS-B", "HS-B.01"], "{file}");
        let typed: Vec<bool> = a.project().tasks.iter().map(|t| t.wbs.is_some()).collect();
        assert_eq!(typed, [false, false, true, false, false], "{file}");
    }
    assert!(fails(&mut a, "setWbsCode", json!({"code": {"prefix": "", "levels": [{"sequence": "roman", "separator": "."}]}})).contains("count in"));
    a.call("setWbsCode", &json!({"code": null})).unwrap();
    assert_eq!(codes(&mut a), ["1", "1.1", "SPECIAL", "2", "2.1"]);
}

#[test]
fn overtime_is_part_of_the_work_and_shortens_the_task() {
    let (mut a, _d) = app();
    let u = add(&mut a, &["Units", "Length", "Effort"]);
    for (i, kind) in ["fixedUnits", "fixedDuration", "fixedWork"].iter().enumerate() {
        set(&mut a, u[i], "duration", "5d");
        set(&mut a, u[i], "resourceNames", ["Ana", "Ben", "Cid"][i]);
        set(&mut a, u[i], "taskType", *kind);
    }
    let own = |a: &App, task: Uid| a.project().assignments_of(task).next().unwrap().clone();
    let facts = |a: &App, task: Uid| {
        let (t, x) = (a.project().task(task).unwrap(), own(a, task));
        (t.duration.minutes, x.work, x.overtime_work, x.units)
    };
    for task in &u {
        let uid = own(&a, *task).uid;
        a.call("setAssignment", &json!({"uid": uid, "field": "overtimeWork", "value": "8h"})).unwrap();
    }
    // 40 hours of work, 8 of them overtime: 32 hours fill working time, four days.
    assert_eq!(facts(&a, u[0]), (4 * 480, 2400, 480, 1.0));
    assert_eq!(facts(&a, u[2]), (4 * 480, 2400, 480, 1.0));
    // A task of fixed duration keeps its length.
    assert_eq!(facts(&a, u[1]), (5 * 480, 2400, 480, 1.0));
    assert_eq!(a.project().task(u[0]).unwrap().calc.finish.date().to_string(), "2026-01-08");
    // A longer task does more regular work; the overtime stays.
    set(&mut a, u[0], "duration", "8d");
    assert_eq!(facts(&a, u[0]), (8 * 480, 8 * 480 + 480, 480, 1.0));
    // Less work than the overtime: the overtime is never more than the work.
    let uid = own(&a, u[0]).uid;
    a.call("setAssignment", &json!({"uid": uid, "field": "work", "value": "4h"})).unwrap();
    assert_eq!(facts(&a, u[0]), (0, 240, 240, 1.0));
    // Taking the overtime away gives the time back.
    let uid = own(&a, u[2]).uid;
    a.call("setAssignment", &json!({"uid": uid, "field": "overtimeWork", "value": "0h"})).unwrap();
    assert_eq!(facts(&a, u[2]), (5 * 480, 2400, 0, 1.0));
    assert!(fails(&mut a, "setAssignment", json!({"uid": uid, "field": "overtimeWork", "value": "0h"})).contains("Nothing changed"));
    a.call("undo", &json!({})).unwrap();
    assert_eq!(facts(&a, u[2]), (4 * 480, 2400, 480, 1.0));
    // Microsoft Project XML names the overtime and the regular work of the task and of the assignment.
    let path = _d.path().join("o.xml");
    a.call("export", &json!({"kind": "xml", "path": path})).unwrap();
    let xml = std::fs::read_to_string(&path).unwrap();
    assert_eq!(xml.matches("<OvertimeWork>PT8H0M0S</OvertimeWork>").count(), 4, "two tasks and their assignments");
    assert_eq!(xml.matches("<RegularWork>PT32H0M0S</RegularWork>").count(), 4);
    a.call("open", &json!({"path": path})).unwrap();
    assert_eq!(facts(&a, u[2]), (4 * 480, 2400, 480, 1.0));
}

#[test]
fn a_plan_can_be_inserted_as_a_copy() {
    let (mut a, d) = app();
    let kitchen = d.path().join("Kitchen.regatta");
    let (mut b, _keep) = app();
    let u = add(&mut b, &["Fit out", "Strip", "Fit"]);
    b.call("indent", &json!({"uids": [u[1], u[2]]})).unwrap();
    set(&mut b, u[1], "duration", "2d");
    set(&mut b, u[2], "duration", "3d");
    set(&mut b, u[2], "predecessors", "2");
    set(&mut b, u[1], "resourceNames", "Ana");
    set(&mut b, u[2], "resourceNames", "Ana,Ben[50%]");
    b.call("save", &json!({"path": kitchen})).unwrap();

    let own = add(&mut a, &["Prep"]);
    set(&mut a, own[0], "resourceNames", "ana");
    let ana = a.project().resources[0].uid;
    let view = a.call("insertSubproject", &json!({"path": kitchen, "copy": true})).unwrap();
    assert_eq!(view["undo"], "Insert project as a copy");
    let head = view["inserted"].as_u64().unwrap() as Uid;
    let p = a.project();
    // A summary task named after the file, and the other plan's tasks one level below theirs.
    let rows: Vec<(&str, u32)> = p.tasks.iter().map(|t| (t.name.as_str(), t.outline_level)).collect();
    assert_eq!(rows, [("Prep", 1), ("Kitchen", 1), ("Fit out", 2), ("Strip", 3), ("Fit", 3)]);
    assert_eq!(p.tasks[1].uid, head);
    // Nothing leads back to the file, and the tasks are this plan's own: new numbers, the link between them kept.
    assert!(p.tasks.iter().all(|t| t.subproject.is_none()));
    assert_eq!(p.tasks[4].predecessors.len(), 1);
    assert_eq!(p.tasks[4].predecessors[0].predecessor, p.tasks[3].uid);
    assert_eq!(p.tasks[4].calc.start.to_string(), "2026-01-07 08:00:00");
    // Ana is this plan's Ana; Ben is new here; the work came along.
    assert_eq!(p.resources.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["ana", "Ben"]);
    let on = |task: usize| p.assignments_of(p.tasks[task].uid).map(|x| (x.resource_uid == ana, x.work)).collect::<Vec<_>>();
    assert_eq!(on(3), [(true, 960)]);
    assert_eq!(on(4), [(true, 1440), (false, 720)]);
    assert_eq!(p.tasks[1].calc.work, 960 + 1440 + 720);
    // One step to undo, people included.
    a.call("undo", &json!({})).unwrap();
    assert_eq!((a.project().tasks.len(), a.project().resources.len(), a.project().assignments.len()), (1, 1, 1));
    // A plan cannot be copied into itself.
    a.call("save", &json!({"path": d.path().join("House.regatta")})).unwrap();
    assert!(fails(&mut a, "insertSubproject", json!({"path": d.path().join("House.regatta"), "copy": true})).contains("its own subproject"));
}

#[test]
fn a_task_can_wait_for_a_task_of_another_plan() {
    let (mut a, d) = app();
    let (kitchen, house) = (d.path().join("Kitchen.regatta"), d.path().join("House.regatta"));
    let (mut b, _keep) = app();
    let u = add(&mut b, &["Strip", "Fit"]);
    set(&mut b, u[0], "duration", "2d");
    set(&mut b, u[1], "duration", "3d");
    set(&mut b, u[1], "predecessors", "1");
    b.call("save", &json!({"path": kitchen})).unwrap();

    let own = add(&mut a, &["Prep", "Paint"]);
    set(&mut a, own[1], "predecessors", "1");
    a.call("save", &json!({"path": house})).unwrap();
    let path = kitchen.display().to_string();
    // Paint waits for the kitchen's Fit, which ends on Friday the 9th: it begins on Monday the 12th.
    let view = a.call("linkOutside", &json!({"uid": own[1], "path": path, "id": 2})).unwrap();
    assert_eq!(view["undo"], "Link to another plan");
    let paint = |a: &App| a.project().task(own[1]).unwrap().clone();
    assert_eq!(paint(&a).calc.start.to_string(), "2026-01-12 08:00:00");
    assert_eq!((paint(&a).outside[0].name.as_str(), paint(&a).outside[0].id), ("Fit", 2));
    // The Predecessors column names the file and the row, after the plan's own links; typing there keeps it.
    let links = |a: &mut App| a.call("state", &json!({})).unwrap()["rows"][1][1].as_str().unwrap().to_string();
    assert_eq!(links(&mut a), "1,Kitchen.regatta\\2");
    set(&mut a, own[1], "predecessors", "1SS,Kitchen.regatta\\2");
    assert_eq!(links(&mut a), "1SS,Kitchen.regatta\\2");
    assert_eq!(paint(&a).outside.len(), 1);
    // Start to start with a day's lag: the kitchen's Fit begins on Wednesday the 7th, Paint a day later.
    a.call("linkOutside", &json!({"uid": own[1], "path": path, "id": 2, "kind": "SS", "lag": 480})).unwrap();
    assert_eq!(paint(&a).outside.len(), 1);
    assert_eq!(paint(&a).calc.start.to_string(), "2026-01-08 08:00:00");
    assert_eq!(links(&mut a), "1SS,Kitchen.regatta\\2SS+1 day");
    assert!(fails(&mut a, "linkOutside", json!({"uid": own[1], "path": path, "id": 2, "kind": "SS", "lag": 480})).contains("Nothing changed"));
    assert!(fails(&mut a, "linkOutside", json!({"uid": own[1], "path": path, "id": 9})).contains("has no task 9"));
    assert!(fails(&mut a, "linkOutside", json!({"uid": own[1], "path": house.display().to_string(), "id": 1})).contains("its own subproject"));
    // Kept with the plan; when the kitchen changes, the link follows on opening and on Update Subprojects.
    a.call("save", &json!({})).unwrap();
    set(&mut b, u[0], "duration", "4d");
    b.call("save", &json!({})).unwrap();
    a.call("open", &json!({"path": house})).unwrap();
    assert_eq!(paint(&a).calc.start.to_string(), "2026-01-12 08:00:00");
    set(&mut b, u[0], "duration", "2d");
    b.call("save", &json!({})).unwrap();
    let view = a.call("updateSubprojects", &json!({})).unwrap();
    assert_eq!(view["subprojects"]["updated"], 1);
    assert_eq!(paint(&a).calc.start.to_string(), "2026-01-08 08:00:00");
    // A file that is gone leaves the link as last read, with a note.
    std::fs::remove_file(&kitchen).unwrap();
    let view = a.call("updateSubprojects", &json!({})).unwrap();
    assert!(view["notes"][0].as_str().unwrap().contains("was not updated"));
    assert_eq!(paint(&a).calc.start.to_string(), "2026-01-08 08:00:00");
    // Taking the link away frees the task.
    a.call("unlinkOutside", &json!({"uid": own[1], "index": 0})).unwrap();
    assert_eq!(paint(&a).calc.start.to_string(), "2026-01-05 08:00:00");
    assert!(fails(&mut a, "unlinkOutside", json!({"uid": own[1], "index": 0})).contains("no such link"));
}

#[test]
fn several_plans_are_open_at_once_each_on_its_own() {
    let d = tempfile::tempdir().unwrap();
    let mut plans = app_core::Plans::new(d.path().join("data"));
    let (house, garden) = (d.path().join("House.regatta"), d.path().join("Garden.regatta"));
    // The first plan is there from the start; a second begins blank when a window first asks for it.
    plans.call(1, "new", &json!({"start": "2026-01-05"})).unwrap();
    plans.call(1, "addTask", &json!({"index": 0, "name": "Walls", "level": 1})).unwrap();
    plans.call(2, "new", &json!({"start": "2026-02-02"})).unwrap();
    plans.call(2, "addTask", &json!({"index": 0, "name": "Beds", "level": 1})).unwrap();
    plans.call(2, "addTask", &json!({"index": 1, "name": "Paths", "level": 1})).unwrap();
    let names = |plans: &app_core::Plans, n: u32| plans.plan(n).unwrap().project().tasks.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&plans, 1), ["Walls"]);
    assert_eq!(names(&plans, 2), ["Beds", "Paths"]);
    // Undo in one leaves the other alone.
    plans.call(2, "undo", &json!({})).unwrap();
    assert_eq!((names(&plans, 1).len(), names(&plans, 2).len()), (1, 1));
    plans.call(1, "save", &json!({"path": house})).unwrap();
    plans.call(2, "save", &json!({"path": garden})).unwrap();
    // The windows can list them, and ask which plan has a file.
    let list = plans.call(1, "plans", &json!({})).unwrap();
    assert_eq!(list["plans"].as_array().unwrap().len(), 2);
    assert_eq!((list["plans"][1]["plan"].clone(), list["plans"][1]["dirty"].clone()), (json!(2), json!(false)));
    assert_eq!(plans.call(1, "planOf", &json!({"path": garden})).unwrap()["plan"], 2);
    assert_eq!(plans.call(1, "planOf", &json!({"path": d.path().join("None.regatta")})).unwrap()["plan"], Value::Null);
    // A file is open in one plan only, by opening or by saving over it.
    let refused = plans.call(1, "open", &json!({"path": garden})).unwrap_err().to_string();
    assert!(refused.contains("already open in another window"), "{refused}");
    assert!(plans.call(1, "save", &json!({"path": garden})).is_err());
    plans.call(2, "open", &json!({"path": garden})).unwrap();
    // One plan can still read the other's file: as a subproject.
    plans.call(1, "insertSubproject", &json!({"path": garden})).unwrap();
    assert_eq!(names(&plans, 1), ["Walls", "Garden"]);
    // When its last window closes the plan goes; its file can then be opened elsewhere. The first plan stays, blank.
    assert_eq!(plans.call(2, "closePlan", &json!({})).unwrap()["open"], 1);
    assert!(plans.plan(2).is_none());
    plans.call(3, "open", &json!({"path": garden})).unwrap();
    assert_eq!(names(&plans, 3), ["Beds"]);
    assert_eq!(plans.call(1, "closePlan", &json!({})).unwrap()["open"], 2);
    assert!(names(&plans, 1).is_empty());
    // Plans without a file keep safety copies apart.
    plans.call(1, "addTask", &json!({"index": 0, "name": "A", "level": 1})).unwrap();
    plans.call(4, "addTask", &json!({"index": 0, "name": "B", "level": 1})).unwrap();
    plans.call(1, "autosave", &json!({})).unwrap();
    plans.call(4, "autosave", &json!({})).unwrap();
    assert!(d.path().join("data/Untitled.regatta.autosave").is_file());
    assert!(d.path().join("data/Untitled-4.regatta.autosave").is_file());
}

#[test]
fn a_macro_is_kept_with_the_plan_and_runs_as_one_step() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig", "Pour"]);
    let steps = json!([
        {"cmd": "setField", "args": {"uid": {"$row": 0}, "field": "duration", "value": "3d"}, "label": "Edit duration"},
        {"cmd": "$ui", "args": {"view": "network"}},
    ]);
    let mac = json!({"name": "Three_days", "description": " Sets three days ", "key": "E", "relative": true, "steps": steps});
    let view = a.call("setMacros", &json!({"macros": [mac]})).unwrap();
    // Tidied: the key is a small letter, the description has no blanks around it.
    assert_eq!(view["properties"]["macros"][0]["key"], "e");
    assert_eq!(view["properties"]["macros"][0]["description"], "Sets three days");
    assert_eq!(view["properties"]["macros"][0]["steps"][0]["args"]["uid"]["$row"], 0);
    assert!(fails(&mut a, "setMacros", json!({"macros": [mac]})).contains("Nothing changed"));
    // What a name, a key and a step may be.
    let with = |change: Value| {
        let mut m = mac.clone();
        m.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        json!({"macros": [m]})
    };
    assert!(fails(&mut a, "setMacros", with(json!({"name": "3 days"}))).contains("not a macro name"));
    assert!(fails(&mut a, "setMacros", with(json!({"name": "Three days"}))).contains("not a macro name"));
    assert!(fails(&mut a, "setMacros", with(json!({"key": "s"}))).contains("already used by the program"));
    assert!(fails(&mut a, "setMacros", with(json!({"key": "ee"}))).contains("one letter"));
    assert!(fails(&mut a, "setMacros", with(json!({"steps": [{"cmd": "save", "args": {"path": "x"}}]}))).contains("cannot hold the step 'save'"));
    let twice = json!({"macros": [mac.clone(), mac.clone()]});
    assert!(fails(&mut a, "setMacros", twice).contains("two macros called"));
    // It travels in the plan's file.
    let file = d.path().join("Macros.regatta");
    a.call("save", &json!({"path": file})).unwrap();
    a.call("open", &json!({"path": file})).unwrap();
    assert_eq!(a.project().properties.macros[0].name, "Three_days");

    // Running: the steps come one by one; together they are one step to undo and to redo.
    a.call("macroBegin", &json!({})).unwrap();
    a.call("macroStep", &json!({"cmd": "setField", "args": {"uid": u[0], "field": "duration", "value": "3d"}})).unwrap();
    a.call("macroStep", &json!({"cmd": "setField", "args": {"uid": u[1], "field": "duration", "value": "4d"}})).unwrap();
    // What reads or writes files, or opens another plan, is refused, and so is a step that is not a command.
    for cmd in ["save", "open", "export", "new", "undo", "setMacros", "macroStep", "insertSubproject"] {
        assert!(fails(&mut a, "macroStep", json!({"cmd": cmd, "args": {"path": file}})).contains("a macro cannot run"), "{cmd}");
    }
    assert!(a.call("macroStep", &json!({"cmd": "noSuchCommand", "args": {}})).is_err());
    let view = a.call("macroEnd", &json!({"label": "Macro Three_days"})).unwrap();
    assert_eq!(view["undo"], "Macro Three_days");
    let length = |a: &App, uid: Uid| a.project().task(uid).unwrap().duration.minutes;
    assert_eq!((length(&a, u[0]), length(&a, u[1])), (1440, 1920));
    let before = (480, 480);
    a.call("undo", &json!({})).unwrap();
    assert_eq!((length(&a, u[0]), length(&a, u[1])), before);
    assert_eq!(a.call("redo", &json!({})).unwrap()["undo"], "Macro Three_days");
    assert_eq!((length(&a, u[0]), length(&a, u[1])), (1440, 1920));
    // A macro that changed nothing leaves the undo list alone; steps after it are their own again.
    a.call("macroBegin", &json!({})).unwrap();
    assert_eq!(a.call("macroEnd", &json!({})).unwrap()["undo"], "Macro Three_days");
    set(&mut a, u[0], "duration", "1d");
    a.call("undo", &json!({})).unwrap();
    assert_eq!(length(&a, u[0]), 1440);
}

/// A copy of a test plan as Microsoft Project saved it.
fn mpp(d: &tempfile::TempDir, plan: &str) -> std::path::PathBuf {
    let from = format!("{}/../../testdata/mpp/opx-{plan}.mpp", env!("CARGO_MANIFEST_DIR"));
    let to = d.path().join(format!("{plan}.mpp"));
    std::fs::copy(from, &to).unwrap();
    to
}

#[test]
fn an_mpp_opens_and_goes_along_in_a_regatta() {
    let (mut a, d) = app();
    let file = mpp(&d, "house");
    let before = std::fs::read(&file).unwrap();
    let view = a.call("open", &json!({"path": file})).unwrap();
    assert_eq!((view["path"].as_str(), &view["dirty"]), (file.to_str(), &json!(false)));
    assert!(a.project().tasks.len() > 5);
    let u = a.project().tasks[1].uid;
    set(&mut a, u, "name", "Changed");
    // An export of another kind refuses the name of an .mpp, there or not, however it is written.
    let new = d.path().join("New.MPP");
    for path in [&file, &new] {
        assert!(fails(&mut a, "export", json!({"kind": "xml", "path": path})).contains("Save As"));
        assert!(fails(&mut a, "exportReportData", json!({"kind": "tasks", "path": path})).contains("Save As"));
    }
    a.call("autosave", &json!({})).unwrap();
    assert!(a.is_dirty());
    let own = d.path().join("house.regatta");
    a.call("save", &json!({"path": own})).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(!new.exists());
    let dates: Vec<String> = (1..=a.project().tasks.len()).map(|r| span(&a, r)).collect();
    a.call("open", &json!({"path": own})).unwrap();
    assert_eq!((1..=a.project().tasks.len()).map(|r| span(&a, r)).collect::<Vec<_>>(), dates);
    // Saved as .mpp from there, it is a change to the file it came from, with all that is in it, and not a new one.
    a.call("save", &json!({"path": new})).unwrap();
    let size = std::fs::metadata(&new).unwrap().len().abs_diff(before.len() as u64);
    assert!(size < 20_000, "{size}");
    assert_eq!(mpp::from_mpp(&std::fs::read(&new).unwrap()).unwrap().project.tasks[1].name, "Changed");
}

fn names(d: &tempfile::TempDir) -> Vec<String> {
    let files = std::fs::read_dir(d.path()).unwrap().map(|f| f.unwrap().path()).filter(|f| f.is_file());
    let mut names: Vec<_> = files.map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn an_opened_mpp_is_saved_with_ctrl_s() {
    let (mut a, d) = app();
    let file = mpp(&d, "house");
    let before = std::fs::read(&file).unwrap();
    a.call("open", &json!({"path": file})).unwrap();
    // Without a change there is nothing to write.
    assert_eq!(a.call("save", &json!({})).unwrap().get("notes"), None);
    assert_eq!((std::fs::read(&file).unwrap() == before, names(&d).len()), (true, 1));

    let u = a.project().tasks[1].uid;
    set(&mut a, u, "name", "Changed");
    let view = a.call("save", &json!({})).unwrap();
    assert_eq!((view["path"].as_str(), &view["dirty"]), (file.to_str(), &json!(false)));
    assert!(view["notes"][0].as_str().unwrap().contains("house (before Regatta).mpp"), "{:?}", view["notes"]);
    let read = || mpp::from_mpp(&std::fs::read(&file).unwrap()).unwrap().project;
    assert_eq!(read().tasks[1].name, "Changed");
    let kept = || std::fs::read(d.path().join("house (before Regatta).mpp")).unwrap();
    assert!(kept() == before);

    // The next one goes on from there, says nothing, and leaves the first file alone.
    set(&mut a, u, "name", "Changed again");
    assert_eq!(a.call("save", &json!({})).unwrap().get("notes"), None);
    assert_eq!((read().tasks[1].name.as_str(), kept() == before, names(&d).len()), ("Changed again", true, 2));

    // What another program saved meanwhile stays, however the name of the file is written.
    let other = std::fs::read(mpp(&d, "links")).unwrap();
    std::fs::write(&file, &other).unwrap();
    let same = d.path().join(".").join("house.mpp");
    for path in [json!({}), json!({"path": same})] {
        assert!(fails(&mut a, "save", path.clone()).contains("another program"));
        set(&mut a, u, "name", "Mine");
        assert!(fails(&mut a, "save", path).contains("another program"));
        assert!(a.is_dirty() && std::fs::read(&file).unwrap() == other);
    }
    // A file that is gone is made again.
    std::fs::remove_file(&file).unwrap();
    a.call("save", &json!({})).unwrap();
    assert_eq!(read().tasks[1].name, "Mine");
}

#[test]
fn an_mpp_is_recovered_into_its_own_file() {
    let (mut a, d) = app();
    let file = mpp(&d, "house");
    let before = std::fs::read(&file).unwrap();
    a.call("open", &json!({"path": file})).unwrap();
    let u = a.project().tasks[1].uid;
    set(&mut a, u, "name", "Not saved");
    a.call("autosave", &json!({})).unwrap();
    assert_eq!((names(&d).len(), std::fs::read(&file).unwrap() == before), (1, true));

    // The program was ended, and is started without a file or with another one.
    let other = mpp(&d, "links");
    for start in [None, Some(&other)] {
        let mut again = App::new(d.path().join("data"));
        if let Some(path) = start {
            again.call("open", &json!({"path": path})).unwrap();
        }
        let copy = again.call("recovery", &json!({})).unwrap();
        assert_eq!(copy["target"].as_str(), file.to_str());
        again.call("recover", &copy).unwrap();
        assert!(again.is_dirty() && again.project().tasks[1].name == "Not saved");
        if start.is_none() {
            // Changed by somebody else since: that stays.
            std::fs::write(&file, b"another").unwrap();
            assert!(fails(&mut again, "save", json!({})).contains("another program"));
            std::fs::write(&file, &before).unwrap();
            continue;
        }
        let view = again.call("save", &json!({})).unwrap();
        assert!(view["notes"][0].as_str().unwrap().contains("(before Regatta)"));
        assert_eq!(mpp::from_mpp(&std::fs::read(&file).unwrap()).unwrap().project.tasks[1].name, "Not saved");
        assert!(again.call("recovery", &json!({})).unwrap().is_null());
    }
}

#[test]
fn a_pool_that_came_from_an_mpp_keeps_it() {
    let (mut pool, d) = app();
    let file = mpp(&d, "house");
    let whole = std::fs::read(&file).unwrap();
    pool.call("open", &json!({"path": file})).unwrap();
    let own = d.path().join("Pool.regatta");
    pool.call("save", &json!({"path": own})).unwrap();
    // A plan that shares from it writes its work into the pool's file.
    let mut a = App::new(d.path().join("a"));
    add(&mut a, &["Dig"]);
    a.call("sharePool", &json!({"path": own})).unwrap();
    a.call("save", &json!({"path": d.path().join("A.regatta")})).unwrap();
    assert_eq!(storage::load(&own).unwrap().properties.sharers.len(), 1);
    assert!(storage::origin(&own).unwrap().is_some_and(|o| o.bytes == whole && o.path.is_none()));
    // And forgets it again.
    a.call("unsharePool", &json!({})).unwrap();
    assert!(storage::load(&own).unwrap().properties.sharers.is_empty());
    assert!(storage::origin(&own).unwrap().is_some_and(|o| o.bytes == whole));
}

#[test]
fn an_mpp_is_exported_beside_the_plan() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig"]);
    let file = d.path().join("Sent.mpp");
    set(&mut a, u[0], "barColor", "#ff0000");
    let done = a.call("export", &json!({"kind": "mpp", "path": file})).unwrap();
    assert!(done["notes"][0].as_str().unwrap().contains("colour of the bar"), "{done}");
    // The plan is as it was: not saved, and without a file.
    assert!(a.is_dirty() && a.call("state", &json!({})).unwrap()["path"].is_null());
    let sent = std::fs::read(&file).unwrap();
    assert_eq!(mpp::from_mpp(&sent).unwrap().project.tasks[0].name, "Dig");
    assert!(fails(&mut a, "export", json!({"kind": "mpp", "path": file})).contains("there already"));
    assert!(std::fs::read(&file).unwrap() == sent);
}

/// The ways of a person, for every test plan: open, save, change, save, change, save; and on through a `.regatta` file.
/// `MPP_OUT` leaves the files for Microsoft Project, to be compared like those of `crates/mpp/tests/written`.
#[test]
fn every_test_plan_is_opened_changed_and_saved() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp");
    let files = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path());
    let plans: Vec<_> = files.filter(|f| f.extension().is_some_and(|e| e == "mpp")).collect();
    assert!(plans.len() >= 71);
    let each = |from: &std::path::PathBuf| {
        let name = from.file_stem().unwrap().to_string_lossy()[4..].to_owned();
        let (mut a, d) = app();
        let file = d.path().join("Plan.mpp");
        std::fs::copy(from, &file).unwrap();
        let before = std::fs::read(&file).unwrap();
        a.call("open", &json!({"path": file})).unwrap();
        a.call("save", &json!({})).unwrap();
        assert!(std::fs::read(&file).unwrap() == before && names(&d).len() == 1, "{name}: changed without a change");

        let save = |a: &mut App, path: &std::path::Path, what: &str| {
            a.call("save", &json!({"path": path})).unwrap_or_else(|e| panic!("{name}, {what}: {e}"));
            assert!(!a.is_dirty());
            let mut again = App::new(d.path().join("other"));
            again.call("open", &json!({"path": path})).unwrap();
            let plan = |a: &App| a.project().tasks.iter().map(|t| (t.uid, t.name.clone(), t.calc.clone())).collect::<Vec<_>>();
            assert_eq!(plan(&again), plan(a), "{name}, {what}");
            again
        };
        let leave = |a: &App, path: &std::path::Path, way: &str| {
            if let Ok(folder) = std::env::var("MPP_OUT") {
                std::fs::copy(path, format!("{folder}/opx-w-{way}-{name}.mpp")).unwrap();
                std::fs::write(format!("{folder}/opx-w-{way}-{name}.json"), serde_json::to_vec(a.project()).unwrap()).unwrap();
            }
        };
        let u = *add(&mut a, &["Added here"]).last().unwrap();
        save(&mut a, &file, "added");
        assert!(std::fs::read(d.path().join("Plan (before Regatta).mpp")).unwrap() == before, "{name}");
        set(&mut a, u, "duration", "3d");
        save(&mut a, &file, "longer");
        leave(&a, &file, "app");

        let mut b = save(&mut a, &d.path().join("Plan.regatta"), "as .regatta");
        set(&mut b, u, "name", "Changed there");
        let out = d.path().join("Out.mpp");
        save(&mut b, &out, "as .mpp again");
        leave(&b, &out, "way");
        // Made of the file that was opened, and not anew.
        let size = |path: &std::path::Path| std::fs::metadata(path).unwrap().len();
        assert!(size(&out).abs_diff(size(&file)) < 20_000, "{name}");
    };
    // Side by side: each has a folder of its own.
    std::thread::scope(|s| {
        for part in plans.chunks(plans.len().div_ceil(6)) {
            s.spawn(move || part.iter().for_each(each));
        }
    });
}

#[test]
fn a_plan_is_saved_as_an_mpp() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Dig", "Pour"]);
    a.call("autosave", &json!({})).unwrap();
    let file = d.path().join("Shed – 屋.mpp");
    let view = a.call("save", &json!({"path": file})).unwrap();
    assert_eq!((&view["dirty"], view["path"].as_str()), (&json!(false), file.to_str()));
    assert_eq!((view.get("notes"), view["properties"]["title"].as_str()), (None, Some("Shed – 屋")));
    assert!(a.call("recovery", &json!({})).unwrap().is_null());
    let read = || mpp::from_mpp(&std::fs::read(&file).unwrap()).unwrap().project;
    assert_eq!(read().tasks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Dig", "Pour"]);
    let files = || std::fs::read_dir(d.path()).unwrap().filter(|f| f.as_ref().unwrap().path().is_file()).count();
    assert_eq!(files(), 1);

    // Ctrl+S goes on in that file. What it has no place for is said once.
    set(&mut a, u[0], "barColor", "#ff0000");
    set(&mut a, u[0], "name", "Dig deeper");
    let view = a.call("save", &json!({})).unwrap();
    assert!(view["notes"].as_array().is_some_and(|n| !n.is_empty()), "{:?}", view["notes"]);
    assert_eq!((read().tasks[0].name.as_str(), files()), ("Dig deeper", 1));
    set(&mut a, u[0], "name", "Dig");
    assert_eq!(a.call("save", &json!({})).unwrap().get("notes"), None);

    // After a crash the safety copy is offered, and belongs to that file.
    set(&mut a, u[0], "name", "Lost?");
    a.call("autosave", &json!({})).unwrap();
    assert_eq!(files(), 1);
    let mut again = App::new(d.path().join("data"));
    let copy = again.call("recovery", &json!({})).unwrap();
    assert_eq!(copy["target"].as_str(), file.to_str());
    again.call("recover", &copy).unwrap();
    assert_eq!(again.project().tasks[0].name, "Lost?");

    // What another program made of the file meanwhile stays, and so does the plan here.
    let other = std::fs::read(mpp(&d, "house")).unwrap();
    std::fs::write(&file, &other).unwrap();
    assert!(fails(&mut a, "save", json!({})).contains("another program"));
    assert!(a.is_dirty());
    assert_eq!(std::fs::read(&file).unwrap(), other);

    // What an .mpp cannot hold is refused, with nothing changed.
    let mut b = App::new(d.path().join("b"));
    let u = add(&mut b, &["Old"]);
    set(&mut b, u[0], "deadline", "1970-01-01T08:00:00");
    let none = d.path().join("None.mpp");
    assert!(fails(&mut b, "save", json!({"path": none})).contains("before 1984"));
    assert!(!none.exists() && b.is_dirty());
    assert_eq!(b.project().properties.title, "Project1");
}

#[test]
fn an_opened_mpp_is_saved_under_another_name_or_over_itself() {
    let (mut a, d) = app();
    let file = mpp(&d, "house");
    let before = std::fs::read(&file).unwrap();
    a.call("open", &json!({"path": file})).unwrap();
    let u = a.project().tasks[1].uid;
    set(&mut a, u, "name", "Changed");
    let copy = d.path().join("Copy.mpp");
    a.call("save", &json!({"path": copy})).unwrap();
    // A copy of the file with the change in it, not a new one: it is as big, give or take.
    let size = std::fs::metadata(&copy).unwrap().len().abs_diff(before.len() as u64);
    assert!(size < 20_000, "{size}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    // Over the file itself, only when that is the name chosen; what was there is kept, and that is said.
    let view = a.call("save", &json!({"path": file})).unwrap();
    assert!(view["notes"][0].as_str().unwrap().contains("house (before Regatta).mpp"), "{:?}", view["notes"]);
    assert_eq!(std::fs::read(d.path().join("house (before Regatta).mpp")).unwrap(), before);
    assert_eq!(mpp::from_mpp(&std::fs::read(&file).unwrap()).unwrap().project.tasks[1].name, "Changed");
}

#[test]
fn an_mpp_can_be_compared_inserted_copied_and_linked_to() {
    let (mut a, d) = app();
    let u = add(&mut a, &["Before", "After"]);
    let file = mpp(&d, "house");
    let house = a.call("peek", &json!({"path": file})).unwrap();
    let tasks = house["tasks"].as_array().unwrap().len();
    assert!(tasks > 5);

    let sub = a.call("insertSubproject", &json!({"index": 1, "path": file})).unwrap()["inserted"].as_u64().unwrap() as Uid;
    // It takes the same dates and cost as the XML that Microsoft Project saved of the same plan.
    let xml = format!("{}/../../testdata/mpp/opx-house.xml", env!("CARGO_MANIFEST_DIR"));
    let twin = a.call("insertSubproject", &json!({"index": 2, "path": xml})).unwrap()["inserted"].as_u64().unwrap() as Uid;
    let figures = |uid: Uid| {
        let c = &a.project().tasks.iter().find(|t| t.uid == uid).unwrap().calc;
        (c.start, c.finish, c.work, (c.cost * 100.0).round())
    };
    assert_eq!(figures(sub), figures(twin));
    assert!(figures(sub).3 > 0.0);
    assert_eq!(a.call("subprojectTasks", &json!({"uid": sub})).unwrap()["tasks"].as_array().map(Vec::len), Some(tasks));
    a.call("updateSubprojects", &json!({})).unwrap();

    a.call("linkOutside", &json!({"uid": u[1], "path": file, "id": 2})).unwrap();
    let rows = a.project().tasks.len();
    a.call("insertSubproject", &json!({"path": file, "copy": true})).unwrap();
    assert!(a.project().tasks.len() >= rows + tasks);
}

#[test]
fn an_mpp_that_cannot_be_opened_leaves_the_plan_alone() {
    let (mut a, d) = app();
    add(&mut a, &["Mine"]);
    let old = format!("{}/../../testdata/mpp-other/opx-2007.mpp", env!("CARGO_MANIFEST_DIR"));
    assert!(fails(&mut a, "open", json!({"path": old})).contains("before 2010"));
    let bad = d.path().join("bad.mpp");
    std::fs::write(&bad, b"nothing").unwrap();
    assert!(fails(&mut a, "open", json!({"path": bad})).contains("not a Microsoft Project file"));
    assert!(fails(&mut a, "open", json!({"path": d.path().join("none.mpp")})).contains("none.mpp"));
    assert_eq!(a.project().tasks[0].name, "Mine");
    assert!(a.is_dirty());
}

/// `cargo test --release -p app-core large -- --ignored --nocapture`: how long a person waits with a plan of 5,000 tasks.
/// `MPP_OUT` leaves the file for Microsoft Project.
#[test]
#[ignore = "measures time, so nothing else should run beside it"]
fn a_large_mpp_is_opened_changed_and_saved() {
    use core_model::{Assignment, Dependency, Duration, Resource, Task};
    let d = tempfile::tempdir().unwrap();
    let mut p = core_model::Project::new("Large", "2026-01-05".parse().unwrap());
    for uid in 1..=5000 {
        let mut t = Task::new(uid, &format!("Task number {uid}"), Duration { minutes: 480 * (1 + i64::from(uid % 7)), elapsed: false, unit: Default::default(), estimated: false });
        t.outline_level = if uid % 10 == 1 { 1 } else { 2 };
        t.predecessors.extend((uid % 10 > 2).then(|| Dependency::fs(uid - 1)));
        // Phases that follow each other, forty side by side.
        t.predecessors.extend((uid % 10 == 2 && uid > 400).then(|| Dependency::fs(uid - 392)));
        t.notes = if uid % 5 == 0 { "What was said about it, in a line or two of plain words.".into() } else { String::new() };
        p.tasks.push(t);
    }
    p.resources = (1..=60).map(|n| Resource::work(6000 + n, &format!("Person {n}"), 20.0)).collect();
    for i in (0..p.tasks.len()).filter(|i| !p.is_summary(*i)).collect::<Vec<_>>() {
        let (uid, work) = (p.tasks[i].uid, p.tasks[i].duration.minutes);
        p.assignments.push(Assignment { work, ..Assignment::new(10_000 + uid, uid, 6001 + uid % 60, 1.0) });
    }
    scheduler::schedule(&mut p).unwrap();
    let file = d.path().join("Large.mpp");
    let now = "2026-01-02T09:30:00".parse().unwrap();
    std::fs::write(&file, mpp::save::new_file(&p, now).unwrap().0).unwrap();
    let mut a = App::new(d.path().join("data"));
    let mut time = |what: &str, cmd: &str, args: Value| {
        let from = std::time::Instant::now();
        let answer = a.call(cmd, &args).unwrap();
        println!("{what}: {:.2} s", from.elapsed().as_secs_f64());
        answer
    };
    time("open", "open", json!({"path": file}));
    time("save without a change", "save", json!({}));
    time("another name", "setField", json!({"uid": 2, "field": "name", "value": "Changed"}));
    time("save", "save", json!({}));
    time("another duration at the start", "setField", json!({"uid": 2, "field": "duration", "value": "9d"}));
    time("save", "save", json!({}));
    time("a new task", "addTask", json!({"index": 5000, "name": "Added", "level": 1}));
    time("safety copy", "autosave", json!({}));
    time("save", "save", json!({}));
    time("save as .regatta", "save", json!({"path": d.path().join("Large.regatta")}));
    time("open the .regatta", "open", json!({"path": d.path().join("Large.regatta")}));
    println!("{} bytes", std::fs::metadata(&file).unwrap().len());
    if let Ok(folder) = std::env::var("MPP_OUT") {
        std::fs::copy(&file, format!("{folder}/opx-w-large.mpp")).unwrap();
        std::fs::write(format!("{folder}/opx-w-large.json"), serde_json::to_vec(a.project()).unwrap()).unwrap();
    }
}
