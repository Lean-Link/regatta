use core_model::*;
use mspdi::{from_json, from_xml, recalculated_notes, to_csv, to_json, to_xml, Imported};
use scheduler::schedule;

fn at(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(&format!("2026-{text}"), "%Y-%m-%d %H:%M").unwrap()
}

fn day(text: &str) -> NaiveDate {
    at(&format!("{text} 00:00")).date()
}

#[test]
fn a_currency_without_a_sign_stays_without_one() {
    let mut p = Project::new("Plan", day("01-05"));
    for sign in ["", "€", "$"] {
        p.properties.currency_symbol = sign.into();
        assert_eq!(mspdi::from_xml(&mspdi::to_xml(&p)).unwrap().project.properties.currency_symbol, sign);
    }
    // Microsoft Project leaves an empty sign out; a file that says nothing of a currency has the usual one.
    let read = |about: &str| {
        let xml = format!(r#"<Project xmlns="http://schemas.microsoft.com/project">{about}</Project>"#);
        mspdi::from_xml(&xml).unwrap().project.properties.currency_symbol
    };
    assert_eq!((read("<CurrencyDigits>2</CurrencyDigits>").as_str(), read("").as_str()), ("", "$"));
}

/// A project that uses every feature the format carries.
fn complex() -> Project {
    let mut p = Project::new("Plant <A> & \"B\"", day("01-05"));
    p.properties.manager = "Ana Ruiz".into();
    p.properties.company = "Ñandú".into();
    p.properties.status_date = Some(at("01-14 17:00"));
    p.properties.currency_symbol = "€".into();
    p.properties.critical_slack_limit = 480;
    p.calendars[0].exceptions.push(CalendarException::holiday("Epiphany", day("01-06"), day("01-06")));
    let mut new_year = CalendarException::holiday("New Year", day("01-01"), day("12-31"));
    new_year.to = NaiveDate::from_ymd_opt(2030, 12, 31).unwrap();
    new_year.recurrence = Recurrence::Yearly;
    p.calendars[0].exceptions.push(new_year);
    let mut short = CalendarException::holiday("Short Fridays", day("02-01"), day("03-31"));
    short.recurrence = Recurrence::Weekly { days: vec![4] };
    short.shifts = vec![Shift::hours(8, 13)];
    p.calendars[0].exceptions.push(short);
    let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| None);
    week[5] = Some(vec![Shift::hours(9, 13)]);
    let (from, to) = (day("01-12"), day("01-18"));
    p.calendars[0].work_weeks.push(WorkWeek { name: "Crunch".into(), from, to, week });
    let own = p.alloc_uid();
    let mut cal = Calendar::derived(own, "Ben", 1);
    cal.week[2] = Some(vec![]);
    p.calendars.push(cal);

    let level = [1, 2, 2, 2, 1, 2, 3, 3, 1, 1, 1, 1];
    let days = [0.0, 3.0, 4.5, 2.0, 0.0, 0.0, 5.0, 1.0, 0.0, 2.0, 3.0, 6.0];
    for (i, (l, d)) in level.iter().zip(days).enumerate() {
        let uid = p.alloc_uid();
        let mut t = Task::new(uid, &format!("Task {} <&>", i + 1), Duration::working((d * 480.0) as i64));
        t.outline_level = *l;
        p.tasks.push(t);
    }
    let uid = |row: usize| 5 + row as u32 - 1;
    assert_eq!(p.tasks[0].uid, uid(1));
    let links = [
        (2, 3, LinkType::Fs, Lag::NONE),
        (2, 4, LinkType::Ss, Lag::percent(50)),
        (3, 4, LinkType::Ff, Lag::working(240)),
        (1, 5, LinkType::Fs, Lag::elapsed(2880)),
        (7, 8, LinkType::Fs, Lag::working(-480)),
        (8, 9, LinkType::Fs, Lag::NONE),
        (9, 10, LinkType::Sf, Lag::NONE),
        (9, 12, LinkType::Fs, Lag { value: 2400, kind: LagKind::Working, unit: TimeUnit::Week }),
    ];
    for (a, b, kind, lag) in links {
        p.tasks[b - 1].predecessors.push(Dependency::new(uid(a), kind, lag));
    }
    let t = &mut p.tasks;
    t[1].percent_complete = 100.0;
    t[1].actual_start = Some(at("01-05 08:00"));
    t[2].percent_complete = 40.0;
    t[2].task_type = TaskType::FixedWork;
    t[2].effort_driven = true;
    t[3].deadline = Some(at("01-13 17:00"));
    t[3].priority = 800;
    t[3].notes = "Line one\nLine two & <tag>".into();
    t[6].constraint = ConstraintType::Snet;
    t[6].constraint_date = Some(at("01-21 13:00"));
    t[6].duration.estimated = true;
    t[6].fixed_cost = 1234.56;
    t[7].duration = Duration::elapsed(2 * 1440);
    t[7].calendar_uid = Some(2);
    t[9].physical_percent = Some(30.0);
    t[9].constraint = ConstraintType::Alap;
    t[10].mode = TaskMode::Manual;
    t[10].manual_start = Some(at("02-02 08:00"));
    t[10].manual_finish = Some(at("02-05 12:00"));
    t[10].unassigned_work = 600;
    t[11].active = false;
    t[11].wbs = Some("X-9".into());
    t[11].leveling_delay = 1440;

    let (ana, ben, paint, fee) = (p.alloc_uid(), p.alloc_uid(), p.alloc_uid(), p.alloc_uid());
    let mut r = Resource::work(ana, "Ana", 33.33);
    r.max_units = 0.5;
    r.rate_tables[0].push(CostRate { from: Some(at("01-08 00:00")), standard: 40.0, overtime: 60.0, per_use: 5.0 });
    r.rate_tables[2][0].standard = 99.0;
    p.resources.push(r);
    let mut r = Resource::work(ben, "Ben", 50.0);
    r.calendar_uid = Some(own);
    r.accrue_at = resource::Accrual::End;
    p.resources.push(r);
    let mut r = Resource::new(paint, "Paint", ResourceKind::Material);
    r.material_label = "litre".into();
    r.rate_tables[0][0].standard = 7.25;
    p.resources.push(r);
    p.resources.push(Resource::new(fee, "Permit", ResourceKind::Cost));
    for (row, who, units) in [(2, ana, 1.0), (3, ana, 0.5), (3, ben, 1.0), (7, ben, 0.75), (7, paint, 12.0), (8, fee, 1.0)] {
        let id = p.alloc_uid();
        let mut a = Assignment::new(id, uid(row), who, units);
        if who == ana || who == ben {
            a.work = (p.tasks[row - 1].duration.minutes as f64 * units) as i64;
        }
        if who == fee {
            a.cost_amount = 321.0;
        }
        a.rate_table = if row == 3 && who == ana { 2 } else { 0 };
        p.assignments.push(a);
    }
    // Custom fields of every kind, at both ends of their numbering.
    let put = |values: &mut CustomValues, key: &str, value: CustomValue| {
        values.insert(key.parse().unwrap(), value);
    };
    let c = &mut p.tasks[2].custom;
    put(c, "text1", CustomValue::Text("Façade <east> & \"west\"".into()));
    put(c, "text30", CustomValue::Text("last".into()));
    put(c, "number1", CustomValue::Number(3.5));
    put(c, "number20", CustomValue::Number(-0.25));
    put(c, "cost1", CustomValue::Number(1250.5));
    put(c, "cost10", CustomValue::Number(0.01));
    put(c, "date1", CustomValue::Date(at("02-03 09:30")));
    put(c, "flag11", CustomValue::Flag(true));
    put(c, "duration4", CustomValue::Duration(Duration::elapsed(2 * 1440)));
    put(c, "start6", CustomValue::Date(at("03-02 08:00")));
    put(c, "finish10", CustomValue::Date(at("03-06 17:00")));
    put(&mut p.tasks[0].custom, "flag1", CustomValue::Flag(true));
    let c = &mut p.resources[0].custom;
    put(c, "text3", CustomValue::Text("Northside".into()));
    put(c, "flag10", CustomValue::Flag(true));
    put(c, "cost4", CustomValue::Number(99.99));
    put(c, "duration1", CustomValue::Duration(Duration { unit: TimeUnit::Week, ..Duration::working(4800) }));
    put(c, "finish6", CustomValue::Date(at("04-01 17:00")));
    let name = |owner, key: &str, name: &str| CustomField::named(owner, key.parse().unwrap(), name);
    p.properties.custom_fields = vec![
        name(FieldOwner::Task, "text1", "Zone & <area>"),
        name(FieldOwner::Task, "date2", "Inspection"),
        name(FieldOwner::Resource, "text3", "Supplier"),
        // A formula, and one that summary rows use too.
        CustomField { formula: Some("[Standard Rate] * 8 & \" a day <net>\"".into()), ..name(FieldOwner::Resource, "text9", "Day rate") },
        CustomField { formula: Some("[Cost4] * 2".into()), summary_formula: true, ..name(FieldOwner::Resource, "cost5", "") },
        // Lists: one that takes nothing else, one of money that does, one of durations.
        CustomField {
            list: vec![
                ListItem { value: CustomValue::Text("North".into()), description: "Beyond the river".into() },
                ListItem { value: CustomValue::Text("South & east".into()), description: String::new() },
            ],
            ..name(FieldOwner::Task, "text7", "Area")
        },
        CustomField {
            list: vec![ListItem { value: CustomValue::Number(1250.5), description: String::new() }],
            allow_other: true,
            ..name(FieldOwner::Task, "cost2", "")
        },
        CustomField {
            list: vec![ListItem { value: CustomValue::Duration(Duration { unit: TimeUnit::Week, ..Duration::working(4800) }), description: "A fortnight".into() }],
            ..name(FieldOwner::Task, "duration9", "")
        },
    ];
    p.properties.custom_fields.sort_by_key(|f| (f.owner, f.key));
    schedule(&mut p).unwrap();
    Command::SetBaseline { number: 0, uids: None }.apply(&mut p).unwrap();
    Command::SetBaseline { number: 7, uids: None }.apply(&mut p).unwrap();
    // A day more for the task, and for each of its people.
    p.tasks[2].duration.minutes += 480;
    let (task, longer) = (p.tasks[2].uid, p.tasks[2].duration.minutes as f64);
    p.assignments.iter_mut().filter(|a| a.task_uid == task).for_each(|a| a.work = (longer * a.units) as i64);
    schedule(&mut p).unwrap();
    p
}

#[test]
fn a_complex_project_survives_the_round_trip() {
    let p = complex();
    let mut back = from_xml(&to_xml(&p)).unwrap();
    assert!(back.notes.is_empty(), "{:?}", back.notes);
    // Before rescheduling only the inputs are there; afterwards every date, slack and cost must
    // be the same.
    schedule(&mut back.project).unwrap();
    let q = back.project;
    assert_eq!(q.calendars, p.calendars);
    assert_eq!(q.resources, p.resources);
    assert_eq!(q.properties.custom_fields, p.properties.custom_fields);
    assert_eq!(q.tasks[2].custom.len(), 11);
    for (a, b) in p.tasks.iter().zip(&q.tasks) {
        let (x, y) = (&a.calc, &b.calc);
        assert_eq!((x.start, x.finish), (y.start, y.finish), "{}", a.name);
        assert_eq!((x.late_start, x.late_finish), (y.late_start, y.late_finish), "{}", a.name);
        assert_eq!((x.total_slack, x.free_slack), (y.total_slack, y.free_slack), "{}", a.name);
        assert!((x.cost - y.cost).abs() < 1e-6, "{}: {} {}", a.name, x.cost, y.cost);
        assert!((x.actual_cost - y.actual_cost).abs() < 1e-6);
        assert_eq!((x.critical, x.work, x.duration), (y.critical, y.work, y.duration), "{}", a.name);
        assert_eq!(a.predecessors, b.predecessors);
        assert_eq!(a.baselines.len(), b.baselines.len());
        for (m, n) in a.baselines.iter().zip(&b.baselines) {
            assert_eq!((m.number, m.start, m.finish, m.duration, m.work), (n.number, n.start, n.finish, n.duration, n.work));
            assert!((m.cost - n.cost).abs() < 1e-6);
        }
        // Everything the person entered.
        let mut b = b.clone();
        b.calc = a.calc.clone();
        b.baselines = a.baselines.clone();
        if a.calc.summary {
            b.duration = a.duration;
            b.percent_complete = a.percent_complete;
        }
        assert_eq!(&b, a);
    }
    assert_eq!(p.assignments.len(), q.assignments.len());
    for (a, b) in p.assignments.iter().zip(&q.assignments) {
        assert_eq!((a.uid, a.task_uid, a.resource_uid, a.work, a.rate_table), (b.uid, b.task_uid, b.resource_uid, b.work, b.rate_table));
        assert!((a.units - b.units).abs() < 1e-9 && (a.cost - b.cost).abs() < 1e-6);
    }
    let mut props = q.properties.clone();
    props.finish = p.properties.finish;
    assert_eq!(props, p.properties);
}

