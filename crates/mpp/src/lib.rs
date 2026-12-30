//! Opens Microsoft Project's own files, `.mpp`, as Project 2010 and every later version save them.
//!
//! The library `mpp-reader` reads most of a file. `tables` reads what it leaves out, with the custom fields in
//! `described` and other files in `elsewhere`; `rtf` turns notes into plain text, and `read` puts it all in an [`exchange::Exchange`], from which the rules shared with the XML
//! format make the plan.
//!
//! `write` puts a changed plan back into its file, with `package`, which takes a file apart to its records and puts
//! it together again. `save` proves the result and puts it in the place of the file. A plan that never
//! was in such a file is written as changes to a blank one.

mod container;
mod described;
mod elsewhere;
mod package;
mod read;
mod rtf;
pub mod save;
mod tables;
pub mod write;

pub use exchange::{recalculated_notes, Imported, Stated};
use std::cell::OnceCell;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Why a file cannot be opened, in words for the user.
#[derive(Debug, thiserror::Error)]
pub enum MppError {
    #[error("This is not a Microsoft Project file, or it is damaged: it does not begin the way an .mpp does.")]
    NotAnMpp,
    #[error("This plan was saved by a version of Microsoft Project from before 2010, whose files Regatta cannot read. Open it in Microsoft Project 2010 or newer, and save it again there as a Project file (.mpp) or as XML.")]
    TooOld,
    #[error("This plan is protected with a password, so Regatta cannot read it. Open it in Microsoft Project, take the password off (File > Save As > Tools > General Options), and save it.")]
    Protected,
    #[error("This file is not a plan of Microsoft Project that Regatta can read.")]
    Unknown,
    #[error("This Microsoft Project file is damaged and cannot be opened: {0}. If Microsoft Project still opens it, save it again there.")]
    Damaged(String),
    #[error("This file is not a plan: it has {0} MB, a hundred times as much as a plan of five thousand tasks. Regatta does not read files of this size.")]
    TooLarge(u64),
    #[error(transparent)]
    Model(#[from] core_model::ModelError),
}

/// Beyond this a file is no plan, and would only fill the memory. A plan of five thousand tasks has seven megabytes.
const LARGEST: u64 = 700 << 20;

/// Why nothing came of opening a file.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error(transparent)]
    Disk(#[from] std::io::Error),
    #[error(transparent)]
    Plan(#[from] MppError),
}

/// An `.mpp` file as it is, with the plan in it once somebody has asked for that: reading takes most of the time that
/// saving takes.
#[derive(Debug, Clone)]
pub struct Original {
    bytes: Vec<u8>,
    read: OnceCell<Imported>,
}

impl Original {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes, read: OnceCell::new() }
    }
    /// The file at `path`. Of one that does not begin as an `.mpp` does, only the beginning is read, for it may be anything.
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut bytes = vec![];
        (&mut file).take(read::COMPOUND.len() as u64).read_to_end(&mut bytes)?;
        if bytes == read::COMPOUND {
            if size > LARGEST {
                return Err(MppError::TooLarge(size >> 20).into());
            }
            file.take(LARGEST).read_to_end(&mut bytes)?;
        }
        Ok(Self::new(bytes))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    /// Why no plan can be saved in it, where that is so from the start. Such a file can still be good enough to be read.
    pub fn refusal(&self) -> Option<String> {
        write::writable(self).err().map(|e| e.to_string())
    }
    /// The plan in it, before it is scheduled.
    pub fn read(&self) -> Result<&Imported, MppError> {
        if let Some(read) = self.read.get() {
            return Ok(read);
        }
        let read = from_mpp(&self.bytes)?;
        Ok(self.read.get_or_init(|| read))
    }
}

/// Reads an `.mpp` file. Dates are recalculated by the scheduler afterwards.
pub fn from_mpp(bytes: &[u8]) -> Result<Imported, MppError> {
    // The reader has never been seen to panic, on tens of thousands of damaged files. If one does make
    // it, that must not take the program down with the plan that is open in it.
    let mut read = std::panic::catch_unwind(|| read::plan(bytes))
        .unwrap_or_else(|_| Err(MppError::Damaged("its content contradicts itself".into())))?;
    // Other than with XML, these are still there when the plan is saved as an .mpp again.
    for note in &mut read.notes {
        if let Some(what) = note.strip_prefix("Not kept: ") {
            *note = format!("Not shown here, but still in the file when you save it as .mpp: {what}");
        }
    }
    Ok(read)
}
