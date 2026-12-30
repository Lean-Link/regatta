use regatta_mcp::{Server, LEGACY, MODERN};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn server() -> (Server, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (Server::new(dir.path().join("data")), dir)
}

/// Calls a tool the way a client does and gives back what it answered, and whether it refused.
fn tool(s: &mut Server, name: &str, args: Value) -> (Value, bool) {
    let request = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let answer = s.handle(&request).unwrap();
    assert_eq!(answer["id"], 7, "{answer}");
    let result = &answer["result"];
    let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("no text in {answer}"));
    assert_eq!(result["content"][0]["type"], "text");
    let refused = result["isError"] == true;
    (if refused { json!(text) } else { serde_json::from_str(text).unwrap() }, refused)
}
fn ok(s: &mut Server, name: &str, args: Value) -> Value {
    let (v, refused) = tool(s, name, args);
    assert!(!refused, "{name} was refused: {v}");
    v
}
fn refused(s: &mut Server, name: &str, args: Value) -> String {
    let (v, refused) = tool(s, name, args);
    assert!(refused, "{name} was not refused: {v}");
    v.as_str().unwrap().to_string()
}

/// A plan of three tasks in a chain, with two people. Gives the uids of the tasks.
fn small_plan(s: &mut Server) -> Vec<u64> {
    ok(s, "new_plan", json!({"start": "2026-01-05"}));
    let mut uids = vec![];
    for (name, fields) in [
        ("Design", json!({"duration": "3d", "resourceNames": "Ann"})),
        ("Build", json!({"duration": "5d", "resourceNames": "Bob"})),
        ("Test", json!({"duration": "2d", "resourceNames": "Ann"})),
    ] {
        uids.push(ok(s, "add_task", json!({"name": name, "fields": fields}))["uid"].as_u64().unwrap());
    }
    ok(s, "link_tasks", json!({"uids": uids}));
    uids
}

#[test]
fn an_older_client_shakes_hands_and_gets_its_own_protocol_version() {
    let (mut s, _d) = server();
    for version in LEGACY {
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}});
        let answer = s.handle(&hello).unwrap();
        assert_eq!(answer["result"]["protocolVersion"], version);
        assert_eq!(answer["result"]["serverInfo"]["name"], "regatta");
        assert!(answer["result"]["capabilities"]["tools"].is_object());
        // Nothing of the newer revision is mixed in.
        assert!(answer["result"].get("resultType").is_none());
    }
    // A version we do not know is answered with the newest one we do.
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}});
    assert_eq!(s.handle(&hello).unwrap()["result"]["protocolVersion"], LEGACY[0]);
    // Notifications are never answered.
    assert!(s.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    assert!(s.handle(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}})).is_none());
    assert_eq!(s.handle(&json!({"jsonrpc": "2.0", "id": "p", "method": "ping"})).unwrap(), json!({"jsonrpc": "2.0", "id": "p", "result": {}}));
}

#[test]
fn a_newer_client_asks_without_a_handshake() {
    let (mut s, _d) = server();
    let meta = |version: &str| json!({"io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {}});
    let discover = json!({"jsonrpc": "2.0", "id": "d", "method": "server/discover", "params": {"_meta": meta(MODERN)}});
    let answer = s.handle(&discover).unwrap();
    let result = &answer["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["supportedVersions"], json!([MODERN]));
    assert!(result["capabilities"]["tools"].is_object());
    assert_eq!(result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "regatta");

    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {"_meta": meta(MODERN)}});
    let result = &s.handle(&list).unwrap()["result"];
    assert_eq!(result["resultType"], "complete");
    assert!(result["tools"].as_array().unwrap().len() > 20);

    let call = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
        "name": "plan_summary", "arguments": {}, "_meta": meta(MODERN)}});
    let result = &s.handle(&call).unwrap()["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["isError"], false);

    // A version we do not speak is refused with the ones we do.
    let old = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": {"_meta": meta("2031-01-01")}});
    let error = &s.handle(&old).unwrap()["error"];
    assert_eq!(error["code"], -32022);
    assert_eq!(error["data"], json!({"supported": [MODERN], "requested": "2031-01-01"}));
}

