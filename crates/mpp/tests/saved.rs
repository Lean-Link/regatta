//! Saving over an `.mpp` never damages it: every way in which it can go wrong leaves the file as it was.

use core_model::Project;
use mpp::save::{backup_of, save, save_as, SaveError};
use mpp::write::WriteError;
use std::path::{Path, PathBuf};

const HOUSE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp/opx-house.mpp");

/// A folder of its own for each test, with a copy of a test plan in it.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> (Self, PathBuf, Vec<u8>) {
        let folder = std::env::temp_dir().join(format!("opx-saved-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("House – 屋.mpp");
        std::fs::copy(HOUSE, &file).unwrap();
        (Self(folder), file, std::fs::read(HOUSE).unwrap())
    }
    fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(file: &Path) -> Project {
    mpp::from_mpp(&std::fs::read(file).unwrap()).unwrap().project
}
/// What this program holds of a file that it has opened.
fn from(bytes: &[u8]) -> mpp::Original {
    mpp::Original::new(bytes.into())
}
fn now() -> chrono::NaiveDateTime {
    "2026-01-02T09:30:00".parse().unwrap()
}

#[test]
fn a_file_is_saved_over_and_the_first_one_kept() {
    let (folder, file, original) = Folder::new("over");
    let mut p = open(&file);
    p.tasks[0].name = "Saved once".into();
    let first = save(&file, &from(&original), true, &p, now()).unwrap();
    let backup = first.backup.expect("the first save keeps the original");
    assert_eq!(backup, backup_of(&file));
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    assert_eq!(std::fs::read(&file).unwrap(), first.file.bytes());
    assert_eq!(open(&file).tasks[0].name, "Saved once");

    // The second save goes on from the first, and leaves the first original alone.
    p.tasks[0].name = "Saved twice".into();
    let second = save(&file, &first.file, true, &p, now()).unwrap();
    assert_eq!(second.backup, None);
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    assert_eq!(open(&file).tasks[0].name, "Saved twice");
    assert_eq!(folder.names(), ["House – 屋 (before Regatta).mpp", "House – 屋.mpp"]);
}

/// The file, and that nothing else is in its folder, after a save that did not work.
fn untouched(folder: &Folder, file: &Path, content: &[u8]) {
    assert_eq!(std::fs::read(file).unwrap(), content);
    assert_eq!(folder.names(), ["House – 屋.mpp"]);
}

#[test]
fn what_cannot_be_written_leaves_the_file_alone() {
    let (folder, file, original) = Folder::new("refused");
    let mut p = open(&file);
    p.tasks[0].deadline = Some("1970-01-01T08:00:00".parse().unwrap());
    let e = save(&file, &from(&original), true, &p, now()).unwrap_err();
    assert!(matches!(&e, SaveError::Write(WriteError::NotYet(_))), "{e}");
    assert!(e.to_string().contains(".regatta"), "{e}");
    untouched(&folder, &file, &original);

    // A zero ends a text in the file, so the name would come back short. The check that reads the file again sees it.
    let mut p = open(&file);
    p.tasks[0].name = "Half\0lost".into();
    let e = save(&file, &from(&original), true, &p, now()).unwrap_err();
    assert!(matches!(&e, SaveError::Differs(what) if what.starts_with("the name of")), "{e}");
    untouched(&folder, &file, &original);
}

#[test]
fn what_another_program_saved_meanwhile_is_not_lost() {
    let (folder, file, original) = Folder::new("meanwhile");
    let mut p = open(&file);
    p.tasks[0].name = "Mine".into();
    std::fs::write(&file, b"saved by somebody else").unwrap();
    assert!(matches!(save(&file, &from(&original), true, &p, now()), Err(SaveError::ChangedMeanwhile)));
    untouched(&folder, &file, b"saved by somebody else");
}

/// As when it is open in Microsoft Project, or on a disk that takes no more.
#[test]
#[cfg(windows)]
fn a_file_that_is_in_use_stays_as_it_is() {
    use std::os::windows::fs::OpenOptionsExt;
    let (folder, file, original) = Folder::new("in-use");
    let mut p = open(&file);
    p.tasks[0].name = "Mine".into();
    // Others may read it, and neither write to it nor take its place.
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
    let e = save(&file, &from(&original), true, &p, now()).unwrap_err();
    assert!(matches!(&e, SaveError::Disk(_)) && e.to_string().contains("close it there"), "{e}");
    drop(held);
    assert_eq!(std::fs::read(&file).unwrap(), original);
    assert!(folder.names().iter().all(|n| !n.ends_with(".tmp")), "{:?}", folder.names());
}

#[test]
fn a_new_file_is_made_and_what_was_there_is_kept() {
    let (folder, file, original) = Folder::new("new");
    let new = folder.0.join("Plan – 新.mpp");
    let mut p = Project::new("Made here", now().date());
    p.tasks.push(core_model::Task::new(1, "Dig", core_model::Duration { minutes: 960, elapsed: false, unit: Default::default(), estimated: false }));
    let made = save_as(&new, None, &p, now()).unwrap();
    assert_eq!((made.backup, std::fs::read(&new).unwrap()), (None, made.file.bytes().to_vec()));
    assert_eq!((open(&new).properties.title.as_str(), open(&new).tasks.len()), ("Made here", 1));
    // It can be saved over like any other. Of a file made here nothing older needs to be kept.
    p.tasks[0].name = "Dig deeper".into();
    let again = save(&new, &made.file, false, &p, now()).unwrap();
    assert_eq!((again.backup, folder.names().len()), (None, 2));

    // In the place of another plan, and as a copy of the file it was opened from.
    let mut p = open(&new);
    p.tasks[0].name = "A copy".into();
    let copy = save_as(&file, Some(&again.file), &p, now()).unwrap();
    assert_eq!(open(&file).tasks[0].name, "A copy");
    assert_eq!(std::fs::read(copy.backup.unwrap()).unwrap(), original);
    assert_eq!(folder.names().len(), 3, "{:?}", folder.names());

    // What cannot be written leaves no file, and touches none.
    p.tasks[0].deadline = Some("1970-01-01T08:00:00".parse().unwrap());
    let (before, nowhere) = (std::fs::read(&file).unwrap(), folder.0.join("None.mpp"));
    assert!(save_as(&nowhere, None, &p, now()).is_err() && save_as(&file, None, &p, now()).is_err());
    assert!(!nowhere.exists() && std::fs::read(&file).unwrap() == before && folder.names().len() == 3);
}
