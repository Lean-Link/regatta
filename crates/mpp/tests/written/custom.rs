//! Custom fields: values, names, lists of values, formulas, roll-ups and pictures.

use super::people::{with_crew, ANA};
use super::*;
use core_model::{CustomField, CustomValue, FieldKey, FieldKind, FieldOwner, Indicator, IndicatorTest, ListItem, Resource, Rollup};
use CustomValue::{Date, Flag, Number, Text};
use FieldOwner::Task as OfTask;

fn key(name: &str) -> FieldKey {
    name.parse().unwrap()
}
fn at(text: &str) -> CustomValue {
    Date(text.parse().unwrap())
}
fn words(text: &str) -> CustomValue {
    Text(text.into())
}
fn lasts(minutes: i64, unit: TimeUnit, elapsed: bool) -> CustomValue {
    CustomValue::Duration(Duration { minutes, elapsed, unit, estimated: false })
}
/// Something for every kind of field, another one for each number.
fn some(key: FieldKey) -> CustomValue {
    let n = i64::from(key.number);
    match key.kind {
        FieldKind::Text => Text(format!("Word {n} – 混凝土 😀")),
        FieldKind::Number => Number(n as f64 * 1.25 - 7.1),
        FieldKind::Cost => Number(n as f64 * 100.37),
        FieldKind::Duration => lasts(n * 90, [TimeUnit::Hour, TimeUnit::Day, TimeUnit::Week][n as usize % 3], n % 4 == 0),
        FieldKind::Flag => Flag(true),
        FieldKind::Date | FieldKind::Start => at(&format!("2026-0{}-{:02}T08:00:00", 1 + n % 9, n + 1)),
        FieldKind::Finish => at(&format!("2027-0{}-{:02}T17:30:00", 1 + n % 9, n + 1)),
    }
}
fn set(p: &mut Project, i: usize, name: &str, value: CustomValue) {
    core_model::custom::put(&mut p.tasks[i].custom, key(name), Some(value));
}
/// Says something about a field, over what the plan said before.
fn describe(p: &mut Project, owner: FieldOwner, name: &str, how: impl FnOnce(&mut CustomField)) {
    let key = key(name);
    let all = &mut p.properties.custom_fields;
    let mut f = match all.iter().position(|f| f.owner == owner && f.key == key) {
        Some(i) => all.remove(i),
        None => CustomField::named(owner, key, ""),
    };
    how(&mut f);
    if !f.is_plain() {
        all.push(f);
    }
    all.sort_by_key(|f| (f.owner, f.key));
}
/// Takes all values of a field away from the tasks.
fn empty(p: &mut Project, name: &str) {
    p.tasks.iter_mut().for_each(|t| _ = t.custom.remove(&key(name)));
}
fn list(values: &[(CustomValue, &str)]) -> Vec<ListItem> {
    values.iter().map(|(value, words)| ListItem { value: value.clone(), description: (*words).into() }).collect()
}
fn refused(original: &[u8], change: impl FnOnce(&mut Project)) -> String {
    let mut after = plan(original);
    change(&mut after);
    scheduler::schedule(&mut after).unwrap();
    match proven(original, &after, now()) {
        Err(SaveError::Write(WriteError::NotYet(what))) => what,
        other => panic!("{:?}", other.map(|b| b.0.len())),
    }
}
/// Two phases with tasks, of which some have values, a task of its own, and two people.
fn phases() -> Vec<u8> {
    written("cf-phases", &file("opx-empty"), |p| {
        for (i, (name, level)) in [("House", 1), ("Dig", 2), ("Walls", 2), ("Brick", 3), ("Paint", 3), ("Alone", 1)].into_iter().enumerate() {
            let mut t = Task::new(i as u32 + 1, name, days(1 + i as i64));
            t.outline_level = level;
            p.tasks.push(t);
        }
        for (i, n) in [(1, 4.0), (3, -2.5), (4, 10.0), (5, 3.0)] {
            for (name, value) in [("number1", Number(n)), ("cost1", Number(n * 10.0)), ("date1", at(&format!("2026-03-{:02}T08:00:00", i + 10)))] {
                set(p, i, name, value);
            }
        }
        set(p, 1, "duration1", lasts(960, TimeUnit::Day, false));
        set(p, 4, "duration1", lasts(480, TimeUnit::Day, false));
        set(p, 1, "flag2", Flag(true));
        set(p, 1, "text1", words("Red"));
        p.resources = vec![Resource::work(20, "Ana", 25.0), Resource::work(21, "Ben", 30.0)];
        p.resources[0].custom.insert(key("text1"), words("North"));
    })
}

