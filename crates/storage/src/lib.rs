//! `.regatta` files: a SQLite database holding one project.
//!
//! Every record is stored as JSON next to a few plain columns, so the files stay readable with any
//! SQLite tool and new fields need no migration.

use core_model::{Project, Uid};
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Marks the file as ours ("OPRJ").
const APPLICATION_ID: i64 = 0x4f50_524a;

const MIGRATIONS: &[&str] = &[
    // 1: the original layout
    "CREATE TABLE project (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL);
     CREATE TABLE calendars (uid INTEGER PRIMARY KEY, position INTEGER NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL);
     CREATE TABLE tasks (uid INTEGER PRIMARY KEY, position INTEGER NOT NULL, name TEXT NOT NULL,
         outline_level INTEGER NOT NULL, start TEXT NOT NULL, finish TEXT NOT NULL, data TEXT NOT NULL);
     CREATE TABLE resources (uid INTEGER PRIMARY KEY, position INTEGER NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL);
     CREATE TABLE assignments (uid INTEGER PRIMARY KEY, position INTEGER NOT NULL,
         task_uid INTEGER NOT NULL, resource_uid INTEGER NOT NULL, data TEXT NOT NULL);",
    // 2: links as rows, for reports made straight from the file
    "CREATE TABLE links (predecessor_uid INTEGER NOT NULL, successor_uid INTEGER NOT NULL,
         kind TEXT NOT NULL, lag INTEGER NOT NULL, PRIMARY KEY (predecessor_uid, successor_uid));",
];

/// Only in files of plans that came from an `.mpp`. Not a new layout: a version that does not know it reads the file as before.
const ORIGIN: &str = "CREATE TABLE mpp (id INTEGER PRIMARY KEY CHECK (id = 1), path TEXT, data BLOB NOT NULL)";

/// The Microsoft Project file that a plan came from. A later save as `.mpp` starts from it, so that what this program does
/// not know is not lost on the way through a `.regatta` file.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub bytes: Vec<u8>,
    /// Where it is, in the safety copy of a plan that is saved there.
    pub path: Option<PathBuf>,
}

