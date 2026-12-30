use app_core::App;
use core_model::Uid;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Desk {
    dir: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    /// A new, empty plan in a program of its own.
    fn app(&self) -> App {
        let mut a = App::new(self.dir.path().join("data"));
        a.call("new", &json!({"start": "2026-01-05"})).unwrap();
        a
    }
    /// A pool with Ann at 50 an hour and Bob, saved as Pool.regatta.
    fn pool(&self) -> PathBuf {
        let mut a = self.app();
        for (name, rate) in [("Ann", "50"), ("Bob", "30")] {
            a.call("setResourceField", &json!({"uid": null, "field": "name", "value": name})).unwrap();
            let uid = person(&a, name);
            a.call("setResourceField", &json!({"uid": uid, "field": "standardRate", "value": rate})).unwrap();
        }
        let path = self.file("Pool.regatta");
        a.call("save", &json!({"path": path})).unwrap();
        path
    }
}

fn person(a: &App, name: &str) -> Uid {
    a.project().resources.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("no {name}")).uid
}
fn people(a: &App) -> Vec<&str> {
    a.project().resources.iter().map(|r| r.name.as_str()).collect()
}
fn rate(a: &App, name: &str) -> f64 {
    a.project().resources.iter().find(|r| r.name == name).unwrap().rate_tables[0][0].standard
}
/// Adds a task of `days` days for `who` and gives its uid.
fn task(a: &mut App, name: &str, days: u32, who: &str) -> Uid {
    let index = a.project().tasks.len();
    a.call("addTask", &json!({"index": index, "name": name, "level": 1})).unwrap();
    let uid = a.project().tasks[index].uid;
    let fields = json!({"duration": format!("{days}d"), "resourceNames": who});
    a.call("setFields", &json!({"uids": [uid], "fields": fields})).unwrap();
    uid
}
fn span(a: &App, uid: Uid) -> String {
    let c = &a.project().task(uid).unwrap().calc;
    format!("{} > {}", c.start.format("%m-%d %H:%M"), c.finish.format("%m-%d %H:%M"))
}
fn fails(a: &mut App, cmd: &str, args: Value) -> String {
    a.call(cmd, &args).unwrap_err().to_string()
}
fn share(a: &mut App, pool: &Path) -> Value {
    a.call("sharePool", &json!({"path": pool})).unwrap()
}
/// The work of other plans this plan knows of, as "plan/task for person".
fn outside(a: &App) -> Vec<String> {
    let p = a.project();
    let link = p.properties.pool.as_ref().expect("the plan shares resources");
    link.outside.iter().map(|o| format!("{}/{} for {}", o.project, o.task, p.resource(o.resource).unwrap().name)).collect()
}
fn over(a: &mut App) -> Value {
    a.call("state", &json!({})).unwrap()["overallocated"].clone()
}

#[test]
fn a_plan_takes_the_pools_resources_and_keeps_its_own() {
    let d = Desk::new();
    let pool = d.pool();
    let mut a = d.app();
    // The plan has an Ann of its own, without a rate, and a Carla the pool does not know.
    let build = task(&mut a, "Build", 5, "ann,Carla");
    let before = a.project().clone();
    let v = share(&mut a, &pool);
    assert_eq!(v["pool"], json!({"resources": 2, "plans": 0, "changed": true}));
    // Matched by name, whatever the capitals: no second Ann. Bob came in from the pool. The
    // list is the pool's, in its order, and then what only this plan has.
    assert_eq!(people(&a), ["ann", "Bob", "Carla"]);
    // The pool's word counts: its rate is here now, and the task costs accordingly.
    assert_eq!(rate(&a, "ann"), 50.0);
    assert_eq!(a.project().task(build).unwrap().calc.cost, 2000.0);
    assert_eq!(v["properties"]["pool"]["poolWins"], true);
    assert_eq!(v["undo"], "Share resources");
    // It is one step to undo, and leaves nothing behind.
    a.call("undo", &json!({})).unwrap();
    assert_eq!(a.project().resources, before.resources);
    assert_eq!(a.project().properties, before.properties);
    a.call("redo", &json!({})).unwrap();
    assert_eq!(people(&a), ["ann", "Bob", "Carla"]);
    // Sharing has not written anything: the pool hears of this plan when the plan is saved.
    let mut p = d.app();
    p.call("open", &json!({"path": pool})).unwrap();
    assert_eq!(people(&p), ["Ann", "Bob"]);
    assert!(p.project().properties.sharers.is_empty());
    a.call("save", &json!({"path": d.file("A.regatta")})).unwrap();
    p.call("open", &json!({"path": pool})).unwrap();
    // Then it also gets the resource only this plan had.
    assert_eq!(people(&p), ["Ann", "Bob", "Carla"]);
    let sharer = &p.project().properties.sharers[0];
    assert_eq!((sharer.title.as_str(), sharer.work.len()), ("A", 2));
    assert_eq!(sharer.work[0].resource, "ann");
    assert!(sharer.path.as_ref().unwrap().ends_with("A.regatta"));
}