#[test]
fn exporting_twice_gives_the_same_file() {
    let p = complex();
    let once = to_xml(&p);
    let mut q = from_xml(&once).unwrap().project;
    schedule(&mut q).unwrap();
    assert_eq!(to_xml(&q), once);
}

#[test]
fn json_round_trips_exactly() {
    let p = complex();
    assert_eq!(from_json(&to_json(&p).unwrap()).unwrap(), p);
    assert!(from_json("{}").is_err());
}

#[test]
fn csv_quotes_and_defuses_formulas() {
    let mut p = Project::new("T", day("01-05"));
    for name in ["=HYPERLINK(\"x\")", "a, \"b\""] {
        let uid = p.alloc_uid();
        p.tasks.push(Task::new(uid, name, Duration::days(1)));
    }
    schedule(&mut p).unwrap();
    let csv = to_csv(&p);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[1].contains("\"'=HYPERLINK(\"\"x\"\")\""), "{}", lines[1]);
    assert!(lines[2].contains("\"a, \"\"b\"\"\""));
    assert!(lines[0].ends_with(",Cost"));
}

#[test]
fn csv_has_a_column_for_each_custom_field_in_use() {
    let p = complex();
    let csv = to_csv(&p);
    let lines: Vec<&str> = csv.lines().collect();
    assert!(lines[0].ends_with(",Cost,Zone & <area>,Text30,Number1,Number20,Cost1,Cost10,Date1,Flag1,Flag11,Duration4,Start6,Finish10"), "{}", lines[0]);
    assert!(lines[3].ends_with(",\"Façade <east> & \"\"west\"\"\",last,3.5,-0.25,1250.50,0.01,2026-02-03 09:30,,Yes,2 edays,2026-03-02 08:00,2026-03-06 17:00"), "{}", lines[3]);
    assert!(lines[1].ends_with(",,,,,,,,Yes,,,,"), "{}", lines[1]);
}

/// Written by hand in the shape desktop schedulers produce: row 0, a blank row, a resource
/// calendar, day rates and a 2003-style exception.
const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
  <Name>Demo.xml</Name><ScheduleFromStart>1</ScheduleFromStart>
  <StartDate>2026-01-05T08:00:00</StartDate><CalendarUID>1</CalendarUID>
  <MinutesPerDay>480</MinutesPerDay>
  <Calendars><Calendar><UID>1</UID><Name>Standard</Name><IsBaseCalendar>1</IsBaseCalendar><BaseCalendarUID>-1</BaseCalendarUID>
    <WeekDays>
      <WeekDay><DayType>1</DayType><DayWorking>0</DayWorking></WeekDay>
      <WeekDay><DayType>2</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime><WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>
      <WeekDay><DayType>3</DayType><DayWorking>1</DayWorking><WorkingTimes><WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime><WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime></WorkingTimes></WeekDay>
      <WeekDay><DayType>0</DayType><DayWorking>0</DayWorking><TimePeriod><FromDate>2026-01-06T00:00:00</FromDate><ToDate>2026-01-06T23:59:00</ToDate></TimePeriod></WeekDay>
    </WeekDays></Calendar></Calendars>
  <Tasks>
    <Task><UID>0</UID><ID>0</ID><Name>Demo</Name><OutlineLevel>0</OutlineLevel></Task>
    <Task><UID>1</UID><ID>1</ID><Name>One</Name><OutlineLevel>1</OutlineLevel><Duration>PT8H0M0S</Duration><DurationFormat>39</DurationFormat></Task>
    <Task><UID>2</UID><ID>2</ID><IsNull>1</IsNull></Task>
    <Task><UID>3</UID><ID>3</ID><Name>Two</Name><OutlineLevel>1</OutlineLevel><Duration>PT4H0M0S</Duration><DurationFormat>5</DurationFormat>
      <PredecessorLink><PredecessorUID>1</PredecessorUID><Type>1</Type><LinkLag>0</LinkLag><LagFormat>7</LagFormat></PredecessorLink>
      <PredecessorLink><PredecessorUID>77</PredecessorUID><Type>1</Type></PredecessorLink></Task>
  </Tasks>
  <Resources><Resource><UID>0</UID><ID>0</ID></Resource><Resource><UID>1</UID><Name>Ana</Name><Type>1</Type><StandardRate>50</StandardRate><StandardRateFormat>3</StandardRateFormat></Resource></Resources>
  <Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units><Work>PT8H0M0S</Work></Assignment>
    <Assignment><UID>2</UID><TaskUID>3</TaskUID><ResourceUID>-65535</ResourceUID><Units>1</Units><Work>PT4H0M0S</Work></Assignment></Assignments>
</Project>"#;

#[test]
fn reads_a_hand_written_file() {
    let i = from_xml(SAMPLE).unwrap();
    let mut p = i.project;
    schedule(&mut p).unwrap();
    assert_eq!(p.tasks.len(), 2);
    assert!(p.tasks[0].duration.estimated && p.tasks[1].duration.unit == TimeUnit::Hour);
    // Tuesday is off and only Mondays and Tuesdays are worked, so the next day is Monday 12th.
    assert_eq!(p.tasks[1].calc.start, at("01-12 08:00"));
    // 50 an hour, shown by the day: Microsoft Project gives its rates by the hour whatever it shows.
    assert_eq!(p.tasks[0].calc.cost, 400.0);
    assert_eq!(p.tasks[1].calc.work, 240);
    assert_eq!(i.notes.len(), 1);
    assert_eq!(p.properties.title, "Demo");
}

#[test]
fn bad_files_are_errors_not_panics() {
    for text in ["", "<a/>", "<Project", "not xml", "<Project><Tasks><Task/></Tasks>"] {
        assert!(from_xml(text).is_err(), "{text}");
    }
    assert!(from_xml("<Project/>").unwrap().project.tasks.is_empty());
}

/// Microsoft Project takes a quantity of material, and progress on work, from the hour fields.
#[test]
fn quantities_and_progress_are_written_as_hours() {
    let p = complex();
    let xml = to_xml(&p);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let find = |row: usize, name: &str| {
        let who = p.resources.iter().find(|r| r.name == name).unwrap().uid.to_string();
        let task = p.tasks[row - 1].uid.to_string();
        doc.descendants()
            .filter(|n| n.tag_name().name() == "Assignment")
            .find(|n| is_named(n, "TaskUID", &task) && is_named(n, "ResourceUID", &who))
            .unwrap()
    };
    let get = |n: roxmltree::Node, tag: &str| {
        n.children().find(|c| c.tag_name().name() == tag).and_then(|c| c.text()).map(str::to_string)
    };
    let paint = find(7, "Paint");
    assert_eq!(get(paint, "Work").as_deref(), Some("PT12H0M0S"));
    assert_eq!(get(paint, "Units").as_deref(), Some("12"));
    let ana = find(2, "Ana");
    assert_eq!(get(ana, "ActualWork"), get(ana, "Work"));
    assert_eq!(get(ana, "RemainingWork").as_deref(), Some("PT0H0M0S"));
    assert!(get(ana, "ActualFinish").is_some());
    let half = find(3, "Ben");
    assert!(get(half, "ActualStart").is_some() && get(half, "ActualFinish").is_none());
    assert_ne!(get(half, "ActualWork").as_deref(), Some("PT0H0M0S"));
    assert_eq!(get(half, "PercentWorkComplete"), None);
}

fn is_named(n: &roxmltree::Node, tag: &str, value: &str) -> bool {
    n.children().any(|c| c.tag_name().name() == tag && c.text() == Some(value))
}

/// Microsoft Project writes work for "nobody" on every task without people. It counts only when
/// the task has work of its own.
#[test]
fn placeholder_work_is_not_real_work() {
    let task = |uid: u32, work: &str| {
        format!(
            "<Task><UID>{uid}</UID><ID>{uid}</ID><Name>T{uid}</Name><OutlineLevel>1</OutlineLevel>\
             <Duration>PT8H0M0S</Duration><Work>{work}</Work></Task>"
        )
    };
    let nobody = |uid: u32| {
        format!(
            "<Assignment><UID>{uid}</UID><TaskUID>{uid}</TaskUID><ResourceUID>-65535</ResourceUID>\
             <Units>1</Units><Work>PT8H0M0S</Work></Assignment>"
        )
    };
    let xml = format!(
        "<Project xmlns=\"http://schemas.microsoft.com/project\"><StartDate>2026-01-05T08:00:00</StartDate>\
         <Tasks>{}{}</Tasks><Assignments>{}{}</Assignments></Project>",
        task(1, "PT0H0M0S"), task(2, "PT8H0M0S"), nobody(1), nobody(2)
    );
    let p = from_xml(&xml).unwrap().project;
    assert_eq!((p.tasks[0].unassigned_work, p.tasks[1].unassigned_work), (0, 480));
}

/// Costs, progress and baselines in the shape Microsoft Project saves them: every calculated
/// field present, rates repeated per table, baselines without work, and work spread by day.
const TRACKED: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Project xmlns="http://schemas.microsoft.com/project">
<SaveVersion>14</SaveVersion><Title>Tracked</Title><ScheduleFromStart>1</ScheduleFromStart>
<StartDate>2026-01-05T08:00:00</StartDate><FinishDate>2026-01-07T17:00:00</FinishDate>
<CurrencySymbol>$</CurrencySymbol><CalendarUID>1</CalendarUID><MinutesPerDay>480</MinutesPerDay>
<MinutesPerWeek>2400</MinutesPerWeek><DaysPerMonth>20</DaysPerMonth>
<StatusDate>2026-01-05T17:00:00</StatusDate>
<Tasks>
<Task><UID>0</UID><ID>0</ID><Name>Tracked</Name><OutlineLevel>0</OutlineLevel><Summary>1</Summary></Task>
<Task><UID>1</UID><ID>1</ID><Name>Pour foundations</Name><Type>0</Type><IsNull>0</IsNull>
<OutlineLevel>1</OutlineLevel><Start>2026-01-05T08:00:00</Start><Finish>2026-01-07T17:00:00</Finish>
<Duration>PT24H0M0S</Duration><DurationFormat>7</DurationFormat><Work>PT24H0M0S</Work>
<Stop>2026-01-05T15:00:00</Stop><Resume>2026-01-05T15:00:00</Resume>
<FixedCost>30000</FixedCost><FixedCostAccrual>2</FixedCostAccrual>
<PercentComplete>25</PercentComplete><PercentWorkComplete>25</PercentWorkComplete>
<Cost>1211000</Cost><ActualStart>2026-01-05T08:00:00</ActualStart>
<ActualDuration>PT6H0M0S</ActualDuration><ActualCost>304250</ActualCost><ActualWork>PT6H0M0S</ActualWork>
<RemainingDuration>PT18H0M0S</RemainingDuration><RemainingCost>906750</RemainingCost>
<RemainingWork>PT18H0M0S</RemainingWork><ACWP>304250.00</ACWP><ConstraintType>0</ConstraintType>
<Baseline><Number>0</Number><Start>2026-01-05T08:00:00</Start><Finish>2026-01-06T17:00:00</Finish>
<Duration>PT16H0M0S</Duration><Work>PT16H0M0S</Work><Cost>1020000</Cost></Baseline>
<Baseline><Number>1</Number><Start>2026-01-05T08:00:00</Start><Finish>2026-01-07T17:00:00</Finish>
<Duration>PT24H0M0S</Duration></Baseline>
<TimephasedData><Type>11</Type><UID>1</UID><Start>2026-01-05T08:00:00</Start>
<Finish>2026-01-05T08:01:00</Finish><Unit>0</Unit><Value>25</Value></TimephasedData>
</Task>
</Tasks>
<Resources>
<Resource><UID>0</UID><ID>0</ID><Type>1</Type><IsNull>0</IsNull></Resource>
<Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type><IsNull>0</IsNull><Initials>C</Initials>
<MaxUnits>1.00</MaxUnits><AccrueAt>3</AccrueAt><StandardRate>160</StandardRate>
<StandardRateFormat>2</StandardRateFormat><Cost>396000</Cost><OvertimeRate>240</OvertimeRate>
<OvertimeRateFormat>2</OvertimeRateFormat><CostPerUse>0</CostPerUse><IsCostResource>0</IsCostResource>
<Rates>
<Rate><RatesFrom>1984-01-01T00:00:00</RatesFrom><RatesTo>2026-01-07T00:00:00</RatesTo><RateTable>0</RateTable>
<StandardRate>160</StandardRate><StandardRateFormat>2</StandardRateFormat><OvertimeRate>240</OvertimeRate>
<OvertimeRateFormat>2</OvertimeRateFormat><CostPerUse>0</CostPerUse></Rate>
<Rate><RatesFrom>2026-01-07T00:00:00</RatesFrom><RatesTo>2149-12-31T23:59:06</RatesTo><RateTable>0</RateTable>
<StandardRate>175</StandardRate><StandardRateFormat>2</StandardRateFormat><OvertimeRate>262.5</OvertimeRate>
<OvertimeRateFormat>2</OvertimeRateFormat><CostPerUse>0</CostPerUse></Rate>
<Rate><RatesFrom>1984-01-01T00:00:00</RatesFrom><RatesTo>2149-12-31T23:59:06</RatesTo><RateTable>1</RateTable>
<StandardRate>90</StandardRate><StandardRateFormat>2</StandardRateFormat><OvertimeRate>135</OvertimeRate>
<OvertimeRateFormat>2</OvertimeRateFormat><CostPerUse>0</CostPerUse></Rate>
</Rates></Resource>
<Resource><UID>2</UID><ID>2</ID><Name>Concrete</Name><Type>0</Type><IsNull>0</IsNull>
<MaterialLabel>m3</MaterialLabel><AccrueAt>3</AccrueAt><StandardRate>140</StandardRate>
<StandardRateFormat>8</StandardRateFormat><OvertimeRateFormat>8</OvertimeRateFormat>
<CostPerUse>12000</CostPerUse><IsCostResource>0</IsCostResource></Resource>
<Resource><UID>3</UID><ID>3</ID><Name>Permit fees</Name><Type>0</Type><IsNull>0</IsNull>
<AccrueAt>3</AccrueAt><IsCostResource>1</IsCostResource></Resource>
</Resources>
<Assignments>
<Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID>
<PercentWorkComplete>25</PercentWorkComplete><ActualCost>96000</ActualCost>
<ActualStart>2026-01-05T08:00:00</ActualStart><ActualWork>PT6H0M0S</ActualWork><Cost>396000</Cost>
<CostRateTable>0</CostRateTable><Finish>2026-01-07T17:00:00</Finish><OvertimeWork>PT0H0M0S</OvertimeWork>
<RegularWork>PT24H0M0S</RegularWork><RemainingCost>300000</RemainingCost>
<RemainingWork>PT18H0M0S</RemainingWork><Start>2026-01-05T08:00:00</Start><Units>1</Units>
<Work>PT24H0M0S</Work>
<Baseline><Number>0</Number><Start>2026-01-05T08:00:00</Start><Finish>2026-01-06T17:00:00</Finish>
<Work>PT16H0M0S</Work><Cost>256000</Cost></Baseline>
<TimephasedData><Type>2</Type><UID>1</UID><Start>2026-01-05T08:00:00</Start>
<Finish>2026-01-05T15:00:00</Finish><Unit>1</Unit><Value>PT6H0M0S</Value></TimephasedData>
</Assignment>
<Assignment><UID>2</UID><TaskUID>1</TaskUID><ResourceUID>2</ResourceUID>
<PercentWorkComplete>25</PercentWorkComplete><ActualCost>159000</ActualCost>
<ActualWork>PT10H30M0S</ActualWork><Cost>600000</Cost><FixedMaterial>1</FixedMaterial>
<RegularWork>PT42H0M0S</RegularWork><RemainingCost>441000</RemainingCost>
<RemainingWork>PT31H30M0S</RemainingWork><Units>42</Units><Work>PT42H0M0S</Work>
<Baseline><Number>0</Number><Start>2026-01-05T08:00:00</Start><Finish>2026-01-06T17:00:00</Finish>
<Work>PT42H0M0S</Work><Cost>600000</Cost></Baseline>
</Assignment>
<Assignment><UID>3</UID><TaskUID>1</TaskUID><ResourceUID>3</ResourceUID>
<ActualCost>46250</ActualCost><Cost>185000</Cost><RemainingCost>138750</RemainingCost>
<Work>PT0H0M0S</Work>
<Baseline><Number>0</Number><Start>2026-01-05T08:00:00</Start><Finish>2026-01-06T17:00:00</Finish>
<Cost>164000</Cost></Baseline>
</Assignment>
</Assignments>
</Project>"#;