/// The newest layout this version reads and writes.
pub const VERSION: usize = MIGRATIONS.len();

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("this is not a Regatta file")]
    NotAProject,
    #[error("this file was made by a newer version of Regatta (format {0})")]
    TooNew(usize),
    #[error("the file could not be read or written: {0}")]
    Io(#[from] std::io::Error),
    #[error("the file is damaged: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the file holds something unexpected: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the file holds an invalid project: {0}")]
    Model(#[from] core_model::ModelError),
}

type Result<T> = std::result::Result<T, StorageError>;

fn version(db: &Connection) -> Result<usize> {
    let v: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    Ok(usize::try_from(v).unwrap_or(0))
}

fn migrate(db: &mut Connection, upto: usize) -> Result<()> {
    for (v, step) in MIGRATIONS.iter().enumerate().take(upto).skip(version(db)?) {
        let tx = db.transaction()?;
        tx.execute_batch(step)?;
        tx.pragma_update(None, "user_version", v as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Where the safety copy of unsaved changes to `path` goes.
pub fn autosave_path(path: &Path) -> PathBuf {
    beside(path, ".autosave")
}

/// Saves the project. The old file stays intact until the new one is complete.
pub fn save(p: &Project, origin: Option<&Origin>, path: &Path) -> Result<()> {
    let tmp = beside(path, ".tmp");
    if tmp.exists() {
        std::fs::remove_file(&tmp)?;
    }
    let written = write(p, origin, &tmp).and_then(|()| Ok(std::fs::rename(&tmp, path)?));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn write(p: &Project, origin: Option<&Origin>, path: &Path) -> Result<()> {
    let mut db = Connection::open(path)?;
    db.pragma_update(None, "application_id", APPLICATION_ID)?;
    migrate(&mut db, VERSION)?;
    let tx = db.transaction()?;
    let json = |v: &dyn erased::Json| v.json();
    tx.execute("INSERT INTO project VALUES (1, ?1)", [json(&p.properties)?])?;
    for (i, c) in p.calendars.iter().enumerate() {
        tx.prepare_cached("INSERT INTO calendars VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![c.uid, i as i64, c.name, json(c)?])?;
    }
    for (i, t) in p.tasks.iter().enumerate() {
        let (start, finish) = (t.calc.start.to_string(), t.calc.finish.to_string());
        tx.prepare_cached("INSERT INTO tasks VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
            .execute(params![t.uid, i as i64, t.name, t.outline_level, start, finish, json(t)?])?;
        for d in &t.predecessors {
            let kind = core_model::project::link_code(d.kind);
            tx.prepare_cached("INSERT OR REPLACE INTO links VALUES (?1, ?2, ?3, ?4)")?
                .execute(params![d.predecessor, t.uid, kind, d.lag.value])?;
        }
    }
    for (i, r) in p.resources.iter().enumerate() {
        tx.prepare_cached("INSERT INTO resources VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![r.uid, i as i64, r.name, json(r)?])?;
    }
    for (i, a) in p.assignments.iter().enumerate() {
        tx.prepare_cached("INSERT INTO assignments VALUES (?1, ?2, ?3, ?4, ?5)")?
            .execute(params![a.uid, i as i64, a.task_uid, a.resource_uid, json(a)?])?;
    }
    if let Some(o) = origin {
        tx.execute(ORIGIN, [])?;
        let path = o.path.as_ref().map(|p| p.to_string_lossy());
        tx.execute("INSERT INTO mpp VALUES (1, ?1, ?2)", params![path, o.bytes])?;
    }
    tx.commit()?;
    db.close().map_err(|(_, e)| e)?;
    Ok(())
}

mod erased {
    pub trait Json {
        fn json(&self) -> serde_json::Result<String>;
    }
    impl<T: super::Serialize> Json for T {
        fn json(&self) -> serde_json::Result<String> {
            serde_json::to_string(self)
        }
    }
}

fn rows<T: DeserializeOwned>(db: &Connection, table: &str) -> Result<Vec<T>> {
    let mut q = db.prepare(&format!("SELECT data FROM {table} ORDER BY position"))?;
    let texts = q.query_map([], |r| r.get::<_, String>(0))?;
    texts.map(|t| Ok(serde_json::from_str(&t?)?)).collect()
}

/// Loads a project. Older files are upgraded in memory; the file itself is not touched.
pub fn load(path: &Path) -> Result<Project> {
    if !path.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
    }
    let file = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let id: i64 = file
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(|_| StorageError::NotAProject)?;
    if id != APPLICATION_ID {
        return Err(StorageError::NotAProject);
    }
    let found = version(&file)?;
    if found > VERSION {
        return Err(StorageError::TooNew(found));
    }
    let mut db = Connection::open_in_memory()?;
    Backup::new(&file, &mut db)?.run_to_completion(1000, std::time::Duration::ZERO, None)?;
    migrate(&mut db, VERSION)?;
    let properties: String =
        db.query_row("SELECT data FROM project WHERE id = 1", [], |r| r.get(0))?;
    let p = Project::from_parts(
        serde_json::from_str(&properties)?,
        rows(&db, "calendars")?,
        rows(&db, "tasks")?,
        rows(&db, "resources")?,
        rows(&db, "assignments")?,
    );
    p.validate()?;
    Ok(p)
}

/// The Microsoft Project file in the project file at `path`, if there is one.
pub fn origin(path: &Path) -> Result<Option<Origin>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if !db.table_exists(None, "mpp")? {
        return Ok(None);
    }
    let read = |r: &rusqlite::Row| Ok(Origin { path: r.get::<_, Option<String>>(0)?.map(Into::into), bytes: r.get(1)? });
    Ok(db.query_row("SELECT path, data FROM mpp", [], read).optional()?)
}

/// The names of the tasks linked to `uid`'s start or finish, straight from the file's tables.
pub fn successors_in_file(path: &Path, uid: Uid) -> Result<Vec<String>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut q = db.prepare(
        "SELECT t.name FROM links l JOIN tasks t ON t.uid = l.successor_uid
         WHERE l.predecessor_uid = ?1 ORDER BY t.position",
    )?;
    let names = q.query_map([uid], |r| r.get(0))?;
    Ok(names.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{Dependency, Duration, NaiveDate, Resource, Task};

    fn sample() -> Project {
        let mut p = Project::new("Ünïcode \"quotes\"", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
        let (a, b, r) = (p.alloc_uid(), p.alloc_uid(), p.alloc_uid());
        p.tasks.push(Task::new(a, "First; DROP TABLE tasks", Duration::days(2)));
        let mut t = Task::new(b, "Second", Duration::days(1));
        t.predecessors.push(Dependency::fs(a));
        p.tasks.push(t);
        p.resources.push(Resource::work(r, "Ana", 40.0));
        scheduler::schedule(&mut p).unwrap();
        p
    }

    #[test]
    fn the_microsoft_project_file_goes_along() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plan.regatta");
        let came = Origin { bytes: vec![0, 1, 255], path: Some("C:/Pläne/屋.mpp".into()) };
        save(&sample(), Some(&came), &path).unwrap();
        assert_eq!((load(&path).unwrap(), origin(&path).unwrap()), (sample(), Some(came)));
        // It is in the layout that versions without it read too.
        let db = Connection::open(&path).unwrap();
        assert_eq!(version(&db).unwrap(), 2);
        drop(db);
        save(&sample(), None, &path).unwrap();
        assert_eq!(origin(&path).unwrap(), None);
    }

    #[test]
    fn save_and_load_give_the_same_project() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.regatta");
        let p = sample();
        save(&p, None, &path).unwrap();
        assert_eq!(load(&path).unwrap(), p);
        assert_eq!(successors_in_file(&path, p.tasks[0].uid).unwrap(), ["Second"]);
    }

    #[test]
    fn saving_again_replaces_the_file_and_leaves_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.regatta");
        let mut p = sample();
        save(&p, None, &path).unwrap();
        p.tasks.truncate(1);
        save(&p, None, &path).unwrap();
        assert_eq!(load(&path).unwrap().tasks.len(), 1);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_save_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.regatta");
        let mut p = sample();
        save(&p, None, &path).unwrap();
        // Two tasks with one uid cannot be stored.
        p.tasks[1].uid = p.tasks[0].uid;
        assert!(save(&p, None, &path).is_err());
        assert_eq!(load(&path).unwrap(), sample());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn version_1_files_still_open_and_are_not_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.regatta");
        let p = sample();
        let mut db = Connection::open(&path).unwrap();
        db.pragma_update(None, "application_id", APPLICATION_ID).unwrap();
        migrate(&mut db, 1).unwrap();
        let data = serde_json::to_string(&p.properties).unwrap();
        db.execute("INSERT INTO project VALUES (1, ?1)", [data]).unwrap();
        for c in &p.calendars {
            let data = serde_json::to_string(c).unwrap();
            db.execute("INSERT INTO calendars VALUES (?1, 0, '', ?2)", params![c.uid, data])
                .unwrap();
        }
        drop(db);
        let before = std::fs::read(&path).unwrap();
        assert_eq!(load(&path).unwrap().properties, p.properties);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn foreign_and_newer_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("x.regatta");
        std::fs::write(&text, "hello, this is not a database at all").unwrap();
        assert!(matches!(load(&text), Err(StorageError::NotAProject)));
        let newer = dir.path().join("n.regatta");
        save(&sample(), None, &newer).unwrap();
        Connection::open(&newer).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(load(&newer), Err(StorageError::TooNew(99))));
        assert!(matches!(load(&dir.path().join("missing")), Err(StorageError::Io(_))));
    }
}
