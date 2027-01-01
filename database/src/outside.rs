//! What Claude Code and the plugin's scripts say, once it's read, and what a review asks of an outside model.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::settings::{ModelId, ReviewEffort, Reviewer};

/// What one review covers.
pub struct Piece {
    /// The repository whose change it is, as a message names it. None for a plan, or when nothing changed.
    pub repository: Option<String>,
    /// The text that goes out.
    pub work: String,
}

/// One review by an outside model.
pub struct ToReview<'a> {
    pub by: Reviewer,
    pub model: &'a ModelId,
    pub effort: ReviewEffort,
    pub piece: &'a Piece,
}

/// A Claude Code session, as claude agents --json lists it.
#[derive(Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    pub pid: Option<u32>,
    pub session_id: String,
    pub cwd: PathBuf,
    pub status: Status,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Busy,
    #[default]
    #[serde(other)]
    Other,
}

impl Session {
    /// One without a pid is a job that's long gone.
    pub fn is_at_work_in(&self, folder: &Path) -> bool {
        let cwd = dunce::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        self.pid.is_some() && self.status == Status::Busy && cwd.starts_with(folder)
    }
}
