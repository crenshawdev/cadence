//! What belongs to /cad-release: one run of it, and every way it can end.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::json;

use crate::{
    branch::{Blocked, MainBranch, NotReleased, OnClash, PatchBranch, WasOn, check_clean, main_of},
    epic::Epic,
    github::{GitHub, GitHubError, HostJob, JobState, MainRules, Workflow},
    item::Item,
    list::item_line,
    next::NO_PROJECT,
    progress::{Follow, Line, Progress, ReleaseJob, ReleaseStep},
    release::Release,
    repository::{GitError, Merged, Pushed, RemoteError, Repository, tag_ref, whole_ref},
    round::{
        Asked, Command, Doubts, FIX_IT, Here, Outcome, Question, Refusal, Round, answered,
        check_nobody_works, choices, still_open,
    },
    text::{BranchName, Version, joined, paragraphs},
};

/// GitHub's words when it won't take a push to a branch that only gets requests.
const NEEDS_REQUEST: &str = "Changes must be made through a pull request.";

const NOT_NOW: &str = "Not now";

/// What you can have done about a clash.
#[derive(Clone, Copy)]
enum ClashAnswer {
    ClaudeSettles,
    YouSettle,
    NotNow,
}

impl ClashAnswer {
    /// In the order the question lists them.
    const ALL: [Self; 3] = [Self::ClaudeSettles, Self::YouSettle, Self::NotNow];

    /// As the question lists it.
    fn choice(self) -> &'static str {
        match self {
            Self::ClaudeSettles => "Have Claude settle it",
            Self::YouSettle => "I'll settle it myself",
            Self::NotNow => NOT_NOW,
        }
    }

    /// None when it's none of the choices.
    fn read(answer: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.choice() == answer)
    }
}

pub const COMMAND: Command = Command {
    names: &[&["Version", "Bring in", "Clash"]],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved: |_, _| "nothing was released",
    round,
};

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    if asked.project.id.is_none() {
        return Ok(Round::saying(NO_PROJECT));
    }
    let Some(releasing) = Releasing::new(here, &asked)? else {
        return Err(Stop::NoMain.refusal());
    };
    match &asked.follow {
        Some(follow) if follow.is_out => releasing.after_release(&follow.version),
        Some(follow) => releasing.follow(follow),
        None => releasing.begin(),
    }
}

/// How a release can end, and what each one says.
pub enum Ending {
    /// It's released, and the remote has all of it.
    Released(Release),
    /// It's released, and there's nowhere to send it.
    NoRemote(Release),
    NothingFinished,
    /// Main never took it, or couldn't take it again.
    Stopped(Stop),
    /// Main only takes a request, and Cadence can't make one on this host.
    NeedsRequest(Version),
    PushFailed {
        version: Version,
        words: String,
    },
    /// It isn't over yet.
    OnItsWay(Version),
    /// A required check of the request, which is made from this branch.
    CheckFailed {
        version: Version,
        branch: BranchName,
        job: HostJob,
    },
    /// GitHub won't open or merge the request, in its words.
    HostRefused {
        version: Version,
        words: String,
    },
    /// Main takes only a request, and there's no gh to make one with.
    NoGh(Version),
    /// The tag is out, and a job it started failed.
    JobFailed {
        version: Version,
        job: HostJob,
    },
    /// The working branches have the released patch now.
    BroughtIn {
        patch: BranchName,
        branches: Vec<BranchName>,
    },
    /// These working branches don't have it.
    NotBroughtIn {
        patch: BranchName,
        branches: Vec<BranchName>,
        why: NotIn,
    },
    /// The merge is open for Claude to settle.
    ClaudeSettles(Clash),
    /// It's open for you to.
    YouSettle(Clash),
}

/// What's in the project's repository that keeps anything from being merged there.
pub enum Unclean {
    OpenMerge,
    Uncommitted(Vec<String>),
}

/// Why a released patch isn't in a working branch.
pub enum NotIn {
    NotNow,
    Unclean(Unclean),
    /// Git's words.
    GitRefused(String),
}

/// A merge of a released patch that stopped, and what Claude needs to settle it.
#[derive(Clone, Serialize)]
pub struct Clash {
    pub patch: BranchName,
    /// The working branch the merge is on.
    pub branch: BranchName,
    pub files: Vec<String>,
    /// The branch you were on, or the commit when you were on none.
    pub back: String,
}

/// Branches in a sentence, with "and" or "or" as the word.
fn listed(branches: &[BranchName], word: &str) -> String {
    let names: Vec<String> = branches.iter().map(BranchName::to_string).collect();
    joined(&names, word)
}

fn not_in_yet(patch: &BranchName, branches: &[BranchName]) -> String {
    format!("{patch} isn't in {} yet", listed(branches, "or"))
}

/// What keeps main from taking a release. Before there is one, it's a refusal.
pub enum Stop {
    NoMain,
    /// Your main has these, and the remote doesn't.
    OwnCommits(Vec<String>),
    /// Git's words.
    Unreachable(String),
    Unclean(Unclean),
    /// Git wouldn't do this.
    GitRefused {
        what: String,
        words: String,
    },
    /// The version couldn't be set in the project's files.
    Files {
        detail: String,
        hint: String,
    },
    /// Somebody typed another version while this one isn't published.
    OtherVersion(Version),
}

/// What Claude needs for a failed check.
#[derive(Serialize)]
struct Failed<'a> {
    /// The call that prints the job's log.
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<String>,
    /// The one the fix goes on.
    branch: &'a BranchName,
}

