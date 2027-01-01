//! A git repository and what Cadence asks it. Nothing is remembered, because you can change it any time.

use std::{
    env, fmt,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Duration,
};

use crate::{
    program::within,
    text::{BranchName, Version},
};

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

/// How every merge starts. A branch's mergeOptions can have git stop short of the commit and still say it
/// went well, and what's on the command line wins over those.
const MERGE: [&str; 4] = ["merge", "--commit", "--no-squash", "--no-overwrite-ignore"];

/// Keeps your git settings from changing what a patch says.
const PLAIN_PATCH: [&str; 2] = [
    // your own diff program would print a deleted file whole
    "--no-ext-diff",
    // and a submodule would come with its own patch, deleted files and all
    "--submodule=short",
];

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
    let output = ran(command)?;
    if output.status.success() {
        return Ok(output);
    }
    Err(failure(&output))
}

/// What git ended with and printed, however it ended.
fn ran(command: &mut Command) -> Result<Output, GitError> {
    command.output().map_err(|error| GitError {
        code: None,
        words: format!("can't run git: {error}"),
    })
}

fn failure(output: &Output) -> GitError {
    // git names a clash on its standard output, so that's kept too
    let words = [trimmed(&output.stdout), trimmed(&output.stderr)].join("\n");
    GitError {
        code: output.status.code(),
        words: words.trim().to_owned(),
    }
}

/// Why the remote couldn't be asked something.
#[derive(Debug)]
pub enum RemoteError {
    /// Git didn't get an answer from it.
    Unreachable(GitError),
    /// It went wrong on this side.
    Git(GitError),
}

impl From<GitError> for RemoteError {
    fn from(cause: GitError) -> Self {
        Self::Git(cause)
    }
}

/// For when it doesn't matter which side it was.
impl From<RemoteError> for GitError {
    fn from(cause: RemoteError) -> Self {
        match cause {
            RemoteError::Unreachable(error) | RemoteError::Git(error) => error,
        }
    }
}

/// How a push ended.
#[derive(Debug)]
pub enum Pushed {
    Done,
    /// The remote has commits you don't.
    Behind,
    /// The host won't have it, and these are its words.
    HostRefuses(String),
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

/// A stretch of one file.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Lines {
    /// Named from the project's folder.
    pub file: String,
    /// One more than `last` where lines were only taken out, between the two.
    pub first: u32,
    pub last: u32,
}

impl Lines {
    pub fn meets(&self, other: &Lines) -> bool {
        self.file == other.file && self.first <= other.last && other.first <= self.last
    }

    /// What a line such as `@@ -4,2 +3,0 @@` says the file has now. None when it can't be read.
    fn of_hunk(file: &str, hunk: &str) -> Option<Self> {
        let now = hunk.strip_prefix("@@ -")?.split_once(" +")?.1;
        let now = now.split_once(" @@")?.0;
        let (start, count) = now.split_once(',').unwrap_or((now, "1"));
        let (start, count): (u32, u32) = (start.parse().ok()?, count.parse().ok()?);
        let (first, last) = match count {
            // with nothing left, git names the line before the gap
            0 => (start.checked_add(1)?, start),
            _ => (start, start.checked_add(count - 1)?),
        };
        Some(Self {
            file: file.to_owned(),
            first,
            last,
        })
    }
}

/// The way an order names a place, such as src/export.rs:41-46.
impl fmt::Display for Lines {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}-{}", self.file, self.first, self.last)
    }
}