#[test]
fn reads_costs_progress_and_baselines_as_microsoft_project_saves_them() {
    let mut p = from_xml(TRACKED).unwrap().project;
    schedule(&mut p).unwrap();
    let (t, c) = (&p.tasks[0], &p.tasks[0].calc);
    assert_eq!((c.start, c.finish), (at("01-05 08:00"), at("01-07 17:00")));
    // Two days at 160 an hour and one at 175; 42 m3 at 140 plus 120 per use; a fee; a fixed cost.
    let cost = |uid: Uid| p.assignments.iter().find(|a| a.uid == uid).unwrap().cost;
    assert_eq!((cost(1), cost(2), cost(3)), (3960.0, 6000.0, 1850.0));
    assert_eq!((c.fixed_cost, t.fixed_cost_accrual), (300.0, resource::Accrual::End));
    assert_eq!(c.cost, 12110.0);
    // A quarter done: a quarter of the crew and the fee, the charge per use in full, and nothing of
    // a fixed cost that falls due at the end.
    assert_eq!(c.actual_cost, 990.0 + (120.0 + 1470.0) + 462.5);
    assert_eq!(c.remaining_cost, 12110.0 - 3042.5);
    assert_eq!((c.work, c.actual_work, c.remaining_work), (1440, 360, 1080));
    assert_eq!((c.actual_duration, c.remaining_duration), (360, 1080));
    assert_eq!((t.percent_complete, t.actual_start), (25.0, Some(at("01-05 08:00"))));
    let (b0, b1) = (t.baseline(0).unwrap(), t.baseline(1).unwrap());
    assert_eq!((b0.finish, b0.duration, b0.work, b0.cost), (at("01-06 17:00"), 960, 960, 10200.0));
    assert_eq!((b1.finish, b1.duration, b1.work, b1.cost), (at("01-07 17:00"), 1440, 0, 0.0));
    assert_eq!((c.finish_variance, c.duration_variance, c.work_variance), (480, 480, 480));
    assert_eq!(c.cost_variance, 1910.0);
    let base = |uid: Uid| p.assignments.iter().find(|a| a.uid == uid).unwrap().baselines[0];
    assert_eq!((base(1).work, base(1).cost), (960, 2560.0));
    // For a material the work field holds the quantity, not time.
    assert_eq!((base(2).work, base(2).cost, base(3).cost), (0, 6000.0, 1640.0));
    assert_eq!(p.resources[0].rate_tables[1][0].standard, 90.0);
    assert_eq!(p.properties.status_date, Some(at("01-05 17:00")));
}

/// Schedules an imported plan and gives every note about it, as opening the file does.
fn opened(xml: &str) -> (Project, Vec<String>) {
    let Imported { mut project, mut notes, stated } = from_xml(xml).unwrap();
    schedule(&mut project).unwrap();
    notes.extend(recalculated_notes(&project, &stated));
    (project, notes)
}

/// Work listed by the day, as Microsoft Project writes it: `(type, from, to, hours)`.
fn by_day(periods: &[(u32, &str, &str, u32)]) -> String {
    let period = |(kind, from, to, hours): &(u32, &str, &str, u32)| {
        format!(
            "<TimephasedData><Type>{kind}</Type><UID>1</UID><Start>2026-{from}:00</Start>\
             <Finish>2026-{to}:00</Finish><Unit>1</Unit><Value>PT{hours}H0M0S</Value></TimephasedData>"
        )
    };
    periods.iter().map(period).collect()
}

/// Microsoft Project spreads a few seconds of "work" over the days of a cost: what is left of a day is less than half a
/// minute of it, which was taken for a break in the task.
#[test]
fn the_seconds_of_a_cost_are_no_break() {
    let days = by_day(&[
        (2, "01-05T08:00", "01-06T08:00", 0),
        (2, "01-06T08:00", "01-06T15:48", 0),
        (1, "01-06T15:48", "01-07T08:00", 0),
        (1, "01-07T08:00", "01-07T17:00", 0),
    ]);
    let read = |days: &str| {
        let xml = format!(
            r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<Tasks><Task><UID>1</UID><ID>1</ID><Name>Permit</Name><OutlineLevel>1</OutlineLevel><PercentComplete>62</PercentComplete>
<ActualStart>2026-01-05T08:00:00</ActualStart><Start>2026-01-05T08:00:00</Start><Finish>2026-01-07T17:00:00</Finish>
<Duration>PT24H0M0S</Duration></Task></Tasks>
<Resources><Resource><UID>1</UID><ID>1</ID><Name>Fee</Name><Type>2</Type></Resource></Resources>
<Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Cost>64000</Cost>
<Work>PT0H2M18S</Work>{days}</Assignment></Assignments></Project>"#
        );
        opened(&xml).0
    };
    for (first, second) in [("46.08", "6.91"), ("0.3", "46.08")] {
        let mut parts = days.split("PT0H0M0S");
        let mut listed = parts.next().unwrap().to_owned();
        for (seconds, rest) in [first, "39.17", second, "46.08"].iter().zip(parts) {
            listed += &format!("PT0H0M{seconds}S{rest}");
        }
        let p = read(&listed);
        assert!(p.tasks[0].splits.is_empty(), "{:?}", p.tasks[0].splits);
        assert_eq!((p.tasks[0].calc.start, p.tasks[0].calc.finish), (at("01-05 08:00"), at("01-07 17:00")));
    }
}

#[test]
fn says_what_it_could_not_keep() {
    let xml = format!(
        r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<ExtendedAttributes>
<ExtendedAttribute><FieldID>188743731</FieldID><FieldName>Text1</FieldName><Alias>Trade</Alias></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743767</FieldID><FieldName>Number1</FieldName></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743752</FieldID><FieldName>Flag1</FieldName><Alias>Unused</Alias></ExtendedAttribute>
</ExtendedAttributes>
<Tasks>
<Task><UID>1</UID><ID>1</ID><Name>Dig</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-05T08:00:00</Start><Finish>2026-01-06T17:00:00</Finish><Duration>PT16H0M0S</Duration>
<ExtendedAttribute><FieldID>188743731</FieldID><Value>Groundworks</Value></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743767</FieldID><Value>3</Value></ExtendedAttribute>
<OutlineCode><FieldID>188744096</FieldID><ValueID>2</ValueID></OutlineCode></Task>
<Task><UID>2</UID><ID>2</ID><Name>Pour</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-07T08:00:00</Start><Finish>2026-01-12T17:00:00</Finish><Duration>PT16H0M0S</Duration>
<PredecessorLink><PredecessorUID>1</PredecessorUID><Type>1</Type></PredecessorLink></Task>
<Task><UID>3</UID><ID>3</ID><Name>Cure</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-06T08:00:00</Start><Finish>2026-01-06T17:00:00</Finish><Duration>PT8H0M0S</Duration></Task>
<Task><UID>4</UID><ID>4</ID><Name>Inspect</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-09T08:00:00</Start><Finish>2026-01-13T17:00:00</Finish><Duration>PT24H0M0S</Duration>
<ConstraintType>4</ConstraintType><ConstraintDate>2026-01-09T08:00:00</ConstraintDate></Task>
<Task><UID>5</UID><ID>5</ID><Name>Annex</Name><OutlineLevel>1</OutlineLevel><Duration>PT8H0M0S</Duration>
<IsSubproject>1</IsSubproject></Task>
</Tasks>
<Resources>
<Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type><MaxUnits>1</MaxUnits>
<AvailabilityPeriods>
<AvailabilityPeriod><AvailableFrom>2026-01-01T00:00:00</AvailableFrom><AvailableTo>2026-01-31T23:59:00</AvailableTo><AvailableUnits>1</AvailableUnits></AvailabilityPeriod>
<AvailabilityPeriod><AvailableFrom>2026-02-01T00:00:00</AvailableFrom><AvailableTo>2026-12-31T23:59:00</AvailableTo><AvailableUnits>2</AvailableUnits></AvailabilityPeriod>
</AvailabilityPeriods></Resource>
<Resource><UID>2</UID><ID>2</ID><Name>Reserve</Name><Type>1</Type><IsBudget>1</IsBudget></Resource>
</Resources>
<Assignments>
<Assignment><UID>1</UID><TaskUID>2</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units>
<Work>PT16H0M0S</Work><WorkContour>1</WorkContour>{pour}</Assignment>
<Assignment><UID>2</UID><TaskUID>4</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units>
<Work>PT24H0M0S</Work><Delay>4800</Delay>{inspect}</Assignment>
</Assignments></Project>"#,
        // Wednesday, then nothing on Thursday and Friday, then Monday.
        pour = by_day(&[
            (1, "01-07T08:00", "01-08T08:00", 8),
            (1, "01-08T08:00", "01-10T08:00", 0),
            (1, "01-10T08:00", "01-12T08:00", 0),
            (1, "01-12T08:00", "01-12T17:00", 8),
        ]),
        // Friday, nothing over the weekend, Monday and Tuesday: one piece.
        inspect = by_day(&[
            (1, "01-09T08:00", "01-10T08:00", 8),
            (1, "01-10T08:00", "01-12T08:00", 0),
            (1, "01-12T08:00", "01-13T08:00", 8),
            (1, "01-13T08:00", "01-13T17:00", 8),
        ]),
    );
    let (p, notes) = opened(&xml);
    // Pouring stops for Thursday and Friday, as in the file; the weekend splits nothing.
    assert_eq!(p.tasks[1].splits, [Split::new(480, 960)]);
    assert_eq!(p.tasks[1].calc.finish, at("01-12 17:00"));
    assert!(p.tasks[3].splits.is_empty());
    // The work contour with a name is kept: 1 is back loaded.
    assert_eq!(p.assignments[0].contour, Contour::BackLoaded);
    // The custom fields are kept, with the names the file gives them.
    let dig: Vec<String> = p.tasks[0].custom.iter().map(|(k, v)| format!("{k} {v:?}")).collect();
    assert_eq!(dig, ["text1 Text(\"Groundworks\")", "number1 Number(3.0)"]);
    let names: Vec<String> = p.properties.custom_fields.iter().map(|f| format!("{} {}", f.key, f.name)).collect();
    assert_eq!(names, ["text1 Trade", "flag1 Unused"]);
    assert_eq!(
        notes,
        [
            "Outline codes are not kept (1 value).",
            "Inserted projects are not opened. This one came in as an ordinary task: 'Annex'.",
            "1 resource's availability changes over time in the file. Here a resource has one maximum \
             for the whole plan: 'Crew'.",
            "Budget resources are not kept apart. This one came in as an ordinary resource: 'Reserve'.",
            "2 tasks start or finish at another time here than in the file: 'Cure', 'Inspect'.",
        ]
    );
}