/// Every field of a task and of a resource, one kind at a time and all together, changed and emptied again.
#[test]
fn values_are_written() {
    let filled = with_crew();
    let fill = |p: &mut Project, which: &dyn Fn(FieldKey) -> bool| {
        let all = || FieldKey::all().filter(|k| which(*k)).map(|k| (k, some(k)));
        p.tasks[4].custom.extend(all());
        p.resources.iter_mut().find(|r| r.uid == ANA).unwrap().custom.extend(all());
    };
    let kinds = [
        FieldKind::Text, FieldKind::Number, FieldKind::Cost, FieldKind::Date, FieldKind::Start, FieldKind::Finish, FieldKind::Duration,
        FieldKind::Flag,
    ];
    for kind in kinds {
        let out = written(&format!("cf-{kind:?}"), &filled, |p| fill(p, &|k| k.kind == kind && k.number % 3 == 1));
        written(&format!("cf-{kind:?}-other"), &out, |p| {
            // One is changed, one goes, and one comes.
            let custom = &mut p.tasks[4].custom;
            custom.remove(&FieldKey::new(kind, 1).unwrap());
            custom.insert(FieldKey::new(kind, 2).unwrap(), some(FieldKey::new(kind, 2).unwrap()));
            if kind != FieldKind::Flag {
                custom.insert(FieldKey::new(kind, 4).unwrap(), some(FieldKey::new(kind, 7).unwrap()));
            }
        });
    }
    let all = written("cf-all", &filled, |p| fill(p, &|_| true));
    written("cf-all-again", &all, |p| p.tasks[0].custom = p.tasks[4].custom.clone());
    written("cf-all-gone", &all, |p| {
        p.tasks[4].custom.clear();
        p.resources.iter_mut().for_each(|r| r.custom.clear());
    });
    // A task and a resource that are new themselves, and a phase.
    written("cf-new", &phases(), |p| {
        let mut t = Task::new(40, "New", days(2));
        t.custom.extend(["text1", "flag1", "number20", "duration10"].map(|n| (key(n), some(key(n)))));
        p.tasks.push(t);
        let mut r = Resource::work(41, "New one", 10.0);
        r.custom.extend(["text1", "flag1", "flag10", "number20", "duration10"].map(|n| (key(n), some(key(n)))));
        p.resources.push(r);
        ["text1", "number1", "flag1", "finish1"].iter().for_each(|n| set(p, 0, n, some(key(n))));
    });
    // As much as Microsoft Project takes.
    written("cf-limits", &filled, |p| {
        set(p, 0, "text1", Text("x".repeat(255)));
        set(p, 0, "text2", words("  \"quoted\" & <tags>  end"));
        set(p, 0, "number1", Number(99_999_999_999_999.0));
        set(p, 0, "number2", Number(-0.000_123_456_789));
        set(p, 0, "cost1", Number(-100_000_000_000.0));
        set(p, 0, "cost2", Number(0.01));
        set(p, 0, "duration1", lasts(3600 * 9600, TimeUnit::Month, false));
        set(p, 0, "duration2", lasts(1, TimeUnit::Minute, true));
        set(p, 0, "date1", at("1984-01-02T08:00:00"));
        set(p, 0, "date2", at("2149-12-30T23:59:00"));
    });
}

#[test]
fn names_are_written() {
    let filled = phases();
    let named = written("cf-named", &filled, |p| {
        describe(p, OfTask, "text1", |f| f.name = "Colour of the wall".into());
        describe(p, OfTask, "flag20", |f| f.name = "Überprüft – 检查".into());
        describe(p, FieldOwner::Resource, "text1", |f| f.name = "Region".into());
        describe(p, OfTask, "number3", |f| f.name = "N".repeat(50));
    });
    written("cf-renamed", &named, |p| {
        describe(p, OfTask, "text1", |f| f.name = "Hue".into());
        describe(p, OfTask, "flag20", |f| f.name.clear());
        describe(p, OfTask, "date7", |f| f.name = "Inspected on".into());
        describe(p, FieldOwner::Resource, "text1", |f| f.name.clear());
    });
}

