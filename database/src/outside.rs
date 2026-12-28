//! What Claude Code and the plugin's scripts say, once it's read, and what a review asks of an outside model.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::Value;

use crate::settings::{ModelId, Reviewer, Tier};

/// What route.mjs says about an agent.
#[derive(Clone, Deserialize)]
pub struct Route {
    pub agent_type: String,
    /// None when it runs on the session's own.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// How strong an outside model should be, and how hard it thinks, for each kind of review.
    #[serde(default)]
    pub reviewer_tiers: BTreeMap<String, Option<Tier>>,
    #[serde(default)]
    pub reviewer_efforts: BTreeMap<String, Option<String>>,
}

/// route.mjs gave no agent, and why.
#[derive(Debug)]
pub struct NoRoute(pub String);

impl Route {
    pub fn read(answer: Value) -> Result<Self, NoRoute> {
        if answer["ok"] != true {
            let why = answer["detail"].as_str();
            let why = why.unwrap_or("route.mjs gave no answer");
            return Err(NoRoute(why.to_owned()));
        }
        serde_json::from_value(answer).map_err(|error| NoRoute(error.to_string()))
    }
}

/// One review by an outside model.
pub struct ToReview<'a> {
    pub by: Reviewer,
    pub model: &'a ModelId,
    pub effort: Option<&'a str>,
    /// What it gets to read.
    pub work: &'a str,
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