#[test]
fn what_is_not_understood_is_answered_as_an_error() {
    let (mut s, _d) = server();
    let code = |v: Option<String>| serde_json::from_str::<Value>(&v.unwrap()).unwrap()["error"]["code"].as_i64().unwrap();
    assert_eq!(code(s.handle_line("{not json")), -32700);
    assert_eq!(code(s.handle_line("[1, 2]")), -32600);
    assert_eq!(code(s.handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#)), -32601);
    assert_eq!(code(s.handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"format_disk"}}"#)), -32602);
    assert!(s.handle_line("   ").is_none());
    // An answer to a question we never asked is passed over.
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","id":9,"result":{}}"#).is_none());
}

#[test]
fn every_tool_is_described_and_answers() {
    let (mut s, _d) = server();
    let list = s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap().clone();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for t in &tools {
        assert!(t["description"].as_str().unwrap().len() > 20, "{t}");
        assert_eq!(t["inputSchema"]["type"], "object");
        for needed in t["inputSchema"]["required"].as_array().unwrap() {
            assert!(t["inputSchema"]["properties"].get(needed.as_str().unwrap()).is_some(), "{t}");
        }
        // Whatever it is given, a listed tool answers as a tool, not as an unknown one.
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": t["name"], "arguments": {}}});
        assert!(s.handle(&call).unwrap()["result"]["content"].is_array(), "{}", t["name"]);
    }
    let reading: Vec<&str> =
        tools.iter().filter(|t| t["annotations"]["readOnlyHint"] == true).map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        reading,
        [
            "plan_summary", "list_tasks", "get_task", "inspect_task", "list_resources", "list_assignments", "get_resource",
            "list_calendars", "task_path", "work_over_time", "reports"
        ]
    );
    // A tool that changes something says whether it can take away what undo does not bring back.
    for t in tools.iter().filter(|t| t["annotations"]["readOnlyHint"] == false) {
        assert!(t["annotations"]["destructiveHint"].is_boolean(), "{}", t["name"]);
    }
    let hint = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap()["annotations"]["destructiveHint"].clone();
    assert_eq!((hint("add_task"), hint("set_task_fields"), hint("level_plan")), (json!(false), json!(false), json!(false)));
    assert_eq!((hint("save_plan"), hint("delete_tasks"), hint("open_plan")), (json!(true), json!(true), json!(true)));
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), tools.len());
}

#[test]
fn a_plan_is_built_read_and_changed() {
    let (mut s, _d) = server();
    let u = small_plan(&mut s);
    let summary = ok(&mut s, "plan_summary", json!({}));
    assert_eq!(summary["tasks"], 3);
    assert_eq!(summary["resources"], 2);
    assert_eq!(summary["workHours"], 80.0);
    assert_eq!(summary["finish"], "2026-01-16T17:00:00");
    assert_eq!(summary["unsavedChanges"], true);
    assert_eq!(summary["undo"], "Link tasks");

    let tasks = ok(&mut s, "list_tasks", json!({}));
    assert_eq!(tasks["total"], 3);
    let build = &tasks["tasks"][1];
    assert_eq!(build["name"], "Build");
    assert_eq!(build["id"], 2);
    assert_eq!(build["duration"], "5 days");
    assert_eq!(build["predecessors"], "1");
    assert_eq!(build["resources"], "Bob");
    assert_eq!(build["start"], "2026-01-08T08:00:00");
    assert_eq!(build["critical"], true);
    assert_eq!(ok(&mut s, "list_tasks", json!({"offset": 2, "limit": 5}))["tasks"].as_array().unwrap().len(), 1);

    // A change answers with the tasks that are different now: the one changed and those it pushed.
    let done = ok(&mut s, "set_task_fields", json!({"uids": [u[1]], "fields": {"duration": "2w", "predecessors": "1FS+1d"}}));
    let changed: Vec<&str> = done["changed"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(changed, ["Build", "Test"]);
    assert_eq!(done["finish"], "2026-01-26T17:00:00");
    let task = ok(&mut s, "get_task", json!({"uid": u[1]}));
    assert_eq!(task["predecessorsText"], "1FS+1 day");
    assert_eq!(task["successorIds"], json!([3]));
    assert_eq!(task["assignments"][0]["work"], 4800);

    // One bad field: nothing changes, and the plan says why.
    let why = refused(&mut s, "set_task_fields", json!({"uids": [u[0]], "fields": {"name": "Other", "duration": "soon"}}));
    assert!(why.contains("soon"), "{why}");
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["name"], "Design");
    // The same for a task that is added with fields it cannot have.
    let why = refused(&mut s, "add_task", json!({"name": "Extra", "fields": {"predecessors": "99"}}));
    assert!(why.ends_with("the task was not added"), "{why}");
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["tasks"], 3);

    // Outline, order, links.
    let phase = ok(&mut s, "add_task", json!({"name": "Phase", "index": 0, "level": 1}))["uid"].as_u64().unwrap();
    ok(&mut s, "indent_tasks", json!({"uids": u}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": phase}))["calc"]["summary"], true);
    ok(&mut s, "indent_tasks", json!({"uids": [u[2]], "outdent": true}));
    ok(&mut s, "unlink_tasks", json!({"uids": [u[2]]}));
    ok(&mut s, "move_tasks", json!({"uids": [u[2]], "index": 0}));
    assert_eq!(ok(&mut s, "list_tasks", json!({}))["tasks"][0]["name"], "Test");
    let gone = ok(&mut s, "delete_tasks", json!({"uids": [phase]}));
    assert_eq!(gone["removedTasks"], 3);
    let back = ok(&mut s, "undo", json!({"steps": 2}));
    assert_eq!(back["undone"], json!(["Delete", "Move tasks"]));
    assert_eq!(ok(&mut s, "redo", json!({}))["redone"], json!(["Move tasks"]));
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["tasks"], 4);
}

