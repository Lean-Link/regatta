//! Every test plan, opened as `.mpp` and as the XML that Microsoft Project saved of the same plan, must be
//! the same plan: every field of it, before and after the scheduler has worked out the dates.

mod common;

use common::{as_json, differences, known, other_slack, other_totals};
use std::path::PathBuf;

/// Tasks for which our scheduler gives another date than Microsoft Project, and why.
const OTHER_DATES: [&str; 6] = [
    // Its finish is put on a Sunday, the day of its constraint; here work ends on the Friday before.
    "opx-constraints: Finish no earlier",
    // 24 seconds: a plan here goes by the minute.
    "opx-contours: Turtle",
    // An inactive task has no dates that count here, and passes no link on.
    "opx-inactive: Off",
    "opx-inactive: Three",
    // The same moment for work: 17:00, or 8:00 the next morning.
    "opx-links: Guard",
    "opx-worn-contours: Turtle",
];

/// Tasks for which our scheduler gives another slack.
const OTHER_SLACK: [&str; 6] = [
    // By the same 24 seconds.
    "opx-contours: Turtle",
    // It comes after an inactive one, which passes no link on here.
    "opx-inactive: Three",
    // What waits for it is under a summary scheduled by hand that begins before it ends. There that makes it late.
    "opx-manual-summary: Lead",
    // As much slack as the plan still calls critical.
    "opx-settings: By hand",
    // What waits for its summary counts here for how late it can be without a delay; there it does not.
    "opx-summary-work: Empty",
    "opx-worn-contours: Turtle",
];

fn files() -> Vec<PathBuf> {
    // Other test plans can be looked at too: `MPP_PLANS=<folder> cargo test -p mpp --test same_plan`.
    let folder = std::env::var("MPP_PLANS").unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp").into());
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "mpp"));
    files.sort();
    files
}