impl Ending {
    pub fn text(&self) -> String {
        match self {
            Self::Released(release) => format!(
                "{} has been released, and everything is up to date on the remote.\n\n{}",
                release.version,
                release.list()
            ),
            Self::NoRemote(release) => format!(
                "{} has been released. This project doesn't have a remote, so it is only local.\n\n{}",
                release.version,
                release.list()
            ),
            Self::Stopped(stop) => stop.text(),
            Self::NothingFinished => "There's nothing finished on this branch to release yet. Switch to the branch you want to release, or run /cad-next to build the next item.".into(),
            Self::NeedsRequest(version) => format!(
                "{version} is merged and tagged on your machine. Your main branch needs a request, and for now Cadence can only handle that on GitHub. Open one yourself and merge it with a merge commit, then run /cad-release again and it'll push the tag."
            ),
            Self::PushFailed { version, words } => format!(
                "{version} has not been released. Git couldn't push it, and this is what it said:\n{words}\nOnce that's sorted, run /cad-release again and it'll pick up from there."
            ),
            Self::OnItsWay(version) => format!(
                "{version} is on its way, and you can follow it in the panel. Closing the panel doesn't stop the release."
            ),
            Self::CheckFailed { version, job, .. } => {
                let text = format!("{version} has not been released because {} failed.", job.name);
                match &job.link {
                    Some(link) => format!("{text} You can look at the run here:\n{link}"),
                    None => text,
                }
            }
            Self::HostRefused { version, words } => format!(
                "{version} has not been released. GitHub wouldn't merge it, and this is what it said:\n{words}\nOnce that's sorted, run /cad-release again and it'll pick up from there."
            ),
            Self::NoGh(version) => format!(
                "{version} has not been released. Your main branch needs a pull request, and Cadence needs GitHub's gh command for that. Install it and sign in with gh auth login, then run /cad-release again and it'll pick up from there."
            ),
            Self::JobFailed { version, job } => {
                let text = format!(
                    "{version} is on the remote, but its release job failed at {}.",
                    job.name
                );
                match &job.link {
                    Some(link) => format!("{text} You can see what happened and rerun it here:\n{link}"),
                    None => text,
                }
            }
            Self::BroughtIn { patch, branches } => {
                format!("{patch} is in {} now.", listed(branches, "and"))
            }
            Self::NotBroughtIn {
                patch,
                branches,
                why,
            } => {
                let not_in = not_in_yet(patch, branches);
                match why {
                    NotIn::NotNow => format!(
                        "{not_in}. Merge it yourself, or run /cad-release on {patch} and it asks again."
                    ),
                    NotIn::Unclean(Unclean::OpenMerge) => {
                        format!("There's a merge open in the project, so {not_in}.")
                    }
                    NotIn::Unclean(Unclean::Uncommitted(files)) => format!(
                        "{not_in}, because you have uncommitted changes:\n{}\nCommit or stash them, then run /cad-release on {patch}.",
                        files.join("\n")
                    ),
                    NotIn::GitRefused(words) => format!(
                        "{not_in}. Git couldn't merge it, and this is what it said:\n{words}\nOnce that's sorted, run /cad-release on {patch}."
                    ),
                }
            }
            Self::ClaudeSettles(clash) => format!(
                "{} and {} clash, and Claude is settling it now.",
                clash.patch, clash.branch
            ),
            Self::YouSettle(clash) => format!(
                "The merge of {} is open on {}, and these files clash:\n{}\nSettle them and commit, and it's in.",
                clash.patch,
                clash.branch,
                clash.files.join("\n")
            ),
        }
    }

    /// As an answer of its own, with the lines when a look got this far.
    pub fn round(self, lines: Vec<Line>) -> Round {
        let mut round = Round::saying(self.text());
        add_lines(&mut round, lines);
        self.add_to(&mut round);
        round
    }

    /// Several of one call, under each other in one answer.
    fn all_in_one(endings: &[Self]) -> Round {
        let texts: Vec<String> = endings.iter().map(Self::text).collect();
        let mut round = Round::saying(texts.join("\n"));
        endings.iter().for_each(|ending| ending.add_to(&mut round));
        round
    }

    /// What Claude needs beside the text.
    fn add_to(&self, round: &mut Round) {
        match self {
            Self::CheckFailed { branch, job, .. } => {
                let log = job.log_command();
                round
                    .told
                    .insert("failed".into(), json!(Failed { log, branch }));
            }
            Self::ClaudeSettles(clash) => {
                round.told.insert("clash".into(), json!(clash));
            }
            _ => {}
        }
    }
}

fn add_lines(round: &mut Round, lines: Vec<Line>) {
    if !lines.is_empty() {
        round.told.insert("lines".into(), json!(lines));
    }
}

impl Stop {
    pub fn text(&self) -> String {
        match self {
            Self::NoMain => "Cadence couldn't tell which branch is your main one. Set git.base_branch with /cad-config, then run /cad-release again.".into(),
            Self::OwnCommits(commits) => format!(
                "Nothing has been released yet, because your main branch has commits that aren't on the remote:\n{}\nPush them or move them to another branch, then run /cad-release again.",
                commits.join("\n")
            ),
            Self::Unreachable(words) => format!(
                "Nothing has been released yet, because Cadence couldn't reach the remote. Git said:\n{words}\nRun /cad-release again once that's working."
            ),
            Self::Unclean(Unclean::OpenMerge) => "There's a merge open in the project, so nothing was released.".into(),
            Self::Unclean(Unclean::Uncommitted(files)) => format!(
                "Nothing has been released yet, because you have uncommitted changes:\n{}\nCommit or stash them, then run /cad-release again.",
                files.join("\n")
            ),
            Self::GitRefused { what, words } => format!(
                "Nothing has been released yet. Git couldn't {what}, and this is what it said:\n{words}\nOnce that's sorted, run /cad-release again."
            ),
            Self::Files { detail, hint } => format!(
                "Nothing has been released yet, because {detail}. {hint}, then run /cad-release again."
            ),
            Self::OtherVersion(version) => format!(
                "{version} has not been released yet, so let's finish that one first. Run /cad-release and it'll pick up where it left off."
            ),
        }
    }

