use regatta_cli::{run, DONE, FAILED, MISUSED, READ, WRITTEN};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs the program with these arguments. Gives the code it ends with, and what it wrote to standard output and error.
fn cli(args: &[&str]) -> (u8, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
    let (mut out, mut err) = (vec![], vec![]);
    let code = run(&args, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// A test plan that Microsoft Project saved, by its name without the ending.
fn plan(name: &str) -> String {
    format!("{}/../../testdata/mpp/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn info(file: &str) -> Value {
    let (code, out, err) = cli(&["info", file]);
    assert_eq!(code, DONE, "{err}");
    serde_json::from_str(&out).unwrap()
}

fn at(folder: &Path, name: &str) -> String {
    folder.join(name).to_str().unwrap().to_string()
}

/// The files of a folder, in order.
fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn an_mpp_becomes_every_format_and_stays_the_same_plan() {
    let d = tempfile::tempdir().unwrap();
    let source = plan("opx-house.mpp");
    let before = std::fs::read(&source).unwrap();
    let first = info(&source);
    assert!(first["tasks"].as_u64().unwrap() > 5 && first["cost"].as_f64().unwrap() > 0.0, "{first}");
    for kind in WRITTEN {
        let to = at(d.path(), &format!("plan.{kind}"));
        let (code, out, err) = cli(&["convert", &source, &to]);
        assert_eq!(code, DONE, "{kind}: {err}");
        assert_eq!(out.trim(), format!("Wrote {to}"));
        assert!(std::fs::metadata(&to).unwrap().len() > 100, "{kind}");
    }
    // What can be read again is the same plan: as many tasks, people and hours, the same dates and cost.
    for kind in READ {
        let again = info(&at(d.path(), &format!("plan.{kind}")));
        for figure in ["start", "finish", "tasks", "resources", "assignments", "workHours", "cost"] {
            assert_eq!(again[figure], first[figure], "{kind} {figure}");
        }
    }
    assert!(std::fs::read(at(d.path(), "plan.pdf")).unwrap().starts_with(b"%PDF"));
    assert!(std::fs::read_to_string(at(d.path(), "plan.svg")).unwrap().contains("<svg"));
    // The plan that was read is as it was, and nothing was left beside it or beside what was written.
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(files(d.path()).len(), WRITTEN.len());
}

#[test]
fn xml_and_our_own_files_go_to_mpp_and_back() {
    let d = tempfile::tempdir().unwrap();
    let source = plan("opx-links.xml");
    let first = info(&source);
    let (code, _, err) = cli(&["convert", &source, &at(d.path(), "links.mpp")]);
    assert_eq!(code, DONE, "{err}");
    let (code, _, err) = cli(&["convert", &at(d.path(), "links.mpp"), &at(d.path(), "links.regatta")]);
    assert_eq!(code, DONE, "{err}");
    // A .regatta made of an .mpp holds that file, so the way back to .mpp loses nothing.
    let (code, _, err) = cli(&["convert", &at(d.path(), "links.regatta"), &at(d.path(), "back.mpp")]);
    assert_eq!(code, DONE, "{err}");
    for file in ["links.mpp", "links.regatta", "back.mpp"] {
        let again = info(&at(d.path(), file));
        for figure in ["start", "finish", "tasks", "resources", "assignments", "workHours"] {
            assert_eq!(again[figure], first[figure], "{file} {figure}");
        }
    }
}

#[test]
fn what_could_not_be_kept_is_said() {
    let d = tempfile::tempdir().unwrap();
    let (code, out, err) = cli(&["convert", &plan("opx-left-out.mpp"), &at(d.path(), "left-out.xml")]);
    assert_eq!(code, DONE, "{err}");
    // One note a line, apart from the answer.
    assert!(err.lines().count() > 0 && err.lines().all(|l| l.starts_with("note: ")), "{err}");
    assert_eq!(out.lines().count(), 1);
    let about = info(&plan("opx-left-out.mpp"));
    assert_eq!(about["notes"].as_array().unwrap().len(), err.lines().count());
    assert_eq!(about["title"], "opx-left-out");
}

#[test]
fn a_file_that_is_there_is_kept_unless_told_otherwise() {
    let d = tempfile::tempdir().unwrap();
    let source = plan("opx-links.mpp");
    for kind in WRITTEN {
        let to = at(d.path(), &format!("there.{kind}"));
        std::fs::write(&to, "mine").unwrap();
        let (code, out, err) = cli(&["convert", &source, &to]);
        assert_eq!((code, out.as_str()), (FAILED, ""), "{kind}");
        assert!(err.contains("is there already") && err.contains("--force"), "{err}");
        assert_eq!(std::fs::read(&to).unwrap(), b"mine");
        let (code, _, err) = cli(&["convert", &source, &to, "--force"]);
        assert_eq!(code, DONE, "{kind}: {err}");
        assert!(std::fs::metadata(&to).unwrap().len() > 100, "{kind}");
    }
    // Nothing was left beside them.
    assert_eq!(files(d.path()).len(), WRITTEN.len());
    assert_eq!(info(&at(d.path(), "there.mpp"))["tasks"], info(&source)["tasks"]);

    // A plan is not written over itself, whatever the path is written like.
    let own = at(d.path(), "there.mpp");
    let before = std::fs::read(&own).unwrap();
    let other: PathBuf = [d.path(), Path::new("."), Path::new("there.mpp")].iter().collect();
    for to in [own.as_str(), other.to_str().unwrap()] {
        let (code, _, err) = cli(&["convert", &own, to, "--force"]);
        assert_eq!(code, FAILED);
        assert!(err.contains("over itself"), "{err}");
    }
    assert_eq!(std::fs::read(&own).unwrap(), before);
    let (code, _, err) = cli(&["convert", &source, d.path().to_str().unwrap(), "--force"]);
    assert_eq!(code, MISUSED, "{err}");
}

#[test]
fn a_chart_marks_what_it_is_asked_to() {
    let d = tempfile::tempdir().unwrap();
    let source = plan("opx-baselines.mpp");
    let chart = |name: &str, flags: &[&str]| {
        let to = at(d.path(), name);
        let mut args = vec!["convert", source.as_str(), to.as_str()];
        args.extend(flags);
        let (code, _, err) = cli(&args);
        assert_eq!(code, DONE, "{err}");
        std::fs::read_to_string(to).unwrap()
    };
    let plain = chart("plain.svg", &[]);
    assert_ne!(plain, chart("critical.svg", &["--critical"]));
    assert_ne!(plain, chart("baseline.svg", &["--baseline"]));
    // The marks are for charts only.
    let (code, _, err) = cli(&["convert", &source, &at(d.path(), "plan.xml"), "--critical"]);
    assert_eq!(code, MISUSED);
    assert!(err.contains(".svg or .pdf"), "{err}");
    assert!(!d.path().join("plan.xml").exists());
}

#[test]
fn what_cannot_be_done_says_why_and_ends_with_its_code() {
    let d = tempfile::tempdir().unwrap();
    let to = at(d.path(), "out.xml");
    let failed = |args: &[&str], code: u8, why: &str| {
        let (ended, out, err) = cli(args);
        assert_eq!((ended, out.as_str()), (code, ""), "{args:?}: {err}");
        assert!(err.contains(why), "{args:?}: {err}");
    };
    failed(&["convert", &at(d.path(), "missing.mpp"), &to], FAILED, "was not found");
    // Files that Microsoft Project protects or that are too old are refused with the way out.
    let other = |name: &str| format!("{}/../../testdata/mpp-other/{name}", env!("CARGO_MANIFEST_DIR"));
    failed(&["convert", &other("opx-password.mpp"), &to], FAILED, "password");
    failed(&["info", &other("opx-2007.mpp")], FAILED, "2007");
    // A file that is not what its name says.
    std::fs::write(at(d.path(), "broken.mpp"), "not a plan").unwrap();
    failed(&["info", &at(d.path(), "broken.mpp")], FAILED, "broken.mpp");
    std::fs::write(at(d.path(), "broken.regatta"), "not a plan").unwrap();
    failed(&["convert", &at(d.path(), "broken.regatta"), &to], FAILED, "broken.regatta");
    // Called wrongly.
    failed(&["convert", &plan("opx-links.mpp")], MISUSED, "two files");
    failed(&["convert", &plan("opx-links.mpp"), &at(d.path(), "out.docx")], MISUSED, ".pdf");
    failed(&["convert", &at(d.path(), "plan.docx"), &to], MISUSED, ".mpp, .xml, .regatta, .json");
    failed(&["convert", &plan("opx-links.mpp"), &to, "--fast"], MISUSED, "--fast is not an option");
    failed(&["info"], MISUSED, "one file");
    failed(&["info", &plan("opx-links.mpp"), "--force"], MISUSED, "--force is not an option");
    failed(&["print", &to], MISUSED, "'print' is not a command");
    failed(&["--force"], MISUSED, "convert or info");
    assert!(files(d.path()).iter().all(|f| f.starts_with("broken.")), "{:?}", files(d.path()));

    let (code, out, _) = cli(&["--help"]);
    assert!(code == DONE && out.contains("convert <from> <to>") && out.contains("info <file>"), "{out}");
    assert_eq!(cli(&[]).1, out);
    assert_eq!(cli(&["--version"]).1.trim(), format!("regatta-cli {}", env!("CARGO_PKG_VERSION")));
}

#[test]
fn the_program_itself_converts_and_ends_with_the_code() {
    let d = tempfile::tempdir().unwrap();
    let program = || Command::new(env!("CARGO_BIN_EXE_regatta-cli"));
    // A name that is not the whole path is looked for from where the program was started.
    let done = program().current_dir(d.path()).args(["convert", &plan("opx-links.mpp"), "links.pdf"]).output().unwrap();
    assert_eq!(done.status.code(), Some(0), "{}", String::from_utf8_lossy(&done.stderr));
    assert!(String::from_utf8_lossy(&done.stdout).trim().ends_with("links.pdf"));
    assert!(std::fs::read(d.path().join("links.pdf")).unwrap().starts_with(b"%PDF"));
    let again = program().current_dir(d.path()).args(["convert", &plan("opx-links.mpp"), "links.pdf"]).output().unwrap();
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).starts_with("error: "));
    assert_eq!(program().arg("nothing").output().unwrap().status.code(), Some(2));
}
