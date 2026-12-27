//! What git says about the project.

use std::{
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

use serde_json::{Value, json};

/// Run a program, give it its input and keep what it prints. None means it ran past the time and was stopped.
pub fn within(
    command: &mut Command,
    input: Option<&str>,
    limit: Duration,
) -> io::Result<Option<Output>> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let (Some(input), Some(mut pipe)) = (input.map(str::to_owned), child.stdin.take()) {
        // its own thread, so a program that prints before it has read can't hang us both
        thread::spawn(move || pipe.write_all(input.as_bytes()));
    }
    let mut pipe = child.stdout.take().expect("stdout is piped");
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut printed = Vec::new();
        let _ = send.send(pipe.read_to_end(&mut printed).map(|_| printed));
    });
    let Ok(printed) = receive.recv_timeout(limit) else {
        child.kill()?;
        child.wait()?;
        return Ok(None);
    };
    Ok(Some(Output {
        status: child.wait()?,
        stdout: printed?,
        stderr: Vec::new(),
    }))
}

/// LC_ALL=C keeps git's messages in English.
fn git_command(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command.args(args).current_dir(folder).env("LC_ALL", "C");
    command
}

/// Run git here and keep what it says.
pub fn git(folder: &Path, args: &[&str]) -> Option<Output> {
    git_command(folder, args).output().ok()
}

/// git for a call that reaches the remote, which never stops to ask for a password or a passphrase.
pub fn remote_git(folder: &Path, args: &[&str]) -> Command {
    let mut command = git_command(folder, args);
    command.env("GIT_TERMINAL_PROMPT", "0");
    // your own ssh command stays, it just gets told not to ask
    let own = env::var("GIT_SSH_COMMAND")
        .ok()
        .or_else(|| said(git(folder, &["config", "core.sshCommand"])));
    // GIT_SSH is a bare program that may not take the option, so it's left alone
    let ssh = own.or_else(|| env::var_os("GIT_SSH").is_none().then(|| "ssh".to_owned()));
    if let Some(ssh) = ssh {
        command.env("GIT_SSH_COMMAND", format!("{ssh} -o BatchMode=yes"));
    }
    command
}