#[test]
fn a_stop_is_a_split_only_if_work_could_have_gone_on() {
    let day = |n: u32| {
        format!(
            "<WeekDay><DayType>{n}</DayType><DayWorking>1</DayWorking><WorkingTimes>\
             <WorkingTime><FromTime>08:00:00</FromTime><ToTime>12:00:00</ToTime></WorkingTime>\
             <WorkingTime><FromTime>13:00:00</FromTime><ToTime>17:00:00</ToTime></WorkingTime>\
             </WorkingTimes></WeekDay>"
        )
    };
    // Both tasks stopped on Monday evening and go on on Wednesday morning.
    let task = |uid: u32, name: &str| {
        format!(
            "<Task><UID>{uid}</UID><ID>{uid}</ID><Name>{name}</Name><OutlineLevel>1</OutlineLevel>\
             <Start>2026-01-05T08:00:00</Start><Finish>2026-01-07T17:00:00</Finish>\
             <Duration>PT16H0M0S</Duration><Stop>2026-01-05T17:00:00</Stop>\
             <Resume>2026-01-07T08:00:00</Resume><PercentComplete>50</PercentComplete>\
             <ActualStart>2026-01-05T08:00:00</ActualStart></Task>"
        )
    };
    let xml = format!(
        r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<CalendarUID>1</CalendarUID>
<Calendars>
<Calendar><UID>1</UID><Name>Standard</Name><IsBaseCalendar>1</IsBaseCalendar><BaseCalendarUID>-1</BaseCalendarUID>
<WeekDays><WeekDay><DayType>1</DayType><DayWorking>0</DayWorking></WeekDay>{week}
<WeekDay><DayType>7</DayType><DayWorking>0</DayWorking></WeekDay></WeekDays></Calendar>
<Calendar><UID>2</UID><Name>Painter</Name><IsBaseCalendar>0</IsBaseCalendar><BaseCalendarUID>1</BaseCalendarUID>
<WeekDays><WeekDay><DayType>0</DayType><DayWorking>0</DayWorking><TimePeriod>
<FromDate>2026-01-06T00:00:00</FromDate><ToDate>2026-01-06T23:59:00</ToDate></TimePeriod></WeekDay></WeekDays></Calendar>
</Calendars>
<Tasks>{paint}{sand}</Tasks>
<Resources><Resource><UID>1</UID><ID>1</ID><Name>Painter</Name><Type>1</Type><CalendarUID>2</CalendarUID></Resource></Resources>
<Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units>
<Work>PT16H0M0S</Work></Assignment></Assignments></Project>"#,
        week = (2..=6).map(day).collect::<String>(),
        paint = task(1, "Paint"),
        sand = task(2, "Sand"),
    );
    let (p, notes) = opened(&xml);
    // The painter is away on Tuesday, so painting only waited for them. Sanding could have gone
    // on, so it is split: both finish when the file says.
    assert!(p.tasks[0].splits.is_empty());
    assert_eq!(p.tasks[1].splits, [Split::new(480, 480)]);
    assert_eq!((p.tasks[0].calc.finish, p.tasks[1].calc.finish), (at("01-07 17:00"), at("01-07 17:00")));
    assert_eq!(notes, [] as [&str; 0]);
}

/// The two shapes Microsoft Project saved for a task whose work does not run in one piece.
#[test]
fn reads_a_split_as_microsoft_project_saves_it() {
    let file = |finish: &str, resume: &str, work: &[(u32, &str, &str, u32)]| {
        format!(
            r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<Tasks><Task><UID>1</UID><ID>1</ID><Name>Lay bricks</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-05T08:00:00</Start><Finish>2026-{finish}:00</Finish><Duration>PT32H0M0S</Duration>
<Stop>2026-01-13T17:00:00</Stop><Resume>2026-{resume}:00</Resume><PercentComplete>50</PercentComplete>
<ActualStart>2026-01-05T08:00:00</ActualStart></Task></Tasks>
<Resources><Resource><UID>1</UID><ID>1</ID><Name>Mason</Name><Type>1</Type></Resource></Resources>
<Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID>
<ActualStart>2026-01-05T08:00:00</ActualStart><ActualWork>PT16H0M0S</ActualWork>
<Finish>2026-{finish}:00</Finish><RemainingWork>PT16H0M0S</RemainingWork>
<Stop>2026-01-13T17:00:00</Stop><Resume>2026-{resume}:00</Resume>
<Start>2026-01-05T08:00:00</Start><Units>1</Units><Work>PT32H0M0S</Work><WorkContour>0</WorkContour>
<Delay>0</Delay>{}</Assignment></Assignments></Project>"#,
            by_day(work)
        )
    };
    let done = [
        (2, "01-05T08:00", "01-12T08:00", 0),
        (2, "01-12T08:00", "01-13T08:00", 8),
        (2, "01-13T08:00", "01-13T17:00", 8),
    ];
    let late = ["1 task has begun in the file, but with no work until a later day. Here such a task \
                 begins with its first work: 'Lay bricks'."];
    let parts = |p: &Project| -> Vec<(NaiveDateTime, NaiveDateTime)> {
        p.tasks[0].parts().iter().map(|x| (x.start, x.finish)).collect()
    };
    // Started on the 5th, but the first work is a week later and the rest follows at once.
    let rest = [(1, "01-14T08:00", "01-15T08:00", 8), (1, "01-15T08:00", "01-15T17:00", 8)];
    let (p, notes) = opened(&file("01-15T17:00", "01-14T08:00", &[&done[..], &rest[..]].concat()));
    assert_eq!(notes, late);
    assert_eq!(parts(&p), [(at("01-12 08:00"), at("01-15 17:00"))]);
    // The same, with the rest moved a week further on by Update Project: two days of work, five
    // working days without, two days of work.
    let rest = [(1, "01-21T08:00", "01-22T08:00", 8), (1, "01-22T08:00", "01-22T17:00", 8)];
    let (p, notes) = opened(&file("01-22T17:00", "01-21T08:00", &[&done[..], &rest[..]].concat()));
    assert_eq!(notes, late);
    assert_eq!(p.tasks[0].splits, [Split::new(960, 2400)]);
    assert_eq!(
        parts(&p),
        [(at("01-12 08:00"), at("01-13 17:00")), (at("01-21 08:00"), at("01-22 17:00"))]
    );
}

#[test]
fn reads_the_split_microsoft_project_makes_when_it_levels() {
    // A week of work that Microsoft Project's own leveling split around two days of an urgent
    // task, then marked done through the second day: it calls the work "Contoured", lists the
    // break and the weekend as stretches without work, and gives the next morning as Resume.
    let file = |days: &[(u32, &str, &str, u32)]| {
        format!(
            r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<Tasks><Task><UID>1</UID><ID>1</ID><Name>Long job</Name><OutlineLevel>1</OutlineLevel>
<Start>2026-01-05T08:00:00</Start><Finish>2026-01-13T17:00:00</Finish><Duration>PT40H0M0S</Duration>
<Stop>2026-01-06T17:00:00</Stop><Resume>2026-01-07T08:00:00</Resume><ResumeValid>0</ResumeValid>
<PercentComplete>40</PercentComplete><ActualStart>2026-01-05T08:00:00</ActualStart></Task></Tasks>
<Resources><Resource><UID>1</UID><ID>1</ID><Name>Ana</Name><Type>1</Type></Resource></Resources>
<Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID>
<ActualStart>2026-01-05T08:00:00</ActualStart><ActualWork>PT16H0M0S</ActualWork>
<Finish>2026-01-13T17:00:00</Finish><RemainingWork>PT24H0M0S</RemainingWork>
<Start>2026-01-05T08:00:00</Start><Stop>2026-01-06T17:00:00</Stop><Resume>2026-01-07T08:00:00</Resume>
<Units>1</Units><Work>PT40H0M0S</Work><WorkContour>8</WorkContour>{}</Assignment></Assignments></Project>"#,
            by_day(days)
        )
    };
    let (p, notes) = opened(&file(&[
        (2, "01-05T08:00", "01-06T08:00", 8),
        (2, "01-06T08:00", "01-06T17:00", 8),
        (1, "01-07T08:00", "01-09T08:00", 0),
        (1, "01-09T08:00", "01-10T08:00", 8),
        (1, "01-10T08:00", "01-12T08:00", 0),
        (1, "01-12T08:00", "01-13T08:00", 8),
        (1, "01-13T08:00", "01-13T17:00", 8),
    ]));
    // Work at one pace with a break in it is a split, not a work contour.
    assert_eq!(notes, [] as [&str; 0]);
    assert_eq!(p.tasks[0].splits, [Split::new(960, 960)]);
    assert_eq!((p.tasks[0].percent_complete, p.tasks[0].calc.finish), (40.0, at("01-13 17:00")));

    // The same contour with days of different weight is one: said, and spread evenly here, which
    // ends the task earlier than the file does.
    let (p, notes) = opened(&file(&[
        (2, "01-05T08:00", "01-06T08:00", 8),
        (2, "01-06T08:00", "01-06T17:00", 8),
        (1, "01-07T08:00", "01-08T08:00", 2),
        (1, "01-08T08:00", "01-09T08:00", 4),
        (1, "01-09T08:00", "01-10T08:00", 6),
        (1, "01-10T08:00", "01-12T08:00", 0),
        (1, "01-12T08:00", "01-13T08:00", 6),
        (1, "01-13T08:00", "01-13T17:00", 6),
    ]));
    assert_eq!(
        notes,
        [
            "1 assignment spreads its work unevenly over the task (a work contour). Here work is spread \
             evenly: 'Long job (Ana)'.",
            "1 task starts or finishes at another time here than in the file: 'Long job'.",
        ]
    );
    assert!(p.tasks[0].splits.is_empty());
}

/// A plan with split tasks of every sort.
fn split_plan() -> Project {
    let mut p = Project::new("Splits", day("01-05"));
    let task = |p: &mut Project, name: &str, minutes: i64, splits: &[(i64, i64)]| {
        let uid = p.alloc_uid();
        let mut t = Task::new(uid, name, Duration::working(minutes));
        t.splits = splits.iter().map(|&(after, gap)| Split::new(after, gap)).collect();
        p.tasks.push(t);
        uid
    };
    // Nobody on it; two breaks, the first in the middle of a day.
    task(&mut p, "Survey", 5 * 480, &[(240, 480), (3 * 480, 2 * 480)]);
    // Two people on it, one of them half the time.
    let wall = task(&mut p, "Build wall", 4 * 480, &[(480, 3 * 480)]);
    // Half done, stopped where the done work ends.
    let paint = task(&mut p, "Paint", 4 * 480, &[(2 * 480, 480)]);
    // Stopped later than the work has got to, and work nobody has been given yet.
    let wire = task(&mut p, "Wire", 6 * 480, &[(4 * 480, 5 * 480)]);
    // In days of the clock.
    let cure = task(&mut p, "Cure", 0, &[(1440, 2 * 1440)]);
    // Finished.
    let clear = task(&mut p, "Clear site", 2 * 480, &[(480, 480)]);
    task(&mut p, "In one piece", 3 * 480, &[]);
    let index = |p: &Project, uid: Uid| p.index_of(uid).unwrap();
    let i = index(&p, cure);
    p.tasks[i].duration = Duration::elapsed(4 * 1440);
    let (ana, ben, sand) = (p.alloc_uid(), p.alloc_uid(), p.alloc_uid());
    p.resources.push(Resource::work(ana, "Ana", 40.0));
    p.resources.push(Resource::work(ben, "Ben", 30.0));
    p.resources.push(Resource::new(sand, "Sand", ResourceKind::Material));
    for (task, who, units, work) in
        [(wall, ana, 1.0, 4 * 480), (wall, ben, 0.5, 2 * 480), (wall, sand, 3.0, 0), (paint, ana, 1.0, 1000)]
    {
        let id = p.alloc_uid();
        let mut a = Assignment::new(id, task, who, units);
        a.work = work;
        p.assignments.push(a);
    }
    let i = index(&p, paint);
    p.tasks[i].actual_start = Some(at("01-05 08:00"));
    p.tasks[i].percent_complete = 50.0;
    let i = index(&p, wire);
    p.tasks[i].actual_start = Some(at("01-06 08:00"));
    p.tasks[i].percent_complete = 25.0;
    p.tasks[i].unassigned_work = 6 * 480;
    let i = index(&p, clear);
    p.tasks[i].actual_start = Some(at("01-05 08:00"));
    p.tasks[i].actual_finish = Some(at("01-07 17:00"));
    p.tasks[i].percent_complete = 100.0;
    schedule(&mut p).unwrap();
    p
}