    /// Why main didn't take it. Items that weren't saved are refused the way every command refuses them.
    fn not_released(why: NotReleased) -> Outcome<Self> {
        match why {
            NotReleased::Git { what, error } => {
                let words = error.to_string();
                Ok(Self::GitRefused { what, words })
            }
            NotReleased::Files { detail, hint } => Ok(Self::Files { detail, hint }),
            NotReleased::Save(error) => Err(error.into()),
        }
    }

    pub fn refusal(self) -> Refusal {
        let reason = match self {
            Self::NoMain => "no-main",
            Self::OwnCommits(_) => "own-commits",
            Self::Unreachable(_) => "unreachable",
            Self::Unclean(_) => "uncommitted",
            Self::GitRefused { .. } => "git-refused",
            Self::Files { .. } => "release-files",
            Self::OtherVersion(_) => "not-published",
        };
        Refusal::complete(reason, self.text())
    }
}

/// What carrying out a step came to.
enum Carried {
    /// It was done, or tried.
    Out,
    /// What the next step goes by has changed, so it's looked at afresh.
    Afresh,
}

/// Why a look or a step goes no further.
enum Halt {
    /// Something couldn't be reached, so it gets tried again.
    Unreachable,
    Over(Box<Ending>),
    /// Something went wrong here, and every command refuses that the same way.
    Refused(Refusal),
}

impl<E: Into<Refusal>> From<E> for Halt {
    fn from(cause: E) -> Self {
        Self::Refused(cause.into())
    }
}

impl From<RemoteError> for Halt {
    fn from(cause: RemoteError) -> Self {
        match cause {
            RemoteError::Unreachable(_) => Self::Unreachable,
            RemoteError::Git(error) => error.into(),
        }
    }
}

impl Halt {
    fn over(ending: Ending) -> Self {
        Self::Over(Box::new(ending))
    }

    fn github(version: &Version, error: GitHubError) -> Self {
        let version = version.clone();
        match error {
            GitHubError::Unreachable => Self::Unreachable,
            GitHubError::NoGh => Self::over(Ending::NoGh(version)),
            GitHubError::Refused(words) => Self::over(Ending::HostRefused { version, words }),
        }
    }
}

/// One run of the command.
pub struct Releasing<'a> {
    here: &'a Here<'a>,
    asked: &'a Asked,
    pub main: MainBranch,
    /// None when the project isn't on GitHub.
    github: Option<GitHub<'a>>,
}

impl<'a> Releasing<'a> {
    /// None when there's no main to release into.
    fn new(here: &'a Here<'a>, asked: &'a Asked) -> Outcome<Option<Self>> {
        let folder = here.project_folder(&asked.project);
        let Some(repository) = Repository::with_commit(&folder)? else {
            return Ok(None);
        };
        let Some(name) = main_of(here.outside, &folder, Some(&repository))? else {
            return Ok(None);
        };
        let host = asked.project.settings.host.as_ref();
        let github = repository
            .address()?
            .and_then(|address| GitHub::of(here.outside.gh, &folder, host, &address));
        Ok(Some(Self {
            here,
            asked,
            main: MainBranch { name, repository },
            github,
        }))
    }

    /// Check everything that can stop a release, ask for the version and have main take it. One that
    /// isn't published yet comes first.
    pub fn begin(&self) -> Outcome<Round> {
        if let Some(release) = self.unpublished()? {
            return self.go_on(release);
        }
        // main itself has nothing to release, and neither does being on no branch
        let on = self.main.repository.current()?;
        let on = on.filter(|on| *on != self.main.name);
        let finished = match &on {
            Some(on) => self.asked.project.finished_on(on)?,
            None => Vec::new(),
        };
        // a patch that shipped can still have to get into the working branch
        if finished.is_empty()
            && let Some(on) = &on
            && let Some(patch) = self.asked.project.patch_called(on)?
            && let Some(version) = self.last_shipped(on)?
            && let Some(round) = self.bring_in(patch, &version)?
        {
            return Ok(round);
        }
        let Some(on) = on.filter(|_| !finished.is_empty()) else {
            return Ok(Ending::NothingFinished.round(Vec::new()));
        };
        if let Some(stop) = self.in_the_way(None)? {
            return Err(stop.refusal());
        }

        let mut answers = self.asked.given.clone().unwrap_or_default();
        let typed = self.asked.typed.trim();
        if !typed.is_empty() {
            answers
                .entry("Version".into())
                .or_insert_with(|| typed.to_owned());
        }
        let why = match answers.get("Version") {
            Some(answer) => match self.usable(answer)? {
                Ok(version) => return self.release(version, on),
                Err(why) => Some(why),
            },
            None => None,
        };
        let question = self.version_question(&on, &finished)?;
        let question = match why {
            Some(why) => question.asked_again(&why),
            None => question,
        };
        Ok(Round {
            title: "Release".into(),
            questions: vec![question],
            is_done: false,
            ..Round::done()
        })
    }

    /// Whether anything can be merged in the project's repository now. Somebody at work is refused, and the
    /// repositories inside the project don't count.
    fn unclean(&self) -> Outcome<Option<Unclean>> {
        check_nobody_works(self.here, self.asked, &self.asked.project)?;
        Ok(match check_clean(&[&self.main.repository]) {
            Ok(()) => None,
            Err(Blocked::OpenMerge { .. }) => Some(Unclean::OpenMerge),
            Err(Blocked::Uncommitted(files)) => Some(Unclean::Uncommitted(files)),
            Err(Blocked::Git(error)) => return Err(error.into()),
        })
    }

