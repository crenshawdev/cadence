//! A git repository and what Cadence asks it. Nothing is remembered, because you can change it any time.

use std::{
    env, fmt,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Duration,
};

use crate::{program::within, text::BranchName};

/// Git couldn't do it.
#[derive(Debug)]
pub struct GitError {
    /// What git ended with, when it ran.
    code: Option<i32>,
    /// Git's own words.
    words: String,
}

impl GitError {
    /// Git's hints are for somebody typing git, and that's not who reads this.
    fn without_hints(self) -> Self {
        let lines = self.words.lines().filter(|line| !line.starts_with("hint:"));
        Self {
            words: lines.collect::<Vec<_>>().join("\n"),
            ..self
        }
    }
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.words)
    }
}

/// LC_ALL=C keeps git's messages in English.
pub fn git(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command.args(args).current_dir(folder).env("LC_ALL", "C");
    command
}

fn trimmed(printed: &[u8]) -> String {
    String::from_utf8_lossy(printed).trim().to_owned()
}

/// What git prints, trimmed.
pub fn said(command: &mut Command) -> Result<String, GitError> {
    run(command).map(|output| trimmed(&output.stdout))
}

fn run(command: &mut Command) -> Result<Output, GitError> {
    let output = command.output().map_err(|error| GitError {
        code: None,
        words: format!("can't run git: {error}"),
    })?;
    if output.status.success() {
        return Ok(output);
    }
    Err(GitError {
        code: output.status.code(),
        words: trimmed(&output.stderr),
    })
}

/// None when git ended with this code, which is how it says there isn't one.
pub fn unless(code: i32, said: Result<String, GitError>) -> Result<Option<String>, GitError> {
    match said {
        Err(error) if error.code == Some(code) => Ok(None),
        said => said.map(Some),
    }
}

/// None when the folder isn't in a repository, or only in a bare one, which has no files to work on.
/// Git ends with 128 for everything that goes wrong here, so only its words tell them apart.
pub fn if_inside(said: Result<String, GitError>) -> Result<Option<String>, GitError> {
    let outside = ["not a git repository (or any", "must be run in a work tree"];
    match said {
        Err(error) if outside.iter().any(|words| error.words.contains(words)) => Ok(None),
        said => said.map(Some),
    }
}

/// What main is usually called.
const USUAL_MAINS: [&str; 2] = ["main", "master"];

/// Whether a branch holds what's released, so no work goes on it.
pub fn is_released(main: Option<&BranchName>, branch: &BranchName) -> bool {
    match main {
        Some(main) => main == branch,
        None => USUAL_MAINS.contains(&branch.to_string().as_str()),
    }
}

/// Why git can't tell who commits.
pub struct Who {
    pub problem: String,
    /// What nothing sets.
    pub missing: Vec<WhoPart>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WhoPart {
    Name,
    Email,
}

impl WhoPart {
    pub const ALL: [Self; 2] = [Self::Name, Self::Email];

    /// What git calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Email => "email",
        }
    }
}

pub struct Repository {
    /// Where git runs, which can be a folder inside it.
    folder: PathBuf,
    /// Its folder in the project, such as tests. None for the project's own.
    place: Option<String>,
}

impl Repository {
    /// None when the folder isn't in one.
    pub fn at(folder: &Path) -> Result<Option<Self>, GitError> {
        let inside = if_inside(said(&mut git(folder, &["rev-parse", "--git-dir"])))?;
        Ok(inside.map(|_| Self {
            folder: folder.to_path_buf(),
            place: None,
        }))
    }

    /// The one here, once it has a commit. Before that there's nothing to build on.
    pub fn with_commit(folder: &Path) -> Result<Option<Self>, GitError> {
        match Self::at(folder)? {
            Some(repository) if repository.has_commit()? => Ok(Some(repository)),
            _ => Ok(None),
        }
    }