#[test]
fn an_mpp_is_the_same_plan_as_its_xml() {
    let files = files();
    let own = std::env::var("MPP_PLANS").is_err();
    assert!(!own || files.len() >= 60, "the test plans are missing");
    let (mut wrong, mut other, mut slack, mut totals, mut tasks) = (vec![], vec![], vec![], vec![], 0);
    for file in &files {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        let mut a = mpp::from_mpp(&std::fs::read(file).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut b = mspdi::from_xml(&std::fs::read_to_string(file.with_extension("xml")).unwrap()).unwrap();
        let mut found = vec![];
        for step in ["read", "scheduled"] {
            if step == "scheduled" {
                scheduler::schedule(&mut a.project).unwrap();
                scheduler::schedule(&mut b.project).unwrap();
            }
            let (x, y) = (as_json(&a.project), as_json(&b.project));
            differences(step, &x, &y, &mut found);
        }
        let xml = std::fs::read_to_string(file.with_extension("xml")).unwrap();
        slack.extend(other_slack(&a.project, &xml).into_iter().map(|s| format!("{name}: {s}")));
        totals.extend(other_totals(&a.project, &xml).into_iter().map(|s| format!("{name}: {s}")));
        // The file's own dates, and that our scheduler comes to the same.
        if a.stated != b.stated {
            found.push("the dates in the two files differ".into());
        }
        for s in &a.stated {
            let t = a.project.task(s.uid).unwrap();
            tasks += 1;
            if (s.start, s.finish) != (Some(t.calc.start), Some(t.calc.finish)) {
                other.push(format!("{name}: {}", t.name));
            }
        }
        // What is not shown is the same; from an `.mpp` it says that it is still there.
        let said = |n: &String| n.replace("Not shown here, but still in the file when you save it as .mpp: ", "Not kept: ");
        if a.notes.iter().map(said).ne(b.notes.iter().cloned()) {
            found.push(format!("notes: {:?} / {:?}", a.notes, b.notes));
        }
        wrong.extend(found.into_iter().map(|f| format!("{name}: {f}")).filter(|f| !known(f)));
    }
    assert!(wrong.is_empty(), "{} differences\n{}", wrong.len(), wrong.join("\n"));
    println!("{} plans, {tasks} tasks, other dates: {other:?}", files.len());
    assert!(!own || other == OTHER_DATES, "{other:?}");
    assert!(!own || totals.is_empty(), "other work or cost: {totals:#?}");
    println!("other slack: {slack:#?}");
    let as_known = slack.len() == OTHER_SLACK.len() && slack.iter().zip(OTHER_SLACK).all(|(s, k)| s.starts_with(k));
    assert!(!own || as_known, "{slack:#?}");
    assert!(!own || tasks > 1100, "only {tasks} tasks looked at");
}

fn open(name: &str) -> mpp::Imported {
    let file = format!("{}/../../testdata/mpp/opx-{name}.mpp", env!("CARGO_MANIFEST_DIR"));
    mpp::from_mpp(&std::fs::read(file).unwrap()).unwrap()
}

fn say(v: &core_model::CustomValue) -> String {
    use core_model::CustomValue::*;
    match v {
        Text(t) => t.clone(),
        Number(n) => n.to_string(),
        Duration(d) => format!("{}m {:?}", d.minutes, d.unit),
        Date(d) => d.format("%Y-%m-%d").to_string(),
        Flag(f) => f.to_string(),
    }
}

/// What the XML leaves out, held to what Microsoft Project was told to make.
#[test]
fn what_only_the_mpp_says() {
    let lists = |name| -> Vec<String> {
        let plan = open(name).project;
        let fields = plan.properties.custom_fields.iter().filter(|f| !f.list.is_empty());
        let item = |i: &core_model::ListItem| format!("{} = {}", say(&i.value), i.description);
        let list = |f: &core_model::CustomField| f.list.iter().map(item).collect::<Vec<_>>().join(", ");
        fields.map(|f| format!("{:?} {}{}: {}", f.owner, f.key.label(), if f.allow_other { " or other" } else { "" }, list(f))).collect()
    };
    // Lists that are in the file and not in use: Microsoft Project does not show them when it opens it.
    for (name, count) in [("custom-named", 1), ("custom-lists", 9), ("custom-lists-two", 3)] {
        assert_eq!(lists(name), Vec::<String>::new());
        let notes = open(name).notes;
        assert!(notes.iter().any(|n| n.starts_with(&format!("The list of values of {count} custom field"))), "{notes:?}");
    }
    assert_eq!(
        lists("custom-listed"),
        [
            "Task Text1: Red = stop, Green = , Blue = cold",
            "Task Text2 or other: Here = x, There = y, Elsewhere = ",
            "Task Text6: C = put in front, B = last, A = first",
            "Task Text30: Only = the one",
            "Task Number3: 10 = ten, 2.5 = two and a half",
            "Task Cost2: 100 = cheap, 2500.5 = dear",
            "Task Date1: 2026-02-03 = a Tuesday, 2026-03-04 = ",
            "Task Duration1: 960m Day = short, 7200m Week = long",
            "Resource Text5: North = cold, South = warm",
        ]
    );
    // What was chosen from them. "Blue" was typed on the second task before the field had its list, and is not shown.
    let chosen = |custom: &core_model::CustomValues| custom.iter().map(|(k, v)| format!("{k} {}", say(v))).collect::<Vec<_>>().join(", ");
    let listed = open("custom-listed").project;
    let of: Vec<String> = listed.tasks.iter().map(|t| chosen(&t.custom)).chain(listed.resources.iter().map(|r| chosen(&r.custom))).collect();
    assert_eq!(of, ["text1 Green, text2 Elsewhere, number3 2.5, cost2 100, date1 2026-03-04, duration1 960m Day", "text2 There", "text5 South"]);

    let plan = open("indicators");
    let mut pictures = vec![];
    for f in &plan.project.properties.custom_fields {
        for i in &f.indicators {
            let values: Vec<String> = i.values.iter().map(say).collect();
            pictures.push(format!("{} {:?} {}: {}", f.key.label(), i.test, values.join(" "), i.image));
        }
    }
    assert_eq!(
        pictures,
        [
            "Text1 Contains late: square-blue",
            "Number1 Greater 5: circle-green",
            "Number1 Equals 0: circle-yellow",
            "Number1 Within 1 3: circle-red",
            "Number1 Any : check-green",
            "Cost1 GreaterOrEqual 12.5: flag-green",
            "Date1 Less 2026-02-01: square-blue",
            "Flag1 Equals true: cross-red",
            "Duration1 NotWithin 480m Day 4800m Week: square-red",
        ]
    );
    assert_eq!(
        plan.notes,
        [
            "1 custom field has pictures by a rule there is none of here, such as one that compares with another field. The value itself is shown: 'Number2'.",
            "2 custom fields have pictures that are not all among the ones here. The nearest one is shown: 'Text1', 'Date1'.",
        ]
    );
    let formulas = open("custom-formulas");
    assert_eq!(formulas.notes.len(), 1);
    assert!(formulas.notes[0].starts_with("The formula of 1 custom field is not kept") && formulas.notes[0].ends_with("'Date4'."));

    // Tasks of other plans, with the dates they had there.
    let outside = |name| -> Vec<String> {
        let plan = open(name).project;
        let line = |t: &core_model::Task, l: &core_model::OutsideLink| {
            format!("{} {:?} {} {} {}..{}", t.name, l.kind, l.id, l.name, l.start.format("%m-%d %H"), l.finish.format("%m-%d %H"))
        };
        plan.tasks.iter().flat_map(|t| t.outside.iter().map(move |l| line(t, l))).collect()
    };
    assert_eq!(outside("linked"), ["Waits Fs 2 Sub two 01-07 08..01-09 17"]);
    assert_eq!(
        outside("linked-two"),
        [
            "One Ss 3 Other two 01-05 08..01-08 17",
            "Two Fs 3 Sub three 01-05 08..01-05 17",
            "Two Ff 1 Other one 01-05 08..01-05 17",
            "Three Fs 3 Other two 01-05 08..01-08 17",
        ]
    );
    assert_eq!(outside("master-two"), ["After Fs 1 Sub one 01-05 08..01-06 17"]);
}

/// A material that is used by the hour or the day comes in with all of what the task takes, from both formats.
#[test]
fn a_material_that_is_used_by_the_day_has_its_quantity() {
    let xml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp/opx-work-mix.xml")).unwrap();
    for read in [open("work-mix"), mspdi::from_xml(&xml).unwrap()] {
        let mut p = read.project;
        scheduler::schedule(&mut p).unwrap();
        let uid = p.tasks.iter().find(|t| t.name == "Eats sand").unwrap().uid;
        let of = |a: &&core_model::Assignment| a.task_uid == uid && p.resource(a.resource_uid).unwrap().kind == core_model::ResourceKind::Material;
        let a = p.assignments.iter().find(of).unwrap();
        assert_eq!((a.units, a.cost), (8.0, 40.0));
        assert!(read.notes.iter().any(|n| n.contains("uses its material by the time it takes")), "{:?}", read.notes);
    }
}