#[test]
fn resources_baselines_leveling_and_the_other_commands() {
    let (mut s, _d) = server();
    let u = small_plan(&mut s);
    // A new resource is made by its first field and keeps the others.
    let made = ok(&mut s, "set_resource", json!({"fields": {"name": "Carla", "standardRate": "40", "maxUnits": "50%"}}));
    assert_eq!(made["added"], true);
    assert_eq!(made["resource"]["name"], "Carla");
    assert_eq!(made["resource"]["maxUnits"], 0.5);
    let carla = made["resource"]["uid"].as_u64().unwrap();
    // A field it cannot have: none of them is kept.
    let why = refused(&mut s, "set_resource", json!({"uid": carla, "fields": {"group": "Paint", "kind": "robot"}}));
    assert!(why.contains("nothing was changed"), "{why}");
    let people = ok(&mut s, "list_resources", json!({}));
    let names: Vec<&str> = people["resources"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Ann", "Bob", "Carla"]);
    assert_eq!(people["resources"][2]["group"], "");
    assert_eq!(people["resources"][2]["standardRate"], 40.0);

    // Two tasks of Ann at once: she is overallocated until the plan is leveled.
    ok(&mut s, "unlink_tasks", json!({"uids": [u[2]]}));
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["overallocated"], json!(["Ann"]));
    assert_eq!(ok(&mut s, "list_resources", json!({}))["resources"][0]["overallocated"], true);
    let leveled = ok(&mut s, "level_plan", json!({}));
    assert_eq!(leveled["leveling"]["unresolved"], 0);
    assert_eq!(leveled["leveling"]["moved"], 1);
    let test = leveled["changed"].as_array().unwrap().iter().find(|t| t["name"] == "Test").unwrap();
    assert_eq!(test["start"], "2026-01-08T08:00:00");
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["overallocated"], json!([]));
    ok(&mut s, "clear_leveling", json!({}));
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["overallocated"], json!(["Ann"]));

    ok(&mut s, "set_baseline", json!({}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["baselines"][0]["number"], 0);
    ok(&mut s, "set_baseline", json!({"clear": true}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["baselines"], json!([]));

    ok(&mut s, "set_properties", json!({"properties": {"title": "Shed", "statusDate": "2026-01-09"}}));
    let summary = ok(&mut s, "plan_summary", json!({}));
    assert_eq!((&summary["title"], &summary["statusDate"]), (&json!("Shed"), &json!("2026-01-09T17:00:00")));
    assert!(ok(&mut s, "reports", json!({})).is_object());

    // The less common changes go through by the application's own names.
    ok(&mut s, "run_command", json!({"command": "assign", "args": {"task": u[1], "resource": carla, "units": 0.5}}));
    let on = ok(&mut s, "list_assignments", json!({"task": u[1]}));
    let who: Vec<&str> = on["assignments"].as_array().unwrap().iter().map(|a| a["resourceName"].as_str().unwrap()).collect();
    assert_eq!(who, ["Bob", "Carla"]);
    assert_eq!(ok(&mut s, "list_assignments", json!({"resource": carla}))["assignments"][0]["taskName"], "Build");
    ok(&mut s, "run_command", json!({"command": "splitTask", "args": {"uid": u[1], "at": "2026-01-09", "resume": "2026-01-14"}}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[1]}))["calc"]["parts"].as_array().unwrap().len(), 2);
    // Why a task is where it is.
    let why = ok(&mut s, "inspect_task", json!({"uid": u[1]}));
    assert!(why["factors"].is_array() && why["problems"].is_array() && why["name"] == "Build", "{why}");
    // Files, the safety copy and the window's own questions are not offered that way.
    for command in ["save", "open", "export", "autosave", "recover", "discardRecovery", "state", "new"] {
        let why = refused(&mut s, "run_command", json!({"command": command, "args": {"path": "C:/x.regatta"}}));
        assert!(why.contains("is not offered here"), "{why}");
    }
    ok(&mut s, "delete_resource", json!({"uid": carla}));
    assert_eq!(ok(&mut s, "list_resources", json!({}))["resources"].as_array().unwrap().len(), 2);
}

