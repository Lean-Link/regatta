//! Saves a plan over the `.mpp` it came from, without ever leaving that file damaged.
//!
//! The changed file is put together in memory and read back; only when the plan in it is the plan that was to be
//! saved is it written, beside the original, read back from the disk, and put in the place of the original in one
//! step. The first time a file is saved over, what was there is kept beside it. Whatever goes wrong before that last
//! step, the original is as it was.

use crate::write::{changed, difference, fresh, WriteError};
use crate::Original;
use chrono::NaiveDateTime;
use core_model::Project;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("{0} No file was changed. Save the plan as a .regatta file or as Microsoft Project XML instead.")]
    Write(#[from] WriteError),
    #[error("The plan was not saved: read back from the new file, {0} was not the same. The file is as it was. Save the plan as a .regatta file or as Microsoft Project XML instead.")]
    Differs(String),
    #[error("The plan was not saved: the file was changed by another program since it was opened here. Save the plan under another name, or open the file again.")]
    ChangedMeanwhile,
    #[error("The plan was not saved, and the file is as it was: {0}. If the file is open in Microsoft Project, close it there and save again.")]
    Disk(#[from] std::io::Error),
}

/// What was saved.
#[derive(Debug)]
pub struct Saved {
    /// What is in the file now: what the next save starts from.
    pub file: Original,
    /// What an `.mpp` has no place for, in words for the user.
    pub notes: Vec<String>,
    /// Where the file as it was is kept, when this was the first time it was saved over.
    pub backup: Option<PathBuf>,
}

/// `original` with `plan` in it, and shown to hold it.
fn shown(original: &Original, plan: &Project, now: NaiveDateTime) -> Result<(Original, Vec<String>), SaveError> {
    let written = changed(original, plan, now)?;
    let new = Original::new(written.bytes);
    match difference(original, &new, plan)? {
        Some(what) => Err(SaveError::Differs(what)),
        None => Ok((new, written.notes)),
    }
}

/// The bytes of `original` with `plan` in it, and shown to hold it.
pub fn proven(original: &[u8], plan: &Project, now: NaiveDateTime) -> Result<(Vec<u8>, Vec<String>), SaveError> {
    shown(&Original::new(original.into()), plan, now).map(|(new, notes)| (new.bytes().into(), notes))
}

/// Saves `plan` over the file at `path`. `original` is what was in it when it was opened or last saved here; `keep` says
/// to keep that beside it, as of a file that this program did not make.
pub fn save(path: &Path, original: &Original, keep: bool, plan: &Project, now: NaiveDateTime) -> Result<Saved, SaveError> {
    if fs::read(path)? != original.bytes() {
        return Err(SaveError::ChangedMeanwhile);
    }
    let (new, notes) = shown(original, plan, now)?;
    place(path, new, notes, Some(original.bytes()), keep)
}

/// Saves `plan` as a file of its own at `path`. `original` is the `.mpp` it was opened from, of which the new file keeps
/// all that this program does not know; without one it is made of the blank file that is part of the program.
/// A file that is there already is kept beside it, as when it is saved over.
pub fn save_as(path: &Path, original: Option<&Original>, plan: &Project, now: NaiveDateTime) -> Result<Saved, SaveError> {
    let (new, notes) = match original {
        Some(original) => shown(original, plan, now)?,
        None => shown(&Original::new(fresh(now)?), plan, now)?,
    };
    let there = match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        other => Some(other?),
    };
    place(path, new, notes, there.as_deref(), true)
}

/// The bytes of a new file with `plan` in it, and shown to hold it.
pub fn new_file(plan: &Project, now: NaiveDateTime) -> Result<(Vec<u8>, Vec<String>), SaveError> {
    proven(&fresh(now)?, plan, now)
}

