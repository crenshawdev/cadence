//! A project and everything in it, which one a folder belongs to, and what its repository's address says.

use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;

use crate::{
    branch::PatchBranch,
    database::{
        Database, DatabaseError, ItemId, Json, List, ProjectId, Row, Save, SaveError, Transaction,
    },
    epic::Epic,
    initiative::Initiative,
    item::Item,
    release::Release,
    repository::{GitError, git, if_inside, said, unless},
    settings::Settings,
    text::{BranchName, SpikeAnswer, Version},
};

#[derive(Clone, PartialEq, Debug)]
pub struct Project {
    /// None until it's saved.
    pub id: Option<ProjectId>,
    /// None without a remote.
    repository: Option<String>,
    folder: String,
    pub settings: Settings,
    pub initiatives: List<Initiative>,
    pub epics: List<Epic>,
    /// As it was when it was read, without what's in it. None for a new one.
    was: Option<Box<Self>>,
}

impl Project {
    pub fn new(places: &Places) -> Self {
        Self {
            id: None,
            repository: places.new.repository.clone(),
            folder: places.new.folder.clone(),
            settings: Settings::default(),
            initiatives: List::default(),
            epics: List::default(),
            was: None,
        }
    }

    /// The project at the first of these places that has one, with its epics.
    pub fn find(db: &Database, places: &Places) -> Result<Option<Self>, DatabaseError> {
        for place in &places.from_here_up {
            let id = db
                .query_row(
                    "SELECT id FROM project WHERE repository = ?1 OR folder = ?2
                     ORDER BY repository IS ?1 DESC LIMIT 1",
                    (&place.repository, &place.folder),
                    |row| row.get(0),
                )
                .optional()?;
            let Some(id) = id else {
                continue;
            };
            let mut project = Self::read(db, id)?;
            project.epics.all()?;
            // it can have got its remote since
            if project.repository.is_none() {
                project.repository.clone_from(&place.repository);
            }
            return Ok(Some(project));
        }
        Ok(None)
    }

    fn read(db: &Database, id: ProjectId) -> rusqlite::Result<Self> {
        let query = "SELECT id, repository, folder, settings FROM project WHERE id = ?1";
        db.query_row(query, [id], |row| {
            let project = Self {
                id: row.get(0)?,
                repository: row.get(1)?,
                folder: row.get(2)?,
                settings: row.get::<_, Json<_>>(3)?.0,
                initiatives: List::of(db, id),
                epics: List::of(db, id),
                was: None,
            };
            Ok(project.remembered())
        })
    }

    pub fn is_at(&self, place: &Place) -> bool {
        let is_its_repository = place.repository.is_some() && place.repository == self.repository;
        is_its_repository || place.folder == self.folder
    }

    /// Add an item to an open epic, or to a new one, and give it its place in the backlog.
    /// Gives back where the epic is in the project, and the item in the epic.
    pub fn add_item(&mut self, epic: Epic, mut item: Item) -> Result<(usize, usize), SaveError> {
        let at = self.place_of(epic)?;
        item.order = Some(if item.item_type.goes_on_top() {
            self.make_room_on_top()?
        } else {
            self.last_place()? + 1
        });
        let epic = &mut self.epics.all_mut()?[at];
        Ok((at, epic.items.add(item)?))
    }

    /// Add an item in front of another one, or at the bottom when there's none. Gives back the same as `add_item`.
    pub fn insert_item(
        &mut self,
        epic: Epic,
        mut item: Item,
        before: Option<ItemId>,
    ) -> Result<(usize, usize), SaveError> {
        let at = self.place_of(epic)?;
        let mut items = self.items_mut()?;
        let other = items
            .iter()
            .position(|one| before.is_some() && one.id == before);
        items.insert(other.unwrap_or(items.len()), &mut item);
        number_again(items);
        let epic = &mut self.epics.all_mut()?[at];
        Ok((at, epic.items.add(item)?))
    }