#[test]
fn plans_share_resources_through_a_pool() {
    let (mut s, d) = server();
    let file = |name: &str| d.path().join(name).display().to_string();
    // The pool: a plan with two people. Then a first plan that gives Ann a week of work.
    ok(&mut s, "new_plan", json!({"start": "2026-01-05"}));
    for name in ["Ann", "Bob"] {
        ok(&mut s, "set_resource", json!({"fields": {"name": name}}));
    }
    ok(&mut s, "save_plan", json!({"path": file("Pool.regatta")}));
    ok(&mut s, "new_plan", json!({"start": "2026-01-05"}));
    assert!(refused(&mut s, "share_resources", json!({})).contains("does not share"));
    let shared = ok(&mut s, "share_resources", json!({"pool": file("Pool.regatta")}));
    assert_eq!((&shared["sharing"], &shared["resources"]), (&json!(true), &json!(2)));
    ok(&mut s, "add_task", json!({"name": "Tiles", "fields": {"duration": "5d", "resourceNames": "Ann"}}));
    let saved = ok(&mut s, "save_plan", json!({"path": file("Roof.regatta")}));
    assert_eq!(saved.get("notes"), None);
    // A second plan sees that work, is overallocated by it, and levels around it.
    ok(&mut s, "new_plan", json!({"start": "2026-01-05"}));
    ok(&mut s, "share_resources", json!({"pool": file("Pool.regatta"), "poolWins": false}));
    let fence = ok(&mut s, "add_task", json!({"name": "Fence", "fields": {"duration": "2d", "resourceNames": "Ann"}}));
    let again = ok(&mut s, "share_resources", json!({}));
    assert_eq!(again["poolWins"], false);
    assert_eq!(again["changed"], false);
    assert_eq!(again["overallocated"], json!(["Ann"]));
    let work = &again["workInOtherPlans"][0];
    assert_eq!((&work["plan"], &work["task"], &work["resource"]), (&json!("Roof"), &json!("Tiles"), &json!("Ann")));
    let leveled = ok(&mut s, "level_plan", json!({}));
    assert_eq!(leveled["leveling"]["moved"], 1);
    assert_eq!(ok(&mut s, "get_task", json!({"uid": fence["uid"]}))["calc"]["start"], "2026-01-12T08:00:00");
    // Back to its own resources: the one it uses stays, the work of the other plan no longer counts.
    let own = ok(&mut s, "share_resources", json!({"ownResources": true}));
    assert_eq!(own, json!({"sharing": false, "resources": 1}));
}

#[test]
fn files_are_written_only_when_asked_and_unsaved_work_is_not_dropped() {
    let (mut s, d) = server();
    small_plan(&mut s);
    let at = |name: &str| d.path().join(name).to_str().unwrap().to_string();
    // Nothing is on disk yet, and there is no file to save to.
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
    assert!(refused(&mut s, "save_plan", json!({})).contains("choose where"));
    assert!(refused(&mut s, "save_plan", json!({"path": at("Plan.xml")})).contains(".regatta"));
    assert!(refused(&mut s, "export_plan", json!({"kind": "xml", "path": at("Plan.regatta")})).contains(".xml"));
    assert!(refused(&mut s, "export_plan", json!({"kind": "docx", "path": at("Plan.docx")})).contains("docx"));
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);

    // Unsaved changes are not given up without being told to.
    assert!(refused(&mut s, "new_plan", json!({})).contains("not saved"));
    assert!(refused(&mut s, "open_plan", json!({"path": at("Other.regatta")})).contains("not saved"));
    assert_eq!(ok(&mut s, "save_plan", json!({"path": at("Plan.regatta")}))["title"], "Plan");
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["unsavedChanges"], false);
    for kind in ["xml", "csv", "json", "svg", "pdf"] {
        ok(&mut s, "export_plan", json!({"kind": kind, "path": at(&format!("Plan.{kind}"))}));
        assert!(std::fs::metadata(at(&format!("Plan.{kind}"))).unwrap().len() > 100);
    }

    // A change, saved without a path, goes to the file the plan came from.
    ok(&mut s, "new_plan", json!({}));
    let opened = ok(&mut s, "open_plan", json!({"path": at("Plan.regatta")}));
    assert_eq!((&opened["tasks"], &opened["title"]), (&json!(3), &json!("Plan")));
    let uid = ok(&mut s, "list_tasks", json!({}))["tasks"][0]["uid"].clone();
    ok(&mut s, "set_task_fields", json!({"uids": [uid], "fields": {"name": "Drawings"}}));
    ok(&mut s, "save_plan", json!({}));
    ok(&mut s, "new_plan", json!({}));
    ok(&mut s, "open_plan", json!({"path": at("Plan.regatta")}));
    assert_eq!(ok(&mut s, "list_tasks", json!({}))["tasks"][0]["name"], "Drawings");
    // Microsoft Project XML opens too; with discard, unsaved changes are let go.
    ok(&mut s, "set_task_fields", json!({"uids": [uid], "fields": {"name": "Sketches"}}));
    let xml = ok(&mut s, "open_plan", json!({"path": at("Plan.xml"), "discard": true}));
    assert_eq!(xml["tasks"], 3);
    assert_eq!(ok(&mut s, "list_tasks", json!({}))["tasks"][0]["name"], "Design");
    assert!(refused(&mut s, "open_plan", json!({"path": at("Missing.regatta")})).len() > 5);
    // No safety copy was left anywhere.
    assert!(!d.path().join("data").exists());
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 6);
}

