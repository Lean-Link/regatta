//! A plan that goes back and forth: changed and saved here, opened, changed and saved in Microsoft Project, ten times.
//! This test runs before and after each of its turns.

use super::*;
use core_model::Uid;
use std::path::Path;

/// One of each kind of content.
const PLANS: [&str; 20] = [
    "house", "worn-house", "contours", "custom-all", "custom-formulas", "baselines-all", "progress", "days-of-people", "own-calendars",
    "split-people", "overtime", "leveled", "backwards", "manual", "wbs-levels", "notes", "recurring", "rates", "left-out", "linked-two",
];

/// The task that is changed there in every round: the first that is not a summary.
fn touched(p: &Project) -> Uid {
    p.tasks.iter().find(|t| !t.calc.summary).unwrap().uid
}
/// What is done here: another name, a new task, and the new task of two rounds ago deleted.
fn here(p: &mut Project, round: i64, new: Uid) {
    let uid = touched(p);
    p.tasks.iter_mut().find(|t| t.uid == uid).unwrap().name = format!("Named in round {round}");
    p.tasks.retain(|t| t.name != format!("New in round {}", round - 2));
    p.drop_dangling();
    p.tasks.push(Task::new(new, &format!("New in round {round}"), days(1)));
    scheduler::schedule(p).unwrap();
}
/// What is done there: another priority, and the new task takes twice as long.
fn there(p: &mut Project, round: i64) {
    let uid = touched(p);
    p.tasks.iter_mut().find(|t| t.uid == uid).unwrap().priority = 500 + round as u32;
    p.tasks.last_mut().unwrap().duration = days(2);
    scheduler::schedule(p).unwrap();
}

/// `MPP_ROUNDS` is the folder, `MPP_ROUND` the round that begins. After the tenth it leaves in `MPP_OUT` what
/// `microsoft_project_has_the_same_plan` needs to compare the plans with the XML of Microsoft Project as well.
#[test]
#[ignore = "needs Microsoft Project between the rounds"]
fn nothing_drifts_in_ten_rounds() {
    let folder = std::env::var("MPP_ROUNDS").unwrap();
    let round: i64 = std::env::var("MPP_ROUND").unwrap().parse().unwrap();
    let mut wrong = vec![];
    for name in PLANS {
        let at = |n: i64, end: &str| format!("{folder}/opx-r{n}-{name}{end}");
        let bytes = if round == 1 { file(&format!("opx-{name}")) } else { std::fs::read(at(round - 1, "-msp.mpp")).unwrap() };
        let mut p = plan(&bytes);
        // The plan as it must be: the first one with every change made since, never read from a file of a later round.
        let mut should = if round == 1 {
            p.clone()
        } else {
            let mut last: Project = serde_json::from_slice(&std::fs::read(at(round - 1, ".json")).unwrap()).unwrap();
            there(&mut last, round - 1);
            last
        };
        common::differences(&format!("opx-{name}: scheduled"), &bare(&p), &bare(&should), &mut wrong);
        if let (11.., Ok(out)) = (round, std::env::var("MPP_OUT")) {
            std::fs::write(format!("{out}/opx-w-way-{name}.mpp"), &bytes).unwrap();
            std::fs::write(format!("{out}/opx-w-way-{name}.json"), serde_json::to_vec(&should).unwrap()).unwrap();
        }
        if Path::new(&at(round, ".mpp")).exists() || round > 10 {
            continue;
        }
        let new = p.alloc_uid();
        here(&mut p, round, new);
        here(&mut should, round, new);
        let (out, _) = proven(&bytes, &p, now()).unwrap_or_else(|e| panic!("{name}, round {round}: {e}"));
        std::fs::write(at(round, ".mpp"), out).unwrap();
        std::fs::write(at(round, ".json"), serde_json::to_vec(&should).unwrap()).unwrap();
        std::fs::write(at(round, ".txt"), format!("{} {} {new}", 500 + round, touched(&p))).unwrap();
    }
    assert!(wrong.is_empty(), "round {round}, {} differences\n{}", wrong.len(), wrong.join("\n"));
}
