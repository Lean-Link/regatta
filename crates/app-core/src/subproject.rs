//! Subprojects: a task of this plan that stands for another plan. The task takes its start, its
//! length, its cost and its progress from the other plan's file, when it is inserted, when the plan
//! is opened and when the person asks; links to and from it work as for any task.

use crate::pool::{find, same_file};
use crate::{arg, App, Result};
use core_model::{Command, ConstraintType, Duration, Lag, LinkType, OutsideLink, Subproject, Task, TaskMode, Uid};
use scheduler::WorkTime;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// What a task takes from the plan it stands for.
struct Figures {
    title: String,
    link: Subproject,
    cost: f64,
    percent: f64,
}

/// The name a plan goes by: its title, or the name of its file where it has none of its own.
fn title_of(p: &core_model::Project, path: &Path) -> String {
    match p.properties.title.as_str() {
        "" | "Project1" => path.file_stem().and_then(|n| n.to_str()).unwrap_or("Subproject").to_string(),
        title => title.to_string(),
    }
}

impl App {
    /// Another plan, read as opening it would without opening it here. A plan cannot stand inside
    /// itself, directly or by way of the plans it inserts.
    fn other(&self, path: &Path) -> Result<App> {
        if self.path.as_deref().is_some_and(|own| same_file(own, path)) {
            return Err("a plan cannot be its own subproject".into());
        }
        let circle = || format!("{} and this plan insert each other in a circle", path.display());
        if self.reading.iter().any(|on_the_way| same_file(on_the_way, path)) {
            self.circle.set(true);
            return Err(circle().into());
        }
        let mut other = App::new(self.data_dir.clone());
        other.reading.clone_from(&self.reading);
        other.reading.extend(self.path.clone());
        other.reading.push(path.to_path_buf());
        other.open(path)?;
        // The other plan read its own subprojects on opening; one of them led back here.
        if other.circle.get() {
            self.circle.set(true);
            return Err(circle().into());
        }
        Ok(other)
    }

    /// What a task takes from the plan in a file.
    fn figures(&self, path: &Path) -> Result<Figures> {
        let other = self.other(path)?;
        let p = &other.project;
        if p.tasks.is_empty() {
            return Err(format!("{} has no tasks", path.display()).into());
        }
        let leaves = || p.tasks.iter().filter(|t| !t.calc.summary && t.active);
        let length: i64 = leaves().map(|t| t.calc.duration).sum();
        let done: i64 = leaves().map(|t| t.calc.actual_duration).sum();
        Ok(Figures {
            title: title_of(p, path),
            link: Subproject {
                path: path.display().to_string(),
                start: other.report.start,
                finish: other.report.finish,
                tasks: p.tasks.len(),
                work: leaves().map(|t| t.calc.work).sum(),
            },
            cost: leaves().map(|t| t.calc.cost).sum(),
            percent: if length > 0 { (done as f64 / length as f64 * 100.0).round().clamp(0.0, 100.0) } else { 0.0 },
        })
    }

    /// `task` with what the other plan says now: its working time from start to finish on this
    /// plan's calendar, its start as the earliest it may begin, its cost and its progress.
    fn standing_for(&self, mut task: Task, f: Figures) -> Task {
        let p = &self.project;
        let minutes = WorkTime::new(&p.calendars, task.calendar_uid.unwrap_or(p.properties.calendar_uid))
            .map_or(0, |time| time.working_duration_between(f.link.start, f.link.finish));
        task.duration = Duration { minutes, estimated: false, ..task.duration };
        task.milestone = false;
        task.mode = TaskMode::Auto;
        // The other plan's start holds the task back; a link in this plan can still push it later.
        if matches!(task.constraint, ConstraintType::Asap | ConstraintType::Snet) && !p.properties.schedule_from_finish {
            task.constraint = ConstraintType::Snet;
            task.constraint_date = Some(f.link.start);
        }
        task.fixed_cost = f.cost;
        task.percent_complete = f.percent;
        if f.percent <= 0.0 {
            task.actual_start = None;
            task.actual_finish = None;
        }
        task.subproject = Some(f.link);
        task
    }