/// What git printed when it worked, trimmed.
pub fn said(output: Option<Output>) -> Option<String> {
    output
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The folder this many up from here, counted the way the places are.
pub fn above(folder: &Path, up: usize) -> PathBuf {
    let here = real(folder);
    let above = here.ancestors().nth(up);
    above.map_or_else(|| here.clone(), Path::to_path_buf)
}

/// What main can be called when neither the setting nor the remote says.
const RELEASED: [&str; 2] = ["main", "master"];

/// Which branch is main: the setting, else the remote's default branch, else main or master.
pub fn main_branch(folder: &Path, setting: Option<String>) -> Option<String> {
    let usual = || RELEASED.into_iter().find(|name| has_branch(folder, name));
    setting
        .or_else(|| default_branch(folder))
        .or_else(|| usual().map(str::to_owned))
}

/// The remote's default branch as git saved it. When it hasn't, the remote is asked and git saves it.
fn default_branch(folder: &Path) -> Option<String> {
    let saved = || {
        let args = ["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"];
        let head = said(git(folder, &args))?;
        head.strip_prefix("refs/remotes/origin/").map(str::to_owned)
    };
    saved().or_else(|| {
        let mut ask = remote_git(folder, &["remote", "set-head", "origin", "--auto"]);
        // offline it fails and saves nothing, which is fine
        let _ = within(&mut ask, None, Duration::from_secs(5));
        saved()
    })
}

/// Whether a branch holds what's released, so no work goes on it.
pub fn is_released(main: Option<&str>, name: &str) -> bool {
    main.map_or_else(|| RELEASED.contains(&name), |main| main == name)
}

fn has_ref(folder: &Path, name: &str) -> bool {
    said(git(folder, &["show-ref", "--verify", "--quiet", name])).is_some()
}

pub fn has_local_branch(folder: &Path, name: &str) -> bool {
    has_ref(folder, &format!("refs/heads/{name}"))
}

/// Here, or in what git last fetched from a remote.
pub fn has_branch(folder: &Path, name: &str) -> bool {
    let remotes = said(git(folder, &["remote"])).unwrap_or_default();
    has_local_branch(folder, name)
        || remotes
            .lines()
            .any(|remote| has_ref(folder, &format!("refs/remotes/{remote}/{name}")))
}

pub fn why_released(main: Option<&str>, name: &str) -> Option<String> {
    is_released(main, name)
        .then(|| format!("{name} holds only what's been released, so work doesn't go on it."))
}

/// Why a name can't be an epic's branch: it has to exist, and it can't be main.
pub fn why_not_branch(folder: &Path, main: Option<&str>, name: &str) -> Option<String> {
    why_released(main, name).or_else(|| {
        (!has_branch(folder, name))
            .then(|| format!("There's no branch \"{name}\" here or in your last fetch."))
    })
}

/// This repository's address, or nothing.
pub fn address(folder: &Path) -> String {
    said(git(folder, &["remote", "get-url", "origin"])).unwrap_or_default()
}

/// What git says when it can't tell who commits here.
pub struct Who {
    pub problem: String,
    /// Which of name and email nothing sets.
    pub missing: Vec<&'static str>,
}

/// None when git can say, or there's no repository to commit in.
pub fn who(folder: &Path) -> Option<Who> {
    said(git(folder, &["rev-parse", "--git-dir"]))?;
    let failed = ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"]
        .map(|who| git(folder, &["var", who]))
        .into_iter()
        .flatten()
        .find(|run| !run.status.success())?;
    let printed = String::from_utf8_lossy(&failed.stderr);
    let problem = printed
        .lines()
        .find(|line| line.starts_with("fatal:"))
        .unwrap_or_else(|| printed.trim());
    let is_set =
        |key: String| said(git(folder, &["config", &key])).is_some_and(|set| !set.is_empty());
    let is_missing = |what: &&str| {
        ["author", "committer"].iter().any(|who| {
            let variable = format!("GIT_{who}_{what}").to_uppercase();
            std::env::var_os(variable).is_none_or(|set| set.is_empty())
                && !is_set(format!("{who}.{what}"))
                && !is_set(format!("user.{what}"))
        })
    };
    Some(Who {
        problem: problem.to_owned(),
        missing: ["name", "email"].into_iter().filter(is_missing).collect(),
    })
}

/// The variables that would aim git at some other repository.
fn local_variables() -> Vec<String> {
    said(git(Path::new("."), &["rev-parse", "--local-env-vars"])).map_or_else(
        || vec!["GIT_DIR".into(), "GIT_COMMON_DIR".into()],
        |names| names.lines().map(str::to_owned).collect(),
    )
}

/// What git says about this folder alone, for the project's names.
fn names_say(folder: &Path, args: &[&str], local: &[String]) -> Option<String> {
    let mut command = Command::new("git");
    command.args(args).current_dir(folder);
    for name in local {
        command.env_remove(name);
    }
    said(
        within(&mut command, None, Duration::from_secs(5))
            .ok()
            .flatten(),
    )
}

fn real(folder: &Path) -> PathBuf {
    dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// The repository name and folder a project can be saved under. These are in people's databases already.
fn place(folder: &Path, local: &[String]) -> Value {
    let here = real(folder);
    let layout = [
        "rev-parse",
        "--show-toplevel",
        "--git-dir",
        "--git-common-dir",
    ];
    let layout = names_say(&here, &layout, local).unwrap_or_default();
    let [top, git_dir, common] = layout.lines().collect::<Vec<_>>()[..] else {
        return json!({"repository": null, "folder": here.to_string_lossy()});
    };
    let [top, git_dir, common] = [top, git_dir, common].map(|path| real(&here.join(path)));
    // a linked worktree goes under its main worktree, the folder the shared git folder sits in
    let main = match common.parent() {
        Some(parent) if git_dir != common && common.ends_with(".git") => parent.to_path_buf(),
        _ => top.clone(),
    };
    let below = here
        .strip_prefix(&top)
        .ok()
        .filter(|below| !below.to_string_lossy().starts_with(".."));
    let mut path = main;
    let mut sub = String::new();
    for part in below.into_iter().flat_map(Path::components) {
        path.push(part);
        sub = format!("{sub}/{}", part.as_os_str().to_string_lossy());
    }
    let address = names_say(&here, &["remote", "get-url", "origin"], local).unwrap_or_default();
    let origin = origin(&address);
    let repository = origin
        .host
        .zip(origin.slug)
        .map(|(host, slug)| format!("{host}/{slug}").to_lowercase() + &sub);
    json!({"repository": repository, "folder": path.to_string_lossy()})
}

/// Where the database looks for this project, from the folder up, and where it makes a new one.
pub fn places(folder: &Path) -> Value {
    let local = local_variables();
    let here = real(folder);
    let top = said(git(&here, &["rev-parse", "--show-toplevel"]));
    let top = top.map_or_else(|| here.clone(), PathBuf::from);
    json!({
        "places": here.ancestors().map(|folder| place(folder, &local)).collect::<Vec<_>>(),
        "new_project": place(&top, &local),
    })
}

/// What a repository's address says.
#[derive(Default)]
pub struct Origin {
    pub host: Option<String>,
    /// The http or https port, which a browser would use too.
    pub port: Option<String>,
    /// owner/name, when there are both.
    pub slug: Option<String>,
}

impl Origin {
    /// github or gitlab, when the host says so and there's an owner and a name.
    pub fn forge(&self) -> Option<&'static str> {
        let host = self.host.as_deref()?;
        self.slug.as_ref()?;
        [("github.com", "github"), ("gitlab.com", "gitlab")]
            .into_iter()
            .find(|(home, _)| {
                let under = host.strip_suffix(home);
                under.is_some_and(|under| under.is_empty() || under.ends_with('.'))
            })
            .map(|(_, forge)| forge)
    }
}

/// Read https://host[:port]/owner/name and the user@host:owner/name form.
pub fn origin(address: &str) -> Origin {
    let address = address.trim();
    let Some((host, path, port)) = schemed(address).or_else(|| scp(address)) else {
        return Origin::default();
    };
    if host
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Origin::default();
    }
    let path = path.strip_suffix(".git").unwrap_or(path);
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    Origin {
        host: Some(host.to_lowercase()),
        port,
        slug: (parts.len() >= 2).then(|| parts.join("/")),
    }
}

