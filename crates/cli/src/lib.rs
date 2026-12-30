//! Regatta on the command line.
//!
//! `convert` opens a plan file and writes it in another format, as the window's Open and Export do
//! ([`app_core::App::call`]), without the window. `info` says what is in a plan. Nothing but the
//! file that is asked for is written: the plan that is read stays as it is.

use app_core::App;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The endings of the files that can be read.
pub const READ: [&str; 4] = ["mpp", "xml", "regatta", "json"];
/// The endings of the files that can be written.
pub const WRITTEN: [&str; 7] = ["mpp", "xml", "regatta", "json", "csv", "svg", "pdf"];

/// The program ended as asked.
pub const DONE: u8 = 0;
/// A file could not be read or written.
pub const FAILED: u8 = 1;
/// The program was called in a way it does not understand.
pub const MISUSED: u8 = 2;

const HELP: &str = "\
Converts project plans between formats and tells about them, without the window.

  regatta-cli convert <from> <to> [--force] [--critical] [--baseline]
  regatta-cli info <file>
  regatta-cli --help | --version

convert  Reads <from> and writes it as <to>. The ending of each name says its format.
         Read:    .mpp (Microsoft Project 2010 or newer), .xml (Microsoft Project XML), .regatta, .json
         Written: .mpp, .xml, .regatta, .json, .csv, .svg and .pdf (the Gantt chart)
         --force     write over <to> if it is there already
         --critical  mark the critical tasks in the chart (.svg, .pdf)
         --baseline  draw the baseline in the chart (.svg, .pdf)
         What could not be kept is said, one note a line, on standard error.
info     Prints what is in a plan as JSON: title, dates, counts, work, cost, who has too much work,
         warnings, and the notes on what could not be read.

Ends with 0 when done, 1 when a file could not be read or written, 2 when called wrongly.";

/// Why nothing was done.
enum Stop {
    /// Called wrongly: said with how to call it.
    Misused(String),
    /// A file could not be read or written.
    Failed(String),
}
use Stop::{Failed, Misused};

type Outcome<T> = Result<T, Stop>;

/// Runs the program with its arguments, the program's own name left out. Gives the code to end with.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    match command(args, out, err) {
        Ok(()) => DONE,
        Err(Misused(why)) => {
            let _ = writeln!(err, "{why}\nTry: regatta-cli --help");
            MISUSED
        }
        Err(Failed(why)) => {
            let _ = writeln!(err, "error: {why}");
            FAILED
        }
    }
}