    /// Project > Subproject, as a copy: the other plan's tasks, with the people on them and their
    /// work, become this plan's own under a summary task named after it. Nothing leads back to the file.
    fn insert_copy(&mut self, args: &Value) -> Result<Value> {
        let path: PathBuf = arg(args, "path")?;
        let other = self.other(&path)?;
        let o = &other.project;
        if o.tasks.is_empty() {
            return Err(format!("{} has no tasks", path.display()).into());
        }
        let (index, level) = {
            let p = &self.project;
            let index = arg::<Option<usize>>(args, "index")?.unwrap_or(p.tasks.len()).min(p.tasks.len());
            let near = p.tasks.get(index).or(p.tasks.last());
            (index, arg::<Option<u32>>(args, "level")?.unwrap_or(near.map_or(1, |n| n.outline_level)).max(1))
        };
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        // A calendar of the other plan is this plan's calendar of the same name, or none.
        let calendar = |uid: Option<Uid>, p: &core_model::Project| {
            let name = &o.calendars.iter().find(|c| Some(c.uid) == uid)?.name;
            p.calendars.iter().find(|c| same(&c.name, name)).map(|c| c.uid)
        };
        let mut commands = vec![];
        // The people and things at work in the other plan: this plan's own of the same name, else new ones.
        let mut who = std::collections::HashMap::new();
        for r in &o.resources {
            if !o.assignments.iter().any(|a| a.resource_uid == r.uid) {
                continue;
            }
            let uid = match self.project.resources.iter().find(|mine| same(&mine.name, &r.name)) {
                Some(mine) => mine.uid,
                None => {
                    let uid = self.project.alloc_uid();
                    let calendar_uid = calendar(r.calendar_uid, &self.project);
                    let resource = core_model::Resource { uid, calendar_uid, custom: Default::default(), ..r.clone() };
                    commands.push(Command::PutResource { resource: Box::new(resource) });
                    uid
                }
            };
            who.insert(r.uid, uid);
        }
        let head = self.project.alloc_uid();
        let mut top = Task::new(head, &title_of(o, &path), Duration::default());
        top.outline_level = level;
        let mut tasks = vec![top];
        let mut new = std::collections::HashMap::new();
        for t in &o.tasks {
            new.insert(t.uid, self.project.alloc_uid());
        }
        for t in &o.tasks {
            let mut t = t.clone();
            t.uid = new[&t.uid];
            t.outline_level += level;
            t.predecessors.retain_mut(|d| new.get(&d.predecessor).map(|uid| d.predecessor = *uid).is_some());
            t.calendar_uid = calendar(t.calendar_uid, &self.project);
            // The other plan's custom fields are its own.
            t.custom = Default::default();
            t.timeline = false;
            tasks.push(t);
        }
        let with_work: Vec<Command> = tasks[1..]
            .iter()
            .zip(&o.tasks)
            .filter_map(|(mine, theirs)| {
                let mut list = vec![];
                for a in o.assignments_of(theirs.uid) {
                    let Some(resource_uid) = who.get(&a.resource_uid) else { continue };
                    list.push(core_model::Assignment { uid: self.project.alloc_uid(), task_uid: mine.uid, resource_uid: *resource_uid, ..a.clone() });
                }
                (!list.is_empty()).then(|| Command::SetTaskWork { task: Box::new(mine.clone()), assignments: list })
            })
            .collect();
        commands.push(Command::InsertTasks { index, tasks });
        commands.extend(with_work);
        self.execute("Insert project as a copy", Command::Batch { commands })?;
        let mut view = self.view();
        view["inserted"] = json!(head);
        Ok(view)
    }

