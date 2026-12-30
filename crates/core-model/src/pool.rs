//! Sharing resources between plans. One plan file is the pool; the plans that share from it
//! copy its resources and tell it when those are busy, so each of them can see the work the
//! others have given the same people.

use crate::Uid;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

/// Kept by a plan that shares resources from a pool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolLink {
    /// The pool's file.
    pub path: String,
    /// How the pool knows this plan, whatever its file is called.
    pub id: String,
    /// When both describe a resource differently: the pool's description counts, or this plan's.
    #[serde(default = "yes")]
    pub pool_wins: bool,
    /// When the pool was last read.
    #[serde(default)]
    pub refreshed: Option<NaiveDateTime>,
    /// The work the other sharing plans have given this plan's resources, as last read.
    #[serde(default)]
    pub outside: Vec<OutsideWork>,
}

fn yes() -> bool {
    true
}

/// A stretch in which a resource of this plan is busy in another plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutsideWork {
    pub resource: Uid,
    /// The other plan's title.
    pub project: String,
    pub task: String,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    /// 1.0 = 100%.
    pub units: f64,
}

/// Kept by the pool for each plan that shares from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sharer {
    pub id: String,
    pub title: String,
    /// The plan's file, if it has one.
    #[serde(default)]
    pub path: Option<String>,
    /// When that plan last told the pool about its work.
    pub updated: NaiveDateTime,
    #[serde(default)]
    pub work: Vec<SharedWork>,
}

/// A stretch of work as a sharing plan reports it: the resource by name, because every file
/// numbers its resources for itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedWork {
    pub resource: String,
    pub task: String,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub units: f64,
}