#[test]
fn split_tasks_survive_the_round_trip() {
    let p = split_plan();
    assert_eq!(p.tasks.iter().filter(|t| t.calc.parts.len() > 1).count(), 6);
    let xml = to_xml(&p);
    let (q, notes) = opened(&xml);
    assert_eq!(notes, [] as [&str; 0]);
    for (a, b) in p.tasks.iter().zip(&q.tasks) {
        assert_eq!(a.splits, b.splits, "{}", a.name);
        assert_eq!(a.duration, b.duration, "{}", a.name);
        assert_eq!(a.parts(), b.parts(), "{}", a.name);
        assert_eq!((a.calc.work, a.unassigned_work), (b.calc.work, b.unassigned_work), "{}", a.name);
        assert_eq!((a.percent_complete, a.actual_start), (b.percent_complete, b.actual_start), "{}", a.name);
    }
    assert_eq!(p.assignments, q.assignments);
    // And once more gives the same file.
    assert_eq!(to_xml(&q), xml);
}

#[test]
fn a_task_in_days_of_the_clock_counts_its_breaks_as_microsoft_project_does() {
    // Four days of the clock, two days off after the first, and half of it done: a day, the
    // break, and one more day. Microsoft Project made 67% of such a task written as 50%.
    let mut p = Project::new("Cure", day("01-05"));
    let uid = p.alloc_uid();
    let mut t = Task::new(uid, "Cure", Duration::elapsed(4 * 1440));
    t.splits = vec![Split::new(1440, 2 * 1440)];
    t.actual_start = Some(at("01-05 08:00"));
    t.percent_complete = 50.0;
    p.tasks.push(t);
    schedule(&mut p).unwrap();
    assert_eq!(p.tasks[0].calc.finish, at("01-11 08:00"));

    let xml = to_xml(&p);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let task = doc.descendants().find(|n| n.has_tag_name("Task") && is_named(n, "Name", "Cure")).unwrap();
    let text = |tag: &str| task.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap_or("");
    assert_eq!((text("Duration"), text("ActualDuration"), text("RemainingDuration")), ("PT144H0M0S", "PT96H0M0S", "PT48H0M0S"));
    assert_eq!((text("PercentComplete"), text("PercentWorkComplete")), ("67", "50"));
    assert_eq!((text("Stop"), text("Resume")), ("2026-01-09T08:00:00", "2026-01-09T08:00:00"));

    let (q, notes) = opened(&xml);
    assert_eq!(notes, [] as [&str; 0]);
    assert_eq!((q.tasks[0].duration, &q.tasks[0].splits), (p.tasks[0].duration, &p.tasks[0].splits));
    assert_eq!(q.tasks[0].percent_complete, 50.0);
    assert_eq!(q.tasks[0].parts(), p.tasks[0].parts());
    assert_eq!(to_xml(&q), xml);
}

#[test]
fn a_split_is_written_the_way_microsoft_project_lists_work() {
    let p = split_plan();
    let xml = to_xml(&p);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let text = |n: &roxmltree::Node, tag: &str| -> String {
        n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).unwrap_or("").to_string()
    };
    let task = |name: &str| doc.descendants().find(|n| n.has_tag_name("Task") && is_named(n, "Name", name)).unwrap();
    let periods = |assignment: &roxmltree::Node| -> Vec<String> {
        assignment
            .children()
            .filter(|c| c.has_tag_name("TimephasedData"))
            .map(|d| {
                assert_eq!((text(&d, "UID"), text(&d, "Unit")), (text(assignment, "UID"), "1".to_string()));
                format!("{} {} > {} {}", text(&d, "Type"), &text(&d, "Start")[5..16], &text(&d, "Finish")[5..16], text(&d, "Value"))
            })
            .collect()
    };
    let of = |name: &str| -> Vec<roxmltree::Node> {
        let uid = text(&task(name), "UID");
        doc.descendants().filter(|n| n.has_tag_name("Assignment") && text(n, "TaskUID") == uid).collect()
    };

    // The file says it was not edited outside Microsoft Project: only then does that program
    // leave the work that is done on the days listed here.
    let setting = doc.root_element().children().find(|c| c.has_tag_name("ProjectExternallyEdited"));
    assert_eq!(setting.and_then(|c| c.text()), Some("0"));

    // Half done and stopped there, as in a file Microsoft Project saved with such a task: the
    // work done up to the stop, the next working moment as the time to resume, and the wait
    // until the work goes on as the first stretch of the work that is left.
    let paint = task("Paint");
    assert_eq!(
        (text(&paint, "Stop"), text(&paint, "Resume"), text(&paint, "ResumeValid")),
        ("2026-01-06T17:00:00".into(), "2026-01-07T08:00:00".into(), "0".into())
    );
    let ana = &of("Paint")[0];
    assert_eq!((text(ana, "Stop"), text(ana, "Resume")), ("2026-01-06T17:00:00".into(), "2026-01-07T08:00:00".into()));
    assert_eq!(
        periods(ana),
        [
            "2 01-05T08:00 > 01-06T08:00 PT4H10M0S",
            "2 01-06T08:00 > 01-06T17:00 PT4H10M0S",
            "1 01-07T08:00 > 01-08T08:00 PT0H0M0S",
            "1 01-08T08:00 > 01-09T08:00 PT4H10M0S",
            "1 01-09T08:00 > 01-09T17:00 PT4H10M0S",
        ]
    );

    // Not begun: every day up to the next, and each break as a stretch without work, as in the
    // file Microsoft Project saved after its own leveling had split a task.
    let wall = of("Build wall");
    assert_eq!(wall.len(), 3);
    assert_eq!(
        periods(&wall[0]),
        [
            "1 01-05T08:00 > 01-06T08:00 PT8H0M0S",
            "1 01-06T08:00 > 01-09T08:00 PT0H0M0S",
            "1 01-09T08:00 > 01-10T08:00 PT8H0M0S",
            "1 01-10T08:00 > 01-12T08:00 PT0H0M0S",
            "1 01-12T08:00 > 01-13T08:00 PT8H0M0S",
            "1 01-13T08:00 > 01-13T17:00 PT8H0M0S",
        ]
    );
    assert_eq!(periods(&wall[1])[0], "1 01-05T08:00 > 01-06T08:00 PT4H0M0S");
    // It reads the days only of an assignment whose work contour is "Contoured".
    assert_eq!((text(&wall[0], "WorkContour"), text(&wall[1], "WorkContour")), ("8".into(), "8".into()));
    assert_eq!(text(ana, "WorkContour"), "8");
    // A length in days of the clock covers the break, as Microsoft Project counts it: one day,
    // two days off, three days.
    let cure = task("Cure");
    assert_eq!((text(&cure, "Duration"), text(&cure, "DurationFormat")), ("PT144H0M0S".into(), "8".into()));
    assert_eq!(text(&cure, "RemainingDuration"), "PT144H0M0S");
    assert_eq!(
        periods(&of("Cure")[0]),
        [
            "1 01-05T08:00 > 01-06T08:00 PT24H0M0S",
            "1 01-06T08:00 > 01-08T08:00 PT0H0M0S",
            "1 01-08T08:00 > 01-09T08:00 PT24H0M0S",
            "1 01-09T08:00 > 01-10T08:00 PT24H0M0S",
            "1 01-10T08:00 > 01-11T08:00 PT24H0M0S",
        ]
    );
    // The material has no days of its own.
    assert!(periods(&wall[2]).is_empty());
    assert_eq!(text(&wall[2], "WorkContour"), "");
    assert_eq!(text(&task("Build wall"), "Stop"), "");

    // Nobody on it: an entry as long as the task carries the days, and the task still has no work.
    let survey = of("Survey");
    assert_eq!((survey.len(), text(&survey[0], "ResourceUID"), text(&survey[0], "Work")), (1, "-65535".into(), "PT40H0M0S".into()));
    assert_eq!(text(&task("Survey"), "Work"), "PT0H0M0S");
    assert_eq!(
        periods(&survey[0])[..3],
        [
            "1 01-05T08:00 > 01-05T12:00 PT4H0M0S",
            "1 01-05T12:00 > 01-06T13:00 PT0H0M0S",
            "1 01-06T13:00 > 01-06T17:00 PT4H0M0S",
        ]
    );
    // The work has got to the middle of a part.
    let wire = task("Wire");
    assert_eq!((text(&wire, "Stop"), text(&wire, "Resume")), ("2026-01-07T12:00:00".into(), "2026-01-07T13:00:00".into()));
    // A task in one piece is written as before.
    assert!(of("In one piece").is_empty());
    assert_eq!(text(&task("In one piece"), "ResumeValid"), "0");
}

#[test]
fn a_file_that_is_kept_whole_gets_no_notes() {
    assert_eq!(opened(TRACKED).1, Vec::<String>::new());
    let many = (1..=5)
        .map(|n| format!("<Task><UID>{n}</UID><ID>{n}</ID><Name>T{n}</Name><OutlineLevel>1</OutlineLevel>\
             <Start>2026-01-09T08:00:00</Start><Duration>PT8H0M0S</Duration><Finish>2026-01-09T17:00:00</Finish></Task>"))
        .collect::<String>();
    let xml = format!(
        "<Project xmlns=\"http://schemas.microsoft.com/project\"><StartDate>2026-01-05T08:00:00</StartDate>\
         <Tasks>{many}</Tasks></Project>"
    );
    // A long list is cut short.
    assert_eq!(
        opened(&xml).1,
        ["5 tasks start or finish at another time here than in the file: 'T1', 'T2', 'T3' and 2 more."]
    );
}