#[test]
fn work_in_another_plan_counts_and_leveling_waits_for_it() {
    let d = Desk::new();
    let pool = d.pool();
    let mut a = d.app();
    share(&mut a, &pool);
    let a1 = task(&mut a, "Frame", 5, "Ann");
    a.call("save", &json!({"path": d.file("A.regatta")})).unwrap();

    let mut b = d.app();
    share(&mut b, &pool);
    assert_eq!(outside(&b), ["A/Frame for Ann"]);
    // Bob is free in both plans; Ann is not.
    let b0 = task(&mut b, "Order", 2, "Bob");
    assert_eq!(over(&mut b), json!([]));
    let b1 = task(&mut b, "Paint", 3, "Ann");
    assert_eq!(over(&mut b), json!([person(&b, "Ann")]));
    assert!(b.project().task(b1).unwrap().calc.overallocated);
    assert!(!b.project().task(b0).unwrap().calc.overallocated);
    // The Team Planner shows where she is busy elsewhere, on a line of its own.
    let team = b.call("team", &json!({})).unwrap();
    let ann = team["rows"].as_array().unwrap().iter().find(|r| r["resource"] == person(&b, "Ann")).unwrap().clone();
    assert_eq!(ann["lanes"], 2);
    assert_eq!(ann["outside"][0]["project"], "A");
    assert_eq!(ann["outside"][0]["task"], "Frame");
    assert_eq!(ann["outside"][0]["finish"], "2026-01-09T17:00:00");
    assert_ne!(ann["outside"][0]["lane"], ann["items"][0]["lane"]);
    // Among the selected tasks alone nothing clashes: the other plan is not part of a selection.
    let v = b.call("level", &json!({"options": {"tasks": [b0, b1]}})).unwrap();
    assert_eq!(v["leveling"], json!({"moved": 0, "split": 0, "unresolved": 0}));
    // Leveling the plan lets the task here wait until she is free there.
    let v = b.call("level", &json!({})).unwrap();
    assert_eq!(v["leveling"], json!({"moved": 1, "split": 0, "unresolved": 0}));
    assert_eq!(span(&b, b1), "01-12 08:00 > 01-14 17:00");
    assert_eq!(span(&b, b0), "01-05 08:00 > 01-06 17:00");
    assert_eq!(over(&mut b), json!([]));
    b.call("save", &json!({"path": d.file("B.regatta")})).unwrap();

    // The first plan learns of it when it is opened again, without counting as changed.
    a.call("open", &json!({"path": d.file("A.regatta")})).unwrap();
    assert_eq!(outside(&a), ["B/Order for Bob", "B/Paint for Ann"]);
    assert!(!a.is_dirty());
    assert_eq!(over(&mut a), json!([]));
    // A task there that grows into her time here shows at once, and leveling cannot move work
    // that is under way elsewhere... but it can move this plan's own task.
    a.call("setField", &json!({"uid": a1, "field": "duration", "value": "7d"})).unwrap();
    assert_eq!(over(&mut a), json!([person(&a, "Ann")]));
    // A finished task is no longer in anybody's way.
    b.call("setField", &json!({"uid": b1, "field": "percentComplete", "value": 100})).unwrap();
    b.call("save", &json!({})).unwrap();
    let v = a.call("refreshPool", &json!({})).unwrap();
    assert_eq!(v["pool"]["changed"], true);
    assert_eq!(v["undo"], "Refresh resource pool");
    assert_eq!(outside(&a), ["B/Order for Bob"]);
    assert_eq!(over(&mut a), json!([]));
    // Reading it again finds nothing new and is not a step to undo.
    let v = a.call("refreshPool", &json!({})).unwrap();
    assert_eq!((&v["pool"]["changed"], &v["undo"]), (&json!(false), &json!("Refresh resource pool")));
}