/// The stretches in a patch with no context lines. `files` are the ones it's about, in its order.
fn stretches(files: &[String], patch: &str) -> Result<Vec<Lines>, GitError> {
    let unreadable = |words: String| GitError { code: None, words };
    // what comes from the files starts with +, - or \, so a line that starts any other way is git's own
    let patch = format!("\n{patch}");
    let parts = patch.split("\ndiff --git ").skip(1);
    // a link that turned into a file comes as gone and then there
    let parts = parts.filter(|part| !part.contains("\ndeleted file mode"));
    let parts: Vec<&str> = parts.collect();
    if parts.len() != files.len() {
        let (listed, shown) = (files.len(), parts.len());
        let words = format!("git lists {listed} changed files and shows {shown}");
        return Err(unreadable(words));
    }
    let mut stretches = Vec::new();
    for (file, part) in files.iter().zip(parts) {
        for hunk in part.lines().filter(|line| line.starts_with("@@ ")) {
            let stretch = Lines::of_hunk(file, hunk);
            let words = || format!("can't read git's line for {file}: {hunk}");
            stretches.push(stretch.ok_or_else(|| unreadable(words()))?);
        }
    }
    Ok(stretches)
}

/// A local branch by its whole ref, so a tag called main can't get in the way.
pub fn whole_ref(branch: &BranchName) -> String {
    format!("refs/heads/{branch}")
}

/// The same for a release's tag.
pub fn tag_ref(version: &Version) -> String {
    format!("refs/tags/{version}")
}

/// Whether git could have a branch of this name. The folder doesn't have to be in a repository.
pub fn is_branch_name(folder: &Path, branch: &BranchName) -> Result<bool, GitError> {
    let checked = said(&mut git(folder, &["check-ref-format", &whole_ref(branch)]));
    Ok(unless(1, checked)?.is_some())
}

/// The range for what `branch` changed since it left `back`.
pub fn since_left(back: &BranchName, branch: &BranchName) -> String {
    format!("{back}...{branch}")
}

/// How a merge git started ended up.
#[derive(Clone, PartialEq, Debug)]
pub enum Merged {
    Done,
    /// It stopped on these files, and it's still open.
    Clashed(Vec<String>),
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