#[test]
fn lists_are_written() {
    let filled = phases();
    let texts = list(&[(words("Red"), "stop"), (words("Green"), ""), (words("Blue"), "cold")]);
    let listed = written("cf-listed", &filled, |p| describe(p, OfTask, "text1", |f| f.list = texts.clone()));
    written("cf-list-other", &listed, |p| describe(p, OfTask, "text1", |f| f.allow_other = true));
    written("cf-list-picked", &listed, |p| set(p, 5, "text1", words("Blue")));
    written("cf-list-named", &listed, |p| describe(p, OfTask, "text1", |f| f.name = "Colour".into()));
    // Another order, one more, one less, and other words for one.
    let moved = written("cf-list-moved", &listed, |p| {
        describe(p, OfTask, "text1", |f| {
            f.list = list(&[(words("Blue"), "cold"), (words("Yellow"), "new"), (words("Red"), "")]);
        })
    });
    written("cf-list-moved-again", &moved, |p| describe(p, OfTask, "text1", |f| f.list.reverse()));
    written("cf-list-gone", &moved, |p| describe(p, OfTask, "text1", |f| f.list.clear()));
    written("cf-list-to-formula", &moved, |p| {
        describe(p, OfTask, "text1", |f| (f.list, f.formula) = (vec![], Some("[Name] & \"!\"".into())))
    });
    // One of each kind, on tasks and on resources, all at once.
    let two = |a: CustomValue, b: CustomValue| list(&[(a, "the first"), (b, "")]);
    written("cf-lists", &listed, |p| {
        for owner in [OfTask, FieldOwner::Resource] {
            describe(p, owner, "text30", |f| f.list = two(words("One"), words("Two")));
            describe(p, owner, "number5", |f| f.list = two(Number(10.0), Number(2.5)));
            describe(p, owner, "cost2", |f| f.list = two(Number(100.0), Number(2500.5)));
            describe(p, owner, "date3", |f| f.list = two(at("2026-02-03T08:00:00"), at("2026-03-04T08:00:00")));
            describe(p, owner, "start3", |f| f.list = two(at("2026-02-03T08:00:00"), at("2026-03-04T08:00:00")));
            describe(p, owner, "finish3", |f| f.list = two(at("2026-02-03T17:00:00"), at("2026-03-04T17:00:00")));
            describe(p, owner, "duration2", |f| f.list = two(lasts(960, TimeUnit::Day, false), lasts(7200, TimeUnit::Week, false)));
        }
        ["number5", "cost2"].iter().zip([2.5, 100.0]).for_each(|(n, v)| set(p, 1, n, Number(v)));
        set(p, 1, "duration2", lasts(7200, TimeUnit::Week, false));
        set(p, 1, "date3", at("2026-02-03T08:00:00"));
        p.resources[1].custom.insert(key("text30"), words("Two"));
    });
    let many: Vec<ListItem> = (1..=400).map(|n| ListItem { value: Text(format!("Place {n}")), description: format!("no. {n}") }).collect();
    written("cf-list-long", &filled, |p| describe(p, OfTask, "text2", |f| f.list = many));
}

#[test]
fn formulas_are_written() {
    let filled = phases();
    let given = |f: &str| {
        let f = f.to_string();
        move |field: &mut CustomField| field.formula = Some(f)
    };
    let one = written("cf-formula", &filled, |p| describe(p, OfTask, "number2", given("[Number1] * 2")));
    written("cf-formula-other", &one, |p| describe(p, OfTask, "number2", given("IIf([Summary], 0, [Duration] / 480)")));
    written("cf-formula-gone", &one, |p| describe(p, OfTask, "number2", |f| f.formula = None));
    written("cf-formula-to-list", &one, |p| {
        empty(p, "number2");
        describe(p, OfTask, "number2", |f| (f.formula, f.list) = (None, list(&[(Number(1.0), ""), (Number(2.0), "")])))
    });
    // Over values that were typed, which go.
    let over = written("cf-formula-over", &filled, |p| describe(p, OfTask, "number1", given("Len([Name])")));
    written("cf-formula-over-gone", &over, |p| {
        describe(p, OfTask, "number1", |f| f.formula = None);
        empty(p, "number1");
        set(p, 1, "number1", Number(77.0));
    });
    // One of each kind, with dates that can be read two ways, and on summary tasks too.
    let every = written("cf-formulas", &filled, |p| {
        describe(p, OfTask, "text2", given("[Name] & \" / \" & [WBS] & \" #6/1/2026#\""));
        describe(p, OfTask, "date2", given("IIf([Start] > #2026-06-01#, [Finish], [Start])"));
        describe(p, OfTask, "date3", given("IIf([Start] > #2026-01-02 07:45#, #2026-02-03 10:30#, #2026-01-13#)"));
        describe(p, OfTask, "start2", given("DateAdd(\"d\", 3, [Start])"));
        describe(p, OfTask, "finish2", given("#2026-05-05 17:00#"));
        describe(p, OfTask, "duration3", given("[Duration] * 2"));
        describe(p, OfTask, "cost3", given("[Number1] * 12.5"));
        describe(p, OfTask, "flag3", given("[Number1] > 3"));
        describe(p, OfTask, "number3", |f| (f.formula, f.summary_formula) = (Some("[Number1] + 1".into()), true));
        describe(p, FieldOwner::Resource, "number4", given("Len([Name]) + 0.5"));
        describe(p, FieldOwner::Resource, "text4", given("[Text1] & \"?\""));
        describe(p, OfTask, "text1", |f| f.name = "Colour".into());
        describe(p, OfTask, "text3", given("[Colour]"));
    });
    written("cf-formulas-renamed", &every, |p| {
        describe(p, OfTask, "text1", |f| f.name = "Hue".into());
        describe(p, OfTask, "text3", given("[Hue]"));
        describe(p, OfTask, "number3", |f| f.summary_formula = false);
    });
    written("cf-formulas-moved", &every, |p| p.tasks[1].duration = days(9));
}

