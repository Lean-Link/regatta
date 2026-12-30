//! The settings of the plan, and new files.

use super::*;
use core_model::{WbsCode, WbsLevel};

fn at(t: &str) -> NaiveDateTime {
    t.parse().unwrap()
}
fn mask(prefix: &str, levels: &[(&str, u8, &str)]) -> Option<WbsCode> {
    let level = |l: &(&str, u8, &str)| WbsLevel { sequence: l.0.into(), length: l.1, separator: l.2.into() };
    Some(WbsCode { prefix: prefix.into(), levels: levels.iter().map(level).collect() })
}

/// Every setting on its own, in a plan without tasks, in one with people and money, and in one that ends when it is told to.
#[test]
fn every_setting_is_written() {
    type Change = (&'static str, fn(&mut Project));
    let changes: [Change; 27] = [
        ("title", |p| p.properties.title = "Another name".into()),
        ("title-wide", |p| p.properties.title = "Café 计划 – 😀 €".into()),
        ("title-long", |p| p.properties.title = "x".repeat(255)),
        ("author", |p| p.properties.author = "Some Body".into()),
        ("manager", |p| p.properties.manager = "Žofie Большая".into()),
        ("company", |p| p.properties.company = "Käse & Söhne".into()),
        ("about", |p| {
            let s = &mut p.properties;
            [&mut s.title, &mut s.author, &mut s.manager, &mut s.company].into_iter().for_each(|t| *t = "工程 é".into());
        }),
        ("start", |p| p.properties.start = at("2026-02-02T08:00:00")),
        ("start-hour", |p| p.properties.start = at("2026-01-05T10:00:00")),
        ("start-weekend", |p| p.properties.start = at("2026-01-10T08:00:00")),
        ("back", |p| (p.properties.schedule_from_finish, p.properties.finish) = (true, Some(at("2026-05-29T17:00:00")))),
        ("back-noon", |p| (p.properties.schedule_from_finish, p.properties.finish) = (true, Some(at("2026-05-29T12:00:00")))),
        ("forth", |p| (p.properties.schedule_from_finish, p.properties.start) = (false, at("2026-01-05T08:00:00"))),
        ("status", |p| p.properties.status_date = Some(at("2026-01-09T17:00:00"))),
        ("no-status", |p| p.properties.status_date = None),
        ("currency", |p| p.properties.currency_symbol = "€".into()),
        ("currency-long", |p| p.properties.currency_symbol = "CHF fr.".into()),
        ("currency-none", |p| p.properties.currency_symbol = String::new()),
        ("days", |p| p.properties.time = core_model::TimeSettings { minutes_per_day: 450, minutes_per_week: 2250, days_per_month: 22 }),
        ("slack", |p| p.properties.critical_slack_limit = 3 * 480),
        ("slack-days", |p| {
            p.properties.time.minutes_per_day = 450;
            p.properties.critical_slack_limit = 5 * 450;
        }),
        ("manual", |p| p.properties.new_tasks_manual = true),
        ("mask", |p| p.properties.wbs_code = mask("", &[("numbers", 0, ".")])),
        ("mask-prefix", |p| p.properties.wbs_code = mask("OPX-", &[("upper", 0, "-"), ("numbers", 3, "/")])),
        ("mask-only-prefix", |p| p.properties.wbs_code = mask("OPX-", &[])),
        ("mask-four", |p| {
            p.properties.wbs_code = mask("", &[("lower", 2, "+"), ("numbers", 0, "/"), ("characters", 0, "-"), ("upper", 0, ".")])
        }),
        ("no-mask", |p| {
            p.properties.wbs_code = None;
            p.tasks.iter_mut().for_each(|t| t.wbs = None);
        }),
    ];
    for of in ["empty", "house", "wbs", "backwards"] {
        let original = file(&format!("opx-{of}"));
        for (name, change) in changes {
            // Which files say of themselves that they are without these names is told once more.
            written(&format!("set-{of}-{name}"), &original, change);
        }
    }
}

#[test]
fn what_no_file_has_a_place_for_is_said_or_refused() {
    let original = file("opx-names");
    let notes = |change: &dyn Fn(&mut Project)| {
        let mut p = plan(&original);
        change(&mut p);
        proven(&original, &p, now()).unwrap().1
    };
    assert!(notes(&|p| p.properties.title = "Another".into()).is_empty());
    let said = notes(&|p| p.properties.company = "Acme".into());
    assert!(said.len() == 1 && said[0].contains("leave out who made it"), "{said:?}");
    let said = notes(&|p| p.properties.critical_slack_limit = 700);
    assert!(said.len() == 1 && said[0].contains("whole days: 1"), "{said:?}");
    let said = notes(&|p| {
        p.properties.macros.push(core_model::macros::Macro { name: "Mine".into(), ..Default::default() });
        let updated = now();
        p.properties.sharers.push(core_model::Sharer { id: "1".into(), title: "Other".into(), path: None, updated, work: vec![] });
    });
    assert!(said.len() == 1 && said[0].contains("macros") && said[0].contains("share"), "{said:?}");

    let empty = file("opx-empty");
    let later = progress::refused(&file("opx-manual"), |p| p.properties.start = at("2026-01-19T08:00:00"));
    assert!(later.contains("'Words' has words"), "{later}");

    let refused = |change: &dyn Fn(&mut Project), words: &str| {
        println!("refused: {words}");
        let why = progress::refused(&empty, |p| change(p));
        assert!(why.contains(words), "{why}");
    };
    refused(&|p| p.properties.title = "x".repeat(256), "255 letters");
    refused(&|p| p.properties.title = "One\ntwo".into(), "line break");
    refused(&|p| p.properties.manager = "One\0two".into(), "line break");
    refused(&|p| p.properties.currency_symbol = "Rappen.!".into(), "currency");
    refused(&|p| p.properties.start = at("1980-01-07T08:00:00"), "start of the plan");
    refused(&|p| p.properties.status_date = Some(at("2160-01-07T08:00:00")), "status date");
    refused(&|p| (p.properties.schedule_from_finish, p.properties.finish) = (true, Some(at("2190-01-07T08:00:00"))), "finish of the plan");
    refused(&|p| p.properties.time.minutes_per_day = 1441, "24 hours");
    refused(&|p| p.properties.time.minutes_per_week = 0, "168 hours");
    refused(&|p| p.properties.time.days_per_month = 100, "month");
    refused(&|p| p.properties.critical_slack_limit = 10_000 * 480, "9999 days");
}

/// A new file of a plan, shown to hold it and left for Microsoft Project. Or why there is none.
fn made(name: &str, p: &Project) -> Result<Vec<u8>, String> {
    let mut after = p.clone();
    scheduler::schedule(&mut after).unwrap();
    match mpp::save::new_file(&after, now()) {
        Ok((out, notes)) => {
            println!("{name}: {notes:?}");
            shown(name, &out, &after, &Project::new("", now().date()), &[]);
            Ok(out)
        }
        Err(SaveError::Write(WriteError::NotYet(why))) => Err(why),
        Err(e) => panic!("{name}: {e}"),
    }
}

/// Every test plan as a plan that never was in an `.mpp`.
#[test]
fn every_test_plan_becomes_a_new_file() {
    let mut refused = vec![];
    let plans = test_plans();
    let count = plans.len();
    for (name, original) in plans {
        if let Err(why) = made(&format!("n-{name}"), &plan(&original)) {
            refused.push(format!("{name}: {why}"));
        }
    }
    println!("{count} plans, {} refused\n{}", refused.len(), refused.join("\n"));
    assert!(refused.len() <= 12, "{}", refused.join("\n"));
}

/// Plans as they begin in this program.
#[test]
fn plans_made_here_become_new_files() {
    let mut p = Project::new("Project1", now().date());
    let empty = made("new-empty", &p).unwrap();
    five(&mut p);
    let [a, b] = [0, 0].map(|_| made("new-five", &p).unwrap());
    assert_ne!(a, b, "each has ids of its own");
    p.properties.author = "Some Body".into();
    p.properties.time.minutes_per_day = 450;
    // As a plan that somebody works on: with people, a calendar and numbers of its own.
    let uid = 5000;
    p.calendars.push(core_model::Calendar { uid, name: "Nights".into(), ..core_model::Calendar::night_shift(0) });
    p.calendars.remove(1);
    p.properties.calendar_uid = uid;
    p.resources.push(core_model::Resource::work(7000, "Ana", 25.0));
    people::give(&mut p, 2, 7000, 1.0);
    let once = made("new-worked", &p).unwrap();
    // What was made is a file like any other, that takes the next change.
    written("new-again", &once, |p| p.tasks[1].name = "Changed afterwards".into());
    written("new-filled", &empty, five);
}