    /// The one at this place in the project's folder, where "" is the project's own.
    pub fn placed(project: &Path, place: &str) -> Self {
        Self {
            folder: project.join(place),
            place: (!place.is_empty()).then(|| place.to_owned()),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn place(&self) -> &str {
        self.place.as_deref().unwrap_or_default()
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
            let repository = Self::placed(&self.folder, place);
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

    /// The commit you're on, in full.
    pub fn head(&self) -> Result<String, GitError> {
        self.said(&["rev-parse", "HEAD"])
    }

    /// The files git tracks with changes nobody committed, named from the project's folder.
    pub fn uncommitted(&self) -> Result<Vec<String>, GitError> {
        self.files(&["diff", "--name-only", "-z", "HEAD"])
    }

    /// The files git neither tracks nor ignores, named the same way.
    pub fn untracked(&self) -> Result<Vec<String>, GitError> {
        self.files(&["ls-files", "--others", "--exclude-standard", "-z"])
    }

    /// The files git has, named from the project's folder. Left out are symbolic links, submodules, what a
    /// sparse checkout keeps off the disk and names that aren't UTF-8.
    pub fn tracked(&self) -> Result<Vec<String>, GitError> {
        let args = ["ls-files", "-t", "--stage", "-z"];
        let output = run(&mut git(&self.folder, &args))?;
        let entries = output.stdout.split(|&byte| byte == 0);
        let tracked = entries.filter_map(|entry| {
            // git's bytes, since a stand-in in a name would make it a file that isn't there
            let (about, name) = str::from_utf8(entry).ok()?.split_once('\t')?;
            let mut about = about.split(' ');
            let (tag, mode) = (about.next()?, about.next()?);
            // S is kept off the disk, and only a plain file's mode starts with 100
            (tag != "S" && mode.starts_with("100")).then(|| self.named(name))
        });
        Ok(tracked.collect())
    }

    /// What one git command lists with -z, named from the project's folder.
    fn files(&self, args: &[&str]) -> Result<Vec<String>, GitError> {
        let listed = self.said(args)?;
        let files = listed.split('\0').filter(|file| !file.is_empty());
        Ok(files.map(|file| self.named(file)).collect())
    }

    /// A file of this repository's, named from the project's folder.
    fn named(&self, file: &str) -> String {
        match &self.place {
            Some(place) => format!("{place}/{file}"),
            None => file.to_owned(),
        }
    }

    /// What `branch` changed since it left `back`, its files named from the project's folder. A deleted one
    /// is there by name only.
    pub fn diff(&self, back: &BranchName, branch: &BranchName) -> Result<String, GitError> {
        let folder = self.named("");
        let own = [
            "--irreversible-delete",
            &format!("--src-prefix=a/{folder}"),
            &format!("--dst-prefix=b/{folder}"),
            &since_left(back, branch),
        ];
        self.said(&[&["diff"], &PLAIN_PATCH[..], &own].concat())
    }

    /// The lines that diff adds or changes. A file that was only renamed has none.
    pub fn changed_lines(
        &self,
        back: &BranchName,
        branch: &BranchName,
    ) -> Result<Vec<Lines>, GitError> {
        let range = since_left(back, branch);
        // --find-renames also overrules a diff.renames that asks for copies, and a copy has no lines
        let diff = ["diff", "--diff-filter=d", "--find-renames", "--relative"];
        let names = [&diff[..], &["--name-only", "-z", &range]].concat();
        let files = self.files(&names)?;
        // nothing in your git settings or .gitattributes changes what these give
        let own = [
            "--unified=0",
            "--inter-hunk-context=0",
            "--no-color",
            "--no-textconv",
            "--text",
            &range,
        ];
        let patch = self.said(&[&diff[..], &PLAIN_PATCH, &own].concat())?;
        stretches(&files, &patch)
    }

    /// Gives back what git said about it.
    pub fn switch_to(&self, branch: &BranchName) -> Result<String, GitError> {
        self.switch(&[&branch.to_string()])
    }

    /// Make a branch and switch to it. Without a branch to come from, it comes from where you are.
    pub fn make(&self, branch: &BranchName, from: Option<&BranchName>) -> Result<(), GitError> {
        let name = branch.to_string();
        let mut args = vec!["--no-track", "-c", &name];
        let from = from.map(whole_ref);
        args.extend(from.as_deref());
        self.switch(&args).map(drop)
    }

    /// The same, but you stay where you are.
    pub fn make_beside(
        &self,
        branch: &BranchName,
        from: Option<&BranchName>,
    ) -> Result<(), GitError> {
        let name = branch.to_string();
        let mut args = vec!["branch", "--no-track", &name];
        let from = from.map(whole_ref);
        args.extend(from.as_deref());
        self.said(&args).map(drop).map_err(GitError::without_hints)
    }

    /// Back to a commit, on no branch.
    pub fn detach(&self, commit: &str) -> Result<(), GitError> {
        self.switch(&["--detach", commit]).map(drop)
    }

    /// Delete a branch here, merged or not.
    pub fn delete(&self, branch: &BranchName) -> Result<(), GitError> {
        self.delete_branch("-D", branch)
    }

    /// The same, but git says no to one that isn't merged.
    pub fn delete_merged(&self, branch: &BranchName) -> Result<(), GitError> {
        self.delete_branch("-d", branch)
    }

    fn delete_branch(&self, how: &str, branch: &BranchName) -> Result<(), GitError> {
        let name = branch.to_string();
        self.said(&["branch", "-q", how, &name]).map(drop)
    }

    /// Put a branch on this commit, without switching to it.
    pub fn move_branch(&self, branch: &BranchName, commit: &str) -> Result<(), GitError> {
        self.said(&["update-ref", &whole_ref(branch), commit])
            .map(drop)
    }

    /// Merge `branch` into the one you're on. One that git won't start, or a hook won't let through, is an
    /// error and leaves nothing open.
    pub fn merge(&self, branch: &BranchName) -> Result<Merged, GitError> {
        // git puts what it's handed into the merge message, so no refs/heads/ here
        let from = branch.to_string();
        self.start_merge(&["--no-edit", &from])
    }

    /// The same for a commit, which needs to be told what the merge is called.
    pub fn merge_commit(&self, commit: &str, message: &str) -> Result<Merged, GitError> {
        self.start_merge(&["-m", message, commit])
    }

    fn start_merge(&self, how: &[&str]) -> Result<Merged, GitError> {
        let args = [&MERGE[..], how].concat();
        let Err(error) = run(&mut git(&self.folder, &args)) else {
            return Ok(Merged::Done);
        };
        let clashing = self.clashing()?;
        if !clashing.is_empty() {
            return Ok(Merged::Clashed(clashing));
        }
        // why it was refused matters more than an abort that fails, or has nothing to undo
        let _ = self.abort_merge();
        Err(error.without_hints())
    }

    /// Merge a whole ref or a commit into what you're on, always with a commit of its own. Unlike `merge`,
    /// a clash is an error too, and it stays open for whoever asked to abort.
    pub fn merge_as(&self, what: &str, message: &str) -> Result<(), GitError> {
        let args = [&MERGE[..], &["--no-ff", "-m", message, what]].concat();
        self.said(&args).map(drop).map_err(GitError::without_hints)
    }

    /// The first line of this commit's message.
    pub fn subject(&self, commit: &str) -> Result<String, GitError> {
        self.said(&["log", "-1", "--no-show-signature", "--format=%s", commit])
    }

    /// The commit this name stands for, in full. None when git can't find it.
    pub fn commit_at(&self, name: &str) -> Result<Option<String>, GitError> {
        self.target(&format!("{name}^{{commit}}"))
    }

    /// What a ref points at, which for an annotated tag is the tag itself.
    pub fn target(&self, name: &str) -> Result<Option<String>, GitError> {
        unless(1, self.said(&["rev-parse", "--verify", "--quiet", name]))
    }

    /// Put a ref back the way `target` found it.
    pub fn set_ref(&self, name: &str, target: Option<&str>) -> Result<(), GitError> {
        let args = match target {
            Some(target) => ["update-ref", name, target],
            None => ["update-ref", "-d", name],
        };
        self.said(&args).map(drop)
    }

    /// Whether `other` is in `commit`, the way something merged is.
    pub fn holds(&self, commit: &str, other: &str) -> Result<bool, GitError> {
        self.finds(&["merge-base", "--is-ancestor", other, commit])
    }

    /// The commits `on` has that none of `known` do, each on a line.
    pub fn commits_beside(&self, on: &str, known: &[&str]) -> Result<Vec<String>, GitError> {
        let args = [&["log", "--format=%h %s", on, "--not"], known].concat();
        Ok(self.said(&args)?.lines().map(str::to_owned).collect())
    }

    /// The newest first.
    pub fn tags(&self) -> Result<Vec<String>, GitError> {
        self.tags_where(&[])
    }

    /// The newest tag this commit holds.
    pub fn last_tag(&self, commit: &str) -> Result<Option<String>, GitError> {
        let tags = self.tags_where(&["--merged", commit])?;
        Ok(tags.into_iter().next())
    }

    fn tags_where(&self, which: &[&str]) -> Result<Vec<String>, GitError> {
        // the last sort wins, so tags of the same second go by their version
        let newest = ["tag", "--sort=-version:refname", "--sort=-creatordate"];
        let args = [&newest[..], which].concat();
        Ok(self.said(&args)?.lines().map(str::to_owned).collect())
    }

    /// Tag the commit you're on, and move the tag when it's there already. Lines that start with # stay.
    pub fn tag(&self, version: &Version, message: &str) -> Result<(), GitError> {
        let name = version.to_string();
        let args = [
            "tag",
            "-a",
            "-f",
            "--cleanup=whitespace",
            "-m",
            message,
            &name,
        ];
        self.said(&args).map(drop).map_err(GitError::without_hints)
    }

    /// The commit the remote has this ref at. None when it hasn't got it. For a tag git gives the tag's
    /// own number, so there it only counts whether there is one.
    pub fn on_remote(&self, name: &str) -> Result<Option<String>, RemoteError> {
        let listed = self.said_remote(&["ls-remote", "origin", name])?;
        let mut found = listed.lines().filter_map(|line| line.split_once('\t'));
        let found = found.find(|(_, found)| *found == name);
        Ok(found.map(|(commit, _)| commit.to_owned()))
    }

    /// Bring in a branch of the remote's, and give the commit it's at there. None when it hasn't got it.
    pub fn fetch(&self, branch: &BranchName) -> Result<Option<String>, RemoteError> {
        let there = whole_ref(branch);
        if self.on_remote(&there)?.is_none() {
            return Ok(None);
        }
        let copy = format!("refs/remotes/origin/{branch}");
        let both = format!("+{there}:{copy}");
        self.said_remote(&["fetch", "--quiet", "--no-tags", "origin", &both])?;
        Ok(self.commit_at(&copy)?)
    }

    /// Push one refspec to the remote.
    pub fn push(&self, what: &str) -> Result<Pushed, GitError> {
        let mut command = self.remote_git(&["push", "--porcelain", "origin", what])?;
        let output = ran(&mut command)?;
        if output.status.success() {
            return Ok(Pushed::Done);
        }
        // the ref's line starts with ! and says which kind of no it is
        let printed = String::from_utf8_lossy(&output.stdout);
        let refused = |kind: &str| {
            let mut lines = printed.lines();
            lines.any(|line| line.starts_with('!') && line.contains(kind))
        };
        if refused("[remote rejected]") {
            // the host's own words come on the other output
            let words = GitError {
                code: None,
                words: trimmed(&output.stderr),
            };
            return Ok(Pushed::HostRefuses(words.without_hints().words));
        }
        if refused("[rejected]") {
            return Ok(Pushed::Behind);
        }
        Err(failure(&output).without_hints())
    }

    /// Take a branch off the remote.
    pub fn delete_there(&self, branch: &BranchName) -> Result<(), RemoteError> {
        let name = whole_ref(branch);
        self.said_remote(&["push", "--quiet", "origin", "--delete", &name])
            .map(drop)
    }

    fn said_remote(&self, args: &[&str]) -> Result<String, RemoteError> {
        said(&mut self.remote_git(args)?).map_err(RemoteError::Unreachable)
    }

    pub fn abort_merge(&self) -> Result<(), GitError> {
        self.said(&["merge", "--abort"]).map(drop)
    }

    /// The files a commit has in this folder of the repository, each with its text.
    pub fn files_at(&self, commit: &str, folder: &str) -> Result<Vec<(String, String)>, GitError> {
        let inside = format!("{folder}/");
        // the whole tree, since the host reads from the top wherever the project sits
        let args = [
            "ls-tree",
            "--full-tree",
            "--name-only",
            "-z",
            commit,
            "--",
            &inside,
        ];
        let listed = self.said(&args)?;
        let files = listed.split('\0').filter(|file| !file.is_empty());
        let read = files.map(|file| {
            let blob = format!("{commit}:{file}");
            let text = self.said(&["cat-file", "blob", &blob])?;
            Ok((file.to_owned(), text))
        });
        read.collect()
    }

    /// Commit what changed in these files, on the branch you're on.
    pub fn commit_files(&self, files: &[String], message: &str) -> Result<(), GitError> {
        self.on_files(&["commit", "-m", message], files)
    }

    /// Put these files back the way the commit you're on has them.
    pub fn restore(&self, files: &[String]) -> Result<(), GitError> {
        self.on_files(&["restore", "--staged", "--worktree"], files)
    }

    fn on_files(&self, args: &[&str], files: &[String]) -> Result<(), GitError> {
        let files = files.iter().map(String::as_str);
        let args: Vec<&str> = args.iter().copied().chain(["--"]).chain(files).collect();
        self.said(&args).map(drop).map_err(GitError::without_hints)
    }

    /// The files a stopped merge left for somebody to settle, named from the project's folder.
    pub fn clashing(&self) -> Result<Vec<String>, GitError> {
        self.files(&["diff", "--name-only", "--diff-filter=U", "-z"])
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
        self.has_ref(&whole_ref(branch))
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