    /// Project > Subproject: a new task that stands for the plan in a file.
    pub(crate) fn insert_subproject(&mut self, args: &Value) -> Result<Value> {
        if arg::<Option<bool>>(args, "copy")? == Some(true) {
            return self.insert_copy(args);
        }
        let path: PathBuf = arg(args, "path")?;
        let f = self.figures(&path)?;
        let p = &self.project;
        let index = arg::<Option<usize>>(args, "index")?.unwrap_or(p.tasks.len()).min(p.tasks.len());
        let near = p.tasks.get(index).or(p.tasks.last());
        let level = arg::<Option<u32>>(args, "level")?.unwrap_or(near.map_or(1, |n| n.outline_level)).max(1);
        let uid = self.project.alloc_uid();
        let mut task = Task::new(uid, &f.title, Duration::default());
        task.outline_level = level;
        let task = self.standing_for(task, f);
        self.execute("Insert subproject", Command::InsertTasks { index, tasks: vec![task] })?;
        let mut view = self.view();
        view["inserted"] = json!(uid);
        Ok(view)
    }

    /// A task of another plan as a predecessor: its row number there, its name and its dates as that plan's file says now.
    fn outside(&self, path: &str, id: u32, kind: LinkType, lag: Lag) -> Result<OutsideLink> {
        let file = find(path, self.path.as_deref()).ok_or_else(|| format!("the file {path} was not found"))?;
        let other = self.other(&file)?;
        let t = other.project.tasks.iter().find(|t| t.calc.id == id).ok_or_else(|| format!("{path} has no task {id}"))?;
        Ok(OutsideLink { path: path.to_string(), id, name: t.name.clone(), kind, lag, start: t.calc.start, finish: t.calc.finish })
    }

    /// Links a task to a task of another plan as its predecessor, or changes that link's kind and lag.
    pub(crate) fn link_outside(&mut self, args: &Value) -> Result<Value> {
        let uid: Uid = arg(args, "uid")?;
        let path: String = arg(args, "path")?;
        let id: u32 = arg(args, "id")?;
        let kind = arg::<Option<LinkType>>(args, "kind")?.unwrap_or_default();
        let lag = Lag::working(arg::<Option<i64>>(args, "lag")?.unwrap_or(0));
        let mut task = self.project.task(uid).ok_or("that task does not exist")?.clone();
        if self.project.index_of(uid).is_some_and(|i| self.project.is_summary(i)) || task.subproject.is_some() {
            return Err("link a task of its own, not a summary task or a subproject".into());
        }
        let link = self.outside(&path, id, kind, lag)?;
        match task.outside.iter_mut().find(|l| same_file(Path::new(&l.path), Path::new(&path)) && l.id == id) {
            Some(old) if *old == link => return Err("Nothing changed.".into()),
            Some(old) => *old = link,
            None => task.outside.push(link),
        }
        self.execute("Link to another plan", Command::SetTask { task: Box::new(task) })?;
        Ok(self.view())
    }

    /// Takes away a task's link to a task of another plan.
    pub(crate) fn unlink_outside(&mut self, args: &Value) -> Result<Value> {
        let uid: Uid = arg(args, "uid")?;
        let index: usize = arg(args, "index")?;
        let mut task = self.project.task(uid).ok_or("that task does not exist")?.clone();
        if index >= task.outside.len() {
            return Err("that task has no such link".into());
        }
        task.outside.remove(index);
        self.execute("Unlink from another plan", Command::SetTask { task: Box::new(task) })?;
        Ok(self.view())
    }

    /// The changes that bring every subproject task up to date, and what could not be read.
    fn updates(&self) -> (Vec<Command>, Vec<String>) {
        let (mut commands, mut notes) = (vec![], vec![]);
        // The predecessors in other plans: their names and dates as those plans say now.
        for t in self.project.tasks.iter().filter(|t| !t.outside.is_empty()) {
            let mut task = t.clone();
            for l in &mut task.outside {
                match self.outside(&l.path, l.id, l.kind, l.lag) {
                    Ok(now) => *l = now,
                    Err(e) => notes.push(format!("The link of {} to {} was not updated: {e}. It holds the task by the dates last read.", t.name, l.text(&self.project.properties.time))),
                }
            }
            if task != *t {
                commands.push(Command::SetTask { task: Box::new(task) });
            }
        }
        for t in self.project.tasks.iter() {
            let Some(link) = &t.subproject else { continue };
            let read = find(&link.path, self.path.as_deref())
                .ok_or_else(|| format!("the file {} was not found", link.path).into())
                .and_then(|path| self.figures(&path));
            match read {
                Ok(mut f) => {
                    // The link keeps the place the person gave, even when the file was found beside the plan.
                    f.link.path.clone_from(&link.path);
                    let task = self.standing_for(t.clone(), f);
                    if task != *t {
                        commands.push(Command::SetTask { task: Box::new(task) });
                    }
                }
                Err(e) => notes.push(format!("The subproject {} was not updated: {e}. It is shown as it was last read.", t.name)),
            }
        }
        (commands, notes)
    }