    /// The ones inside the project, which it ignores. One without a commit is left alone.
    pub fn inside(&self) -> Result<Vec<Self>, GitError> {
        let ignored = self.said(&[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ])?;
        let mut inside = Vec::new();
        for place in ignored.lines().filter_map(|line| line.strip_suffix('/')) {
            let repository = Self {
                folder: self.folder.join(place),
                place: Some(place.to_owned()),
            };
            if repository.folder.join(".git").exists() && repository.has_commit()? {
                inside.push(repository);
            }
        }
        Ok(inside)
    }

    /// As a message names it.
    pub fn name(&self) -> String {
        match &self.place {
            Some(place) => format!("{place}/"),
            None => "the project".to_owned(),
        }
    }

    pub fn has_commit(&self) -> Result<bool, GitError> {
        self.knows("HEAD")
    }

    /// A merge that stopped and is still open.
    pub fn has_open_merge(&self) -> Result<bool, GitError> {
        self.knows("MERGE_HEAD")
    }

    fn knows(&self, commit: &str) -> Result<bool, GitError> {
        self.finds(&["rev-parse", "--verify", "--quiet", commit])
    }

    /// For what ends with 1 when git can't find it.
    fn finds(&self, args: &[&str]) -> Result<bool, GitError> {
        Ok(unless(1, self.said(args))?.is_some())
    }

    /// The branch you're on. None when you're on none.
    pub fn current(&self) -> Result<Option<BranchName>, GitError> {
        Ok(BranchName::new(&self.said(&["branch", "--show-current"])?))
    }

    /// The commit you're on, the short way.
    pub fn commit(&self) -> Result<String, GitError> {
        self.said(&["rev-parse", "--short", "HEAD"])
    }

    /// The files git tracks with changes nobody committed, named from the project's folder.
    pub fn uncommitted(&self) -> Result<Vec<String>, GitError> {
        let listed = self.said(&["diff", "--name-only", "-z", "HEAD"])?;
        let files = listed.split('\0').filter(|file| !file.is_empty());
        let named = files.map(|file| match &self.place {
            Some(place) => format!("{place}/{file}"),
            None => file.to_owned(),
        });
        Ok(named.collect())
    }

    /// Gives back what git said about it.
    pub fn switch_to(&self, branch: &BranchName) -> Result<String, GitError> {
        self.switch(&[&branch.to_string()])
    }

    /// Make a branch and switch to it. Without a branch to come from, it comes from where you are.
    pub fn make(&self, branch: &BranchName, from: Option<&BranchName>) -> Result<(), GitError> {
        let name = branch.to_string();
        let mut args = vec!["--no-track", "-c", &name];
        // the whole ref, so a tag called main can't get in the way
        let from = from.map(|from| format!("refs/heads/{from}"));
        args.extend(from.as_deref());
        self.switch(&args).map(drop)
    }

    /// git switch that won't write over an ignored file.
    fn switch(&self, args: &[&str]) -> Result<String, GitError> {
        let args = [&["switch", "--no-overwrite-ignore"], args].concat();
        let switched = run(&mut git(&self.folder, &args));
        switched
            .map(|output| trimmed(&output.stderr))
            .map_err(GitError::without_hints)
    }

    fn said(&self, args: &[&str]) -> Result<String, GitError> {
        said(&mut git(&self.folder, args))
    }

    /// None without a remote.
    pub fn address(&self) -> Result<Option<String>, GitError> {
        unless(2, self.said(&["remote", "get-url", "origin"]))
    }

    /// The remote's default branch, else main or master. None when it has none of them.
    pub fn main(&self) -> Result<Option<BranchName>, GitError> {
        if let Some(branch) = self.default_branch()? {
            return Ok(Some(branch));
        }
        for branch in USUAL_MAINS.into_iter().filter_map(BranchName::new) {
            if self.has(&branch)? {
                return Ok(Some(branch));
            }
        }
        Ok(None)
    }