/// A date in a formula stands in the file in a way that nobody can take for another day.
#[test]
fn a_date_in_a_formula_is_not_taken_for_another() {
    let out = written("cf-formula-date", &phases(), |p| {
        describe(p, OfTask, "date2", |f| f.formula = Some("IIf([Start] > #2026-06-01#, #2026-02-03 10:30#, #2026-01-13#)".into()))
    });
    let back = plan(&out).properties.custom_fields;
    assert_eq!(
        back[0].formula.as_deref(),
        Some("IIf([Start] > DateSerial(2026,6,1), DateAdd(\"n\",630,DateSerial(2026,2,3)), #2026-01-13#)")
    );
}

#[test]
fn roll_ups_are_written() {
    use Rollup::*;
    let filled = phases();
    let ways = [Maximum, Minimum, CountAll, Sum, Average, AverageFirst, CountFirst, CountLeaves];
    for how in ways {
        written(&format!("cf-roll-{how:?}"), &filled, |p| {
            for (name, kind) in [("number1", FieldKind::Number), ("cost1", FieldKind::Cost), ("date1", FieldKind::Date), ("duration1", FieldKind::Duration), ("flag2", FieldKind::Flag)] {
                if how.fits(kind) {
                    describe(p, OfTask, name, |f| f.rollup = Some(how));
                }
            }
        });
    }
    let sum = written("cf-roll", &filled, |p| describe(p, OfTask, "number1", |f| f.rollup = Some(Sum)));
    written("cf-roll-value", &sum, |p| set(p, 3, "number1", Number(100.0)));
    written("cf-roll-other", &sum, |p| describe(p, OfTask, "number1", |f| f.rollup = Some(Average)));
    written("cf-roll-gone", &sum, |p| describe(p, OfTask, "number1", |f| f.rollup = None));
    written("cf-roll-task", &sum, |p| {
        let mut t = Task::new(60, "One more", days(1));
        (t.outline_level, t.custom) = (2, [(key("number1"), Number(1000.0))].into());
        p.tasks.insert(1, t);
    });
    written("cf-roll-formula", &filled, |p| {
        describe(p, OfTask, "number2", |f| (f.formula, f.rollup) = (Some("[Number1] * 2".into()), Some(Sum)))
    });
}

#[test]
fn pictures_are_written() {
    use IndicatorTest::*;
    let rule = |test: IndicatorTest, values: &[CustomValue], image: &str| Indicator { test, values: values.to_vec(), image: image.into() };
    let filled = phases();
    let one = written("cf-picture", &filled, |p| {
        describe(p, OfTask, "number1", |f| f.indicators = vec![rule(Greater, &[Number(3.0)], "circle-green"), rule(Any, &[], "flag-red")])
    });
    written("cf-picture-more", &one, |p| {
        describe(p, OfTask, "number1", |f| f.indicators.insert(1, rule(Within, &[Number(1.0), Number(3.0)], "circle-yellow")))
    });
    written("cf-picture-gone", &one, |p| describe(p, OfTask, "number1", |f| f.indicators.clear()));
    let tests = [Equals, NotEquals, Greater, Less, GreaterOrEqual, LessOrEqual, Within, NotWithin];
    written("cf-pictures", &filled, |p| {
        let of = |a: CustomValue, b: CustomValue| -> Vec<Indicator> {
            let images = core_model::INDICATOR_IMAGES.iter().cycle();
            tests.iter().zip(images).map(|(t, i)| rule(*t, &[a.clone(), b.clone()][..t.takes()], i)).collect()
        };
        describe(p, OfTask, "number1", |f| f.indicators = of(Number(1.0), Number(5.5)));
        describe(p, OfTask, "cost1", |f| f.indicators = of(Number(1.0), Number(5.5)));
        describe(p, OfTask, "date1", |f| f.indicators = of(at("2026-02-01T08:00:00"), at("2026-03-12T08:00:00")));
        describe(p, OfTask, "duration1", |f| f.indicators = of(lasts(480, TimeUnit::Day, false), lasts(2400, TimeUnit::Week, false)));
        describe(p, OfTask, "flag2", |f| f.indicators = vec![rule(Equals, &[Flag(true)], "check-green"), rule(Equals, &[Flag(false)], "cross-red")]);
        describe(p, OfTask, "text1", |f| {
            f.name = "Colour".into();
            f.indicators = [Contains, NotContains, ContainsExactly, Equals].map(|t| rule(t, &[words("Red")], "flag-blue")).into();
        });
        describe(p, OfTask, "number2", |f| (f.formula, f.indicators) = (Some("[Number1]*2".into()), of(Number(2.0), Number(8.0))));
        describe(p, FieldOwner::Resource, "text1", |f| f.indicators = vec![rule(Equals, &[words("North")], "square-green")]);
    });
}