    /// Project > Update Subprojects: reads every subproject's file again, as one step that can be undone.
    pub(crate) fn update_subprojects(&mut self) -> Result<Value> {
        if !self.project.tasks.iter().any(|t| t.subproject.is_some() || !t.outside.is_empty()) {
            return Err("this plan has no subprojects and no links to other plans".into());
        }
        let (commands, notes) = self.updates();
        let updated = commands.len();
        if updated > 0 {
            self.execute("Update subprojects", Command::Batch { commands })?;
        }
        let mut view = self.view();
        view["notes"] = json!(notes);
        view["subprojects"] = json!({ "updated": updated });
        Ok(view)
    }

    /// When a plan is opened its subprojects are read again; that is no change of the person's.
    pub(crate) fn subprojects_on_open(&mut self) -> Vec<String> {
        let (commands, mut notes) = self.updates();
        let applied = (|| -> Result<()> {
            for c in commands {
                c.apply(&mut self.project)?;
            }
            self.report = scheduler::schedule(&mut self.project)?;
            Ok(())
        })();
        if let Err(e) = applied {
            notes.push(format!("The subprojects could not be updated: {e}."));
        }
        notes
    }

    /// The tasks of the plan a subproject task stands for, as its file says now: to show under the
    /// task, not to change. Where this plan has moved the task, they move along with it: each keeps
    /// its distance in working time from the start.
    pub(crate) fn subproject_tasks(&self, uid: Uid) -> Result<Value> {
        let standing = self.project.task(uid).ok_or("that task is not a subproject")?;
        let link = standing.subproject.as_ref().ok_or("that task is not a subproject")?;
        let path = find(&link.path, self.path.as_deref()).ok_or_else(|| format!("the file {} was not found", link.path))?;
        let other = self.other(&path)?;
        let p = &self.project;
        let time = WorkTime::new(&p.calendars, standing.calendar_uid.unwrap_or(p.properties.calendar_uid));
        let (from, to) = (other.report.start, standing.calc.start);
        let moved = |t: chrono::NaiveDateTime, starts: bool| match &time {
            Some(time) if from != to => {
                let at = time.add_working_duration(to, time.working_duration_between(from, t));
                if starts { time.next_work(at) } else { at }
            }
            _ => t,
        };
        let rows: Vec<Value> = other
            .project
            .tasks
            .iter()
            .map(|t| {
                json!({
                    "id": t.calc.id, "name": t.name, "level": t.outline_level,
                    "start": moved(t.calc.start, true), "finish": moved(t.calc.finish, t.calc.finish == t.calc.start),
                    "duration": t.calc.duration, "percentComplete": t.calc.percent_complete, "summary": t.calc.summary,
                    "milestone": t.is_milestone() && !t.calc.summary, "critical": t.calc.critical, "active": t.active,
                })
            })
            .collect();
        Ok(json!({ "path": path, "tasks": rows }))
    }

    /// Where the file of a subproject task is now, for opening it.
    pub(crate) fn subproject_path(&self, uid: Uid) -> Result<Value> {
        let link = self.project.task(uid).and_then(|t| t.subproject.as_ref()).ok_or("that task is not a subproject")?;
        let path = find(&link.path, self.path.as_deref()).ok_or_else(|| format!("the file {} was not found", link.path))?;
        Ok(json!({ "path": path }))
    }
}
