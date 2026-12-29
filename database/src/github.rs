//! The project's repository on GitHub, asked through gh: what main needs, the request and the jobs that run.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    io,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned, de::IgnoredAny};

use crate::{
    program::within,
    project::origin,
    release::Release,
    settings::CodeHost,
    text::{BranchName, Version},
};

/// A call may be renewing the sign-in, so it isn't stopped early.
const LIMIT: Duration = Duration::from_secs(60);

/// One gh call, run in a folder.
pub type Gh = dyn Fn(&Path, &[&str]) -> Result<String, GitHubError>;

/// Why a gh call gave no answer.
#[derive(Debug)]
pub enum GitHubError {
    /// It's missing, or nobody's signed in with it.
    NoGh,
    /// GitHub can't be reached.
    Unreachable,
    /// GitHub said no, in these words.
    Refused(String),
}

impl GitHubError {
    /// What a call that failed came to, by how gh ended and what it said.
    pub fn of(code: Option<i32>, words: &str) -> Self {
        let words = words.trim().to_owned();
        let is_cut_off = ["error connecting to", "dial tcp"];
        if code == Some(4) {
            Self::NoGh
        } else if is_cut_off.iter().any(|sign| words.contains(sign)) {
            Self::Unreachable
        } else {
            Self::Refused(words)
        }
    }
}

/// Run gh, which never stops to ask anything.
pub fn gh(folder: &Path, args: &[&str]) -> Result<String, GitHubError> {
    let mut command = Command::new("gh");
    command
        .args(args)
        .current_dir(folder)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");
    match within(&mut command, None, LIMIT) {
        Ok(Some(run)) if run.status.success() => {
            Ok(String::from_utf8_lossy(&run.stdout).into_owned())
        }
        Ok(Some(run)) => {
            let words = String::from_utf8_lossy(&run.stderr);
            Err(GitHubError::of(run.status.code(), &words))
        }
        Ok(None) => Err(GitHubError::Unreachable),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(GitHubError::NoGh),
        Err(error) => Err(GitHubError::Refused(format!("can't run gh: {error}"))),
    }
}

fn read<T: DeserializeOwned>(printed: &str) -> Result<T, GitHubError> {
    serde_json::from_str(printed)
        .map_err(|error| GitHubError::Refused(format!("gh printed something else: {error}")))
}

/// None when GitHub won't show it.
fn shown<T>(asked: Result<T, GitHubError>) -> Result<Option<T>, GitHubError> {
    match asked {
        Err(GitHubError::Refused(_)) => Ok(None),
        asked => asked.map(Some),
    }
}

/// What main asks of anything that gets onto it.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct MainRules {
    pub needs_request: bool,
    /// The names of the checks that have to pass.
    pub checks: Vec<String>,
}

impl MainRules {
    /// A required check means main needs a request.
    fn require(&mut self, checks: impl IntoIterator<Item = String>) {
        self.needs_request = true;
        for check in checks {
            if !self.checks.contains(&check) {
                self.checks.push(check);
            }
        }
    }
}

