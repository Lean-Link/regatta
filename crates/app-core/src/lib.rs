//! The application without its window: one open project, its history and its file.
//!
//! The UI sends a command name and JSON arguments to [`App::call`] and gets the new state back.

mod edit;
mod inspect;
mod plans;
mod pool;
mod render;
mod reports;
mod subproject;
mod team;
mod templates;
mod usage;
mod view;
mod visual;

pub use render::{gantt_pdf, gantt_svg, Marks};
pub use plans::Plans;
pub use templates::{template, TEMPLATES};

use chrono::{Datelike, Duration as Span, Local, NaiveDate, NaiveDateTime};
use core_model::{Calendar, Command, History, ModelError, Project, Task, Uid};
use scheduler::{LevelOptions, ScheduleError, ScheduleReport};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Model(#[from] ModelError),
    #[error("{0}")]
    Schedule(#[from] ScheduleError),
    #[error("{0}")]
    Storage(#[from] storage::StorageError),
    #[error("{0}")]
    Mspdi(#[from] mspdi::MspdiError),
    #[error("{0}")]
    Mpp(#[from] mpp::MppError),
    #[error("{0}")]
    SaveMpp(#[from] mpp::save::SaveError),
    #[error("{0}: {1}")]
    File(String, std::io::Error),
    #[error("bad arguments: {0}")]
    Arguments(#[from] serde_json::Error),
    #[error("{0}")]
    Message(String),
}

impl From<String> for AppError {
    fn from(m: String) -> Self {
        Self::Message(m)
    }
}
impl From<&str> for AppError {
    fn from(m: &str) -> Self {
        Self::Message(m.into())
    }
}

type Result<T> = std::result::Result<T, AppError>;

fn is_mpp(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mpp"))
}

/// Refuses to export to a file named .mpp: what an export writes is not one, and there may be a plan
/// of Microsoft Project's in it.
fn spare_mpp(path: &Path) -> Result<()> {
    if is_mpp(path) {
        return Err("An export cannot have a name that ends in .mpp. To make a Microsoft Project file, \
                    use File > Save As."
            .into());
    }
    Ok(())
}

pub struct App {
    pub(crate) project: Project,
    history: History,
    report: ScheduleReport,
    path: Option<PathBuf>,
    /// The `.mpp` that the plan was opened from or last saved to, as it was then: what is saved is a change to it, so
    /// that what this program does not know stays in the file.
    mpp: Option<mpp::Original>,
    /// What is in that file was put there by this program since the plan was opened: nothing older has to be kept.
    ours: bool,
    /// What was already said to be left out of that file.
    told: Vec<String>,
    dirty: bool,
    /// Changed since the last autosave.
    unsaved_copy: bool,
    /// Where the safety copy of a project without a file goes.
    data_dir: PathBuf,
    /// Which of the open plans this is; the first is 1.
    plan: u32,
    /// While a macro runs: how many steps it has put on the undo list so far.
    running: Option<usize>,
    /// The tasks as the UI last received them, to send only what changed.
    sent: HashMap<Uid, Task>,
    /// The resources this plan had when it was opened or last saved, by name: one that is in
    /// its file but not here was added to the file by a plan that shares from it.
    seen: HashSet<String>,
    /// Sharing plans taken off this pool since then.
    dropped: Vec<String>,
    /// The files that are being read as subprojects on the way to this one, to catch plans that
    /// insert each other in a circle.
    reading: Vec<PathBuf>,
    /// Set when reading this plan's subprojects came back to a file on that way.
    circle: std::cell::Cell<bool>,
}

/// One argument out of a JSON object.
fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T> {
    let value = args.get(name).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|e| AppError::Message(format!("{name}: {e}")))
}

pub(crate) fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Today, or Monday at the weekend.
fn default_start() -> NaiveDate {
    let t = today();
    match t.weekday().num_days_from_monday() {
        5 => t + Span::days(2),
        6 => t + Span::days(1),
        _ => t,
    }
}

impl App {
    pub fn new(data_dir: PathBuf) -> Self {
        let mut project = Project::new("Project1", default_start());
        let start = project.properties.start;
        let report = scheduler::schedule(&mut project).unwrap_or(ScheduleReport {
            start,
            finish: start,
            warnings: vec![],
        });
        Self {
            project,
            history: History::default(),
            report,
            path: None,
            mpp: None,
            ours: false,
            told: vec![],
            dirty: false,
            unsaved_copy: false,
            data_dir,
            plan: 1,
            running: None,
            sent: HashMap::new(),
            seen: HashSet::new(),
            dropped: vec![],
            reading: vec![],
            circle: std::cell::Cell::new(false),
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }
    /// Whether `path` is the file of this plan.
    pub fn has_file(&self, path: &Path) -> bool {
        self.path.as_deref().is_some_and(|own| pool::same_file(own, path))
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Runs one UI command.
    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value> {
        match name {
            "state" => {
                self.sent.clear();
                Ok(self.view())
            }
            "templates" => Ok(json!(TEMPLATES
                .iter()
                .map(|t| json!({"id": t.id, "name": t.name, "about": t.about}))
                .collect::<Vec<_>>())),
            "new" => {
                let start = arg::<Option<NaiveDate>>(args, "start")?.unwrap_or_else(default_start);
                let project = match arg::<Option<String>>(args, "template")? {
                    Some(id) => template(&id, start)?,
                    None => Project::new("Project1", start),
                };
                self.replace(project, None, false)?;
                Ok(self.view())
            }
            "open" => self.open(&arg::<PathBuf>(args, "path")?),
            // Compare Projects: another plan as it would look if it were opened, without opening it.
            "peek" => App::new(self.data_dir.clone()).open(&arg::<PathBuf>(args, "path")?),
            "save" => {
                let path = arg::<Option<PathBuf>>(args, "path")?
                    .or_else(|| self.path.clone())
                    .ok_or("choose where to save the project")?;
                let notes = self.save(&path)?;
                let mut view = self.view();
                if !notes.is_empty() {
                    view["notes"] = json!(notes);
                }
                Ok(view)
            }
            "insertSubproject" => self.insert_subproject(args),
            "updateSubprojects" => self.update_subprojects(),
            "linkOutside" => self.link_outside(args),
            "unlinkOutside" => self.unlink_outside(args),
            "subprojectPath" => self.subproject_path(arg(args, "uid")?),
            "subprojectTasks" => self.subproject_tasks(arg(args, "uid")?),
            "sharePool" => self.share_pool(args),
            "refreshPool" => self.refresh_pool(),
            "unsharePool" => self.unshare_pool(),
            "dropSharer" => self.drop_sharer(&arg::<String>(args, "id")?),
            "export" => {
                let path: PathBuf = arg(args, "path")?;
                let on = |name| arg::<Option<bool>>(args, name).map(Option::unwrap_or_default);
                let marks = Marks { critical: on("critical")?, baseline: on("baseline")? };
                let notes = self.export(&arg::<String>(args, "kind")?, marks, &path)?;
                Ok(json!({ "path": path, "notes": notes }))
            }
            // Visual Reports: a table of the plan's figures for a spreadsheet.
            "exportReportData" => {
                let path: PathBuf = arg(args, "path")?;
                spare_mpp(&path)?;
                let level = arg::<Option<String>>(args, "level")?.unwrap_or_else(|| "weeks".into());
                let text = visual::table(&self.project, &arg::<String>(args, "kind")?, &level)?;
                // The mark makes spreadsheets read the file as UTF-8.
                std::fs::write(&path, format!("\u{feff}{text}"))
                    .map_err(|e| AppError::File(path.display().to_string(), e))?;
                Ok(json!({ "path": path, "rows": text.lines().count().saturating_sub(1) }))
            }
            "autosave" => Ok(json!({ "saved": self.autosave()? })),
            "recovery" => Ok(self.recovery()),
            "recover" => {
                let path: PathBuf = arg(args, "path")?;
                let target: Option<PathBuf> = arg(args, "target")?;
                let (project, origin) = (storage::load(&path)?, storage::origin(&path)?);
                self.replace(project, target, true)?;
                self.mpp = origin.map(|o| mpp::Original::new(o.bytes));
                Ok(self.view())
            }
            "discardRecovery" => {
                self.drop_autosave(self.path.clone().as_deref());
                Ok(json!({}))
            }
            // A macro runs: its steps come one by one and are undone as one.
            "macroBegin" => {
                self.running = Some(0);
                Ok(json!({}))
            }
            "macroStep" => {
                let cmd: String = arg(args, "cmd")?;
                if !core_model::macros::allowed(&cmd) {
                    return Err(format!("a macro cannot run '{cmd}'").into());
                }
                self.call(&cmd, args.get("args").unwrap_or(&Value::Null))
            }
            "macroEnd" => {
                if let Some(steps) = self.running.take() {
                    let label = arg::<Option<String>>(args, "label")?.unwrap_or_else(|| "Macro".into());
                    self.history.merge(steps, &label);
                }
                Ok(self.view())
            }
            "undo" | "redo" => {
                let step = if name == "undo" { History::undo } else { History::redo };
                if step(&mut self.history, &mut self.project)?.is_some() {
                    self.touched()?;
                }
                Ok(self.view())
            }
            "usage" => usage::usage(&self.project),
            "team" => team::team(&self.project),
            "inspect" => inspect::inspect(&self.project, arg(args, "uid")?),
            // The tasks before and after one task along its links, and those that decide.
            "taskPath" => Ok(serde_json::to_value(scheduler::task_path(&self.project, arg(args, "uid")?)?)?),
            "respectLinks" => {
                let tasks: Vec<Uid> = arg(args, "tasks")?;
                let command = inspect::respect_links(&self.project, &tasks)?;
                self.execute("Respect links", command)?;
                Ok(self.view())
            }
            "reschedule" => {
                let command = inspect::reschedule(&self.project, arg(args, "uid")?)?;
                self.execute("Reschedule to available date", command)?;
                Ok(self.view())
            }
            // What a formula can name: the built-in fields of tasks and of resources, and the functions.
            "formulaHelp" => Ok(json!({
                "task": scheduler::formula::field_names(core_model::FieldOwner::Task),
                "resource": scheduler::formula::field_names(core_model::FieldOwner::Resource),
                "functions": scheduler::formula::FUNCTIONS.as_slice(),
            })),
            "reports" => reports::reports(&self.project, &self.report),
            "calculate" => {
                self.report = scheduler::schedule(&mut self.project)?;
                Ok(self.view())
            }
            "level" => {
                let options: LevelOptions = arg::<Option<_>>(args, "options")?.unwrap_or_default();
                let label = edit::level_scope(&self.project, &options)?;
                let result = scheduler::level(&self.project, &options)?;
                let alone = &result.assignment_delays;
                if !result.delays.is_empty() || !result.splits.is_empty() || !alone.is_empty() {
                    let commands = vec![
                        Command::SetLevelingDelays { delays: result.delays.clone() },
                        Command::SetSplits { splits: result.splits.clone() },
                        Command::SetAssignmentDelays { delays: alone.clone() },
                    ];
                    self.execute(label, Command::Batch { commands })?;
                }
                // The tasks that wait, and those where only one of the people does.
                let mut moved: Vec<Uid> = result.delays.iter().map(|d| d.0).collect();
                for (id, _) in alone {
                    if let Some(a) = self.project.assignments.iter().find(|a| a.uid == *id) {
                        if !moved.contains(&a.task_uid) {
                            moved.push(a.task_uid);
                        }
                    }
                }
                let mut view = self.view();
                view["leveling"] = json!({
                    "moved": moved.len(),
                    "split": result.splits.len(),
                    "unresolved": result.unresolved.len(),
                });
                Ok(view)
            }
            "clearLeveling" => {
                // With `tasks`, only for those tasks and the tasks under them.
                let only: Option<Vec<Uid>> = arg(args, "tasks")?;
                let only = only.map(|uids| edit::with_subtasks(&self.project, &uids)).transpose()?;
                let only = only.as_deref();
                let delays = scheduler::clear_leveling(&self.project, only);
                let splits = scheduler::clear_leveled_splits(&self.project, only);
                let alone = scheduler::clear_assignment_delays(&self.project, only);
                if !delays.is_empty() || !splits.is_empty() || !alone.is_empty() {
                    let commands = vec![
                        Command::SetLevelingDelays { delays },
                        Command::SetSplits { splits },
                        Command::SetAssignmentDelays { delays: alone },
                    ];
                    let label = if only.is_some() { "Clear leveling of selection" } else { "Clear leveling" };
                    self.execute(label, Command::Batch { commands })?;
                }
                Ok(self.view())
            }
            _ => {
                let (label, command) = edit::command(self, name, args)?;
                let links = |p: &Project| p.tasks.iter().map(|t| t.predecessors.len()).sum::<usize>();
                let before = links(&self.project);
                self.execute(&label, command)?;
                let mut view = self.view();
                // Nesting a task under its own predecessor makes their link impossible.
                if matches!(name, "indent" | "outdent" | "moveTask" | "moveTasks") {
                    view["droppedLinks"] = json!(before.saturating_sub(links(&self.project)));
                }
                Ok(view)
            }
        }
    }

    /// Runs an undoable command and reschedules. If the result cannot be scheduled (a loop of
    /// links), the command is taken back.
    fn execute(&mut self, label: &str, command: Command) -> Result<()> {
        self.history.execute(&mut self.project, label, command)?;
        if let Err(e) = self.touched() {
            self.history.rollback(&mut self.project)?;
            self.report = scheduler::schedule(&mut self.project)?;
            return Err(e);
        }
        if let Some(steps) = &mut self.running {
            *steps += 1;
        }
        Ok(())
    }

    fn touched(&mut self) -> Result<()> {
        self.report = scheduler::schedule(&mut self.project)?;
        self.dirty = true;
        self.unsaved_copy = true;
        Ok(())
    }

    fn replace(&mut self, mut project: Project, path: Option<PathBuf>, dirty: bool) -> Result<()> {
        self.report = scheduler::schedule(&mut project)?;
        self.project = project;
        self.path = path;
        self.mpp = None;
        self.ours = false;
        self.told.clear();
        self.dirty = dirty;
        self.unsaved_copy = dirty;
        self.history.clear();
        self.sent.clear();
        self.seen = pool::names(&self.project);
        self.dropped.clear();
        Ok(())
    }

    fn open(&mut self, path: &Path) -> Result<Value> {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let read = || {
            std::fs::read_to_string(path).map_err(|e| AppError::File(path.display().to_string(), e))
        };
        let mut notes = vec![];
        match extension.as_str() {
            "xml" => {
                let imported = mspdi::from_xml(&read()?)?;
                notes = imported.notes;
                self.replace(imported.project, None, false)?;
                // Now that the dates are known: what came out different from the file.
                notes.extend(mspdi::recalculated_notes(&self.project, &imported.stated));
            }
            "json" => self.replace(mspdi::from_json(&read()?)?, None, false)?,
            "mpp" => {
                let original = mpp::Original::open(path).map_err(|e| match e {
                    mpp::OpenError::Disk(e) => AppError::File(path.display().to_string(), e),
                    mpp::OpenError::Plan(e) => e.into(),
                })?;
                let imported = original.read()?;
                notes.clone_from(&imported.notes);
                self.replace(imported.project.clone(), Some(path.into()), false)?;
                notes.extend(mpp::recalculated_notes(&self.project, &imported.stated));
                // Better known now than after an hour of work.
                notes.extend(original.refusal().map(|why| {
                    format!("{why} Look closely at whether the plan is complete, and save it as a .regatta file.")
                }));
                self.mpp = Some(original);
            }
            _ => {
                let (project, origin) = (storage::load(path)?, storage::origin(path)?);
                self.replace(project, Some(path.into()), false)?;
                self.mpp = origin.map(|o| mpp::Original::new(o.bytes));
                // A plan that shares resources begins with what the pool says now.
                notes.extend(self.refresh_on_open());
                // Tasks that stand for other plans begin with what those plans say now.
                notes.extend(self.subprojects_on_open());
            }
        }
        let mut view = self.view();
        view["notes"] = json!(notes);
        Ok(view)
    }

    /// Saves the plan. A plan that shares resources tells its pool about its work as well; what
    /// went wrong with that comes back as a note, because the plan itself is saved. So does what an `.mpp` has no place
    /// for; such a file does not know of the pool, so the pool is not told of it either.
    fn save(&mut self, path: &Path) -> Result<Vec<String>> {
        let title = self.project.properties.title.clone();
        if self.path.is_none() && self.project.properties.title == "Project1" {
            if let Some(name) = path.file_stem().and_then(|n| n.to_str()) {
                self.project.properties.title = name.into();
            }
        }
        let notes = if is_mpp(path) {
            self.save_mpp(path).inspect_err(|_| self.project.properties.title = title)?
        } else {
            self.reconcile(path);
            storage::save(&self.project, self.origin(None).as_ref(), path)?;
            self.seen = pool::names(&self.project);
            self.dropped.clear();
            self.publish(path).into_iter().collect()
        };
        let old = self.path.replace(path.into());
        self.dirty = false;
        self.unsaved_copy = false;
        self.drop_autosave(old.as_deref());
        self.drop_autosave(Some(path));
        Ok(notes)
    }

    fn save_mpp(&mut self, path: &Path) -> Result<Vec<String>> {
        let now = Local::now().naive_local();
        let own = self.path.as_deref().is_some_and(|p| pool::same_file(p, path));
        let saved = match &self.mpp {
            // Nothing was changed, here or there: the file is not touched.
            Some(original) if own && !self.dirty && std::fs::read(path).is_ok_and(|there| there == original.bytes()) => {
                return Ok(vec![]);
            }
            Some(original) if own && path.exists() => {
                mpp::save::save(path, original, !self.ours, &self.project, now)?
            }
            original => mpp::save::save_as(path, original.as_ref(), &self.project, now)?,
        };
        self.mpp = Some(saved.file);
        self.ours = true;
        // Said once for a file, not with every save.
        if !own {
            self.told.clear();
        }
        let told = std::mem::replace(&mut self.told, saved.notes.clone());
        let mut notes: Vec<_> = saved.notes.into_iter().filter(|n| !told.contains(n)).collect();
        notes.extend(saved.backup.map(|b| format!("The file that was there before is kept as {}.", b.display())));
        Ok(notes)
    }

    /// The `.mpp` this plan came from, to go along in one of our own files.
    fn origin(&self, path: Option<&Path>) -> Option<storage::Origin> {
        self.mpp.as_ref().map(|m| storage::Origin { bytes: m.bytes().into(), path: path.map(Into::into) })
    }

    /// Writes the plan in another format; the answer is what to tell about it. The plan goes on in the file it has.
    fn export(&self, kind: &str, marks: Marks, path: &Path) -> Result<Vec<String>> {
        if kind == "mpp" {
            if path.exists() {
                return Err(format!("{} is there already. Choose another name.", path.display()).into());
            }
            let now = Local::now().naive_local();
            return Ok(mpp::save::save_as(path, self.mpp.as_ref(), &self.project, now)?.notes);
        }
        spare_mpp(path)?;
        // A copy in our own format, for the converter. Unlike a save it is not this plan's file afterwards: no
        // resource pool hears of it and no safety copy is cleared. An `.mpp` the plan came from goes along.
        if kind == "regatta" {
            storage::save(&self.project, self.origin(None).as_ref(), path)?;
            return Ok(vec![]);
        }
        let bytes = match kind {
            "xml" => mspdi::to_xml(&self.project).into_bytes(),
            // The mark makes spreadsheets read the file as UTF-8.
            "csv" => format!("\u{feff}{}", mspdi::to_csv(&self.project)).into_bytes(),
            "json" => mspdi::to_json(&self.project)?.into_bytes(),
            "svg" => gantt_svg(&self.project, marks).into_bytes(),
            "pdf" => gantt_pdf(&self.project, marks),
            _ => return Err(format!("unknown export format '{kind}'").into()),
        };
        std::fs::write(path, bytes).map_err(|e| AppError::File(path.display().to_string(), e))?;
        Ok(vec![])
    }

    fn untitled_autosave(&self) -> PathBuf {
        // Each open plan that has no file yet keeps a safety copy of its own.
        match self.plan {
            0 | 1 => self.data_dir.join("Untitled.regatta.autosave"),
            n => self.data_dir.join(format!("Untitled-{n}.regatta.autosave")),
        }
    }

    /// Writes the safety copy when something changed. The project's own file is not touched.
    fn autosave(&mut self) -> Result<bool> {
        if !self.unsaved_copy {
            return Ok(false);
        }
        let target = match &self.path {
            // Windows opens an .mpp in Microsoft Project, so a copy beside it would hardly be found again. The one
            // of an unsaved project is, whatever this program is started with, and says which file it belongs to.
            Some(p) if !is_mpp(p) => storage::autosave_path(p),
            _ => {
                std::fs::create_dir_all(&self.data_dir)
                    .map_err(|e| AppError::File(self.data_dir.display().to_string(), e))?;
                self.untitled_autosave()
            }
        };
        let own = self.path.as_deref().filter(|p| is_mpp(p));
        storage::save(&self.project, self.origin(own).as_ref(), &target)?;
        self.unsaved_copy = false;
        Ok(true)
    }

    fn drop_autosave(&self, path: Option<&Path>) {
        let copy = path.filter(|p| !is_mpp(p)).map_or_else(|| self.untitled_autosave(), storage::autosave_path);
        // Nothing to remove is the usual case.
        let _ = std::fs::remove_file(copy);
    }

    /// A safety copy left behind by a crash, for the open file or for an unsaved project.
    fn recovery(&self) -> Value {
        let copy = self
            .path
            .as_deref()
            .filter(|p| !is_mpp(p))
            .map_or_else(|| self.untitled_autosave(), storage::autosave_path);
        if copy.is_file() && !self.dirty {
            let own = self.path.clone().filter(|p| !is_mpp(p));
            let target = own.or_else(|| storage::origin(&copy).ok()??.path);
            json!({ "path": copy, "target": target })
        } else {
            Value::Null
        }
    }

    /// The date progress is measured at.
    pub(crate) fn status(p: &Project) -> NaiveDateTime {
        p.properties
            .status_date
            .unwrap_or_else(|| today().and_hms_opt(17, 0, 0).unwrap_or_default())
    }
}

pub(crate) fn project_calendar(p: &Project) -> scheduler::WorkTime {
    scheduler::WorkTime::new(&p.calendars, p.properties.calendar_uid)
        .or_else(|| scheduler::WorkTime::new(&[Calendar::standard(1)], 1))
        .expect("the standard calendar has working time")
}
