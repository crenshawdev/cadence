//! What one look saw of a release that's under way, what comes next, and the lines that show it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    github::{HostJob, JobState, MainRules, PullRequest, Workflow},
    text::Version,
};

/// What the next call sends along with a release that isn't over. It's here and not with the command,
/// because round.rs reads it and the command reads round.rs.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Follow {
    pub version: Version,
    /// What main needs, once it has been read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<MainRules>,
    /// In seconds since 1970. None until it's pushed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_pushed_at: Option<u64>,
    /// The release is out, and a question is left.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_out: bool,
}

/// Where the release stands with the remote and its host.
#[derive(Default)]
pub struct Progress {
    pub has_remote: bool,
    /// The commit the tag is on.
    pub commit: String,
    /// The remote's main has that commit.
    pub is_on_main: bool,
    pub has_tag: bool,
    pub needs_request: bool,
    /// The newest request of this release that's open or merged.
    pub request: Option<PullRequest>,
    /// The required ones.
    pub checks: Vec<HostJob>,
    /// None when the project has none, or it can't be followed.
    pub release_job: Option<ReleaseJob>,
}

/// How long a run gets to show up after the tag is pushed, in seconds.
const RUN_COMES: u64 = 60;

/// What a push of the tag starts on the host.
pub struct ReleaseJob {
    /// What the workflow files call its jobs.
    pub names: Vec<String>,
    /// None while there's no run.
    pub jobs: Option<Vec<HostJob>>,
    /// Seconds since the tag was pushed. None until it is.
    pub since_push: Option<u64>,
}

impl ReleaseJob {
    /// The one these workflows make, before there's a run. None without any.
    pub fn of(workflows: &[Workflow]) -> Option<Self> {
        let names = workflows.iter().flat_map(|one| one.jobs.iter().cloned());
        let names: BTreeSet<String> = names.collect();
        (!workflows.is_empty()).then(|| Self {
            names: names.into_iter().collect(),
            jobs: None,
            since_push: None,
        })
    }

    /// Whether there's still something to wait for.
    fn is_going(&self) -> bool {
        match &self.jobs {
            Some(jobs) => jobs.iter().any(|job| !job.state.is_over()),
            // a pattern that doesn't fit the tag never makes one
            None => self.since_push.is_none_or(|since| since < RUN_COMES),
        }
    }

    pub fn failed(&self) -> Option<&HostJob> {
        let jobs = self.jobs.iter().flatten();
        jobs.into_iter().find(|job| job.state == JobState::Failed)
    }

    fn lines(&self) -> Vec<Line> {
        let head = |mark, names: &[String]| {
            let names = names.join(", ");
            Line::new(mark, format!("Release job: {names}"))
        };
        let Some(jobs) = &self.jobs else {
            // one that's been given up on isn't worth a line
            let waiting = self.is_going().then(|| head(Mark::Ahead, &self.names));
            return waiting.into_iter().collect();
        };
        let names: Vec<String> = jobs.iter().map(|job| job.name.clone()).collect();
        if jobs.iter().all(|job| job.state == JobState::Passed) {
            return vec![head(Mark::Done, &names)];
        }
        let mark = match self.failed() {
            Some(_) => Mark::Failed,
            None => Mark::Going,
        };
        [head(mark, &names)]
            .into_iter()
            .chain(under(jobs))
            .collect()
    }
}

/// What a look does next.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReleaseStep {
    Push,
    OpenRequest,
    MergeRequest,
    MergeAgain,
    PushTag,
    Wait,
    End,
}

/// How far a line has got.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub enum Mark {
    #[serde(rename = "✓")]
    Done,
    #[serde(rename = "●")]
    Going,
    #[serde(rename = "○")]
    Ahead,
    #[serde(rename = "✗")]
    Failed,
}

/// One line of the panel.
#[derive(Debug, Serialize)]
pub struct Line {
    pub mark: Mark,
    pub text: String,
    /// Such as the step a job is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    /// It belongs under the line before it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_under: bool,
}

impl Line {
    pub fn new(mark: Mark, text: impl Into<String>) -> Self {
        Self {
            mark,
            text: text.into(),
            note: None,
            started_at: None,
            ended_at: None,
            is_under: false,
        }
    }

    /// The line that says what's coming until it's done, and then what was.
    fn step(is_done: bool, coming: &str, done: &str) -> Self {
        if is_done {
            Self::new(Mark::Done, done)
        } else {
            Self::new(Mark::Ahead, coming)
        }
    }

    fn job(job: &HostJob) -> Self {
        let mark = match job.state {
            JobState::Failed => Mark::Failed,
            JobState::Running => Mark::Going,
            JobState::Waiting => Mark::Ahead,
            JobState::Passed => Mark::Done,
        };
        let note = match job.state {
            JobState::Waiting => Some("waiting to start".to_owned()),
            _ => job.step.clone(),
        };
        Self {
            note,
            started_at: job.started_at.clone(),
            ended_at: job.ended_at.clone(),
            is_under: true,
            ..Self::new(mark, &job.name)
        }
    }