    /// What stops a release: what stops any merge, a remote that can't be reached, or commits of your own on
    /// main.
    fn in_the_way(&self, unpublished: Option<&Release>) -> Outcome<Option<Stop>> {
        if let Some(unclean) = self.unclean()? {
            return Ok(Some(Stop::Unclean(unclean)));
        }
        Ok(match self.main.own_commits(unpublished) {
            Ok(own) => (!own.is_empty()).then_some(Stop::OwnCommits(own)),
            Err(RemoteError::Unreachable(error)) => Some(Stop::Unreachable(error.to_string())),
            Err(RemoteError::Git(error)) => return Err(error.into()),
        })
    }

    /// The version somebody gave, or why it can't be used.
    fn usable(&self, answer: &str) -> Outcome<Result<Version, String>> {
        let Some(version) = Version::new(answer) else {
            return Ok(Err(format!(
                "Git can't use \"{answer}\" as a tag. Use letters, digits, dots, dashes, underscores and plus signs, such as v7.0.0."
            )));
        };
        let repository = &self.main.repository;
        let tag = tag_ref(&version);
        let is_there = || {
            let there = repository.on_remote(&tag);
            Ok::<_, Refusal>(there.map_err(unreachable_at_the_start)?.is_some())
        };
        let is_tagged =
            repository.commit_at(&tag)?.is_some() || repository.address()?.is_some() && is_there()?;
        if is_tagged {
            return Ok(Err(format!(
                "There's already a tag called {version}, so pick another version."
            )));
        }
        let is_a_branch = match BranchName::new(answer) {
            Some(branch) => repository.has(&branch)?,
            None => false,
        };
        if is_a_branch {
            return Ok(Err(format!(
                "There's already a branch called {version}, and git would mix the two up, so pick another version."
            )));
        }
        Ok(Ok(version))
    }

    fn version_question(&self, on: &BranchName, finished: &[(&Epic, &Item)]) -> Outcome<Question> {
        let (main, repository) = (&self.main.name, &self.main.repository);
        let listed = finished.iter();
        let listed: Vec<String> = listed
            .map(|(epic, item)| format!("- {}", item_line(epic, item)))
            .collect();
        let items = format!(
            "These finished items on {on} will ship:\n{}",
            listed.join("\n")
        );
        let tag = match repository.commit_at(&whole_ref(main))? {
            Some(commit) => repository.last_tag(&commit)?,
            None => None,
        };
        let last = tag.map_or_else(
            || format!("There's no tag on {main} yet."),
            |tag| format!("The last tag on {main} is {tag}."),
        );
        let ask = paragraphs([
            items,
            last,
            left_out(&repository.inside()?),
            "What version is this release?".to_owned(),
        ]);
        Ok(Question {
            required: true,
            reasons: Some("Once it's out, Cadence can't take it back.".into()),
            ..Question::new("Version", ask)
        })
    }

    /// Put the version on what's finished, and have main take it.
    fn release(&self, version: Version, on: BranchName) -> Outcome<Round> {
        let mut release = self.here.look()?.release(version, on)?;
        let commit = self.main.repository.head()?;
        self.take(&mut release, &commit)?;
        self.first_look(release)
    }

    /// Have main take it at the start of a run, where a no stops the command.
    fn take(&self, release: &mut Release, commit: &str) -> Outcome<()> {
        match self.main.take(self.here, release, commit) {
            Ok(()) => Ok(()),
            Err(why) => Err(Stop::not_released(why)?.refusal()),
        }
    }

    /// The release of the newest tag here that a release of this project has, while the remote doesn't
    /// have that tag. Without a remote there's none.
    fn unpublished(&self) -> Outcome<Option<Release>> {
        let repository = &self.main.repository;
        if repository.address()?.is_none() {
            return Ok(None);
        }
        for tag in repository.tags()? {
            let Some(version) = Version::new(&tag) else {
                continue;
            };
            if let Some(release) = self.asked.project.release_in(&version)? {
                let there = repository.on_remote(&tag_ref(&version));
                let there = there.map_err(unreachable_at_the_start)?;
                return Ok(there.is_none().then_some(release));
            }
        }
        Ok(None)
    }

    /// Go on with the release that isn't published. It's only taken again when its branch has something
    /// new and the remote's main doesn't have it yet. Otherwise nothing gets switched.
    fn go_on(&self, mut release: Release) -> Outcome<Round> {
        let typed = self.asked.typed.trim();
        if !typed.is_empty() && typed != release.version.to_string() {
            return Err(Stop::OtherVersion(release.version).refusal());
        }
        let repository = &self.main.repository;
        let tagged = self.tagged(&release.version)?;
        if let Some(tip) = repository.commit_at(&whole_ref(&release.branch))?
            && !repository.holds(&tagged, &tip)?
        {
            let there = repository.fetch(&self.main.name);
            let is_on_main = match there.map_err(unreachable_at_the_start)? {
                Some(there) => repository.holds(&there, &tagged)?,
                None => false,
            };
            if !is_on_main {
                if let Some(stop) = self.in_the_way(Some(&release))? {
                    return Err(stop.refusal());
                }
                // with what has been finished since
                let mut project = self.here.look()?;
                release = project.release(release.version, release.branch)?;
                self.take(&mut release, &tip)?;
            }
        }
        self.first_look(release)
    }

    fn first_look(&self, release: Release) -> Outcome<Round> {
        let follow = Follow {
            version: release.version.clone(),
            main: None,
            tag_pushed_at: None,
            is_out: false,
        };
        self.look(release, follow, true)
    }