#[test]
fn a_file_that_is_there_is_replaced_only_when_told_to() {
    let (mut s, d) = server();
    small_plan(&mut s);
    let at = |name: &str| d.path().join(name).to_str().unwrap().to_string();
    let theirs = b"somebody else's file".as_slice();
    let calls = |name: &str, more: Value| {
        let mut args = json!({"path": at(name)});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };

    for kind in ["xml", "csv", "json", "svg", "pdf"] {
        let name = format!("theirs.{kind}");
        std::fs::write(at(&name), theirs).unwrap();
        for more in [json!({"kind": kind}), json!({"kind": kind, "overwrite": false}), json!({"kind": kind, "overwrite": "true"})] {
            assert!(refused(&mut s, "export_plan", calls(&name, more)).contains("already"), "{kind}");
            assert_eq!(std::fs::read(at(&name)).unwrap(), theirs, "{kind}");
        }
        ok(&mut s, "export_plan", calls(&name, json!({"kind": kind, "overwrite": true})));
        assert_ne!(std::fs::read(at(&name)).unwrap(), theirs, "{kind}");
    }

    std::fs::write(at("theirs.regatta"), theirs).unwrap();
    assert!(refused(&mut s, "save_plan", calls("theirs.regatta", json!({}))).contains("already"));
    assert_eq!(std::fs::read(at("theirs.regatta")).unwrap(), theirs);
    // The refused save left the plan as it was: without a file, and not saved.
    assert!(refused(&mut s, "save_plan", json!({})).contains("choose where"));
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["unsavedChanges"], true);
    ok(&mut s, "save_plan", calls("theirs.regatta", json!({"overwrite": true})));

    // The plan's own file is saved to again without a word, with its path or without.
    ok(&mut s, "save_plan", json!({}));
    ok(&mut s, "save_plan", calls("theirs.regatta", json!({})));

    // Another plan of Microsoft Project's stays, whatever the call says.
    std::fs::write(at("theirs.mpp"), theirs).unwrap();
    for (tool, more) in [("save_plan", json!({"overwrite": true})), ("export_plan", json!({"kind": "mpp", "overwrite": true}))] {
        refused(&mut s, tool, calls("theirs.mpp", more));
        assert_eq!(std::fs::read(at("theirs.mpp")).unwrap(), theirs, "{tool}");
    }
}