/// Try what follows the user name first, then the whole of it.
fn after_user<'a>(text: &'a str, read: impl Fn(&'a str) -> Option<Parts<'a>>) -> Option<Parts<'a>> {
    text.split_once('@')
        .filter(|(user, _)| !user.contains('/'))
        .and_then(|(_, rest)| read(rest))
        .or_else(|| read(text))
}

/// Host, path and browser port.
type Parts<'a> = (&'a str, &'a str, Option<String>);

fn schemed(address: &str) -> Option<Parts<'_>> {
    let (scheme, rest) = address.split_once("://")?;
    let is_scheme = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    if !is_scheme {
        return None;
    }
    let scheme = scheme.to_lowercase();
    after_user(rest, |rest| {
        let (host, tail) = rest.split_at(rest.find(['/', ':'])?);
        let (explicit, path) = match tail.strip_prefix(':') {
            Some(tail) => {
                let (digits, path) = tail.split_once('/')?;
                let is_port = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
                (Some(is_port.then_some(digits)?), path)
            }
            None => (None, &tail[1..]),
        };
        if host.is_empty() || path.is_empty() || path.contains('\n') {
            return None;
        }
        let port = match (scheme.as_str(), explicit) {
            ("https", None) => Some("443".to_owned()),
            ("http", None) => Some("80".to_owned()),
            ("https" | "http", Some(port)) => port.parse::<u64>().ok().map(|port| port.to_string()),
            _ => None,
        };
        Some((host, path, port))
    })
}

fn scp(address: &str) -> Option<Parts<'_>> {
    after_user(address, |rest| {
        let (host, path) = rest.split_once(':')?;
        let is_path = !path.is_empty() && !path.starts_with('/') && !path.contains('\n');
        (!host.is_empty() && !host.contains('/') && is_path).then_some((host, path, None))
    })
}