    /// Look at a release that's under way, and go on with it.
    fn follow(&self, follow: &Follow) -> Outcome<Round> {
        match self.asked.project.release_in(&follow.version)? {
            Some(release) => self.look(release, follow.clone(), false),
            None => Ok(Ending::NothingFinished.round(Vec::new())),
        }
    }

    /// Carry out what comes next until there's something to wait for, or it's over. Claude's call waits
    /// and looks again, and the others come back. `has_begun` is true in the call that began the run.
    fn look(&self, mut release: Release, mut follow: Follow, has_begun: bool) -> Outcome<Round> {
        // the step that was just carried out, so it isn't done twice in a row
        let mut done = None;
        let mut has_merged_again = false;
        // what the last look that got through saw
        let mut shown = Vec::new();
        loop {
            let (halt, lines) = match self.see(&release, &mut follow) {
                Err(halt) => (halt, Vec::new()),
                Ok(progress) => {
                    let step = progress.next();
                    if step == ReleaseStep::End {
                        return Ok(self.end(release, &progress));
                    }
                    shown = progress.lines();
                    if step == ReleaseStep::Wait || done == Some(step) {
                        (Halt::Unreachable, progress.lines())
                    } else {
                        let carried = self.carry_out(
                            step,
                            &progress,
                            &mut release,
                            &mut follow,
                            &mut has_merged_again,
                        );
                        match carried {
                            Ok(Carried::Out) => {
                                done = Some(step);
                                continue;
                            }
                            Ok(Carried::Afresh) => {
                                done = None;
                                continue;
                            }
                            Err(halt) => (halt, Vec::new()),
                        }
                    }
                }
            };
            match halt {
                Halt::Over(ending) => return Ok(ending.round(shown)),
                Halt::Refused(refusal) => return Err(refusal),
                Halt::Unreachable => {}
            }
            if !(self.asked.waits && (self.here.outside.wait)()) {
                return Ok(self.on_its_way(follow, &lines, has_begun));
            }
        }
    }

    /// Where the release stands.
    fn see(&self, release: &Release, follow: &mut Follow) -> Result<Progress, Halt> {
        if self.main.repository.address()?.is_none() {
            return Ok(Progress::default());
        }
        let version = &release.version;
        let commit = self.tagged(version)?;
        let workflows = self.release_workflows(&commit)?;
        let rules = self.main_rules(follow)?;
        let mut progress = Progress {
            has_remote: true,
            commit,
            needs_request: rules.needs_request,
            release_job: ReleaseJob::of(&workflows),
            ..Progress::default()
        };
        self.see_request(release, &rules, &mut progress)?;
        // while it's open only GitHub has news, so git is left alone
        if progress.open_request().is_none() {
            self.see_main(version, &rules, &mut progress)?;
            self.see_release_job(follow, &workflows, &mut progress)?;
        }
        Ok(progress)
    }

    /// What main needs. It's read once, and kept in `follow`.
    fn main_rules(&self, follow: &mut Follow) -> Result<MainRules, Halt> {
        let Some(github) = &self.github else {
            return Ok(MainRules::default());
        };
        if let Some(rules) = &follow.main {
            return Ok(rules.clone());
        }
        let rules = match github.main_rules(&self.main.name) {
            // without gh it gets pushed, and a refusal tells whether a request was needed
            Err(GitHubError::NoGh) => MainRules::default(),
            asked => asked.map_err(|error| Halt::github(&follow.version, error))?,
        };
        follow.main = Some(rules.clone());
        Ok(rules)
    }

    /// The release's request and its checks, where main needs one.
    fn see_request(
        &self,
        release: &Release,
        rules: &MainRules,
        progress: &mut Progress,
    ) -> Result<(), Halt> {
        let Some(github) = self.github.as_ref().filter(|_| rules.needs_request) else {
            return Ok(());
        };
        let halt = |error| Halt::github(&release.version, error);
        progress.request = github.find_request(release).map_err(halt)?;
        if let Some(request) = progress.open_request() {
            progress.checks = github.checks(request, &rules.checks).map_err(halt)?;
        }
        Ok(())
    }

    /// Whether the remote's main has the release, and whether the tag is there.
    fn see_main(
        &self,
        version: &Version,
        rules: &MainRules,
        progress: &mut Progress,
    ) -> Result<(), Halt> {
        let repository = &self.main.repository;
        let main = repository.fetch(&self.main.name)?;
        let tag = repository.on_remote(&tag_ref(version))?;
        progress.is_on_main = match main {
            Some(main) => repository.holds(&main, &progress.commit)?,
            None => false,
        };
        progress.has_tag = tag.is_some();
        if progress.is_on_main && progress.request.as_ref().is_some_and(|one| one.is_merged) {
            // they all passed, or it wouldn't be merged
            let passed = |name| HostJob::new(name, JobState::Passed);
            progress.checks = rules.checks.iter().map(passed).collect();
        }
        Ok(())
    }

    /// How the release job stands, once the tag is out.
    fn see_release_job(
        &self,
        follow: &mut Follow,
        workflows: &[Workflow],
        progress: &mut Progress,
    ) -> Result<(), Halt> {
        if !(progress.is_on_main && progress.has_tag) {
            return Ok(());
        }
        let (Some(github), Some(release_job)) = (&self.github, &mut progress.release_job) else {
            return Ok(());
        };
        let pushed = *follow.tag_pushed_at.get_or_insert_with(now);
        match github.release_job(&follow.version, &progress.commit, workflows) {
            Ok(jobs) => {
                release_job.jobs = jobs;
                release_job.since_push = Some(now().saturating_sub(pushed));
            }
            // without gh there's nothing to follow it with
            Err(GitHubError::NoGh) => progress.release_job = None,
            // it's out, so anything else is only GitHub not saying yet
            Err(_) => return Err(Halt::Unreachable),
        }
        Ok(())
    }