    /// Where an open epic is in the project. A new one gets added.
    fn place_of(&mut self, epic: Epic) -> Result<usize, SaveError> {
        let Some(id) = epic.id else {
            return Ok(self.epics.add(epic)?);
        };
        let mut epics = self.epics.all()?.iter();
        let at = epics.position(|open| open.id == Some(id));
        at.ok_or(SaveError::EpicNotOpen(id))
    }

    /// Everything in the backlog goes down one place, which leaves the first one free.
    fn make_room_on_top(&mut self) -> Result<i64, DatabaseError> {
        for item in self.items_mut()? {
            item.order = item.order.map(|order| order + 1);
        }
        Ok(1)
    }

    fn last_place(&self) -> Result<i64, DatabaseError> {
        let backlog = self.backlog()?;
        let last = backlog.last().and_then(|(_, item)| item.order);
        Ok(last.unwrap_or(0))
    }

    /// Every item with its epic, top first.
    pub fn backlog(&self) -> Result<Vec<(&Epic, &Item)>, DatabaseError> {
        let mut backlog = self.with_epics(|epic| &epic.items)?;
        backlog.sort_by_key(|(_, item)| (item.order, item.id));
        Ok(backlog)
    }

    /// What's in this list of each epic, each with its epic.
    fn with_epics(
        &self,
        list: fn(&Epic) -> &List<Item>,
    ) -> Result<Vec<(&Epic, &Item)>, DatabaseError> {
        let mut all = Vec::new();
        for epic in self.epics.all()? {
            all.extend(list(epic).all()?.iter().map(|item| (epic, item)));
        }
        Ok(all)
    }

    /// The backlog to change, in the same order.
    fn items_mut(&mut self) -> Result<Vec<&mut Item>, DatabaseError> {
        let mut items: Vec<&mut Item> = Vec::new();
        for epic in self.epics.all_mut()? {
            items.extend(epic.items.all_mut()?);
        }
        items.sort_by_key(|item| (item.order, item.id));
        Ok(items)
    }

    /// The item with this number and the epic it's in. The others aren't read for it.
    pub fn item_with_epic(&self, number: &str) -> Result<Option<(&Epic, Item)>, DatabaseError> {
        self.one_in(number, |epic| &epic.items)
    }

    /// What the closed spike with this number found out. None when no closed item with it has an answer.
    pub fn answer_of(&self, number: &str) -> Result<Option<SpikeAnswer>, DatabaseError> {
        let closed = self.one_in(number, |epic| &epic.finished)?;
        Ok(closed.and_then(|(_, item)| item.answer))
    }

    /// The item with this number in this list of one of the epics, with that epic.
    fn one_in(
        &self,
        number: &str,
        list: fn(&Epic) -> &List<Item>,
    ) -> Result<Option<(&Epic, Item)>, DatabaseError> {
        for epic in self.epics.all()? {
            if let Some(item) = list(epic).one(number)? {
                return Ok(Some((epic, item)));
            }
        }
        Ok(None)
    }

    pub fn item(&self, number: &str) -> Result<Option<Item>, DatabaseError> {
        Ok(self.item_with_epic(number)?.map(|(_, item)| item))
    }

    /// The started items, top first. One you've turned into a spike since keeps what it has, but it can't go on.
    pub fn to_carry_on(&self) -> Result<Vec<&Item>, DatabaseError> {
        let items = self.backlog()?.into_iter().map(|(_, item)| item);
        Ok(items.filter(|item| item.can_go_on()).collect())
    }

    /// The epics that can be broken up into stories.
    pub fn to_break_up(&self) -> Result<Vec<&Epic>, DatabaseError> {
        let epics = self.epics.all()?.iter();
        Ok(epics.filter(|epic| epic.check_break_up().is_ok()).collect())
    }

