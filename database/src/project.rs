//! Which project a folder belongs to, and what its repository's address says.

use std::path::{Path, PathBuf};

use crate::repository::{GitError, git, if_inside, said, unless};

/// The folder this many up from here, counted the way the places are.
pub fn above(folder: &Path, up: usize) -> PathBuf {
    let here = real(folder);
    let above = here.ancestors().nth(up);
    above.map_or_else(|| here.clone(), Path::to_path_buf)
}

/// The variables that would aim git at some other repository.
fn local_variables() -> Result<Vec<String>, GitError> {
    let names = said(&mut git(Path::new("."), &["rev-parse", "--local-env-vars"]))?;
    Ok(names.lines().map(str::to_owned).collect())
}

fn real(folder: &Path) -> PathBuf {
    dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// The repository name and folder a project can be saved under. These are in people's databases already.
pub struct Place {
    /// None without a remote.
    pub repository: Option<String>,
    pub folder: String,
}

/// Where the database looks for this project, from the folder up, and where it makes a new one.
pub struct Places {
    pub from_here_up: Vec<Place>,
    pub new: Place,
}

fn place(folder: &Path, local: &[String]) -> Result<Place, GitError> {
    let here = real(folder);
    let ask = |args: &[&str]| {
        let mut command = git(&here, args);
        for name in local {
            command.env_remove(name);
        }
        said(&mut command)
    };
    let layout = if_inside(ask(&[
        "rev-parse",
        "--show-toplevel",
        "--git-dir",
        "--git-common-dir",
    ]))?;
    let layout = layout.unwrap_or_default();
    let [top, git_dir, common] = layout.lines().collect::<Vec<_>>()[..] else {
        return Ok(Place {
            repository: None,
            folder: here.to_string_lossy().into_owned(),
        });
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
    let address = unless(2, ask(&["remote", "get-url", "origin"]))?;
    let origin = origin(&address.unwrap_or_default());
    let repository = origin
        .host
        .zip(origin.slug)
        .map(|(host, slug)| format!("{host}/{slug}").to_lowercase() + &sub);
    Ok(Place {
        repository,
        folder: path.to_string_lossy().into_owned(),
    })
}

pub fn places(folder: &Path) -> Result<Places, GitError> {
    let local = local_variables()?;
    let here = real(folder);
    let top = if_inside(said(&mut git(&here, &["rev-parse", "--show-toplevel"])))?;
    let top = top.map_or_else(|| here.clone(), PathBuf::from);
    let from_here_up: Result<_, _> = here
        .ancestors()
        .map(|folder| place(folder, &local))
        .collect();
    Ok(Places {
        from_here_up: from_here_up?,
        new: place(&top, &local)?,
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
    /// GitHub or GitLab, when the host says so and there's an owner and a name.
    pub fn forge(&self) -> Option<&'static str> {
        let host = self.host.as_deref()?;
        self.slug.as_ref()?;
        [("github.com", "GitHub"), ("gitlab.com", "GitLab")]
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