#[test]
fn the_program_speaks_over_standard_input_and_output() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_regatta-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    fn ask(input: &mut impl Write, output: &mut impl BufRead, message: Value) -> Value {
        writeln!(input, "{message}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    let mut ask = |input: &mut std::process::ChildStdin, message: Value| ask(input, &mut output, message);
    let hello = ask(&mut input, json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    // A notification has no answer: the next line is the answer to the next question.
    writeln!(input, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).unwrap();
    let list = ask(&mut input, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    assert_eq!(list["id"], 2);
    let added = ask(&mut input, json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
        "name": "add_task", "arguments": {"name": "Line\nbreak"}}}));
    let text = added["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap()["changed"][0]["name"], "Line\nbreak");
    // Closing its input ends it.
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn an_mpp_file_is_opened_changed_and_saved() {
    let (mut s, d) = server();
    let file = d.path().join("left-out.mpp").to_str().unwrap().to_string();
    std::fs::copy(format!("{}/../../testdata/mpp/opx-left-out.mpp", env!("CARGO_MANIFEST_DIR")), &file).unwrap();
    let before = std::fs::read(&file).unwrap();
    let opened = ok(&mut s, "open_plan", json!({"path": file}));
    assert_eq!(opened["title"], "opx-left-out");
    // What only the original file keeps is said.
    assert!(opened["notes"].to_string().contains("Not shown here, but still in the file"), "{opened}");
    let task = ok(&mut s, "list_tasks", json!({}))["tasks"][0]["uid"].clone();
    ok(&mut s, "set_task_fields", json!({"uids": [task], "fields": {"name": "Changed"}}));
    // A copy for somebody else: the plan goes on in its own file.
    let path = |name: &str| d.path().join(name).to_str().unwrap().to_string();
    let sent = ok(&mut s, "export_plan", json!({"kind": "mpp", "path": path("sent.mpp")}));
    assert_eq!(sent["exported"], path("sent.mpp"));
    assert!(refused(&mut s, "export_plan", json!({"kind": "mpp", "path": file})).contains("there already"));
    assert!(refused(&mut s, "save_plan", json!({"path": path("sent.mpp")})).contains("another plan"));
    assert!(refused(&mut s, "save_plan", json!({"path": path("plan.xml")})).contains(".regatta or .mpp"));
    assert_eq!(std::fs::read(&file).unwrap(), before);

    let saved = ok(&mut s, "save_plan", json!({}));
    assert_eq!(saved["saved"], file);
    assert!(saved["notes"].to_string().contains("(before Regatta)"), "{saved}");
    assert_eq!(std::fs::read(path("left-out (before Regatta).mpp")).unwrap(), before);
    for name in ["left-out.mpp", "sent.mpp"] {
        ok(&mut s, "open_plan", json!({"path": path(name)}));
        assert_eq!(ok(&mut s, "list_tasks", json!({}))["tasks"][0]["name"], "Changed");
    }
    // A new plan becomes an .mpp too, and goes on there.
    small_plan(&mut s);
    ok(&mut s, "save_plan", json!({"path": path("new.mpp")}));
    ok(&mut s, "undo", json!({}));
    assert_eq!(ok(&mut s, "save_plan", json!({}))["saved"], path("new.mpp"));
}

/// The commands `run_command` takes, as its description lists them for the client.
fn commands(s: &mut Server) -> Vec<String> {
    let list = s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    let run = tools.iter().find(|t| t["name"] == "run_command").unwrap();
    let names = run["inputSchema"]["properties"]["command"]["enum"].as_array().unwrap();
    names.iter().map(|n| n.as_str().unwrap().to_string()).collect()
}

#[test]
fn the_repairs_inspect_names_can_be_made() {
    let (mut s, _d) = server();
    let u = small_plan(&mut s);
    let offered = commands(&mut s);
    // Build is scheduled by hand and begins before Design ends; Test is taken off its link, so Ann has two tasks at once.
    ok(&mut s, "set_task_fields", json!({"uids": [u[1]], "fields": {"mode": "manual", "start": "2026-01-05"}}));
    ok(&mut s, "unlink_tasks", json!({"uids": [u[2]]}));
    let why = ok(&mut s, "inspect_task", json!({"uid": u[1]}));
    assert_eq!(why["problems"][0]["kind"], "links", "{why}");
    let repairs: Vec<&str> = why["repairs"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
    assert!(repairs.contains(&"respectLinks"), "{why}");
    // Whatever inspect names is either a command that is passed on, or one of the two the description sends elsewhere.
    for uid in &u {
        for repair in ok(&mut s, "inspect_task", json!({"uid": uid}))["repairs"].as_array().unwrap() {
            let repair = repair.as_str().unwrap();
            assert!(offered.iter().any(|c| c == repair) || ["autoSchedule", "teamPlanner"].contains(&repair), "{repair}");
        }
    }
    let done = ok(&mut s, "run_command", json!({"command": "respectLinks", "args": {"tasks": [u[1]]}}));
    assert_eq!(done["undo"], "Respect links");
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[1]}))["calc"]["start"], "2026-01-08T08:00:00");
    let why = ok(&mut s, "inspect_task", json!({"uid": u[1]}));
    assert!(why["problems"].as_array().unwrap().iter().all(|p| p["kind"] != "links"), "{why}");

    // Test waits until Ann is free of Design.
    let why = ok(&mut s, "inspect_task", json!({"uid": u[2]}));
    assert!(why["repairs"].as_array().unwrap().contains(&json!("reschedule")), "{why}");
    ok(&mut s, "run_command", json!({"command": "reschedule", "args": {"uid": u[2]}}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[2]}))["calc"]["start"], "2026-01-08T08:00:00");
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["overallocated"], json!([]));
}