    /// Every finished item with its epic, by epic and then by number.
    fn finished(&self) -> Result<Vec<(&Epic, &Item)>, DatabaseError> {
        let mut finished = self.with_epics(|epic| &epic.finished)?;
        finished.sort_by_key(|(epic, item)| (epic.id, item.id));
        Ok(finished)
    }

    /// The finished items that go on this branch and haven't shipped.
    pub fn finished_on(&self, branch: &BranchName) -> Result<Vec<(&Epic, &Item)>, DatabaseError> {
        let mut finished = self.finished()?;
        finished
            .retain(|(epic, item)| item.still_to_ship() && epic.branch_of(item) == Some(branch));
        Ok(finished)
    }

    /// Put this version on what `finished_on` gives, and give back everything that has it. Nothing is
    /// saved until the release is.
    pub fn release(
        &mut self,
        version: Version,
        branch: BranchName,
    ) -> Result<Release, DatabaseError> {
        let waiting = self.finished_on(&branch)?.into_iter();
        let waiting: Vec<Option<ItemId>> = waiting.map(|(_, item)| item.id).collect();
        for epic in self.epics.all_mut()? {
            for item in epic.finished.all_mut()? {
                if waiting.contains(&item.id) {
                    item.released_in = Some(version.clone());
                }
            }
        }
        let items = self.shipped_in(&version)?;
        Ok(Release {
            version,
            branch,
            items,
        })
    }

    /// The release of this version. None when nothing has it.
    pub fn release_in(&self, version: &Version) -> Result<Option<Release>, DatabaseError> {
        let items = self.shipped_in(version)?;
        // nothing saves which branch an item went into, so it's the one it goes on now
        let branch = items
            .first()
            .and_then(|(epic, item)| epic.branch_of(item).cloned());
        Ok(branch.map(|branch| Release {
            version: version.clone(),
            branch,
            items,
        }))
    }

    fn shipped_in(&self, version: &Version) -> Result<Vec<(Epic, Item)>, DatabaseError> {
        let finished = self.finished()?.into_iter();
        let shipped = finished.filter(|(_, item)| item.released_in.as_ref() == Some(version));
        Ok(shipped
            .map(|(epic, item)| (epic.clone(), item.clone()))
            .collect())
    }

    /// Every item that was put in a patch, open or finished, with that patch.
    fn in_patches(&self) -> Result<Vec<(&Item, &PatchBranch)>, DatabaseError> {
        let mut items = self.with_epics(|epic| &epic.items)?;
        items.extend(self.with_epics(|epic| &epic.finished)?);
        let patched = items.into_iter().filter_map(|(_, item)| {
            let patch = item.patch_put_in()?;
            Some((item, patch))
        });
        Ok(patched.collect())
    }

    /// The patch on a branch of this name.
    pub fn patch_called(&self, branch: &BranchName) -> Result<Option<&PatchBranch>, DatabaseError> {
        let mut patches = self.in_patches()?.into_iter().map(|(_, patch)| patch);
        Ok(patches.find(|patch| patch.name == *branch))
    }

    /// Whether it goes in a patch that no other item goes in.
    pub fn is_last_in_patch(&self, item: &Item) -> Result<bool, DatabaseError> {
        let Some(patch) = item.patch_put_in() else {
            return Ok(false);
        };
        let mut others = self.in_patches()?.into_iter();
        Ok(!others.any(|(other, theirs)| other.id != item.id && theirs.name == patch.name))
    }

    /// The versions that the finished items on this branch shipped in, each once.
    pub fn shipped_from(&self, branch: &BranchName) -> Result<Vec<&Version>, DatabaseError> {
        let mut versions = Vec::new();
        for (epic, item) in self.finished()? {
            if epic.branch_of(item) == Some(branch)
                && let Some(version) = &item.released_in
                && !versions.contains(&version)
            {
                versions.push(version);
            }
        }
        Ok(versions)
    }