    /// As it reads in the chat, where there are no times.
    pub fn in_chat(&self) -> String {
        let under = if self.is_under { "    " } else { "" };
        let mark = match self.mark {
            Mark::Done => "✓",
            Mark::Going => "●",
            Mark::Ahead => "○",
            Mark::Failed => "✗",
        };
        let note = self.note.as_ref();
        let note = note.map_or_else(String::new, |note| format!("  {note}"));
        format!("{under}{mark} {}{note}", self.text)
    }
}

/// Every failed and running job, then waiting and finished ones up to five lines in all, and the rest
/// counted.
fn under(jobs: &[HostJob]) -> Vec<Line> {
    const NAMED: usize = 5;
    let mut ordered: Vec<&HostJob> = jobs.iter().collect();
    ordered.sort_by_key(|job| job.state);
    let pressing = ordered
        .iter()
        .filter(|job| job.state <= JobState::Running)
        .count();
    let named = pressing.max(NAMED).min(ordered.len());
    let (named, rest) = ordered.split_at(named);
    let mut lines: Vec<Line> = named.iter().map(|job| Line::job(job)).collect();
    if !rest.is_empty() {
        let is_done = rest.iter().all(|job| job.state == JobState::Passed);
        let mark = if is_done { Mark::Done } else { Mark::Ahead };
        lines.push(Line {
            is_under: true,
            ..Line::new(mark, format!("{} more", rest.len()))
        });
    }
    lines
}

/// How the checks stand in one line, with the jobs under it while that's worth knowing.
fn check_lines(checks: &[HostJob]) -> Vec<Line> {
    let all = checks.len();
    let passed = checks.iter().filter(|job| job.state == JobState::Passed);
    let passed = passed.count();
    if all == 0 {
        return Vec::new();
    }
    if passed == all {
        return vec![Line::new(Mark::Done, format!("Checks: all {all} passed"))];
    }
    let failed = checks.iter().find(|job| job.state == JobState::Failed);
    let head = match failed {
        Some(job) => Line::new(Mark::Failed, format!("Checks: {} failed", job.name)),
        None => Line::new(Mark::Going, format!("Checks: {passed} of {all} passed")),
    };
    [head].into_iter().chain(under(checks)).collect()
}

impl Progress {
    /// The request to merge, when there's an open one for the tagged commit.
    pub fn open_request(&self) -> Option<&PullRequest> {
        let request = self.request.as_ref();
        request.filter(|request| !request.is_merged && request.commit == self.commit)
    }

    pub fn failed_check(&self) -> Option<&HostJob> {
        self.checks.iter().find(|job| job.state == JobState::Failed)
    }

    pub fn next(&self) -> ReleaseStep {
        if !self.has_remote {
            return ReleaseStep::End;
        }
        if self.is_on_main {
            let release_job = self.release_job.as_ref();
            return if !self.has_tag {
                ReleaseStep::PushTag
            } else if release_job.is_some_and(ReleaseJob::is_going) {
                ReleaseStep::Wait
            } else {
                ReleaseStep::End
            };
        }
        if !self.needs_request {
            return ReleaseStep::Push;
        }
        match self.open_request() {
            None => ReleaseStep::OpenRequest,
            Some(request) if request.is_behind => ReleaseStep::MergeAgain,
            Some(_) if self.failed_check().is_some() => ReleaseStep::End,
            Some(request) => {
                let is_over = self.checks.iter().all(|job| job.state == JobState::Passed);
                if request.is_checked && is_over {
                    ReleaseStep::MergeRequest
                } else {
                    ReleaseStep::Wait
                }
            }
        }
    }

    pub fn lines(&self) -> Vec<Line> {
        let mut lines = vec![Line::new(Mark::Done, "Merged into main and tagged here")];
        if !self.has_remote {
            return lines;
        }
        if self.needs_request {
            self.request_lines(&mut lines);
        } else {
            lines.push(Line::step(
                self.is_on_main && self.has_tag,
                "Push main and the tag",
                "Pushed main and the tag",
            ));
        }
        if let Some(release_job) = &self.release_job {
            lines.extend(release_job.lines());
        }
        lines
    }

    fn request_lines(&self, lines: &mut Vec<Line>) {
        let request = self.request.as_ref();
        match request.filter(|request| request.commit == self.commit) {
            Some(request) => {
                let opened = format!("Opened pull request #{}", request.number);
                lines.push(Line::new(Mark::Done, opened));
            }
            None if !self.is_on_main => {
                lines.push(Line::new(Mark::Ahead, "Open a pull request"));
            }
            None => {}
        }
        lines.extend(check_lines(&self.checks));
        lines.push(Line::step(
            self.is_on_main,
            "Merge the pull request",
            "Merged the pull request",
        ));
        lines.push(Line::step(self.has_tag, "Push the tag", "Pushed the tag"));
    }
}