    /// The workflows in the tagged commit that a push of tags starts. Only GitHub's can be followed.
    fn release_workflows(&self, commit: &str) -> Result<Vec<Workflow>, GitError> {
        if self.github.is_none() {
            return Ok(Vec::new());
        }
        let repository = &self.main.repository;
        let files = repository.files_at(commit, ".github/workflows")?;
        let read = files
            .iter()
            .filter_map(|(path, text)| Workflow::read(path, text));
        Ok(read.filter(|workflow| workflow.runs_on_tags).collect())
    }

    /// The commit the release's tag is on.
    fn tagged(&self, version: &Version) -> Outcome<String> {
        let commit = self.main.repository.commit_at(&tag_ref(version))?;
        commit.ok_or_else(|| {
            let detail = format!("there's no tag called {version} here anymore");
            Refusal::new("git", detail, FIX_IT)
        })
    }

    fn carry_out(
        &self,
        step: ReleaseStep,
        progress: &Progress,
        release: &mut Release,
        follow: &mut Follow,
        has_merged_again: &mut bool,
    ) -> Result<Carried, Halt> {
        match step {
            ReleaseStep::Push => self.push_main(progress, release, follow, has_merged_again),
            ReleaseStep::OpenRequest => self.open_request(progress, release),
            ReleaseStep::MergeRequest => self.merge_request(progress, release),
            ReleaseStep::MergeAgain => self.merge_again(release, has_merged_again),
            ReleaseStep::PushTag => self.push_tag(progress, release, follow),
            // there's nothing to do for these
            ReleaseStep::Wait | ReleaseStep::End => Ok(Carried::Out),
        }
    }

    /// What goes to main is the commit the tag is on, wherever your own main is.
    fn push_main(
        &self,
        progress: &Progress,
        release: &mut Release,
        follow: &mut Follow,
        has_merged_again: &mut bool,
    ) -> Result<Carried, Halt> {
        let what = format!("{}:{}", progress.commit, whole_ref(&self.main.name));
        let pushed = self.main.repository.push(&what);
        if let Ok(Pushed::HostRefuses(words)) = &pushed {
            if self.github.is_none() {
                return Err(Halt::over(Ending::NeedsRequest(release.version.clone())));
            }
            if words.contains(NEEDS_REQUEST) {
                follow.main.get_or_insert_default().needs_request = true;
                return Ok(Carried::Afresh);
            }
        }
        if got_there(pushed, &release.version)? {
            return Ok(Carried::Out);
        }
        self.merge_again(release, has_merged_again)
    }

    fn push_tag(
        &self,
        progress: &Progress,
        release: &Release,
        follow: &mut Follow,
    ) -> Result<Carried, Halt> {
        let repository = &self.main.repository;
        let pushed = repository.push(&tag_ref(&release.version));
        // when somebody else's got there first, the next look sees it
        if got_there(pushed, &release.version)? {
            follow.tag_pushed_at = Some(now());
            if progress.needs_request {
                // one git can't delete just stays, and nobody needs to hear about it
                let _ = repository.delete_there(&release.request_branch());
            }
            // now, and not once the release job is over
            let _ = self.catch_up(release);
        }
        Ok(Carried::Out)
    }

    fn open_request(&self, progress: &Progress, release: &Release) -> Result<Carried, Halt> {
        // the branch is Cadence's own, so what's there gets written over
        let branch = whole_ref(&release.request_branch());
        let what = format!("+{}:{branch}", progress.commit);
        if got_there(self.main.repository.push(&what), &release.version)? {
            let opened = self.request(release);
            opened.map_err(|error| Halt::github(&release.version, error))?;
        }
        Ok(Carried::Out)
    }

    fn merge_request(&self, progress: &Progress, release: &Release) -> Result<Carried, Halt> {
        if let Some((github, request)) = self.github.as_ref().zip(progress.open_request()) {
            let merged = github.merge_request(request);
            merged.map_err(|error| Halt::github(&release.version, error))?;
        }
        Ok(Carried::Out)
    }

    /// Open the release's request, or give the one that's open its title and text.
    fn request(&self, release: &Release) -> Result<(), GitHubError> {
        let Some(github) = &self.github else {
            return Ok(());
        };
        let found = github.find_request(release)?;
        match found.filter(|request| !request.is_merged) {
            Some(request) if request.text == release.notes() => Ok(()),
            Some(request) => github.update_request(&request, release),
            None => github.open_request(release, &self.main.name),
        }
    }

    /// Main has moved on at the remote, so the release goes on top of that. Once in a call, and after that
    /// it gets a moment first.
    fn merge_again(
        &self,
        release: &mut Release,
        has_merged_again: &mut bool,
    ) -> Result<Carried, Halt> {
        if *has_merged_again {
            return Ok(Carried::Out);
        }
        match self.in_the_way(Some(release))? {
            Some(Stop::Unreachable(_)) => return Err(Halt::Unreachable),
            Some(stop) => return Err(Halt::over(Ending::Stopped(stop))),
            None => {}
        }
        // new commits on the branch wait for the next run
        let commit = self.shipped(&release.version)?;
        if let Err(why) = self.main.take(self.here, release, &commit) {
            return Err(Halt::over(Ending::Stopped(Stop::not_released(why)?)));
        }
        *has_merged_again = true;
        Ok(Carried::Afresh)
    }