/// One rule of a ruleset.
#[derive(Deserialize)]
struct Rule {
    r#type: RuleType,
    #[serde(default)]
    parameters: Parameters,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RuleType {
    PullRequest,
    RequiredStatusChecks,
    #[serde(other)]
    Other,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Parameters {
    required_status_checks: Vec<Context>,
}

#[derive(Deserialize)]
struct Context {
    context: String,
}

/// A branch, with the checks the older protection asks for.
#[derive(Deserialize)]
struct Branch {
    protected: bool,
    #[serde(default)]
    protection: Older,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Older {
    required_status_checks: OlderChecks,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OlderChecks {
    contexts: Vec<String>,
}

/// The rest of the older protection, which not everybody gets to see.
#[derive(Deserialize)]
struct Protection {
    required_pull_request_reviews: Option<IgnoredAny>,
    required_status_checks: Option<IgnoredAny>,
}

/// A release's request.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(from = "ListedRequest")]
pub struct PullRequest {
    pub number: u64,
    /// The one it's for.
    pub commit: String,
    pub text: String,
    pub is_merged: bool,
    /// Main has moved on too far for it.
    pub is_behind: bool,
    /// False while GitHub is still working out whether it can be merged.
    pub is_checked: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListedRequest {
    number: u64,
    head_ref_oid: String,
    body: String,
    state: RequestState,
    mergeable: Mergeable,
    merge_state_status: MergeState,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
enum RequestState {
    Open,
    Merged,
    #[serde(other)]
    Closed,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
enum Mergeable {
    Unknown,
    #[serde(other)]
    Known,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum MergeState {
    Behind,
    Dirty,
    #[serde(other)]
    Other,
}

impl From<ListedRequest> for PullRequest {
    fn from(listed: ListedRequest) -> Self {
        Self {
            number: listed.number,
            commit: listed.head_ref_oid,
            text: listed.body,
            is_merged: listed.state == RequestState::Merged,
            is_behind: matches!(
                listed.merge_state_status,
                MergeState::Behind | MergeState::Dirty
            ),
            is_checked: listed.mergeable != Mergeable::Unknown,
        }
    }
}

/// How far a job is. The order is the one they're named in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum JobState {
    Failed,
    Running,
    Waiting,
    Passed,
}

impl JobState {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Failed | Self::Passed)
    }
}

/// One check of a request, or one job of the release job.
#[derive(Clone, PartialEq, Debug)]
pub struct HostJob {
    pub name: String,
    pub state: JobState,
    /// The step it's on, or the one it failed at.
    pub step: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub link: Option<String>,
}

impl HostJob {
    /// One that nothing is known about but its name.
    pub fn new(name: impl Into<String>, state: JobState) -> Self {
        Self {
            name: name.into(),
            state,
            step: None,
            started_at: None,
            ended_at: None,
            link: None,
        }
    }

    /// The call that prints its log. None when it isn't a job of GitHub Actions.
    pub fn log_command(&self) -> Option<String> {
        let rest = self.link.as_deref()?.split_once("://")?.1;
        let (repository, ids) = rest.split_once("/actions/runs/")?;
        let (host, slug) = repository.split_once('/')?;
        let job: u64 = ids.split_once("/job/")?.1.parse().ok()?;
        Some(format!(
            "gh api --hostname {host} repos/{slug}/actions/jobs/{job}/logs --allow-escape-sequences"
        ))
    }

    /// The run of GitHub Actions its link is in.
    fn run(&self) -> Option<u64> {
        let (_, ids) = self.link.as_deref()?.split_once("/actions/runs/")?;
        ids.split_once("/job/")?.0.parse().ok()
    }
}

/// gh prints nothing, or the year 1, for a time there isn't one of.
fn time(printed: Option<String>) -> Option<String> {
    printed.filter(|time| !time.is_empty() && !time.starts_with("0001-"))
}

/// A check as gh pr checks prints it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListedCheck {
    name: String,
    bucket: Bucket,
    state: CheckState,
    link: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Bucket {
    Pass,
    Skipping,
    Fail,
    Cancel,
    Pending,
}

#[derive(Deserialize, PartialEq)]
enum CheckState {
    #[serde(rename = "IN_PROGRESS")]
    InProgress,
    #[serde(other)]
    Other,
}

impl From<ListedCheck> for HostJob {
    fn from(check: ListedCheck) -> Self {
        let state = match check.bucket {
            Bucket::Pass | Bucket::Skipping => JobState::Passed,
            Bucket::Fail | Bucket::Cancel => JobState::Failed,
            Bucket::Pending if check.state == CheckState::InProgress => JobState::Running,
            Bucket::Pending => JobState::Waiting,
        };
        Self {
            started_at: time(check.started_at),
            ended_at: time(check.completed_at),
            link: check.link.filter(|link| !link.is_empty()),
            ..Self::new(check.name, state)
        }
    }
}

#[derive(Deserialize)]
struct RunJobs {
    jobs: Vec<RunJob>,
}

/// A job of a run, as the API lists it.
#[derive(Deserialize)]
struct RunJob {
    name: String,
    status: RunStatus,
    conclusion: Option<Conclusion>,
    started_at: Option<String>,
    completed_at: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    name: String,
    status: RunStatus,
    conclusion: Option<Conclusion>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum RunStatus {
    Completed,
    InProgress,
    #[serde(other)]
    NotYet,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Conclusion {
    Success,
    Skipped,
    Neutral,
    #[serde(other)]
    Failure,
}

/// How far that leaves a job or one of its steps.
fn state_of(status: RunStatus, conclusion: Option<Conclusion>) -> JobState {
    match (status, conclusion) {
        (RunStatus::Completed, Some(Conclusion::Failure) | None) => JobState::Failed,
        (RunStatus::Completed, Some(_)) => JobState::Passed,
        (RunStatus::InProgress, _) => JobState::Running,
        (RunStatus::NotYet, _) => JobState::Waiting,
    }
}

impl From<RunJob> for HostJob {
    fn from(job: RunJob) -> Self {
        let state = state_of(job.status, job.conclusion);
        // a job that's done well or hasn't started isn't on any step
        let is_on_one = matches!(state, JobState::Running | JobState::Failed);
        let mut steps = job.steps.into_iter();
        let step = steps.find(|step| is_on_one && state_of(step.status, step.conclusion) == state);
        Self {
            step: step.map(|step| step.name),
            started_at: time(job.started_at),
            ended_at: time(job.completed_at),
            link: job.html_url,
            ..Self::new(job.name, state)
        }
    }
}

/// One workflow file of the project.
pub struct Workflow {
    /// Its file's name, which is how gh finds its runs.
    pub file: String,
    pub runs_on_tags: bool,
    /// What its jobs are called, alphabetically.
    pub jobs: BTreeSet<String>,
}

impl Workflow {
    /// None when it isn't a workflow, or can't be read.
    pub fn read(path: &str, text: &str) -> Option<Self> {
        let file = path.rsplit('/').next()?;
        if !file.ends_with(".yml") && !file.ends_with(".yaml") {
            return None;
        }
        let written: Written = serde_saphyr::from_str(text).ok()?;
        let runs_on_tags =
            matches!(written.on, On::Each { push: Some(push) } if push.tags.is_some());
        let jobs = written.jobs.into_iter();
        Some(Self {
            file: file.to_owned(),
            runs_on_tags,
            jobs: jobs.map(|(id, job)| job.name.unwrap_or(id)).collect(),
        })
    }
}

#[derive(Deserialize)]
struct Written {
    #[serde(default)]
    on: On,
    #[serde(default)]
    jobs: BTreeMap<String, WrittenJob>,
}

/// What starts it. Only the long form can name tags.
#[derive(Deserialize, Default)]
#[serde(untagged)]
enum On {
    Each {
        push: Option<OnPush>,
    },
    #[default]
    Nothing,
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct OnPush {
    tags: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct WrittenJob {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListedRun {
    database_id: u64,
    status: RunStatus,
}

/// Whether a run's job is the one its file calls this. A matrix and a called workflow add to the name.
fn is_job_of(listed: &str, named: &str) -> bool {
    let added = listed.strip_prefix(named);
    added.is_some_and(|added| {
        added.is_empty() || added.starts_with(" (") || added.starts_with(" / ")
    })
}

/// The project's repository on GitHub.
pub struct GitHub<'a> {
    gh: &'a Gh,
    folder: PathBuf,
    host: String,
    /// owner/name
    slug: String,
}

impl<'a> GitHub<'a> {
    /// None when the project isn't on GitHub: its settings say something else, or say nothing and so does
    /// the address.
    pub fn of(gh: &'a Gh, folder: &Path, host: Option<&CodeHost>, address: &str) -> Option<Self> {
        let origin = origin(address);
        let is_github = match host {
            Some(host) => matches!(host, CodeHost::GitHub { .. }),
            None => origin.forge() == Some("GitHub"),
        };
        if !is_github {
            return None;
        }
        Some(Self {
            gh,
            folder: folder.to_path_buf(),
            host: origin.host?,
            slug: origin.slug?,
        })
    }

    fn run(&self, args: &[&str]) -> Result<String, GitHubError> {
        (self.gh)(&self.folder, args)
    }

    /// One of gh's own commands, which is told the repository every time.
    fn on_repository(&self, args: &[&str]) -> Result<String, GitHubError> {
        let repository = format!("{}/{}", self.host, self.slug);
        self.run(&[args, &["--repo", &repository]].concat())
    }

    fn api<T: DeserializeOwned>(&self, path: &str) -> Result<T, GitHubError> {
        let path = format!("repos/{}/{path}", self.slug);
        read(&self.run(&["api", "--hostname", &self.host, &path])?)
    }

    pub fn main_rules(&self, main: &BranchName) -> Result<MainRules, GitHubError> {
        let mut found = MainRules::default();
        let rules: Vec<Rule> = self.api(&format!("rules/branches/{main}"))?;
        for rule in rules {
            match rule.r#type {
                RuleType::PullRequest => found.needs_request = true,
                RuleType::RequiredStatusChecks => {
                    let checks = rule.parameters.required_status_checks.into_iter();
                    found.require(checks.map(|one| one.context));
                }
                RuleType::Other => {}
            }
        }
        // the older protection, as far as GitHub shows it. A refused push tells the rest.
        let branch = shown(self.api::<Branch>(&format!("branches/{main}")))?;
        if let Some(branch) = branch.filter(|branch| branch.protected) {
            let checks = branch.protection.required_status_checks.contexts;
            if !checks.is_empty() {
                found.require(checks);
            }
            let path = format!("branches/{main}/protection");
            if let Some(more) = shown(self.api::<Protection>(&path))? {
                found.needs_request |= more.required_pull_request_reviews.is_some()
                    || more.required_status_checks.is_some();
            }
        }
        Ok(found)
    }

    /// The newest open or merged request of this release.
    pub fn find_request(&self, release: &Release) -> Result<Option<PullRequest>, GitHubError> {
        let branch = release.request_branch().to_string();
        let listed = self.on_repository(&[
            "pr",
            "list",
            "--head",
            &branch,
            "--state",
            "all",
            "--json",
            "number,headRefOid,body,state,mergeable,mergeStateStatus",
        ])?;
        // a closed one that was never merged is as good as none
        let listed: Vec<ListedRequest> = read(&listed)?;
        let standing = listed
            .into_iter()
            .filter(|one| one.state != RequestState::Closed);
        Ok(standing.max_by_key(|one| one.number).map(PullRequest::from))
    }

    pub fn open_request(&self, release: &Release, main: &BranchName) -> Result<(), GitHubError> {
        let (main, branch) = (main.to_string(), release.request_branch().to_string());
        let (title, notes) = (release.title(), release.notes());
        let args = [
            "pr", "create", "--base", &main, "--head", &branch, "--title", &title, "--body", &notes,
        ];
        self.on_repository(&args).map(drop)
    }

    pub fn update_request(
        &self,
        request: &PullRequest,
        release: &Release,
    ) -> Result<(), GitHubError> {
        let number = request.number.to_string();
        let (title, notes) = (release.title(), release.notes());
        let args = ["pr", "edit", &number, "--title", &title, "--body", &notes];
        self.on_repository(&args).map(drop)
    }

    /// A merge commit, and only of the commit the request was seen at.
    pub fn merge_request(&self, request: &PullRequest) -> Result<(), GitHubError> {
        let number = request.number.to_string();
        let args = [
            "pr",
            "merge",
            &number,
            "--merge",
            "--match-head-commit",
            &request.commit,
        ];
        self.on_repository(&args).map(drop)
    }

    /// Each required check. One the rules name that isn't there yet is waiting.
    pub fn checks(
        &self,
        request: &PullRequest,
        required: &[String],
    ) -> Result<Vec<HostJob>, GitHubError> {
        let number = request.number.to_string();
        let args = [
            "pr",
            "checks",
            &number,
            "--required",
            "--json",
            "name,bucket,state,link,startedAt,completedAt",
        ];
        let listed: Vec<ListedCheck> = match self.on_repository(&args) {
            // gh ends with 1 when there isn't a single one, which is no error here
            Err(GitHubError::Refused(words))
                if words.contains("no checks reported")
                    || words.contains("no required checks reported") =>
            {
                Vec::new()
            }
            printed => read(&printed?)?,
        };
        let mut jobs: Vec<HostJob> = listed.into_iter().map(HostJob::from).collect();
        for name in required {
            if !jobs.iter().any(|job| job.name == *name) {
                jobs.push(HostJob::new(name, JobState::Waiting));
            }
        }
        self.add_steps(&mut jobs)?;
        Ok(jobs)
    }

    /// The step each job that's going or has failed is on, with one call for each run of theirs.
    fn add_steps(&self, jobs: &mut [HostJob]) -> Result<(), GitHubError> {
        let mut runs: BTreeMap<u64, Vec<HostJob>> = BTreeMap::new();
        let on_a_step =
            |job: &&mut HostJob| matches!(job.state, JobState::Running | JobState::Failed);
        for job in jobs.iter_mut().filter(on_a_step) {
            let Some(run) = job.run() else {
                continue;
            };
            let listed = match runs.entry(run) {
                Entry::Occupied(listed) => listed.into_mut(),
                Entry::Vacant(none) => none.insert(self.run_jobs(run)?),
            };
            let ran = listed.iter().find(|ran| ran.link == job.link);
            job.step = ran.and_then(|ran| ran.step.clone());
        }
        Ok(())
    }

    /// The jobs of the runs these workflows made for the tag. None while there's no run.
    pub fn release_job(
        &self,
        version: &Version,
        commit: &str,
        workflows: &[Workflow],
    ) -> Result<Option<Vec<HostJob>>, GitHubError> {
        let tag = version.to_string();
        let mut found: Option<Vec<HostJob>> = None;
        for workflow in workflows {
            let listed = self.on_repository(&[
                "run",
                "list",
                "--workflow",
                &workflow.file,
                "--event",
                "push",
                "--branch",
                &tag,
                "--commit",
                commit,
                "--json",
                "databaseId,status",
            ])?;
            let runs: Vec<ListedRun> = read(&listed)?;
            let Some(run) = runs.into_iter().max_by_key(|run| run.database_id) else {
                continue;
            };
            let listed = self.run_jobs(run.database_id)?;
            let jobs = found.get_or_insert_default();
            // GitHub only lists a job once it can start, so a run that's going has more to come
            if run.status != RunStatus::Completed {
                let is_listed =
                    |name: &&String| listed.iter().any(|job| is_job_of(&job.name, name));
                let to_come = workflow.jobs.iter().filter(|name| !is_listed(name));
                let to_come: Vec<HostJob> = to_come
                    .map(|name| HostJob::new(name, JobState::Waiting))
                    .collect();
                jobs.extend(to_come);
            }
            jobs.extend(listed);
        }
        Ok(found)
    }

    fn run_jobs(&self, run: u64) -> Result<Vec<HostJob>, GitHubError> {
        // GitHub gives 30 unless it's asked for more
        let listed: RunJobs = self.api(&format!("actions/runs/{run}/jobs?per_page=100"))?;
        Ok(listed.jobs.into_iter().map(HostJob::from).collect())
    }
}