    /// The remote's default branch as git saved it. When it hasn't, the remote is asked and git saves it.
    fn default_branch(&self) -> Result<Option<BranchName>, GitError> {
        let saved = || -> Result<Option<BranchName>, GitError> {
            let args = ["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"];
            let head = unless(1, self.said(&args))?;
            let name = head
                .as_deref()
                .and_then(|head| head.strip_prefix("refs/remotes/origin/"));
            Ok(name.and_then(BranchName::new))
        };
        if let Some(branch) = saved()? {
            return Ok(Some(branch));
        }
        let mut ask = self.remote_git(&["remote", "set-head", "origin", "--auto"])?;
        // offline it fails and saves nothing, which is fine
        let _ = within(&mut ask, None, Duration::from_secs(5));
        saved()
    }

    pub fn has_here(&self, branch: &BranchName) -> Result<bool, GitError> {
        self.has_ref(&format!("refs/heads/{branch}"))
    }

    /// Here, or in what git last fetched from a remote.
    pub fn has(&self, branch: &BranchName) -> Result<bool, GitError> {
        if self.has_here(branch)? {
            return Ok(true);
        }
        for remote in self.said(&["remote"])?.lines() {
            if self.has_ref(&format!("refs/remotes/{remote}/{branch}"))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn has_ref(&self, name: &str) -> Result<bool, GitError> {
        self.finds(&["show-ref", "--verify", "--quiet", name])
    }

    /// None when git can tell who commits here.
    pub fn who(&self) -> Result<Option<Who>, GitError> {
        let known = ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"].map(|who| self.said(&["var", who]));
        let Some(error) = known.into_iter().find_map(Result::err) else {
            return Ok(None);
        };
        let mut lines = error.words.lines();
        let problem = lines.find(|line| line.starts_with("fatal:"));
        let mut missing = Vec::new();
        for part in WhoPart::ALL {
            if self.is_missing(part)? {
                missing.push(part);
            }
        }
        Ok(Some(Who {
            problem: problem.unwrap_or(&error.words).to_owned(),
            missing,
        }))
    }

    fn is_missing(&self, part: WhoPart) -> Result<bool, GitError> {
        let part = part.name();
        if self.is_set(&format!("user.{part}"))? {
            return Ok(false);
        }
        for who in ["author", "committer"] {
            let variable = format!("GIT_{who}_{part}").to_uppercase();
            let is_given = env::var_os(variable).is_some_and(|set| !set.is_empty());
            if !is_given && !self.is_set(&format!("{who}.{part}"))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn is_set(&self, key: &str) -> Result<bool, GitError> {
        let set = unless(1, self.said(&["config", key]))?;
        Ok(set.is_some_and(|set| !set.is_empty()))
    }

    /// Set who commits in this repository alone. False when it was set to that already.
    pub fn set_who(&self, part: WhoPart, value: &str) -> Result<bool, GitError> {
        let key = format!("user.{}", part.name());
        let now = unless(1, self.said(&["config", "--local", &key]))?;
        if now.as_deref() == Some(value) {
            return Ok(false);
        }
        self.said(&["config", "--local", &key, value])?;
        Ok(true)
    }

    /// git for a call that reaches the remote, which never stops to ask for a password or a passphrase.
    fn remote_git(&self, args: &[&str]) -> Result<Command, GitError> {
        let mut command = git(&self.folder, args);
        command.env("GIT_TERMINAL_PROMPT", "0");
        // your own ssh command stays, it just gets told not to ask
        let own = match env::var("GIT_SSH_COMMAND") {
            Ok(own) => Some(own),
            Err(_) => unless(1, self.said(&["config", "core.sshCommand"]))?,
        };
        // GIT_SSH is a bare program that may not take the option, so it's left alone
        let ssh = own.or_else(|| env::var_os("GIT_SSH").is_none().then(|| "ssh".to_owned()));
        if let Some(ssh) = ssh {
            command.env("GIT_SSH_COMMAND", format!("{ssh} -o BatchMode=yes"));
        }
        Ok(command)
    }
}