    fn end(&self, release: Release, progress: &Progress) -> Round {
        let lines = progress.lines();
        let (version, branch) = (release.version.clone(), release.branch.clone());
        if !progress.has_remote {
            return self.out(Ending::NoRemote(release), &version, &branch, lines);
        }
        if let Some(job) = progress.failed_check() {
            let job = job.clone();
            return Ending::CheckFailed {
                version,
                branch,
                job,
            }
            .round(lines);
        }
        // it's out either way, so a main that won't move just stays where it is
        let _ = self.catch_up(&release);
        let failed = progress.release_job.as_ref().and_then(ReleaseJob::failed);
        let ending = match failed {
            Some(job) => Ending::JobFailed {
                version: release.version,
                job: job.clone(),
            },
            None => Ending::Released(release),
        };
        self.out(ending, &version, &branch, lines)
    }

    /// The answer for a release that's out. A patch's comes with the question about the working branch.
    fn out(
        &self,
        ending: Ending,
        version: &Version,
        branch: &BranchName,
        lines: Vec<Line>,
    ) -> Round {
        let patch = self.asked.project.patch_called(branch);
        let asked = patch.map_err(Refusal::from).and_then(|patch| match patch {
            Some(patch) => self.bring_in(patch, version),
            None => Ok(None),
        });
        match asked {
            Ok(None) => ending.round(lines),
            Ok(Some(mut round)) => {
                round.saved.insert(0, ending.text());
                add_lines(&mut round, lines);
                round
            }
            // it's out all the same
            Err(why) => {
                let text = format!(
                    "{}\n{}\nOnce that's sorted, run /cad-release on {branch}.",
                    ending.text(),
                    why.detail()
                );
                let mut round = Round::saying(text);
                add_lines(&mut round, lines);
                round
            }
        }
    }

    /// The commit of the released branch that went into this version.
    fn shipped(&self, version: &Version) -> Outcome<String> {
        let tagged = self.tagged(version)?;
        let repository = &self.main.repository;
        // when main had the branch already, the release made no merge and the tag is on whatever was there,
        // which can be a merge of something else
        let commit = if repository.subject(&tagged)? == Release::title_of(version) {
            repository.commit_at(&format!("{tagged}^2"))?
        } else {
            None
        };
        Ok(commit.unwrap_or(tagged))
    }

    /// The newest version that shipped from this branch.
    fn last_shipped(&self, branch: &BranchName) -> Outcome<Option<Version>> {
        let shipped = self.asked.project.shipped_from(branch)?;
        let tags = self.main.repository.tags()?;
        let mut versions = tags.iter().filter_map(|tag| Version::new(tag));
        Ok(versions.find(|version| shipped.contains(&version)))
    }

    /// Go on with the question that's left after a release. The remote isn't looked at.
    fn after_release(&self, version: &Version) -> Outcome<Round> {
        let project = &self.asked.project;
        let Some(release) = project.release_in(version)? else {
            return Ok(Round::done());
        };
        let Some(patch) = project.patch_called(&release.branch)? else {
            return Ok(Round::done());
        };
        Ok(self.bring_in(patch, version)?.unwrap_or_else(Round::done))
    }

    /// Ask whether to bring a released patch into the working branches that don't have it, and carry out
    /// the answers. None means there's nothing to ask.
    fn bring_in(&self, patch: &PatchBranch, version: &Version) -> Outcome<Option<Round>> {
        let (commit, lacking) = self
            .lacking(version)
            .map_err(|why| why.ending_with("nothing was merged"))?;
        if lacking.is_empty() {
            return Ok(None);
        }
        let round = self.ask_or_merge(patch, version, &commit, &lacking);
        round
            .map(Some)
            .map_err(|why| why.ending_with(not_in_yet(&patch.name, &lacking)))
    }

    /// The commit that shipped in this version, and the working branches here that don't have it.
    fn lacking(&self, version: &Version) -> Outcome<(String, Vec<BranchName>)> {
        let repository = &self.main.repository;
        let commit = self.shipped(version)?;
        let mut lacking = Vec::new();
        for branch in self.asked.project.working_branches()? {
            if repository.has_here(branch)? && !repository.holds(&whole_ref(branch), &commit)? {
                lacking.push(branch.clone());
            }
        }
        Ok((commit, lacking))
    }