#[test]
fn tasks_move_by_days_and_to_the_status_date() {
    let (mut s, _d) = server();
    let u = small_plan(&mut s);
    let moved = ok(&mut s, "run_command", json!({"command": "shiftTasks", "args": {"uids": [u[0]], "days": 2}}));
    assert_eq!(moved["undo"], "Move task forward");
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["calc"]["start"], "2026-01-07T08:00:00");
    ok(&mut s, "run_command", json!({"command": "shiftTasks", "args": {"uids": [u[0]], "days": -1}}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["calc"]["start"], "2026-01-06T08:00:00");
    assert!(refused(&mut s, "run_command", json!({"command": "shiftTasks", "args": {"uids": [u[0]], "days": 0}})).contains("how far"));

    // Work that is not done and lies before the status date goes on after it.
    ok(&mut s, "set_properties", json!({"properties": {"statusDate": "2026-01-12"}}));
    ok(&mut s, "run_command", json!({"command": "moveToStatus", "args": {"uids": [u[0]], "part": "incomplete"}}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["calc"]["start"], "2026-01-13T08:00:00");
    let why = refused(&mut s, "run_command", json!({"command": "moveToStatus", "args": {"uids": [u[0]], "part": "completed"}}));
    assert!(why.contains("Nothing to move"), "{why}");
}

#[test]
fn calendars_resources_and_the_wbs_code_are_read_and_changed() {
    let (mut s, _d) = server();
    let u = small_plan(&mut s);
    // What putCalendar takes is what list_calendars gives.
    let before = ok(&mut s, "list_calendars", json!({}));
    let count = before["calendars"].as_array().unwrap().len();
    assert_eq!(before["projectCalendar"], before["calendars"][0]["uid"]);
    ok(&mut s, "run_command", json!({"command": "newCalendar", "args": {"name": "Site"}}));
    let after = ok(&mut s, "list_calendars", json!({}));
    assert_eq!(after["calendars"].as_array().unwrap().len(), count + 1);
    let mut site = after["calendars"].as_array().unwrap().iter().find(|c| c["name"] == "Site").unwrap().clone();
    site["exceptions"] = json!([{"name": "Closed", "from": "2026-01-06", "to": "2026-01-06"}]);
    ok(&mut s, "run_command", json!({"command": "putCalendar", "args": {"calendar": site}}));
    ok(&mut s, "set_task_fields", json!({"uids": [u[0]], "fields": {"calendar": site["uid"], "ignoreResourceCalendar": true}}));
    // Three days of work with Tuesday closed end on Thursday.
    assert_eq!(ok(&mut s, "get_task", json!({"uid": u[0]}))["calc"]["finish"], "2026-01-08T17:00:00");
    let read = ok(&mut s, "list_calendars", json!({}));
    let site = read["calendars"].as_array().unwrap().iter().find(|c| c["name"] == "Site").unwrap();
    assert_eq!(site["exceptions"][0]["name"], "Closed");

    // A second rate table, which set_resource has no field for.
    let ann = ok(&mut s, "list_resources", json!({}))["resources"][0]["uid"].clone();
    let got = ok(&mut s, "get_resource", json!({"uid": ann}));
    assert_eq!(got["resource"]["name"], "Ann");
    assert_eq!(got["resource"]["rateTables"].as_array().unwrap().len(), 5);
    assert_eq!(got["assignments"].as_array().unwrap().len(), 2);
    let mut resource = got["resource"].clone();
    resource["rateTables"][1] = json!([{"standard": 55.0}, {"from": "2026-02-02T08:00:00", "standard": 60.0}]);
    ok(&mut s, "run_command", json!({"command": "putResource", "args": {"resource": resource}}));
    let got = ok(&mut s, "get_resource", json!({"uid": ann}));
    assert_eq!(got["resource"]["rateTables"][1][1]["standard"], 60.0);
    assert!(refused(&mut s, "get_resource", json!({"uid": 9999})).contains("does not exist"));

    // The mask of the WBS codes, read back with the properties.
    let code = json!({"prefix": "P-", "levels": [{"sequence": "numbers", "length": 0, "separator": "."}]});
    ok(&mut s, "run_command", json!({"command": "setWbsCode", "args": {"code": code}}));
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["properties"]["wbsCode"]["prefix"], "P-");
    ok(&mut s, "run_command", json!({"command": "setWbsCode", "args": {"code": null}}));
    assert_eq!(ok(&mut s, "plan_summary", json!({}))["properties"].get("wbsCode"), None);
}