fn command(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Outcome<()> {
    let (flags, names): (Vec<&str>, Vec<&str>) = args.iter().map(String::as_str).partition(|a| a.starts_with("--"));
    let flag = |name: &str| flags.contains(&name);
    let only = |allowed: &[&str]| match flags.iter().find(|f| !allowed.contains(f)) {
        Some(unknown) => Err(Misused(format!("{unknown} is not an option here"))),
        None => Ok(()),
    };
    // A pipe that was closed early is no reason to complain.
    let mut say = |text: String| {
        let _ = writeln!(out, "{text}");
    };
    if flag("--help") || args.is_empty() {
        say(HELP.into());
        return Ok(());
    }
    if flag("--version") {
        say(format!("regatta-cli {}", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    match names.as_slice() {
        ["convert", from, to] => {
            only(&["--force", "--critical", "--baseline"])?;
            let marks = Marks { critical: flag("--critical"), baseline: flag("--baseline") };
            let (written, notes) = convert(Path::new(from), Path::new(to), flag("--force"), marks)?;
            for note in notes {
                let _ = writeln!(err, "note: {note}");
            }
            say(format!("Wrote {}", written.display()));
            Ok(())
        }
        ["convert", ..] => Err(Misused("convert takes two files: the plan to read and the file to write".into())),
        ["info", file] => {
            only(&[])?;
            let about = info(Path::new(file))?;
            say(serde_json::to_string_pretty(&about).unwrap_or_else(|_| about.to_string()));
            Ok(())
        }
        ["info", ..] => Err(Misused("info takes one file".into())),
        [other, ..] => Err(Misused(format!("'{other}' is not a command: there are convert and info"))),
        [] => Err(Misused("say what to do: convert or info".into())),
    }
}

/// What to mark in a chart.
#[derive(Clone, Copy)]
struct Marks {
    critical: bool,
    baseline: bool,
}

/// The ending of a file's name in small letters, if it is one of `known`.
fn ending(path: &Path, known: &[&'static str]) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?.to_lowercase();
    known.iter().find(|k| **k == ending).copied()
}

fn list(endings: &[&str]) -> String {
    endings.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(", ")
}

/// The whole path of a file, so that what is said about it does not depend on where the program was started.
fn whole(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A path as text, which is how the application is told of it.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A plan file, opened. Gives the notes on what could not be kept as well.
fn open(from: &Path) -> Outcome<(App, Vec<String>)> {
    if ending(from, &READ).is_none() {
        return Err(Misused(format!("{} cannot be read: a plan is one of {}", from.display(), list(&READ))));
    }
    let from = whole(from);
    if !from.is_file() {
        return Err(Failed(format!("{} was not found", from.display())));
    }
    // Only where the application would put a safety copy; none is made here.
    let mut app = App::new(std::env::temp_dir().join("regatta-cli"));
    let view = app.call("open", &json!({ "path": text(&from) })).map_err(|e| Failed(format!("{}: {e}", from.display())))?;
    Ok((app, notes(&view)))
}

fn notes(answer: &Value) -> Vec<String> {
    let notes = answer["notes"].as_array().into_iter().flatten();
    notes.filter_map(Value::as_str).map(str::to_string).collect()
}

/// Reads one plan file and writes it as another. Gives the file written and what there is to say about it.
fn convert(from: &Path, to: &Path, force: bool, marks: Marks) -> Outcome<(PathBuf, Vec<String>)> {
    let Some(kind) = ending(to, &WRITTEN) else {
        return Err(Misused(format!("{} cannot be written: choose one of {}", to.display(), list(&WRITTEN))));
    };
    if (marks.critical || marks.baseline) && !["svg", "pdf"].contains(&kind) {
        return Err(Misused("--critical and --baseline are for a chart: .svg or .pdf".into()));
    }
    let (app, mut said) = open(from)?;
    let to = whole(to);
    let there = to.exists();
    if there {
        let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b);
        if same(&whole(from), &to) {
            return Err(Failed("a plan is not written over itself: choose another name".into()));
        }
        if to.is_dir() {
            return Err(Failed(format!("{} is a folder", to.display())));
        }
        if !force {
            return Err(Failed(format!(
                "{} is there already: choose another name, or pass --force to write over it",
                to.display()
            )));
        }
    }
    // An .mpp is never written over a file that is there, so it is made beside it and then put in its place.
    // The other formats are worked out whole before the file that is there is touched.
    let beside = to.with_extension(format!("{}-new.{kind}", std::process::id()));
    let target = if there && kind == "mpp" { &beside } else { &to };
    let mut app = app;
    let args = json!({ "kind": kind, "path": text(target), "critical": marks.critical, "baseline": marks.baseline });
    let done = app.call("export", &args).map_err(|e| Failed(e.to_string()))?;
    if target != &to {
        std::fs::rename(target, &to).map_err(|e| {
            let _ = std::fs::remove_file(target);
            Failed(format!("{}: {e}", to.display()))
        })?;
    }
    said.extend(notes(&done));
    Ok((to, said))
}

/// What is in a plan file, at a glance.
fn info(file: &Path) -> Outcome<Value> {
    let (mut app, said) = open(file)?;
    let view = app.call("state", &json!({})).map_err(|e| Failed(e.to_string()))?;
    let p = app.project();
    let top = || p.tasks.iter().filter(|t| t.outline_level == 1 && t.active);
    let hours = |minutes: i64| (minutes as f64 / 60.0 * 100.0).round() / 100.0;
    let over = view["overallocated"].as_array().into_iter().flatten().filter_map(Value::as_u64);
    let over: Vec<&str> =
        over.filter_map(|uid| p.resources.iter().find(|r| u64::from(r.uid) == uid)).map(|r| r.name.as_str()).collect();
    Ok(json!({
        "file": text(&whole(file)),
        "title": p.properties.title,
        "start": view["start"],
        "finish": view["finish"],
        "statusDate": p.properties.status_date,
        "tasks": p.tasks.len(),
        "resources": p.resources.len(),
        "assignments": p.assignments.len(),
        "workHours": hours(top().map(|t| t.calc.work).sum()),
        // An empty sum is minus zero, which reads oddly.
        "cost": top().map(|t| t.calc.cost).sum::<f64>() + 0.0,
        "currencySymbol": p.properties.currency_symbol,
        "overallocated": over,
        "warnings": view["warnings"],
        "notes": said,
    }))
}