/// What Microsoft Project itself saved, changed here: only what was changed is another one afterwards.
#[test]
fn fields_that_microsoft_project_described_change() {
    for (name, _) in test_plans().into_iter().filter(|(n, _)| n.starts_with("custom-") || n == "indicators" || n == "worn-custom-all") {
        let original = file(&format!("opx-{name}"));
        written(&format!("cf-of-{name}"), &original, |p| {
            let free = |k: &FieldKey| p.properties.custom_fields.iter().all(|f| f.key != *k);
            let [a, b] = [FieldKind::Text, FieldKind::Number].map(|kind| FieldKey::all().filter(|k| k.kind == kind).find(free).unwrap().to_string());
            [&a, &b].iter().for_each(|k| empty(p, k));
            describe(p, OfTask, &a, |f| f.list = list(&[(words("In"), "x"), (words("Out"), "")]));
            describe(p, OfTask, &b, |f| f.formula = Some("Len([Name])".into()));
            let last = p.tasks.len() - 1;
            set(p, last, &a, words("In"));
        });
    }
    let lists = file("opx-custom-listed");
    written("cf-of-list-changed", &lists, |p| {
        describe(p, OfTask, "text1", |f| {
            f.list.remove(2);
            f.list.push(ListItem { value: words("Added"), description: "here".into() });
        })
    });
}

#[test]
fn fields_that_a_file_has_no_room_for_are_refused() {
    let filled = phases();
    let says = |what: String, words: &str| assert!(what.contains(words), "{what}");
    for (name, value, words) in [
        ("text1", Text("x".repeat(256)), "more than 255 letters"),
        ("text1", words("two\nlines"), "more than one line"),
        ("number1", Number(1e14), "too large"),
        ("cost1", Number(-2e11), "too large"),
        ("duration1", lasts(40_000_000, TimeUnit::Day, false), "too large"),
        ("date1", at("1970-01-01T08:00:00"), "before 1984"),
    ] {
        says(refused(&filled, |p| set(p, 1, name, value)), words);
    }
    says(refused(&filled, |p| describe(p, OfTask, "text1", |f| f.name = "x".repeat(51))), "more than 50 letters");
    says(refused(&filled, |p| describe(p, OfTask, "flag1", |f| f.list = list(&[(Flag(true), "")]))), "Yes and No");
    says(refused(&filled, |p| describe(p, OfTask, "text1", |f| f.list = list(&[(words("a\tb"), "")]))), "more than one line");
    // A formula that is in the file and that cannot be read here is not written over.
    let unread = file("opx-custom-formulas");
    says(refused(&unread, |p| set(p, 1, "date4", at("2026-02-03T08:00:00"))), "has a formula in the file");
    says(refused(&unread, |p| describe(p, OfTask, "date4", |f| f.formula = Some("[Start]".into()))), "has a formula in the file");
    // Values that are not in a list that takes no others, and a list together with a roll-up.
    let listed = file("opx-custom-listed");
    says(refused(&listed, |p| set(p, 1, "text1", words("Violet"))), "not in the list of that field");
    says(refused(&listed, |p| describe(p, OfTask, "number3", |f| f.rollup = Some(core_model::Rollup::Sum))), "is rolled up");
    says(refused(&filled, |p| describe(p, OfTask, "text1", |f| f.list = list(&[(words("None has this"), "")]))), "its list does not have");
}