    /// The patch that the next bug can still go on: nothing has shipped from its branch.
    pub fn patch_to_release(&self) -> Result<Option<&PatchBranch>, DatabaseError> {
        for (_, patch) in self.in_patches()? {
            if self.shipped_from(&patch.name)?.is_empty() {
                return Ok(Some(patch));
            }
        }
        Ok(None)
    }

    /// The branch of each epic that still has something to ship from it, once.
    pub fn working_branches(&self) -> Result<Vec<&BranchName>, DatabaseError> {
        let mut branches = Vec::new();
        for epic in self.epics.all()? {
            let Some(branch) = &epic.branch else {
                continue;
            };
            let waiting = epic.finished.all()?.iter();
            let waiting = waiting.filter(|item| item.still_to_ship());
            let mut to_ship = epic.items.all()?.iter().chain(waiting);
            if to_ship.any(|item| epic.branch_of(item) == Some(branch))
                && !branches.contains(&branch)
            {
                branches.push(branch);
            }
        }
        Ok(branches)
    }

    /// Put an item at this place in the backlog, where 1 is the top. The others keep their order.
    pub fn move_item(&mut self, id: ItemId, place: usize) -> Result<(), MoveError> {
        let mut items = self.items_mut()?;
        let last = items.len();
        let at = items.iter().position(|item| item.id == Some(id));
        let item = items.remove(at.ok_or(MoveError::NotOpen(id))?);
        if !(1..=last).contains(&place) {
            return Err(MoveError::NoSuchPlace { last });
        }
        items.insert(place - 1, item);
        number_again(items);
        Ok(())
    }
}

/// Give the whole backlog its places again, in this order.
fn number_again(backlog: Vec<&mut Item>) {
    for (order, item) in (1..).zip(backlog) {
        item.order = Some(order);
    }
}

/// Why an item can't be moved.
#[derive(Debug)]
pub enum MoveError {
    /// It isn't open, or isn't this project's.
    NotOpen(ItemId),
    /// The backlog ends before it.
    NoSuchPlace {
        last: usize,
    },
    Database(DatabaseError),
}

impl From<DatabaseError> for MoveError {
    fn from(cause: DatabaseError) -> Self {
        Self::Database(cause)
    }
}

impl Row for Project {
    type Id = ProjectId;

    fn id(&self) -> Option<ProjectId> {
        self.id
    }

    fn was(&mut self) -> &mut Option<Box<Self>> {
        &mut self.was
    }

    fn row(&self) -> Self {
        Self {
            initiatives: List::default(),
            epics: List::default(),
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Database, id: ProjectId) -> Result<Self, SaveError> {
        Ok(Self::read(db, id)?)
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.id = db.query_row(
            "INSERT INTO project (id, repository, folder, settings) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET repository = excluded.repository, settings = excluded.settings
             RETURNING id",
            (
                self.id,
                &self.repository,
                &self.folder,
                Json(&self.settings),
            ),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for Project {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)?;
        let id = self.id;
        self.initiatives
            .save(db, |initiative| initiative.project = id)?;
        self.epics.save(db, |epic| epic.project = id)
    }
}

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
#[derive(Default)]
pub struct Place {
    /// None without a remote.
    pub repository: Option<String>,
    pub folder: String,
}

/// Where the database looks for this project, from the folder up, and where it makes a new one.
#[derive(Default)]
pub struct Places {
    pub from_here_up: Vec<Place>,
    pub new: Place,
    /// The top of the repository the folder is in. None when it isn't in one.
    pub top: Option<PathBuf>,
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
    let top = top.map(|top| real(Path::new(&top)));
    let from_here_up: Result<_, _> = here
        .ancestors()
        .map(|folder| place(folder, &local))
        .collect();
    Ok(Places {
        from_here_up: from_here_up?,
        new: place(top.as_deref().unwrap_or(&here), &local)?,
        top,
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