#[test]
fn leveling_gives_the_dates_microsoft_project_gave() {
    // Seen in Microsoft Project on 2026-12-23: a 3-day task of Ann in one sharing plan, a 5-day
    // task of hers in another, both from Monday 5 January. Level All in the second moved its
    // task to Thursday 8 through Wednesday 14 and left the first plan alone.
    let d = Desk::new();
    let pool = d.pool();
    let mut a = d.app();
    share(&mut a, &pool);
    let paint = task(&mut a, "Paint", 3, "Ann");
    a.call("save", &json!({"path": d.file("A.regatta")})).unwrap();
    let mut b = d.app();
    share(&mut b, &pool);
    let frame = task(&mut b, "Frame", 5, "Ann");
    b.call("level", &json!({})).unwrap();
    assert_eq!(span(&b, frame), "01-08 08:00 > 01-14 17:00");
    b.call("save", &json!({"path": d.file("B.regatta")})).unwrap();
    a.call("open", &json!({"path": d.file("A.regatta")})).unwrap();
    assert_eq!(span(&a, paint), "01-05 08:00 > 01-07 17:00");
    assert_eq!(over(&mut a), json!([]));
}

#[test]
fn whose_word_counts_and_new_resources_travel_through_the_pool() {
    let d = Desk::new();
    let pool = d.pool();
    let mut a = d.app();
    share(&mut a, &pool);
    a.call("save", &json!({"path": d.file("A.regatta")})).unwrap();
    // This plan's word counts: the pool's rate does not replace its own, and saving tells the pool.
    let mut b = d.app();
    b.call("setResourceField", &json!({"uid": null, "field": "name", "value": "Ann"})).unwrap();
    let ann = person(&b, "Ann");
    b.call("setResourceField", &json!({"uid": ann, "field": "standardRate", "value": "70"})).unwrap();
    b.call("sharePool", &json!({"path": pool, "poolWins": false})).unwrap();
    assert_eq!((rate(&b, "Ann"), rate(&b, "Bob")), (70.0, 30.0));
    b.call("setResourceField", &json!({"uid": null, "field": "name", "value": "Dana"})).unwrap();
    b.call("save", &json!({"path": d.file("B.regatta")})).unwrap();
    // The other plan, where the pool's word counts, gets both on its next reading.
    a.call("refreshPool", &json!({})).unwrap();
    assert_eq!(rate(&a, "Ann"), 70.0);
    assert_eq!(people(&a), ["Ann", "Bob", "Dana"]);
    // Sharing again with the same pool keeps the name the pool knows the plan by.
    let id = b.project().properties.pool.as_ref().unwrap().id.clone();
    share(&mut b, &pool);
    let link = b.project().properties.pool.clone().unwrap();
    assert_eq!((link.id, link.pool_wins), (id, true));
}

#[test]
fn going_back_to_own_resources_and_taking_a_plan_off_the_pool() {
    let d = Desk::new();
    let pool = d.pool();
    let (mut a, mut b) = (d.app(), d.app());
    for (app, name, who) in [(&mut a, "A.regatta", "Ann"), (&mut b, "B.regatta", "Bob")] {
        share(app, &pool);
        task(app, "Work", 2, who);
        app.call("save", &json!({"path": d.file(name)})).unwrap();
    }
    let mut p = d.app();
    p.call("open", &json!({"path": pool})).unwrap();
    let titles = |p: &App| p.project().properties.sharers.iter().map(|s| s.title.clone()).collect::<Vec<_>>();
    assert_eq!(titles(&p), ["A", "B"]);
    // A stops sharing: it keeps the people it has given work and those the pool does not have,
    // and the pool forgets it at once.
    a.call("setResourceField", &json!({"uid": null, "field": "name", "value": "Own"})).unwrap();
    let v = a.call("unsharePool", &json!({})).unwrap();
    assert_eq!(v["properties"].get("pool"), None);
    assert_eq!(people(&a), ["Ann", "Own"]);
    // That is one step to take back.
    a.call("undo", &json!({})).unwrap();
    assert_eq!(people(&a), ["Ann", "Bob", "Own"]);
    assert!(a.project().properties.pool.is_some());
    a.call("redo", &json!({})).unwrap();
    assert!(fails(&mut a, "refreshPool", json!({})).contains("does not share"));
    p.call("open", &json!({"path": pool})).unwrap();
    assert_eq!(titles(&p), ["B"]);
    // The pool takes B off itself. B's next reading is unchanged; its next save puts it back.
    let id = p.project().properties.sharers[0].id.clone();
    assert!(fails(&mut p, "dropSharer", json!({"id": "nobody"})).contains("does not share"));
    p.call("dropSharer", &json!({"id": id})).unwrap();
    p.call("save", &json!({})).unwrap();
    p.call("open", &json!({"path": pool})).unwrap();
    assert!(titles(&p).is_empty());
}