/// Puts a file in the place of what is `there` at `path`, which is kept beside it the first time when `keep` says so.
fn place(path: &Path, file: Original, notes: Vec<String>, there: Option<&[u8]>, keep: bool) -> Result<Saved, SaveError> {
    let backup = there.filter(|_| keep).map(|there| (backup_of(path), there));
    // Never over a backup that is there: that one is the oldest, and may be all that is left of it.
    let backup = match &backup {
        Some((to, _)) if to.try_exists()? => None,
        _ => backup,
    };
    let new = beside(path, file.bytes())?;
    let place = || {
        if let Some((backup, there)) = &backup {
            fs::rename(beside(backup, there)?, backup)?;
        }
        let same = match fs::read(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => there.is_none(),
            now => Some(&now?[..]) == there,
        };
        if !same {
            return Err(SaveError::ChangedMeanwhile);
        }
        Ok(fs::rename(&new, path)?)
    };
    if let Err(e) = place() {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    Ok(Saved { file, notes, backup: backup.map(|(to, _)| to) })
}

/// "House.mpp" is kept as "House (before Regatta).mpp".
pub fn backup_of(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{name} (before Regatta).mpp"))
}

/// Writes a new file beside another, and makes sure that it is on the disk as it was meant.
fn beside(path: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // Another program may be saving a file of the same name.
    for n in 0..100 {
        let new = path.with_file_name(format!("~{name}.{}-{n}.tmp", std::process::id()));
        let mut file = match File::create_new(&new) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            other => other?,
        };
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        match written.and_then(|()| fs::read(&new)) {
            Ok(there) if there == bytes => return Ok(new),
            other => {
                let _ = fs::remove_file(&new);
                return Err(other
                    .err()
                    .unwrap_or_else(|| std::io::Error::other("the disk did not keep what was written")));
            }
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// What real files have and the test plans of this repository do not, put into one of those.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::Package;
    use crate::write::USUAL_WEEK;
    use core_model::calendar::Shift;

    fn plan(name: &str) -> Package {
        Package::open(&fs::read(format!("{}/../../testdata/mpp/opx-{name}.mpp", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
    }
    fn opened(file: &Package) -> (Original, Project) {
        let file = Original::new(file.bytes().unwrap());
        let mut p = file.read().unwrap().project.clone();
        scheduler::schedule(&mut p).unwrap();
        (file, p)
    }

    /// Most files have no stream for the values of links, because there are none.
    #[test]
    fn a_table_that_is_left_out_because_it_is_empty_is_no_damage() {
        let mut file = plan("links");
        assert!(file.leave_out("TBkndCons/Var2Data").is_empty());
        let (file, mut p) = opened(&file);
        assert_eq!(file.refusal(), None);
        p.tasks[1].name = "Changed".into();
        let (saved, _) = shown(&file, &p, NaiveDateTime::default()).unwrap();
        assert_eq!(saved.read().unwrap().project.tasks[1].name, "Changed");
    }

    /// In other countries a working day begins with other hours, which stand beside the calendars and not in them.
    #[test]
    fn the_usual_hours_of_a_file_are_its_own() {
        let mut file = plan("empty");
        let mut week = file.property(USUAL_WEEK);
        // From 9 to 12 and from 13 to 18, in tenths of a minute from midnight, on the five days from Monday.
        for day in 1..6 {
            let day = &mut week[day * 60..][..60];
            for (at, tenths) in [(8, 5400u16), (10, 7800), (20, 1800), (24, 3000), (40, 1800)] {
                day[at..at + 2].copy_from_slice(&tenths.to_le_bytes());
            }
        }
        file.set_property(USUAL_WEEK, &week).unwrap();
        let (file, mut p) = opened(&file);
        let hours = vec![Shift::hours(9, 12), Shift::hours(13, 18)];
        let base = |p: &Project| p.calendar(p.properties.calendar_uid).unwrap().week.clone();
        assert_eq!(base(&p)[0], Some(hours.clone()));
        assert_eq!(base(&p)[5], Some(vec![]));
        // One day changed; the others stay the usual ones, also of a new calendar.
        let uid = p.properties.calendar_uid;
        p.calendars.iter_mut().find(|c| c.uid == uid).unwrap().week[4] = Some(vec![Shift::hours(9, 14)]);
        let uid = p.alloc_uid();
        p.calendars.push(core_model::Calendar { name: "Usual hours".into(), ..core_model::Calendar::standard(uid) });
        scheduler::schedule(&mut p).unwrap();
        let (saved, _) = shown(&file, &p, NaiveDateTime::default()).unwrap();
        let there = &saved.read().unwrap().project;
        assert_eq!(base(there)[4], Some(vec![Shift::hours(9, 14)]));
        assert_eq!(base(there)[3], Some(hours));
        let new = there.calendars.iter().find(|c| c.name == "Usual hours").unwrap();
        assert_eq!(new.week, core_model::Calendar::standard(0).week);
    }
}