    fn ask_or_merge(
        &self,
        patch: &PatchBranch,
        version: &Version,
        commit: &str,
        lacking: &[BranchName],
    ) -> Outcome<Round> {
        let answers = self.asked.given.clone().unwrap_or_default();
        let name = &patch.name;
        // `still` are the branches that don't have it when this call is over
        let left_to_ask = |questions: Vec<Question>, saved: Vec<String>, still: &[BranchName]| {
            let follow = Follow {
                version: version.clone(),
                main: None,
                tag_pushed_at: None,
                is_out: true,
            };
            let mut round = Round {
                title: "Release".into(),
                questions,
                saved,
                is_done: false,
                unsaved: Some(not_in_yet(name, still)),
                ..Round::done()
            };
            round.told.insert("follow".into(), json!(follow));
            round
        };
        let open = still_open(
            vec![bring_in_question(name, lacking)],
            &answers,
            &Doubts::new(),
        );
        if !open.is_empty() {
            return Ok(left_to_ask(open, Vec::new(), lacking));
        }
        // None until there's an answer that's one of the choices
        let chosen = ClashAnswer::read(answered(&answers, "Clash"));
        let not_in = |branches: &[BranchName], why| Ending::NotBroughtIn {
            patch: name.clone(),
            branches: branches.to_vec(),
            why,
        };
        let is_put_off = matches!(chosen, Some(ClashAnswer::NotNow));
        if answered(&answers, "Bring in") == NOT_NOW || is_put_off {
            return Ok(not_in(lacking, NotIn::NotNow).round(Vec::new()));
        }

        if let Some(unclean) = self.unclean()? {
            return Ok(not_in(lacking, NotIn::Unclean(unclean)).round(Vec::new()));
        }
        let repository = &self.main.repository;

        let on_clash = match chosen {
            Some(ClashAnswer::ClaudeSettles | ClashAnswer::YouSettle) => OnClash::LeaveOpen,
            Some(ClashAnswer::NotNow) | None => OnClash::Undo,
        };
        let back = WasOn::of(repository)?.to_string();
        let (mut brought, mut endings, mut clash) = (Vec::new(), Vec::new(), None);
        for branch in lacking {
            match patch.bring_into(repository, commit, branch, on_clash) {
                Ok(Merged::Done) => brought.push(branch.clone()),
                Ok(Merged::Clashed(files)) => {
                    clash.get_or_insert_with(|| Clash {
                        patch: name.clone(),
                        branch: branch.clone(),
                        files,
                        back: back.clone(),
                    });
                    // nothing gets merged on top of one that's open
                    if on_clash == OnClash::LeaveOpen {
                        break;
                    }
                }
                Err(error) => {
                    let why = NotIn::GitRefused(error.to_string());
                    endings.push(not_in(std::slice::from_ref(branch), why));
                }
            }
        }
        let still: Vec<BranchName> = lacking
            .iter()
            .filter(|branch| !brought.contains(branch))
            .cloned()
            .collect();
        if !brought.is_empty() {
            let patch = name.clone();
            endings.insert(
                0,
                Ending::BroughtIn {
                    patch,
                    branches: brought,
                },
            );
        }
        if let Some(clash) = clash {
            match chosen {
                Some(ClashAnswer::ClaudeSettles) => endings.push(Ending::ClaudeSettles(clash)),
                Some(ClashAnswer::YouSettle) => endings.push(Ending::YouSettle(clash)),
                // it's undone by now, so closing the question leaves nothing open
                Some(ClashAnswer::NotNow) | None => {
                    let question = clash_question(&clash);
                    let open = still_open(vec![question], &answers, &Doubts::new());
                    let saved = endings.iter().map(Ending::text).collect();
                    return Ok(left_to_ask(open, saved, &still));
                }
            }
        }
        Ok(Ending::all_in_one(&endings))
    }

    /// Bring your main up to date, unless it has commits of its own or you're on it with something
    /// uncommitted.
    fn catch_up(&self, release: &Release) -> Result<(), GitError> {
        let repository = &self.main.repository;
        let is_on_it = repository.current()?.as_ref() == Some(&self.main.name);
        if is_on_it && !repository.uncommitted()?.is_empty() {
            return Ok(());
        }
        if self.main.own_commits(Some(release))?.is_empty() {
            self.main.catch_up()?;
        }
        Ok(())
    }

    /// What a call says while it isn't over, with what the next one has to send along.
    fn on_its_way(&self, follow: Follow, lines: &[Line], has_begun: bool) -> Round {
        let text = if self.asked.waits {
            let lines: Vec<String> = lines.iter().map(Line::in_chat).collect();
            lines.join("\n")
        } else if has_begun {
            // only here, since it talks about a panel
            Ending::OnItsWay(follow.version.clone()).text()
        } else {
            String::new()
        };
        let mut round = Round {
            is_done: false,
            ..Round::done()
        };
        if !text.is_empty() {
            round.told.insert("text".into(), text.into());
        }
        if !lines.is_empty() {
            round.told.insert("lines".into(), json!(lines));
        }
        round.told.insert("follow".into(), json!(follow));
        round
    }
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_secs()
}

/// Whether a push got there. It didn't when the remote has moved on, and any other no ends the release.
fn got_there(pushed: Result<Pushed, GitError>, version: &Version) -> Result<bool, Halt> {
    let words = match pushed {
        Ok(Pushed::Done) => return Ok(true),
        Ok(Pushed::Behind) => return Ok(false),
        Ok(Pushed::HostRefuses(words)) => words,
        Err(error) => error.to_string(),
    };
    let version = version.clone();
    Err(Halt::over(Ending::PushFailed { version, words }))
}

/// At the start of a run a remote nobody can reach stops it. Later on it keeps trying.
fn unreachable_at_the_start(error: RemoteError) -> Refusal {
    match error {
        RemoteError::Unreachable(error) => Stop::Unreachable(error.to_string()).refusal(),
        RemoteError::Git(error) => error.into(),
    }
}

fn bring_in_question(patch: &BranchName, lacking: &[BranchName]) -> Question {
    let into = listed(lacking, "and");
    let have = if lacking.len() == 1 {
        "doesn't have"
    } else {
        "don't have"
    };
    Question {
        choices: choices(&["Yes", NOT_NOW]),
        reasons: Some(format!("{into} {have} these fixes yet.")),
        downside: Some("The two can clash, and then you have that to settle first.".into()),
        ..Question::new(
            "Bring in",
            format!("Do you want to bring {patch} into {into} now?"),
        )
    }
}

fn clash_question(clash: &Clash) -> Question {
    let Clash {
        patch,
        branch,
        files,
        ..
    } = clash;
    let files = files.join("\n");
    Question {
        choices: choices(&ClashAnswer::ALL.map(ClashAnswer::choice)),
        reasons: Some("Claude keeps what both sides changed and commits the merge.".into()),
        downside: Some("Nobody reviews that merge, so look it over yourself.".into()),
        ..Question::new(
            "Clash",
            format!("{patch} and {branch} clash in these files:\n{files}\nWhat do you want to do?"),
        )
    }
}

/// Names the repositories inside the project, which aren't released with it.
fn left_out(inside: &[Repository]) -> String {
    let names: Vec<String> = inside.iter().map(Repository::name).collect();
    match &names[..] {
        [] => String::new(),
        [one] => {
            format!("{one} is its own repository, so its commits aren't part of this release.")
        }
        _ => format!(
            "{} are their own repositories, so their commits aren't part of this release.",
            joined(&names, "and")
        ),
    }
}