/// Custom fields as Microsoft Project wrote them on 2026-12-22, with the extra lines it adds.
#[test]
fn reads_custom_fields_as_microsoft_project_saves_them() {
    let field = |id: u32, name: &str, more: &str| {
        format!(
            "<ExtendedAttribute><FieldID>{id}</FieldID><FieldName>{name}</FieldName>{more}\
             <Guid>079F5641-0CFE-F111-97F2-FC329251CC4B</Guid><SecondaryPID>255869028</SecondaryPID>\
             <SecondaryGuid>000039B7-8BBE-4CEB-82C4-FA8C0F404064</SecondaryGuid></ExtendedAttribute>"
        )
    };
    let value = |id: u32, value: &str| {
        format!("<ExtendedAttribute><FieldID>{id}</FieldID><Value>{value}</Value></ExtendedAttribute>")
    };
    let xml = format!(
        r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<OutlineCodes/><WBSMasks/>
<ExtendedAttributes>{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}</ExtendedAttributes>
<Tasks><Task><UID>1</UID><ID>1</ID><Name>Excavate</Name><OutlineLevel>1</OutlineLevel><Duration>PT8H0M0S</Duration>
<IsPublished>1</IsPublished><CommitmentType>0</CommitmentType>{}{}{}{}{}{}{}
<ExtendedAttribute><FieldID>188743783</FieldID><Value>PT16H0M0S</Value><DurationFormat>7</DurationFormat></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743955</FieldID><Value>PT80H0M0S</Value><DurationFormat>9</DurationFormat></ExtendedAttribute>
{}<Baseline><Number>0</Number><Start>2026-01-05T08:00:00</Start><Finish>2026-01-05T17:00:00</Finish></Baseline></Task></Tasks>
<Resources><Resource><UID>1</UID><ID>1</ID><Name>Concrete</Name><Type>0</Type><IsBudget>0</IsBudget>{}
<ExtendedAttribute><FieldID>205521403</FieldID><Value>1</Value></ExtendedAttribute>
<Rates/></Resource></Resources>
<Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units>{}
</Assignment></Assignments></Project>"#,
        field(188743731, "Text1", "<Alias>Trade</Alias>"),
        field(188743734, "Text2", ""),
        // Microsoft Project writes the fields in a formula by their numbers.
        field(188743767, "Number1", "<Alias>Risk score</Alias><Ltuid>6CAFAF5B-1601-F211-97F2-FC329251CC4B</Ltuid><Formula>[MSPJ188743786]/480</Formula>"),
        field(188743752, "Flag1", "<Alias>Client sign-off</Alias>"),
        field(188743786, "Cost1", "<Alias>Contingency</Alias>"),
        // One that reads a field there is no name for here, and one that cannot be read at all.
        field(188743768, "Number2", "<Alias>Lateness</Alias><Ltuid>6CAFAF5B-1601-F211-97F2-FC329251CC4B</Ltuid><Formula>[MSPJ188749999] + 1</Formula>"),
        field(188743769, "Number3", "<Ltuid>6CAFAF5B-1601-F211-97F2-FC329251CC4B</Ltuid><Formula>Frobnicate([Duration])</Formula>"),
        field(188743740, "Text4", "<Ltuid>6CAFAF5B-1601-F211-97F2-FC329251CC4B</Ltuid><Formula>IIf([Flag1], \"[Signed]\", [Name])</Formula><CalculationType>2</CalculationType>"),
        // Without the name of a table the formula is there, but switched off.
        field(188743770, "Number4", "<Formula>[Duration]*3</Formula>"),
        field(188743945, "Date1", "<Alias>Inspection booked</Alias>"),
        field(188743783, "Duration1", "<Alias>Float allowance</Alias>"),
        field(188743737, "Text3", "<Alias>Phase</Alias><ValueList><Value><ID>1</ID><Value>Shell</Value><Description>Walls and roof</Description></Value><Value><ID>2</ID><Value>Fit-out</Value></Value><Value><ID>3</ID><Value>shell</Value></Value></ValueList>"),
        field(188743746, "Text6", "<RestrictValues>0</RestrictValues><ValueList><Value><ID>1</ID><Value>A</Value></Value></ValueList>"),
        field(205520904, "Text1", "<Alias>Supplier</Alias>"),
        field(255869028, "Text1", "<Alias>Shift</Alias>"),
        value(188743731, "Groundworks"),
        value(188743734, " Needs dry weather "),
        value(188743752, "1"),
        value(188743767, "3.5"),
        value(188743786, "125050"),
        value(188743945, "2026-03-22T09:00:00"),
        value(188743737, "Shell"),
        // A value of Microsoft Project's own, under a number the file does not describe. The
        // resource has one too.
        value(188744339, "1"),
        value(205520904, "Northside Readymix"),
        value(255869028, "Night"),
    );
    let (p, notes) = opened(&xml);
    let shown = |values: &CustomValues| -> Vec<String> { values.iter().map(|(k, v)| format!("{k} {v:?}")).collect() };
    assert_eq!(
        shown(&p.tasks[0].custom),
        [
            "text1 Text(\"Groundworks\")",
            "text2 Text(\" Needs dry weather \")",
            "text3 Text(\"Shell\")",
            // The two the formulas of the file work out: the file said 3.5 for the second.
            "text4 Text(\"[Signed]\")",
            "number1 Number(2.605208333333333)",
            "cost1 Number(1250.5)",
            "date1 Date(2026-03-22T09:00:00)",
            "flag1 Flag(true)",
            "duration1 Duration(Duration { minutes: 960, elapsed: false, unit: Day, estimated: false })",
            "duration4 Duration(Duration { minutes: 4800, elapsed: false, unit: Week, estimated: false })",
        ]
    );
    assert_eq!(shown(&p.resources[0].custom), ["text1 Text(\"Northside Readymix\")"]);
    assert_eq!(p.field_name(FieldOwner::Task, "text1".parse().unwrap()), "Trade");
    assert_eq!(p.field_name(FieldOwner::Task, "text2".parse().unwrap()), "Text2");
    assert_eq!(p.field_name(FieldOwner::Resource, "text1".parse().unwrap()), "Supplier");
    assert_eq!(p.properties.custom_fields.len(), 11);
    let field = |key: &str| p.custom_field(FieldOwner::Task, key.parse().unwrap()).unwrap();
    // A formula is kept, with the name the field it reads has here.
    assert_eq!(field("number1").formula.as_deref(), Some("[Cost1]/480"));
    assert!(!field("number1").summary_formula);
    assert_eq!(field("text4").formula.as_deref(), Some("IIf([Flag1], \"[Signed]\", [Name])"));
    assert!(field("text4").summary_formula);
    assert_eq!(field("number2").formula, None);
    // So is a list, without the value it has twice.
    let list: Vec<String> = field("text3").list.iter().map(|i| format!("{:?} {}", i.value, i.description)).collect();
    assert_eq!(list, ["Text(\"Shell\") Walls and roof", "Text(\"Fit-out\") "]);
    assert!(!field("text3").allow_other);
    assert!(field("text6").allow_other);
    assert_eq!(
        notes,
        [
            "Some custom fields are of a kind that is not kept: 'Shift' (1 value).",
            "2 custom fields are worked out by a formula in the file that cannot be read here. Here \
             they keep the values the file has, if any: 'Lateness', 'Number3'.",
        ]
    );

    // Written again, the fields come back the same.
    // (Scheduled, because the file rounds what a formula gave.)
    let mut again = from_xml(&to_xml(&p)).unwrap().project;
    schedule(&mut again).unwrap();
    assert_eq!(again.tasks[0].custom, p.tasks[0].custom);
    assert_eq!(again.resources[0].custom, p.resources[0].custom);
    assert_eq!(again.properties.custom_fields, p.properties.custom_fields);
}

/// What Microsoft Project wrote on 2026-12-23 for a plan it had read from here: fields by their
/// numbers, without spaces, dates month first, and each list as a lookup table of its own.
#[test]
fn a_file_saved_by_microsoft_project_keeps_its_formulas_and_lists() {
    let field = |id: u32, name: &str, rest: &str| {
        format!("<ExtendedAttribute><FieldID>{id}</FieldID><FieldName>{name}</FieldName>{rest}</ExtendedAttribute>")
    };
    let line = |id: u32, kind: u32, value: &str, rest: &str| {
        format!("<Value><ValueID>{id}</ValueID><FieldGUID>1B2C3D4E-0000-4000-8000-0000000000{id:02}</FieldGUID><ParentValueID>0</ParentValueID><Type>{kind}</Type><IsCollapsed>0</IsCollapsed><Value>{value}</Value>{rest}<Color>0</Color></Value>")
    };
    let table = |n: u32, only: u32, lines: String| {
        format!("<OutlineCode><Guid>1B2C3D4E-0000-4000-8000-00000000000{n}</Guid><OnlyTableValuesAllowed>{only}</OnlyTableValuesAllowed><Values>{lines}</Values></OutlineCode>")
    };
    let xml = format!(
        r#"<?xml version="1.0"?><Project xmlns="http://schemas.microsoft.com/project">
        <StartDate>2026-01-05T08:00:00</StartDate>
        <OutlineCodes>{}{}{}{}</OutlineCodes>
        <ExtendedAttributes>{}{}{}{}{}{}{}</ExtendedAttributes>
        <Tasks><Task><UID>1</UID><ID>1</ID><Name>Dig</Name><Duration>PT16H0M0S</Duration><Cost>123400</Cost>
          <ExtendedAttribute><FieldID>188743731</FieldID><Value>South</Value><ValueGUID>1B2C3D4E-0000-4000-8000-000000000002</ValueGUID></ExtendedAttribute>
          <ExtendedAttribute><FieldID>188743783</FieldID><Value>PT-40H0M0S</Value><DurationFormat>21</DurationFormat></ExtendedAttribute>
        </Task></Tasks>
        <Resources><Resource><UID>1</UID><ID>1</ID><Name>Ana</Name><Type>1</Type></Resource></Resources></Project>"#,
        table(1, 0, line(1, 21, "North", "<Description>Beyond the river</Description>") + &line(2, 21, "South", "")),
        table(2, 1, line(3, 15, "1.00", "") + &line(4, 15, "2.50", "<Description>Two</Description>")),
        table(3, 1, line(5, 9, "125050.00", "")),
        table(4, 1, line(6, 4, "46104", "")),
        field(188743731, "Text1", "<Ltuid>1b2c3d4e-0000-4000-8000-000000000001</Ltuid>"),
        field(188743767, "Number1", "<Ltuid>1B2C3D4E-0000-4000-8000-000000000002</Ltuid>"),
        field(188743786, "Cost1", "<Ltuid>1B2C3D4E-0000-4000-8000-000000000003</Ltuid>"),
        field(188743945, "Date1", "<Alias>Visit</Alias><Ltuid>1B2C3D4E-0000-4000-8000-000000000004</Ltuid>"),
        field(188743734, "Text2", "<Formula>[MSPJ188743694]&amp;\" \"&amp;[MSPJ188744967]/480&amp;IIf([MSPJ188744966]&gt;#1/31/2026#,\"late\",\"\")</Formula>"),
        field(188743768, "Number2", "<Formula>[MSPJ188743685]*2+[MSPJ188743709]</Formula>"),
        field(205520904, "Text1", "<Formula>[MSPJ205520897]&amp;[MSPJ205521196]</Formula>"),
    );
    let (mut p, notes) = opened(&xml);
    assert_eq!(notes, ["The list of values of 'Visit' is not kept: only lists of texts, numbers and costs can be read."]);
    let field = |p: &Project, owner, key: &str| p.custom_field(owner, key.parse().unwrap()).unwrap().clone();
    let list = |p: &Project, key: &str| -> Vec<String> {
        field(p, FieldOwner::Task, key).list.iter().map(|i| format!("{:?} {}", i.value, i.description)).collect()
    };
    assert_eq!(list(&p, "text1"), ["Text(\"North\") Beyond the river", "Text(\"South\") "]);
    assert!(field(&p, FieldOwner::Task, "text1").allow_other);
    assert_eq!(list(&p, "number1"), ["Number(1.0) ", "Number(2.5) Two"]);
    assert!(!field(&p, FieldOwner::Task, "number1").allow_other);
    assert_eq!(list(&p, "cost1"), ["Number(1250.5) "]);
    // The fields of the formulas have their names again, and the date reads the same everywhere.
    assert_eq!(
        field(&p, FieldOwner::Task, "text2").formula.as_deref(),
        Some("[Name]&\" \"&[Duration]/480&IIf([Finish]>#2026-01-31#,\"late\",\"\")")
    );
    assert_eq!(field(&p, FieldOwner::Task, "number2").formula.as_deref(), Some("[Cost]*2+[Duration]"));
    assert_eq!(field(&p, FieldOwner::Resource, "text1").formula.as_deref(), Some("[Name]&[Type]"));
    schedule(&mut p).unwrap();
    let value = |key: &str| format!("{:?}", p.tasks[0].custom[&key.parse().unwrap()]);
    assert_eq!(value("text1"), "Text(\"South\")");
    assert_eq!(value("text2"), "Text(\"Dig 2\")");
    // It writes a duration below zero with the sign after the letters.
    assert!(value("duration1").contains("minutes: -2400"), "{}", value("duration1"));
    // (The cost is worked out here, and nobody is on the task.)
    assert_eq!(value("number2"), "Number(960.0)");
    // The kind of a resource is a number in a formula: 0 is work (which the file calls 1).
    assert_eq!(format!("{:?}", p.resources[0].custom[&"text1".parse().unwrap()]), "Text(\"Ana0\")");

    // Written from here, the lists are lookup tables too, each value says which line it is, and
    // the date is month first again.
    let out = to_xml(&p);
    for part in [
        "<Ltuid>4F50584C-0000-4000-8000-00000B400033</Ltuid>",
        "<OnlyTableValuesAllowed>0</OnlyTableValuesAllowed>",
        "<Type>21</Type>",
        "<Value>125050</Value>",
        "<ValueGUID>4F505856-0002-4000-8000-00000B400033</ValueGUID>",
        "#1/31/2026#",
    ] {
        assert!(out.contains(part), "{part} is missing");
    }
    assert!(out.find("<OutlineCodes>").unwrap() < out.find("<ExtendedAttributes>").unwrap());
    let mut again = from_xml(&out).unwrap().project;
    schedule(&mut again).unwrap();
    assert_eq!(again.properties.custom_fields, p.properties.custom_fields);
    assert_eq!(again.tasks[0].custom, p.tasks[0].custom);
}