#[test]
fn the_path_of_a_task_and_its_work_over_time_are_read() {
    let (mut s, _d) = server();
    let u = small_plan(&mut s);
    let path = ok(&mut s, "task_path", json!({"uid": u[1]}));
    let names = |list: &str| -> Vec<String> {
        path[list].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!((names("predecessors"), names("driving")), (vec!["Design".to_string()], vec!["Design".to_string()]));
    assert_eq!((names("successors"), names("driven")), (vec!["Test".to_string()], vec!["Test".to_string()]));
    assert_eq!(path["predecessors"][0]["id"], 1);

    // Design Mon to Wed, Build Thu to Wed, Test Thu and Fri: two weeks, 80 hours in all.
    let weeks = ok(&mut s, "work_over_time", json!({}));
    assert_eq!(weeks["by"], "week");
    let rows = weeks["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let build = rows.iter().find(|r| r["taskName"] == "Build").unwrap();
    assert_eq!(build["periods"], json!([
        {"from": "2026-01-05", "hours": 16.0, "hoursDone": 0.0, "cost": 0.0},
        {"from": "2026-01-12", "hours": 24.0, "hoursDone": 0.0, "cost": 0.0},
    ]));
    let all: f64 = rows.iter().flat_map(|r| r["periods"].as_array().unwrap()).map(|p| p["hours"].as_f64().unwrap()).sum();
    assert_eq!(all, 80.0);
    assert_eq!(weeks["overallocations"], json!([]));

    // By day, for Ann, in the first week only: her three days of Design.
    let ann = ok(&mut s, "list_resources", json!({}))["resources"][0]["uid"].clone();
    let days = ok(&mut s, "work_over_time", json!({"by": "day", "resource": ann, "to": "2026-01-11"}));
    let rows = days["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    let on: Vec<&str> = rows[0]["periods"].as_array().unwrap().iter().map(|p| p["from"].as_str().unwrap()).collect();
    assert_eq!(on, ["2026-01-05", "2026-01-06", "2026-01-07"]);
    assert_eq!(ok(&mut s, "work_over_time", json!({"by": "month"}))["assignments"][1]["periods"][0]["from"], "2026-01-01");
    // Two of her tasks at once show as a stretch with too much to do, with her name.
    ok(&mut s, "unlink_tasks", json!({"uids": [u[2]]}));
    let over = ok(&mut s, "work_over_time", json!({"resource": ann}));
    assert_eq!(over["overallocations"][0]["resourceName"], "Ann");
    assert!(refused(&mut s, "work_over_time", json!({"by": "hour"})).contains("'day', 'week' or 'month'"));
    assert!(refused(&mut s, "work_over_time", json!({"from": "soon"})).contains("a date such as"));
}

#[test]
fn a_plan_starts_from_a_template() {
    let (mut s, _d) = server();
    let made = ok(&mut s, "new_plan", json!({"template": "construction", "start": "2026-03-02"}));
    assert!(made["tasks"].as_u64().unwrap() > 5 && made["resources"].as_u64().unwrap() > 0, "{made}");
    assert_eq!(made["start"], "2026-03-02T08:00:00");
    assert!(refused(&mut s, "new_plan", json!({"template": "spaceship"})).contains("no such template"));
}

#[test]
fn another_plan_is_inserted_and_linked_to() {
    let (mut s, d) = server();
    let file = |name: &str| d.path().join(name).to_str().unwrap().to_string();
    small_plan(&mut s);
    ok(&mut s, "save_plan", json!({"path": file("Part.regatta")}));
    ok(&mut s, "new_plan", json!({"start": "2026-01-05"}));
    let own = ok(&mut s, "add_task", json!({"name": "Handover", "fields": {"duration": "1d"}}))["uid"].clone();

    // The other plan as one task, with its ten days.
    let done = ok(&mut s, "other_plans", json!({"action": "insert", "path": file("Part.regatta")}));
    let part = done["inserted"].clone();
    let task = ok(&mut s, "get_task", json!({"uid": part}));
    assert_eq!((&task["name"], &task["calc"]["finish"]), (&json!("Part"), &json!("2026-01-16T17:00:00")));

    // Handover waits for the last task of the other plan.
    ok(&mut s, "other_plans", json!({"action": "link", "uid": own, "path": file("Part.regatta"), "id": 3}));
    let task = ok(&mut s, "get_task", json!({"uid": own}));
    assert_eq!(task["outside"][0]["name"], "Test");
    assert_eq!(task["calc"]["start"], "2026-01-19T08:00:00");
    let read = ok(&mut s, "other_plans", json!({"action": "update"}));
    assert_eq!(read["subprojects"]["updated"], 0);
    ok(&mut s, "other_plans", json!({"action": "unlink", "uid": own, "link": 0}));
    assert_eq!(ok(&mut s, "get_task", json!({"uid": own}))["calc"]["start"], "2026-01-05T08:00:00");

    // As a copy, its tasks and people are this plan's own.
    let copied = ok(&mut s, "other_plans", json!({"action": "copy", "path": file("Part.regatta")}));
    assert!(copied["inserted"].is_number(), "{copied}");
    let summary = ok(&mut s, "plan_summary", json!({}));
    assert_eq!(summary["resources"], 2);
    assert!(summary["tasks"].as_u64().unwrap() >= 5, "{summary}");
    // Other plans' files are read by the tool that says so, not by run_command.
    assert!(refused(&mut s, "other_plans", json!({"action": "delete"})).contains("action:"));
    for command in ["insertSubproject", "linkOutside", "unlinkOutside", "updateSubprojects", "sharePool"] {
        let why = refused(&mut s, "run_command", json!({"command": command, "args": {"path": file("Part.regatta")}}));
        assert!(why.contains("is not offered here"), "{why}");
    }
}