#[test]
fn a_pool_that_is_open_keeps_what_sharing_plans_wrote_meanwhile() {
    let d = Desk::new();
    let pool = d.pool();
    // The pool is open in one window...
    let mut p = d.app();
    p.call("open", &json!({"path": pool})).unwrap();
    // ...while a plan starts sharing from it, brings a resource and saves.
    let mut a = d.app();
    share(&mut a, &pool);
    task(&mut a, "Work", 2, "Ann,Erik");
    a.call("save", &json!({"path": d.file("A.regatta")})).unwrap();
    // The pool is changed and saved from its window, which has not seen any of that.
    let bob = person(&p, "Bob");
    p.call("deleteResource", &json!({"uid": bob})).unwrap();
    p.call("save", &json!({})).unwrap();
    p.call("open", &json!({"path": pool})).unwrap();
    // The plan's word is still there, and so is what was done in the window.
    assert_eq!(people(&p), ["Ann", "Erik"]);
    assert_eq!(p.project().properties.sharers.len(), 1);
    assert_eq!(p.project().properties.sharers[0].work.len(), 2);
}

#[test]
fn what_cannot_be_shared_says_why_and_a_missing_pool_is_only_a_note() {
    let d = Desk::new();
    let pool = d.pool();
    let mut a = d.app();
    assert!(fails(&mut a, "sharePool", json!({"path": d.file("Plan.xml")})).contains(".regatta"));
    assert!(fails(&mut a, "sharePool", json!({"path": d.file("Nowhere.regatta")})).len() > 5);
    share(&mut a, &pool);
    a.call("save", &json!({"path": d.file("A.regatta")})).unwrap();
    assert!(fails(&mut a, "sharePool", json!({"path": d.file("A.regatta")})).contains("its own"));
    // A plan that shares cannot be a pool, and a pool cannot share.
    let mut b = d.app();
    assert!(fails(&mut b, "sharePool", json!({"path": d.file("A.regatta")})).contains("from a pool itself"));
    let mut p = d.app();
    p.call("open", &json!({"path": pool})).unwrap();
    assert!(fails(&mut p, "sharePool", json!({"path": d.file("A.regatta")})).contains("other plans share"));

    // The pool is moved away: the plan still opens and saves, and says what it could not do.
    std::fs::rename(&pool, d.file("Elsewhere.regatta")).unwrap();
    task(&mut a, "Work", 2, "Ann");
    let v = a.call("save", &json!({})).unwrap();
    assert!(v["notes"][0].as_str().unwrap().contains("was not found"), "{}", v["notes"]);
    assert!(!a.is_dirty());
    let v = a.call("open", &json!({"path": d.file("A.regatta")})).unwrap();
    assert!(v["notes"][0].as_str().unwrap().contains("as it was last read"), "{}", v["notes"]);
    assert_eq!(a.project().tasks.len(), 1);
    assert!(fails(&mut a, "refreshPool", json!({})).contains("was not found"));
    // Plan and pool moved into one folder together find each other by the file's name.
    let moved = d.file("moved");
    std::fs::create_dir(&moved).unwrap();
    std::fs::rename(d.file("Elsewhere.regatta"), moved.join("Pool.regatta")).unwrap();
    std::fs::rename(d.file("A.regatta"), moved.join("A.regatta")).unwrap();
    let v = a.call("open", &json!({"path": moved.join("A.regatta")})).unwrap();
    assert_eq!(v["notes"], json!([]));
    assert_eq!(a.call("save", &json!({})).unwrap().get("notes"), None);
    // The safety copy never tells the pool anything.
    task(&mut a, "More", 2, "Bob");
    a.call("autosave", &json!({})).unwrap();
    p.call("open", &json!({"path": moved.join("Pool.regatta")})).unwrap();
    assert_eq!(p.project().properties.sharers[0].work.len(), 1);
}
