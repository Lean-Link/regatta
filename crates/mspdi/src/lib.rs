//! Microsoft Project XML (MSPDI), CSV and JSON.

mod codes;
mod export;
mod import;
mod text;

pub use export::to_xml;
pub use exchange::{recalculated_notes, Imported, Stated};
pub use import::from_xml;
pub use text::{from_json, to_csv, to_json};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum MspdiError {
    #[error("this is not valid XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("this is not a Microsoft Project XML file")]
    NotAProject,
    #[error("{0}")]
    Model(#[from] core_model::ModelError),
    #[error("this is not a Regatta JSON file: {0}")]
    Json(#[from] serde_json::Error),
}