#[test]
fn a_formula_is_written_with_the_names_every_plan_has() {
    let mut p = Project::new("P", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let key = |k: &str| k.parse().unwrap();
    p.properties.custom_fields = vec![
        CustomField::named(FieldOwner::Task, key("number1"), "Days"),
        CustomField {
            formula: Some("IIf([ days ] > 3, \"[Days] is big\", [Name])".into()),
            ..CustomField::named(FieldOwner::Task, key("text1"), "Size")
        },
    ];
    let xml = to_xml(&p);
    assert!(xml.contains("<Formula>IIf([Number1] &gt; 3, \"[Days] is big\", [Name])</Formula>"), "{xml}");
    let back = from_xml(&xml).unwrap().project;
    assert_eq!(back.custom_field(FieldOwner::Task, key("text1")).unwrap().formula.as_deref(), Some("IIf([Number1] > 3, \"[Days] is big\", [Name])"));
}

#[test]
fn a_roll_up_of_a_custom_field_goes_through_xml() {
    let mut p = Project::new("P", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let key = |k: &str| k.parse().unwrap();
    p.properties.custom_fields = vec![
        CustomField { rollup: Some(Rollup::Sum), ..CustomField::named(FieldOwner::Task, key("number1"), "Points") },
        CustomField { rollup: Some(Rollup::Minimum), ..CustomField::named(FieldOwner::Task, key("flag1"), "") },
        CustomField { rollup: Some(Rollup::CountLeaves), ..CustomField::named(FieldOwner::Task, key("cost2"), "") },
    ];
    let xml = to_xml(&p);
    // Microsoft Project's numbers: 3 is the sum, 1 the smallest (all, for a flag), 7 the count of tasks that are no summary.
    let tight: String = xml.split_whitespace().collect();
    for code in [3, 1, 7] {
        assert!(tight.contains(&format!("<RollupType>{code}</RollupType><CalculationType>1</CalculationType>")), "{code}: {xml}");
    }
    let back = from_xml(&xml).unwrap().project;
    let how = |k: &str| back.custom_field(FieldOwner::Task, key(k)).and_then(|f| f.rollup);
    assert_eq!([how("number1"), how("flag1"), how("cost2")], [Some(Rollup::Sum), Some(Rollup::Minimum), Some(Rollup::CountLeaves)]);
    // A way that does not fit the kind of field in a file is left out.
    let odd = xml.replace("<RollupType>1</RollupType>", "<RollupType>3</RollupType>");
    assert_eq!(from_xml(&odd).unwrap().project.custom_field(FieldOwner::Task, key("flag1")).and_then(|f| f.rollup), None);
}

#[test]
fn blank_custom_values_in_a_file_are_not_kept() {
    let xml = r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<Tasks><Task><UID>1</UID><ID>1</ID><Name>A</Name><OutlineLevel>1</OutlineLevel>
<ExtendedAttribute><FieldID>188743752</FieldID><Value>0</Value></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743767</FieldID><Value>0</Value></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743731</FieldID><Value></Value></ExtendedAttribute>
<ExtendedAttribute><FieldID>188743945</FieldID><Value>NA</Value></ExtendedAttribute>
<ExtendedAttribute><FieldID>205520904</FieldID><Value>a resource's field on a task</Value></ExtendedAttribute>
</Task></Tasks></Project>"#;
    let (p, notes) = opened(xml);
    assert!(p.tasks[0].custom.is_empty() && notes.is_empty(), "{:?} {notes:?}", p.tasks[0].custom);
    assert!(!to_xml(&p).contains("ExtendedAttribute"));
}

const DAY: i64 = 480;

/// Leveling can make one person on a task begin after the others, and move a task that is
/// scheduled by hand; both are in the file and come back.
#[test]
fn single_assignment_and_manual_leveling_go_through_xml() {
    let mut p = Project::new("Leveled", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    for (name, days) in [("Dig", 2), ("Pour", 2), ("By hand", 1)] {
        let uid = p.alloc_uid();
        p.tasks.push(Task::new(uid, name, Duration::days(days)));
    }
    let (ana, ben) = (p.alloc_uid(), p.alloc_uid());
    p.resources.push(Resource::work(ana, "Ana", 10.0));
    p.resources.push(Resource::work(ben, "Ben", 10.0));
    for (task, who) in [(0, ana), (1, ana), (1, ben), (2, ben)] {
        let uid = p.alloc_uid();
        let mut a = Assignment::new(uid, p.tasks[task].uid, who, 1.0);
        a.work = p.tasks[task].duration.minutes;
        p.assignments.push(a);
    }
    p.tasks[2].mode = TaskMode::Manual;
    p.tasks[2].manual_start = Some(p.properties.start);
    schedule(&mut p).unwrap();
    let dates = |p: &Project| -> Vec<String> {
        p.tasks.iter().map(|t| format!("{} > {}", t.calc.start.format("%d %H:%M"), t.calc.finish.format("%d %H:%M"))).collect()
    };
    let leveled = |p: &mut Project| {
        let made = scheduler::level(p, &scheduler::LevelOptions::default()).unwrap();
        assert!(made.unresolved.is_empty());
        Command::SetLevelingDelays { delays: made.delays }.apply(p).unwrap();
        Command::SetAssignmentDelays { delays: made.assignment_delays }.apply(p).unwrap();
        schedule(p).unwrap();
    };
    leveled(&mut p);
    // As Microsoft Project leveled the same plan on 2026-12-23: the task by hand stays, so Ben
    // pours from Tuesday and Ana, who digs until then, from Wednesday.
    assert_eq!(dates(&p), ["05 08:00 > 06 17:00", "06 08:00 > 08 17:00", "05 08:00 > 05 17:00"]);

    let xml = to_xml(&p);
    // The pour waits a day by the clock, and Ana one working day more: both in tenths of a
    // minute, hers with her own dates.
    assert_eq!(xml.matches("<LevelingDelay>14400</LevelingDelay>").count(), 1);
    assert_eq!(xml.matches("<LevelingDelay>4800</LevelingDelay>").count(), 1);
    assert!(xml.contains("<LevelingDelayFormat>39</LevelingDelayFormat>"));
    // The pour is written three days long, from Ben's first day to Ana's last, and read back
    // as the two days each of them works.
    assert_eq!(p.tasks[1].calc.duration, 3 * DAY);
    assert_eq!(xml.matches("<Duration>PT24H0M0S</Duration>").count(), 1);
    assert!(xml.contains("<Start>2026-01-07T08:00:00</Start>"));
    let mut again = from_xml(&xml).unwrap().project;
    schedule(&mut again).unwrap();
    assert_eq!(dates(&again), dates(&p));
    let delays = |p: &Project| -> Vec<i64> { p.assignments.iter().map(|a| a.leveling_delay).collect() };
    assert_eq!(delays(&again), delays(&p));
    assert_eq!(again.tasks[1].duration.minutes, 2 * DAY);
    assert!(again.tasks[1].splits.is_empty());
    assert_eq!(delays(&p), [0, DAY, 0, 0]);

    // A task by hand that leveling moved is written with its moved dates as the typed ones, as
    // Microsoft Project does; read back, it is where it was moved to.
    p.tasks[0].mode = TaskMode::Manual;
    p.tasks[0].manual_start = Some(p.properties.start);
    p.tasks[1].mode = TaskMode::Manual;
    p.tasks[1].manual_start = Some(p.properties.start);
    p.assignments.retain(|a| a.resource_uid == ana);
    schedule(&mut p).unwrap();
    leveled(&mut p);
    assert_eq!(dates(&p)[..2], ["05 08:00 > 06 17:00", "07 08:00 > 08 17:00"]);
    assert_eq!(p.tasks[1].manual_start, Some(p.properties.start));
    let xml = to_xml(&p);
    assert!(xml.contains("<ManualStart>2026-01-07T08:00:00</ManualStart>"));
    let mut other = from_xml(&xml).unwrap().project;
    schedule(&mut other).unwrap();
    assert_eq!(other.tasks[1].leveling_delay, 0);
    assert_eq!(dates(&other)[..2], dates(&p)[..2]);
}

#[test]
fn work_contours_go_through_xml() {
    let mut p = Project::new("Contours", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let ana = p.alloc_uid();
    p.resources.push(Resource::work(ana, "Ana", 10.0));
    for (i, contour) in Contour::ALL.iter().enumerate() {
        let uid = p.alloc_uid();
        p.tasks.push(Task::new(uid, &format!("Task {i}"), Duration::days(10)));
        let mut a = Assignment::new(p.alloc_uid(), uid, ana, 1.0);
        a.contour = *contour;
        a.work = (4800.0 * a.pace()).round() as i64;
        p.assignments.push(a);
    }
    schedule(&mut p).unwrap();
    let xml = to_xml(&p);
    // Written with Microsoft Project's numbers, 1 to 7; flat is not written.
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let written: Vec<String> = doc
        .descendants()
        .filter(|n| n.has_tag_name("Assignment"))
        .map(|n| n.children().find(|c| c.has_tag_name("WorkContour")).and_then(|c| c.text()).unwrap_or("").to_string())
        .collect();
    assert_eq!(written, ["", "1", "2", "3", "4", "5", "6", "7"]);
    // The days of a contour are listed, as Microsoft Project lists them itself: without them it
    // halves the work of a bell on a task of fixed duration (seen 2026-12-23). A bell over ten
    // days: 48 minutes, 1 hour 36, 3 hours 12, 6 hours 24, 8 hours, and back down.
    let bell = doc.descendants().filter(|n| n.has_tag_name("Assignment")).nth(6).unwrap();
    let hours: Vec<&str> = bell
        .children()
        .filter(|c| c.has_tag_name("TimephasedData"))
        .map(|d| d.children().find(|c| c.has_tag_name("Value")).and_then(|c| c.text()).unwrap())
        .collect();
    assert_eq!(
        hours,
        // The weekend in the middle is listed as a stretch without work.
        [
            "PT0H48M0S", "PT1H36M0S", "PT3H12M0S", "PT6H24M0S", "PT8H0M0S", "PT0H0M0S", "PT8H0M0S", "PT6H24M0S", "PT3H12M0S",
            "PT1H36M0S", "PT0H48M0S"
        ]
    );
    let flat = doc.descendants().find(|n| n.has_tag_name("Assignment")).unwrap();
    assert!(!flat.children().any(|c| c.has_tag_name("TimephasedData")));
    let (q, notes) = opened(&xml);
    assert_eq!(notes, [] as [&str; 0]);
    assert_eq!(p.assignments, q.assignments);
    assert_eq!(to_xml(&q), xml);
}

#[test]
fn a_subproject_link_is_written_and_read_back() {
    use chrono::NaiveDate;
    let mut p = core_model::Project::new("House", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let at = |d: u32, h: u32| NaiveDate::from_ymd_opt(2026, 1, d).unwrap().and_hms_opt(h, 0, 0).unwrap();
    let uid = p.alloc_uid();
    let mut t = core_model::Task::new(uid, "Kitchen", core_model::Duration::default());
    t.duration.minutes = 5 * 480;
    t.subproject = Some(core_model::Subproject { path: r"C:\Plans\Kitchen.regatta".into(), start: at(5, 8), finish: at(9, 17), tasks: 2, work: 0 });
    core_model::Command::InsertTasks { index: 0, tasks: vec![t] }.apply(&mut p).unwrap();
    scheduler::schedule(&mut p).unwrap();
    let xml = mspdi::to_xml(&p);
    assert!(xml.contains("<IsSubproject>1</IsSubproject>"));
    assert!(xml.contains(r"<SubprojectName>C:\Plans\Kitchen.regatta</SubprojectName>"));
    let back = mspdi::from_xml(&xml).unwrap();
    let link = back.project.tasks[0].subproject.clone().unwrap();
    assert_eq!((link.path.as_str(), link.start, link.finish), (r"C:\Plans\Kitchen.regatta", at(5, 8), at(9, 17)));
    assert!(back.notes.iter().any(|n| n.contains("stands for its file as last read: 'Kitchen'")), "{:?}", back.notes);
    // An ordinary task says it is none.
    let mut plain = core_model::Project::new("Plain", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let uid = plain.alloc_uid();
    core_model::Command::InsertTasks { index: 0, tasks: vec![core_model::Task::new(uid, "Dig", core_model::Duration::default())] }.apply(&mut plain).unwrap();
    scheduler::schedule(&mut plain).unwrap();
    let xml = mspdi::to_xml(&plain);
    assert!(xml.contains("<IsSubproject>0</IsSubproject>") && !xml.contains("SubprojectName"));
}

/// A link to a task of another plan is written the way Microsoft Project wrote one it made
/// itself on 2026-12-24, and read back; a file from Microsoft Project with such a link keeps
/// the task where that file has it. The exchange file says the option "Tasks will always honor
/// their constraint dates" the other way round: 0 is on.
#[test]
fn a_link_to_another_plan_goes_through_xml() {
    let mut p = Project::new("Links", day("01-05"));
    let uid = p.alloc_uid();
    let mut t = Task::new(uid, "Other", Duration::working(4 * 480));
    t.outside.push(OutsideLink {
        path: r"C:\plans\first.mpp".into(),
        id: 1,
        name: "A".into(),
        kind: LinkType::Fs,
        lag: Lag::default(),
        start: at("01-05 08:00"),
        finish: at("01-06 17:00"),
    });
    p.tasks.push(t);
    schedule(&mut p).unwrap();
    assert_eq!(p.tasks[0].calc.start, at("01-07 08:00"));
    let xml = to_xml(&p);
    assert!(xml.contains("<CrossProject>1</CrossProject>"));
    assert!(xml.contains(r"<CrossProjectName>C:\plans\first.mpp\1</CrossProjectName>"));
    assert!(xml.contains("<HonorConstraints>0</HonorConstraints>"));
    let Imported { project: mut back, .. } = from_xml(&xml).unwrap();
    schedule(&mut back).unwrap();
    let link = &back.tasks[0].outside[0];
    assert_eq!((link.path.as_str(), link.id, link.kind), (r"C:\plans\first.mpp", 1, LinkType::Fs));
    assert!(back.tasks[0].predecessors.is_empty());
    assert_eq!(back.tasks[0].calc.start, at("01-07 08:00"));
}

/// How an amount of a cost resource has to be written for Microsoft Project to keep it, found
/// on 2026-12-24: the assignment without a length and without units, with the cost that is
/// left; and a task with nothing but cost resources as a task of fixed duration.
#[test]
fn a_cost_resource_is_written_the_way_microsoft_project_keeps_it() {
    let mut p = Project::new("Amounts", day("01-05"));
    let uid = p.alloc_uid();
    p.tasks.push(Task::new(uid, "Crane", Duration::working(3 * 480)));
    let hire = p.alloc_uid();
    p.resources.push(Resource::new(hire, "Hire", ResourceKind::Cost));
    let a = p.alloc_uid();
    let mut on = Assignment::new(a, uid, hire, 1.0);
    on.cost_amount = 3200.0;
    p.assignments.push(on);
    schedule(&mut p).unwrap();
    let xml = to_xml(&p);
    let block = &xml[xml.find("<Assignment>").unwrap()..xml.find("</Assignment>").unwrap()];
    assert!(block.contains("<Cost>320000</Cost>") && block.contains("<RemainingCost>320000</RemainingCost>"));
    assert!(block.contains("<Start>2026-01-05T08:00:00</Start>") && block.contains("<Finish>2026-01-05T08:00:00</Finish>"));
    assert!(!block.contains("<Units>"));
    let task = &xml[xml.find("<Name>Crane</Name>").unwrap()..];
    assert!(task[..task.find("</Task>").unwrap()].contains("<Type>1</Type>"));
    // Read back, the amount and the three days are as they were.
    let mut back = from_xml(&xml).unwrap().project;
    schedule(&mut back).unwrap();
    assert_eq!((back.tasks[0].calc.cost, back.tasks[0].calc.duration), (3200.0, 3 * 480));
}

/// Pieces of files as Microsoft Project saved them on 2026-12-26.
#[test]
fn reads_what_microsoft_project_writes_its_own_way() {
    let xml = r#"<Project xmlns="http://schemas.microsoft.com/project"><StartDate>2026-01-05T08:00:00</StartDate>
<WBSMasks><VerifyUniqueCodes>1</VerifyUniqueCodes><GenerateCodes>1</GenerateCodes><Prefix>OPX-</Prefix><Masks>
<WBSMask><Level>1</Level><Type>1</Type><Length>0</Length><Separator>-</Separator></WBSMask>
<WBSMask><Level>2</Level><Type>0</Type><Length>3</Length><Separator>/</Separator></WBSMask></Masks></WBSMasks>
<Tasks>
<Task><UID>1</UID><ID>1</ID><Name>Waits</Name><OutlineLevel>1</OutlineLevel><Duration>PT16H0M0S</Duration>
<Start>2026-01-13T08:00:00</Start><Finish>2026-01-14T17:00:00</Finish><PredecessorLink><Type>1</Type>
<CrossProject>1</CrossProject><CrossProjectName>C:\plans\part.mpp\2</CrossProjectName><LinkLag>4800</LinkLag><LagFormat>7</LagFormat></PredecessorLink></Task>
<Task><UID>2</UID><ID>2</ID><Name>Meeting</Name><OutlineLevel>1</OutlineLevel><Recurring>1</Recurring><Duration>PT1H0M0S</Duration></Task>
<Task><UID>3</UID><ID>3</ID><Name>Meeting 1</Name><OutlineLevel>2</OutlineLevel><Recurring>1</Recurring><Duration>PT1H0M0S</Duration></Task>
<Task><UID>4</UID><ID>4</ID><Name>Page</Name><OutlineLevel>1</OutlineLevel><Duration>PT8H0M0S</Duration>
<Hyperlink>https://example.com/a</Hyperlink><HyperlinkAddress>https://example.com/a</HyperlinkAddress></Task>
<Task><UID>5</UID><ID>5</ID><Name>Named page</Name><OutlineLevel>1</OutlineLevel><Duration>PT8H0M0S</Duration><Contact>the front desk</Contact><StartText>after the summer</StartText>
<Hyperlink>Shown</Hyperlink><HyperlinkAddress>https://example.com/b</HyperlinkAddress></Task>
</Tasks>
<Resources><Resource><UID>1</UID><ID>1</ID><Name>Crew</Name><Type>1</Type><MaxUnits>0</MaxUnits><AvailabilityPeriods>
<AvailabilityPeriod><AvailableFrom>1984-01-01T00:00:00</AvailableFrom><AvailableTo>2026-01-31T23:59:00</AvailableTo><AvailableUnits>2</AvailableUnits></AvailabilityPeriod>
<AvailabilityPeriod><AvailableFrom>2026-02-01T00:00:00</AvailableFrom><AvailableTo>2026-03-31T23:59:00</AvailableTo><AvailableUnits>4</AvailableUnits></AvailabilityPeriod>
</AvailabilityPeriods></Resource>
<Resource><UID>2</UID><ID>2</ID><Name>Always</Name><Type>1</Type><MaxUnits>1</MaxUnits><AvailabilityPeriods>
<AvailabilityPeriod><AvailableFrom>1984-01-01T00:00:00</AvailableFrom><AvailableTo>2049-12-31T23:59:00</AvailableTo><AvailableUnits>1</AvailableUnits></AvailabilityPeriod>
</AvailabilityPeriods></Resource></Resources>
<Assignments><Assignment><UID>1</UID><TaskUID>1</TaskUID><ResourceUID>1</ResourceUID><Units>1</Units><Notes>only here</Notes></Assignment></Assignments></Project>"#;
    let (p, notes) = opened(xml);
    let mask = p.properties.wbs_code.as_ref().unwrap();
    let levels: Vec<_> = mask.levels.iter().map(|l| (l.sequence.as_str(), l.length, l.separator.as_str())).collect();
    assert_eq!((mask.prefix.as_str(), levels.len(), levels[1].1, levels[1].2), ("OPX-", 2, 3, "/"));
    // The task it waits for is a day earlier than it: the lag of the link lies between them.
    assert_eq!(p.tasks[0].outside[0].finish, "2026-01-12T08:00:00".parse().unwrap());
    assert_eq!(p.tasks[0].calc.start, "2026-01-13T08:00:00".parse().unwrap());
    // On the day it was saved nobody was there; the most there ever is counts.
    assert_eq!((p.resources[0].max_units, p.resources[1].max_units), (4.0, 1.0));
    let about = |word: &str| notes.iter().filter(|n| n.contains(word)).map(String::as_str).collect::<Vec<_>>();
    assert_eq!(about("recurring"), ["1 recurring task is an ordinary summary task here, with an ordinary task under it for each time: 'Meeting'."]);
    assert_eq!(
        about("Not kept"),
        ["Not kept: the name, the place in the page or the tip of a hyperlink of 1 task; the contact of 1 task; the words in place of a start, finish or duration of 1 task; the notes of 1 assignment."]
    );
    assert_eq!(about("'Crew'").len(), 1);
    assert!(about("'Always'").is_empty());
}

/// Somebody with a delay typed for them alone, somebody with less to do, and breaks that count in a fixed duration.
#[test]
fn delays_and_breaks_go_through_xml() {
    let mut p = Project::new("Later", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let (ana, ben) = (p.alloc_uid(), p.alloc_uid());
    p.resources.push(Resource::work(ana, "Ana", 10.0));
    p.resources.push(Resource::work(ben, "Ben", 10.0));
    for name in ["Later", "Fixed", "Uneven"] {
        let uid = p.alloc_uid();
        p.tasks.push(Task::new(uid, name, Duration::days(4)));
        for who in [ana, ben] {
            let mut a = Assignment::new(p.alloc_uid(), uid, who, 1.0);
            a.work = 4 * DAY;
            p.assignments.push(a);
        }
    }
    p.assignments[1].delay = 200;
    p.tasks[1].task_type = core_model::TaskType::FixedDuration;
    p.tasks[1].splits = vec![Split::new(DAY, 2 * DAY)];
    p.tasks[2].splits = vec![Split::new(2 * DAY, DAY)];
    p.assignments[5].work = 3 * DAY;
    schedule(&mut p).unwrap();
    let xml = to_xml(&p);
    // Tenths of a minute, as Microsoft Project has it.
    assert_eq!(xml.matches("<Delay>2000</Delay>").count(), 1);
    // Four days of work and two of a break: a fixed duration has both.
    assert_eq!(xml.matches("<Duration>PT48H0M0S</Duration>").count(), 1);
    let (q, notes) = opened(&xml);
    assert_eq!(notes, [] as [&str; 0]);
    assert_eq!(p.assignments, q.assignments);
    let shown = |p: &Project| -> Vec<_> {
        p.tasks.iter().map(|t| (t.duration.minutes, t.splits.clone(), t.calc.start, t.calc.finish)).collect()
    };
    assert_eq!(shown(&p), shown(&q));
    assert_eq!(to_xml(&q), xml);
}

/// Microsoft Project gives work with a break in it no contour, only its days.
#[test]
fn a_contour_shows_in_the_days_of_work_with_a_break() {
    let mut p = Project::new("Bell", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let (ana, uid) = (p.alloc_uid(), p.alloc_uid());
    p.resources.push(Resource::work(ana, "Ana", 10.0));
    p.tasks.push(Task::new(uid, "Bell", Duration::days(8)));
    let mut a = Assignment::new(p.alloc_uid(), uid, ana, 1.0);
    (a.contour, a.work) = (Contour::Bell, 4 * DAY);
    p.assignments.push(a);
    p.tasks[0].splits = vec![Split::new(DAY, 2 * DAY)];
    schedule(&mut p).unwrap();
    let xml = to_xml(&p);
    assert!(xml.contains("<WorkContour>8</WorkContour>"));
    let (q, notes) = opened(&xml);
    assert_eq!(notes, [] as [&str; 0]);
    assert_eq!((q.assignments[0].contour, &q.tasks[0].splits), (Contour::Bell, &p.tasks[0].splits));
    // Days that no contour gives are no contour.
    let first = xml.split_once("<Value>").unwrap().1.split_once("</Value>").unwrap().0;
    let typed = xml.replacen(&format!("<Value>{first}</Value>"), "<Value>PT3H0M0S</Value>", 1);
    assert_eq!(opened(&typed).0.assignments[0].contour, Contour::Flat);

    // Somebody who begins later has no place for a break beside it, and the notes say so.
    let later = to_xml(&{
        p.assignments[0].contour = Contour::Flat;
        p.assignments[0].work = 8 * DAY;
        schedule(&mut p).unwrap();
        p
    })
    .replace("</Units>", "</Units><Delay>4800</Delay>");
    let (q, notes) = opened(&later);
    assert!(q.tasks[0].splits.is_empty() && q.assignments[0].delay == DAY);
    assert!(notes[0].contains("has breaks whose people do not all begin with it. Here such a task goes on without a break: 'Bell'"), "{notes:?}");
}

/// A damaged file can ask for a wait of two hundred years: to go through all those days would take minutes.
#[test]
fn a_wait_longer_than_any_plan_is_no_wait() {
    let mut p = Project::new("Damaged", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    let (ana, uid) = (p.alloc_uid(), p.alloc_uid());
    p.resources.push(Resource::work(ana, "Ana", 10.0));
    p.tasks.push(Task::new(uid, "Job", Duration::days(2)));
    let mut a = Assignment::new(p.alloc_uid(), uid, ana, 1.0);
    (a.work, a.delay, a.leveling_delay) = (2 * DAY, 480, 960);
    p.assignments.push(a);
    p.tasks[0].leveling_delay = 1440;
    schedule(&mut p).unwrap();
    let xml = to_xml(&p);
    let waits = |p: &Project| (p.tasks[0].leveling_delay, p.assignments[0].leveling_delay, p.assignments[0].delay);
    assert_eq!(waits(&opened(&xml).0), (1440, 960, 480));
    let damaged = xml.replace("Delay>4800<", "Delay>1095016140<").replace("Delay>9600<", "Delay>1095016140<").replace("Delay>14400<", "Delay>-7<");
    assert_ne!(damaged, xml);
    assert_eq!(waits(&opened(&damaged).0), (0, 0, 0));
}
