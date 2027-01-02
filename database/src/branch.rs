//! Getting onto the branch an epic's work or an item's goes on, and what can be in the way.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use serde::{Deserialize, Serialize};

use crate::{
    building::{Building, Commits, Standing},
    database::{DatabaseError, Save, SaveError, number_of},
    epic::Epic,
    item::{Item, Stage},
    project::Project,
    project_code::{LookAlikes, ProjectCode, SearchError},
    release::Release,
    repository::{GitError, Merged, RemoteError, Repository, is_released, tag_ref, whole_ref},
    round::{
        Answers, Asked, Doubts, Here, NEW_ONE, Outcome, Question, Refusal, Round, answered,
        choices, still_open,
    },
    settings::Settings,
    text::{BranchName, Version},
};

pub const BRANCH_NAMES: [&str; 2] = ["Branch", "New branch"];

// --- what can be in the way ---

/// Why Cadence can't switch, or can't start anything.
#[derive(Debug)]
pub enum Blocked {
    /// These files have changes nobody committed.
    Uncommitted(Vec<String>),
    /// A merge stopped in this repository and is still open, on whatever branch it's on.
    OpenMerge {
        repository: String,
        on: Option<BranchName>,
    },
    Git(GitError),
}

impl From<GitError> for Blocked {
    fn from(cause: GitError) -> Self {
        Self::Git(cause)
    }
}

impl Blocked {
    /// `so` says what didn't happen because of it.
    fn refusal(self, project: &Project, so: &str) -> Refusal {
        match self {
            Self::Uncommitted(files) => {
                let files = files.join("\n");
                let detail = format!("There are uncommitted changes, so {so}:\n{files}");
                let hint = "commit or stash them, then pick it again";
                Refusal::new("uncommitted", detail, hint)
            }
            // it can't be committed or stashed away, so it gets advice of its own
            Self::OpenMerge { repository, on } => {
                let item = match standing_on(project, "", on.as_ref()) {
                    Ok(found) => found.map(|(item, _)| item),
                    Err(error) => return error.into(),
                };
                let whose = item.map_or_else(
                    || "There's".to_owned(),
                    |item| format!("Item {} has", number_of(item.id)),
                );
                let goes_on = item
                    .filter(|item| item.can_go_on())
                    .map_or_else(String::new, |item| {
                        format!("/cad-next {} goes on with it. ", number_of(item.id))
                    });
                let detail = format!("{whose} a merge open in {repository}, so {so}.");
                let hint = format!(
                    "{goes_on}git merge --abort there undoes it and throws away changes in the files that clash."
                );
                Refusal::new("uncommitted", detail, &hint)
            }
            Self::Git(error) => error.into(),
        }
    }
}

/// The changes nobody committed, in all of these.
fn uncommitted<'a>(
    repositories: impl IntoIterator<Item = &'a Repository>,
) -> Result<Vec<String>, GitError> {
    let mut files = Vec::new();
    for repository in repositories {
        files.extend(repository.uncommitted()?);
    }
    Ok(files)
}

/// An open merge comes first, because its files count as uncommitted too.
pub fn check_clean(repositories: &[&Repository]) -> Result<(), Blocked> {
    for repository in repositories {
        if repository.has_open_merge()? {
            return Err(Blocked::OpenMerge {
                repository: repository.name(),
                on: repository.current()?,
            });
        }
    }
    let files = uncommitted(repositories.iter().copied())?;
    if files.is_empty() {
        Ok(())
    } else {
        Err(Blocked::Uncommitted(files))
    }
}

/// The unfinished item whose branch a repository is on, and the branch it goes back to there, which is
/// None while it has none. `place` and `on` are the repository's.
fn standing_on<'a>(
    project: &'a Project,
    place: &str,
    on: Option<&BranchName>,
) -> Result<Option<(&'a Item, Option<&'a BranchName>)>, DatabaseError> {
    let Some(on) = on else {
        return Ok(None);
    };
    let mut items = project.backlog()?.into_iter().map(|(_, item)| item);
    let item = items.find(|item| item.branch() == *on);
    Ok(item.map(|item| {
        let building = item.own_building();
        (item, building.and_then(|one| one.merges_into.get(place)))
    }))
}

/// Why nothing can be built here.
pub const NO_REPOSITORY: &str =
    "There's no git repository with a commit here, so nothing can be built";

pub fn no_repository() -> Refusal {
    let hint = "make one and commit what's there, then pick it again";
    Refusal::new("no-repository", NO_REPOSITORY, hint)
}

/// Git wouldn't do something the run needs, so you get it in git's own words.
fn git_refused(what: &str, error: GitError) -> Refusal {
    let detail = format!("Cadence couldn't {what}. Git said:\n{error}");
    Refusal::new("git-refused", detail, "Sort that out, then pick it again.")
}

/// The project's own repository once it has a commit, then every one inside it.
fn repositories(folder: &Path) -> Result<Vec<Repository>, GitError> {
    let Some(own) = Repository::at(folder)? else {
        return Ok(Vec::new());
    };
    let mut all = own.inside()?;
    if own.has_commit()? {
        all.insert(0, own);
    }
    Ok(all)
}

/// The project's own goes first, when there's one to build in.
fn has_own(repositories: &[Repository]) -> bool {
    repositories
        .first()
        .is_some_and(|one| one.place().is_empty())
}

/// A pick starts nothing while something is uncommitted, in the project or in a repository inside it.
/// One that goes to the planner needs a repository to be built in too. `picked` is None for an epic.
pub fn check_pick(
    here: &Here,
    project: &Project,
    is_planned: bool,
    picked: Option<&Item>,
) -> Outcome<()> {
    let repositories = repositories(&here.project_folder(project))?;
    let name = picked.map(Item::branch);
    let is_on_it = |repository: &Repository| -> Result<bool, GitError> {
        Ok(name.is_some() && repository.current()? == name)
    };
    let own = repositories.first().filter(|one| one.place().is_empty());
    // on the picked item's own branch, what's uncommitted is the builder's
    let is_going_on = match own {
        Some(own) => is_on_it(own)?,
        None => false,
    };
    if !is_going_on {
        let mut others = Vec::new();
        for repository in &repositories {
            // so is a merge it stopped on in a repository that's still on its branch
            if !(repository.has_open_merge()? && is_on_it(repository)?) {
                others.push(repository);
            }
        }
        let checked = check_clean(&others);
        checked.map_err(|why| why.refusal(project, "nothing was started"))?;
    }
    if is_planned && own.is_none() {
        return Err(no_repository());
    }
    // one that's never been started can't have its branch yet
    if let Some(item) = picked.filter(|item| item.stage() != Stage::Started) {
        let branch = item.branch();
        for repository in &repositories {
            if repository.has_here(&branch)? {
                let detail = format!(
                    "{branch} exists already, and item {} was never started",
                    number_of(item.id)
                );
                let hint = "rename or delete that branch, then pick it again";
                return Err(Refusal::new("branch-taken", detail, hint));
            }
        }
    }
    Ok(())
}

// --- which branch can be an epic's ---

/// The branch that holds what's released: the one that's set, else the one git knows.
pub fn main_of(
    settings: &Settings,
    repository: Option<&Repository>,
) -> Result<Option<BranchName>, GitError> {
    match (&settings.base_branch, repository) {
        (Some(main), _) => Ok(Some(main.clone())),
        (None, Some(repository)) => repository.main(),
        (None, None) => Ok(None),
    }
}

fn why_released(main: Option<&BranchName>, branch: &BranchName) -> Option<String> {
    let why = "holds only what's been released, so work doesn't go on it.";
    is_released(main, branch).then(|| format!("{branch} {why}"))
}

/// Why a branch can't be an epic's: it has to exist, and it can't be main.
pub fn why_not_branch(
    repository: Option<&Repository>,
    main: Option<&BranchName>,
    branch: &BranchName,
) -> Result<Option<String>, GitError> {
    if let Some(why) = why_released(main, branch) {
        return Ok(Some(why));
    }
    let is_there = match repository {
        Some(repository) => repository.has(branch)?,
        None => false,
    };
    let why = || format!("There's no branch \"{branch}\" here or in your last fetch.");
    Ok((!is_there).then(why))
}

// --- getting onto it ---

const NOT_SWITCHED: &str = "nothing was switched";

/// Getting onto the branch of one epic, or of the patch that one of its items goes in.
struct EpicBranch<'a> {
    here: &'a Here<'a>,
    project: &'a Project,
    epic: &'a Epic,
    /// None when the epic itself was picked.
    item: Option<&'a Item>,
    repository: Repository,
    /// The one you're on. None when you're on none.
    current: Option<BranchName>,
    /// The branch of the item this is settled for. With one, nothing gets switched to.
    own: Option<&'a BranchName>,
}

impl<'a> EpicBranch<'a> {
    /// None without a repository, or before its first commit, because then there's nothing to switch.
    fn new(
        here: &'a Here,
        project: &'a Project,
        epic: &'a Epic,
        item: Option<&'a Item>,
        own: Option<&'a BranchName>,
    ) -> Result<Option<Self>, GitError> {
        let Some(repository) = Repository::with_commit(&here.project_folder(project))? else {
            return Ok(None);
        };
        Ok(Some(Self {
            here,
            project,
            epic,
            item,
            current: repository.current()?,
            repository,
            own,
        }))
    }

    /// Whether the work goes on a patch's branch.
    fn is_patch(&self) -> bool {
        self.item.and_then(Item::patch).is_some()
    }

    /// The branch the work goes on. A patch's is given even when it's gone, because it's never made again or
    /// asked for. The epic's is only given while it's there, so None means it has to be asked for.
    fn find(&self) -> Result<Option<&'a BranchName>, GitError> {
        let branch = match self.item {
            Some(item) => self.epic.branch_of(item),
            None => self.epic.branch.as_ref(),
        };
        match branch {
            Some(branch) if self.is_patch() || self.repository.has(branch)? => Ok(Some(branch)),
            _ => Ok(None),
        }
    }

    /// The unfinished item whose branch you're on, and the branch it goes back to.
    fn on_item(&self) -> Result<Option<(&Item, &BranchName)>, DatabaseError> {
        let found = standing_on(self.project, "", self.current.as_ref())?;
        Ok(found.and_then(|(item, back)| Some((item, back?))))
    }

    /// Where that item goes back to, while it's there.
    fn back_there(&self) -> Outcome<Option<&BranchName>> {
        match self.on_item()? {
            Some((_, back)) if self.repository.has_here(back)? => Ok(Some(back)),
            _ => Ok(None),
        }
    }

    /// What there is to ask with these answers. The last one is the one that names the branch.
    fn questions(&self, answers: &Answers, main: Option<&BranchName>) -> Outcome<Vec<Question>> {
        let gone = self.epic.branch.as_ref();
        let gone = gone.map(|branch| format!("The epic's branch, {branch}, is gone."));
        let mut questions = Vec::new();
        let item = self.on_item()?;
        // on an item's branch, it's where that one goes back to that's offered
        let offered = match item {
            // and coming back to that very item, there's nothing to offer
            _ if self.own.is_some() && self.current.as_ref() == self.own => None,
            Some(_) => self.back_there()?,
            None => self.current.as_ref(),
        };
        // a patch branch is never an epic's
        let offered = match offered {
            Some(offered) if self.project.patch_called(offered)?.is_none() => Some(offered),
            _ => None,
        };
        if let Some(offered) = offered.filter(|offered| !is_released(main, offered)) {
            let now = match item {
                Some((item, back)) => format!(
                    "You're on item {}'s branch now, and that item goes back into {back}.",
                    number_of(item.id)
                ),
                None => format!("You're on {offered} now."),
            };
            let answer = answers.get("Branch").filter(|answer| *answer != NEW_ONE);
            // git looks at it here already, because a question's own check can't say that git failed
            let why_not = match answer.and_then(|answer| BranchName::new(answer)) {
                Some(branch) => why_not_branch(Some(&self.repository), main, &branch)?,
                None => None,
            };
            let reasons = format!(
                "{now} Finished items collect there until the release, and Cadence switches to it for this epic from now on."
            );
            questions.push(Question {
                choices: choices(&[&offered.to_string(), NEW_ONE]),
                reasons: Some(match &gone {
                    Some(gone) => format!("{gone} {reasons}"),
                    None => reasons,
                }),
                downside: Some("Whatever is on it goes out with the same release.".into()),
                why_not: Some(Rc::new(move |_| why_not.clone())),
                ..Question::new("Branch", "Which branch does this epic's work go on?")
            });
        }
        if questions.is_empty() || answered(answers, "Branch") == NEW_ONE {
            questions.push(self.new_branch_question(main.cloned(), gone));
        }
        Ok(questions)
    }

    fn new_branch_question(&self, main: Option<BranchName>, gone: Option<String>) -> Question {
        let mut ask = format!(
            "What should the branch for {}, be called?",
            self.epic.in_a_sentence()
        );
        // only true while you're standing on a released one
        let current = self.current.as_ref();
        if let Some(current) = current.filter(|current| is_released(main.as_ref(), current)) {
            ask = format!(
                "You're on {current}, and new work stays off {current} until it's released. {ask}"
            );
        }
        let why_not = move |answer: &str| why_released(main.as_ref(), &BranchName::new(answer)?);
        Question {
            required: true,
            reasons: gone,
            why_not: Some(Rc::new(why_not)),
            ..Question::new("New branch", ask)
        }
    }

    /// Where a new branch comes off: your main, else `back`, else where you are. With it, what to call that.
    fn start_of<'b>(
        &self,
        main: Option<&'b BranchName>,
        back: Option<&'b BranchName>,
    ) -> Result<(Option<&'b BranchName>, String), GitError> {
        // on no branch, it's the commit you're on that you want to go on with
        let main = main.filter(|_| self.current.is_some());
        let from = match main {
            Some(main) if self.repository.has_here(main)? => Some(main),
            _ => back,
        };
        let came_from = match from {
            Some(from) => from.to_string(),
            None => self.repository.commit()?,
        };
        Ok((from, came_from))
    }

    /// Have the branch there, and be on it unless it's only being settled for an item. Gives back what
    /// happened, if anything did.
    fn have(
        &self,
        branch: &BranchName,
        main: Option<&BranchName>,
        back: Option<&BranchName>,
    ) -> Result<Option<String>, Blocked> {
        if self.own.is_none() {
            return self.get_onto(branch, main, back);
        }
        // no file changes here, so nothing has to be clean
        if self.repository.has(branch)? {
            return Ok(None);
        }
        let (from, came_from) = self.start_of(main, back)?;
        self.repository.make_beside(branch, from)?;
        Ok(Some(format!("Made {branch} from {came_from}")))
    }

    /// Switch to a branch, or make it first when there's no such branch. A new one comes off your main, or
    /// else off `back`. Gives back what happened, if anything did.
    fn get_onto(
        &self,
        branch: &BranchName,
        main: Option<&BranchName>,
        back: Option<&BranchName>,
    ) -> Result<Option<String>, Blocked> {
        if self.repository.has(branch)? {
            return self.switch_onto(branch);
        }
        check_clean(&[&self.repository])?;
        let (from, came_from) = self.start_of(main, back)?;
        self.repository.make(branch, from)?;
        Ok(Some(format!(
            "Made {branch} from {came_from} and switched to it"
        )))
    }

    /// Switch to a branch that's there, unless you're on it. Gives back what happened, if anything did.
    fn switch_onto(&self, branch: &BranchName) -> Result<Option<String>, Blocked> {
        if self.current.as_ref() == Some(branch) {
            return Ok(None);
        }
        check_clean(&[&self.repository])?;
        let said = self.repository.switch_to(branch)?;
        Ok(Some(match self.current {
            Some(_) => format!("Switched to {branch}"),
            // leaving no branch, git warns about the commits that stay behind
            None => format!("Switched to {branch}\n{said}"),
        }))
    }

    /// Get onto the branch that's saved, which is never made here.
    fn go_back_to(&self, branch: &BranchName) -> Outcome<Option<String>> {
        self.switch_onto(branch).map_err(|why| match why {
            Blocked::Git(error) => self.not_switched_to(branch, error),
            why => why.refusal(self.project, NOT_SWITCHED),
        })
    }

    /// Git wouldn't switch to the branch the work goes on.
    fn not_switched_to(&self, branch: &BranchName, error: GitError) -> Refusal {
        if self.is_patch() {
            let text = format!(
                "Cadence couldn't switch to {branch}, the patch branch. Git said:\n{error}\nSort that out, then pick it again."
            );
            return Refusal::complete("git-refused", text);
        }
        let name = self.epic.in_a_sentence();
        git_refused(&format!("switch to {branch}, the branch for {name}"), error)
    }

    /// What `find` gives, or else it's asked for. None means there's a question first.
    fn settle(&self, asked: &Asked, round: &mut Round) -> Outcome<Option<BranchName>> {
        match self.find()? {
            Some(branch) => Ok(Some(branch.clone())),
            None => self.choose(asked, round),
        }
    }

    /// Ask which branch it is, have it there and save it. None means there's a question first.
    fn choose(&self, asked: &Asked, round: &mut Round) -> Outcome<Option<BranchName>> {
        let answers = asked.given.clone().unwrap_or_default();
        let settings = self.here.all_projects()?.settings_for(&asked.project);
        let main = main_of(&settings, Some(&self.repository))?;
        let mut questions = self.questions(&answers, main.as_ref())?;
        round.questions = still_open(questions.clone(), &answers, &Doubts::new());
        let named = questions.last().map(|last| answered(&answers, &last.name));
        let named = named.filter(|_| round.questions.is_empty());
        let Some(branch) = named.and_then(BranchName::new) else {
            return Ok(None);
        };
        match self.have(&branch, main.as_ref(), self.back_there()?) {
            Ok(line) => round.saved.extend(line),
            // git has something against that name, so it's asked again with git's words
            Err(Blocked::Git(error)) => {
                let last = questions.pop();
                let again = last.map(|last| last.asked_again(&error.to_string()));
                round.questions.extend(again);
                return Ok(None);
            }
            Err(why) => return Err(why.refusal(self.project, NOT_SWITCHED)),
        }
        let line = format!("Saved Branch: {branch}");
        self.save(branch.clone())?;
        round.saved.push(line);
        Ok(Some(branch))
    }

    /// Only the branch, so whatever somebody else just changed about the epic stays.
    fn save(&self, branch: BranchName) -> Outcome<()> {
        let number = number_of(self.epic.id);
        self.here.change(|project, db| {
            let epic = project.epics.one(&number)?;
            let mut epic = epic.ok_or_else(|| Refusal::not_open(&number, "epic"))?;
            epic.branch = Some(branch);
            Ok(epic.save(db)?)
        })
    }
}

/// Get onto the branch the work goes on before anyone reads its code: the epic's, or the patch's for an
/// item that goes in one. False means there's a question first.
pub fn onto_epic(
    here: &Here,
    asked: &Asked,
    epic: &Epic,
    item: Option<&Item>,
    round: &mut Round,
) -> Outcome<bool> {
    // a panel is open already, so nothing switches under it
    if asked.is_busy {
        return Ok(true);
    }
    let Some(epics) = EpicBranch::new(here, &asked.project, epic, item, None)? else {
        return Ok(true);
    };
    let branch = match epics.find()? {
        Some(branch) => {
            round.saved.extend(epics.go_back_to(branch)?);
            branch.clone()
        }
        None => match epics.choose(asked, round)? {
            Some(branch) => branch,
            None => return Ok(false),
        },
    };
    let is_patch = epics.is_patch();
    take_inside_along(&epics.repository, &asked.project, &branch, is_patch, round)?;
    Ok(true)
}

/// What settling the epic's branch for an item with one of its own comes to.
pub enum EpicSettled {
    /// There's a question first.
    Asking,
    /// There's no repository with a commit to hold one.
    NoRepository,
    Branch(BranchName),
}

/// Have the branch the item goes back into there, without leaving the item's for it: the epic's, which is
/// asked for when it's gone, or the patch's.
pub fn settle_epic(
    here: &Here,
    asked: &Asked,
    epic: &Epic,
    item: &Item,
    item_branch: &BranchName,
    round: &mut Round,
) -> Outcome<EpicSettled> {
    let project = &asked.project;
    let found = EpicBranch::new(here, project, epic, Some(item), Some(item_branch))?;
    let Some(epic_branch) = found else {
        return Ok(EpicSettled::NoRepository);
    };
    let Some(branch) = epic_branch.settle(asked, round)? else {
        return Ok(EpicSettled::Asking);
    };
    let repository = &epic_branch.repository;
    if !repository.has(&branch)? {
        // only a patch's can be gone by now. The switch fails, and that's for git's words. What's
        // uncommitted here can be the builder's, so nothing has to be clean.
        let switched = repository.switch_to(&branch);
        switched.map_err(|error| epic_branch.not_switched_to(&branch, error))?;
    }
    Ok(EpicSettled::Branch(branch))
}

/// Where a repository inside the project goes back to when it stands on an unfinished item's branch or on a
/// patch's. None when it's on neither.
fn way_back(project: &Project, repository: &Repository) -> Outcome<Option<BranchName>> {
    let place = repository.place();
    let on = repository.current()?;
    let back = standing_on(project, place, on.as_ref())?.and_then(|(_, back)| back);
    let mut patch = None;
    for branch in back.into_iter().chain(&on) {
        patch = patch.or(project.patch_called(branch)?);
    }
    let Some(patch) = patch else {
        return Ok(back.cloned());
    };
    match patch.came_from.get(place) {
        Some(branch) if repository.has_here(branch)? => Ok(Some(branch.clone())),
        _ => Ok(repository.main()?),
    }
}

/// The repositories inside the project go along. Onto a patch branch, each one that has it goes to it.
/// Otherwise only one with a way back moves, so nothing gets read on an item's branch or a patch's, or comes
/// off it: to `branch` when it has that, or else back.
fn take_inside_along(
    own: &Repository,
    project: &Project,
    branch: &BranchName,
    is_patch: bool,
    round: &mut Round,
) -> Outcome<()> {
    let inside = own.inside()?;
    let mut moves = Vec::new();
    for repository in &inside {
        let has_it = repository.has(branch)?;
        let to = if is_patch && has_it {
            branch.clone()
        } else {
            match way_back(project, repository)? {
                Some(_) if has_it => branch.clone(),
                Some(back) => back,
                None => continue,
            }
        };
        if repository.current()?.as_ref() != Some(&to) {
            moves.push((repository, to));
        }
    }
    round
        .saved
        .extend(switch_all(&moves, project, NOT_SWITCHED)?);
    Ok(())
}

/// Switch each of these to the branch beside it, all of them or none, and give a line for each. `so` says
/// what didn't happen when it's none.
fn switch_all(
    moves: &[(&Repository, BranchName)],
    project: &Project,
    so: &str,
) -> Outcome<Vec<String>> {
    let leaving: Vec<&Repository> = moves.iter().map(|&(repository, _)| repository).collect();
    check_clean(&leaving).map_err(|why| why.refusal(project, so))?;
    let names: Vec<&BranchName> = moves.iter().map(|(_, to)| to).collect();
    in_all_or_none(&leaving, &names, |at, repository| {
        let to = &moves[at].1;
        let what = match repository.place() {
            "" => format!("to {to}"),
            place => format!("{place} to {to}"),
        };
        let switched = repository.switch_to(to);
        switched.map_err(|error| git_refused(&format!("switch {what}"), error))?;
        Ok(format!("Switched {what}"))
    })
}

/// Do something in each of these repositories, and when it fails in one, put back every one it was tried
/// in. `names` are the branches that might turn up as new ones. What to do gets the place in the list.
fn in_all_or_none<T, E: From<GitError>>(
    repositories: &[&Repository],
    names: &[&BranchName],
    mut what: impl FnMut(usize, &Repository) -> Result<T, E>,
) -> Result<Vec<T>, E> {
    // noted for all of them before any is touched
    let before = Before::of_all(repositories, names)?;
    let mut done = Vec::new();
    for (at, repository) in repositories.iter().enumerate() {
        match what(at, repository) {
            Ok(one) => done.push(one),
            Err(error) => {
                Before::put_all_back(&before[..=at]);
                return Err(error);
            }
        }
    }
    Ok(done)
}

// --- an item's own branch ---

/// Why the builder's work doesn't count yet.
#[derive(Debug)]
pub enum NotCounted {
    OpenMerge,
    /// This repository isn't on the item's branch.
    Off {
        repository: String,
        branch: BranchName,
    },
    Uncommitted(Vec<String>),
    Git(GitError),
}

impl From<GitError> for NotCounted {
    fn from(cause: GitError) -> Self {
        Self::Git(cause)
    }
}

/// The item's branch, in the project and in each repository inside it.
pub struct ItemBranch {
    pub name: BranchName,
    /// The project's.
    folder: PathBuf,
    repositories: Vec<Repository>,
    /// Where each one goes back to, by its place. Empty until there's a building to say.
    merges_into: BTreeMap<String, BranchName>,
}

/// What the item changed in one repository.
pub struct RepositoryChange<'a> {
    pub repository: &'a Repository,
    pub diff: String,
}

impl ItemBranch {
    /// Before there's a building it's every repository there is. After that it's the ones it was made in.
    pub fn new(
        folder: &Path,
        name: BranchName,
        building: Option<&Building>,
    ) -> Result<Self, GitError> {
        let (repositories, merges_into) = match building {
            Some(building) => {
                let places = building.merges_into.keys();
                let placed = places.map(|place| Repository::placed(folder, place));
                (placed.collect(), building.merges_into.clone())
            }
            None => (repositories(folder)?, BTreeMap::new()),
        };
        Ok(Self {
            name,
            folder: folder.to_path_buf(),
            repositories,
            merges_into,
        })
    }

    /// Make it in all of them or in none, and switch to it. Gives back the branch each one came off.
    pub fn make(
        &self,
        project: &Project,
        epics: &BranchName,
    ) -> Outcome<BTreeMap<String, BranchName>> {
        if !has_own(&self.repositories) {
            return Err(no_repository());
        }
        let all: Vec<&Repository> = self.repositories.iter().collect();
        check_clean(&all).map_err(|why| why.refusal(project, NOT_SWITCHED))?;
        let came_off = in_all_or_none(&all, &[epics, &self.name], |_, repository| {
            let back = self.branch_off(repository, epics)?;
            Ok::<_, GitError>((repository.place().to_owned(), back))
        });
        let came_off =
            came_off.map_err(|error| git_refused(&format!("make {}", self.name), error))?;
        Ok(came_off.into_iter().collect())
    }

    /// Make it in one repository, and give the branch it came off.
    fn branch_off(
        &self,
        repository: &Repository,
        epics: &BranchName,
    ) -> Result<BranchName, GitError> {
        let is_own = repository.place().is_empty();
        let back = if is_own || repository.has(epics)? {
            epics.clone()
        } else {
            // one inside without the epic's branch stays on its own, unless that one's released
            let main = repository.main()?;
            let current = repository.current()?;
            match current.filter(|on| !is_released(main.as_ref(), on)) {
                Some(on) => on,
                None => {
                    repository.make(epics, None)?;
                    epics.clone()
                }
            }
        };
        if repository.current()?.as_ref() != Some(&back) {
            repository.switch_to(&back)?;
        }
        repository.make(&self.name, None)?;
        Ok(back)
    }

    /// Switch each repository that's off it, and none while one of those has something uncommitted. Gives
    /// back what happened, if anything did.
    pub fn get_onto(&self, project: &Project) -> Outcome<Option<String>> {
        let off = self.off()?;
        check_clean(&off).map_err(|why| why.refusal(project, NOT_SWITCHED))?;
        for repository in &off {
            let switched = repository.switch_to(&self.name);
            switched.map_err(|error| git_refused(&format!("switch to {}", self.name), error))?;
        }
        Ok((!off.is_empty()).then(|| format!("Switched to {}", self.name)))
    }

    /// Where the item can go back into this branch of its epic's: in the project, and in each repository
    /// inside it that has a branch of that name of its own.
    pub fn places_with(&self, epic_branch: &BranchName) -> Result<Vec<&str>, GitError> {
        let mut places = Vec::new();
        for repository in &self.repositories {
            if repository.place().is_empty() || repository.has_here(epic_branch)? {
                places.push(repository.place());
            }
        }
        Ok(places)
    }

    /// Step off it wherever a repository's on it, back to where the item came off there. With the last bug
    /// of a patch, the repositories inside the project go back off the patch branch too. No branch is going
    /// anywhere. Gives back what you get to read.
    pub fn leave(&self, project: &Project, item: &Item) -> Outcome<Vec<String>> {
        // by place, so the project's own comes first
        let mut moves = BTreeMap::new();
        let mut is_here = false;
        for repository in &self.repositories {
            if repository.current()?.as_ref() == Some(&self.name)
                && let Some(back) = self.merges_into.get(repository.place())
            {
                moves.insert(repository.place(), (repository, back.clone()));
            }
            is_here |= repository.has_here(&self.name)?;
        }
        let patch = match item.patch_put_in() {
            Some(patch) if project.is_last_in_patch(item)? => Some(patch),
            _ => None,
        };
        let all = match patch {
            Some(_) => repositories(&self.folder)?,
            None => Vec::new(),
        };
        if let Some(patch) = patch {
            for repository in all.iter().filter(|one| !one.place().is_empty()) {
                let on = repository.current()?;
                let is_on_it = [&patch.name, &self.name].map(Some).contains(&on.as_ref());
                if is_on_it && let Some(back) = way_back(project, repository)? {
                    moves.insert(repository.place(), (repository, back));
                }
            }
        }
        let moves: Vec<_> = moves.into_values().collect();
        let mut lines = switch_all(&moves, project, "nothing was dropped")?;
        if is_here {
            lines.push(format!("Its branch, {}, stays.", self.name));
        }
        Ok(lines)
    }

    /// The repositories that aren't on the item's branch.
    fn off(&self) -> Result<Vec<&Repository>, GitError> {
        let mut off = Vec::new();
        for repository in &self.repositories {
            if repository.current()?.as_ref() != Some(&self.name) {
                off.push(repository);
            }
        }
        Ok(off)
    }

    /// Each repository with the branch it goes back to. One without such a branch is left out.
    fn going_back(&self) -> impl DoubleEndedIterator<Item = (&Repository, &BranchName)> {
        self.repositories.iter().filter_map(|repository| {
            let back = self.merges_into.get(repository.place())?;
            Some((repository, back))
        })
    }

    /// What the item changed, in each repository it changed something in.
    pub fn changes(&self) -> Result<Vec<RepositoryChange<'_>>, GitError> {
        let mut changes = Vec::new();
        for (repository, back) in self.going_back() {
            let diff = repository.diff(back, &self.name)?;
            if !diff.is_empty() {
                changes.push(RepositoryChange { repository, diff });
            }
        }
        Ok(changes)
    }

    fn has_open_merge(&self) -> Result<bool, GitError> {
        for repository in &self.repositories {
            if repository.has_open_merge()? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Merge in what each repository's branch to go back to has gained. A clash stays open for the builder.
    /// With something uncommitted or a merge open, that waits.
    pub fn bring_in(&self) -> Outcome<()> {
        if !uncommitted(&self.repositories)?.is_empty() || self.has_open_merge()? {
            return Ok(());
        }
        for (repository, back) in self.going_back() {
            let merged = repository.merge(back);
            merged.map_err(|error| git_refused(&format!("merge {back} in"), error))?;
        }
        Ok(())
    }

    /// Merge it back in every repository or in none of them, the ones inside the project first.
    pub fn merge_back(&self, message: &str) -> Result<(), GitError> {
        let mut begun = Vec::new();
        // the project's own is first in the list, so going backwards leaves it for last
        for (repository, back) in self.going_back().rev() {
            let mut one = MergeBack {
                repository,
                back,
                was_at: None,
            };
            let merged = one.merge(&self.name, message);
            begun.push(one);
            if let Err(error) = merged {
                begun.iter().rev().for_each(|one| one.undo(&self.name));
                return Err(error);
            }
        }
        Ok(())
    }

    /// Delete it in every repository, once it's merged.
    pub fn delete(&self) {
        for repository in &self.repositories {
            // on purpose: a branch git won't delete just stays, and nobody needs to hear about it
            let _ = repository.delete_merged(&self.name);
        }
    }

    /// The files waiting to be settled. None when no merge is open.
    pub fn clashing(&self) -> Result<Option<Vec<String>>, GitError> {
        if !self.has_open_merge()? {
            return Ok(None);
        }
        let mut files = Vec::new();
        for repository in &self.repositories {
            files.extend(repository.clashing()?);
        }
        Ok(Some(files))
    }

    /// Work only counts committed, on the item's branch, with no merge half done. A builder that's stuck
    /// can leave things uncommitted, since that may be what it's stuck on.
    pub fn check_committed(&self, is_stuck: bool) -> Result<(), NotCounted> {
        if self.has_open_merge()? {
            return Err(NotCounted::OpenMerge);
        }
        if let Some(repository) = self.off()?.first() {
            let place = match repository.place() {
                "" => "the project",
                place => place,
            };
            return Err(NotCounted::Off {
                repository: place.to_owned(),
                branch: self.name.clone(),
            });
        }
        let files = uncommitted(&self.repositories)?;
        if is_stuck || files.is_empty() {
            Ok(())
        } else {
            Err(NotCounted::Uncommitted(files))
        }
    }

    pub fn standing(&self) -> Result<Standing, GitError> {
        let mut commits = Commits::new();
        for repository in &self.repositories {
            commits.insert(repository.place().to_owned(), repository.head()?);
        }
        Ok(Standing {
            uncommitted: !uncommitted(&self.repositories)?.is_empty(),
            has_clash: self.has_open_merge()?,
            commits,
        })
    }

    /// The places in the project's code that look alike, where the item changed at least one of the two.
    pub fn look_alikes(&self) -> Result<Option<LookAlikes>, SearchError> {
        let mut changed = Vec::new();
        for (repository, back) in self.going_back() {
            changed.extend(repository.changed_lines(back, &self.name)?);
        }
        changed.retain(|lines| ProjectCode::searches(&lines.file));
        if changed.is_empty() {
            return Ok(None);
        }
        let mut files = Vec::new();
        for repository in &self.repositories {
            files.extend(repository.tracked()?);
        }
        let code = ProjectCode::read(&self.folder, &files)?;
        Ok(LookAlikes::of(code.alike(&changed)))
    }

    /// The files git doesn't track, in all of them.
    pub fn untracked(&self) -> Result<BTreeSet<String>, GitError> {
        let mut files = BTreeSet::new();
        for repository in &self.repositories {
            files.extend(repository.untracked()?);
        }
        Ok(files)
    }
}

/// One repository the item's branch is being merged back in.
struct MergeBack<'a> {
    repository: &'a Repository,
    back: &'a BranchName,
    /// The commit `back` was on. None when git never got as far as merging.
    was_at: Option<String>,
}

impl MergeBack<'_> {
    fn merge(&mut self, branch: &BranchName, message: &str) -> Result<(), GitError> {
        self.repository.switch_to(self.back)?;
        self.was_at = Some(self.repository.head()?);
        // the whole ref, so a tag of the same name can't sneak in instead
        self.repository.merge_as(&whole_ref(branch), message)
    }

    /// Get back onto the item's branch, and `back` to where it was. Whatever git says on the way, you've
    /// already got the refusal that counts.
    fn undo(&self, branch: &BranchName) {
        if self.was_at.is_some() {
            let _ = self.repository.abort_merge();
        }
        let _ = self.repository.switch_to(branch);
        if let Some(commit) = &self.was_at {
            let _ = self.repository.move_branch(self.back, commit);
        }
    }
}

// --- a patch ---

/// The main of the project and of each repository inside it, the project's own first, each one fit to make
/// a patch branch from. No branch moves here.
pub fn every_main(here: &Here, project: &Project) -> Outcome<Vec<MainBranch>> {
    let folder = here.project_folder(project);
    let repositories = repositories(&folder)?;
    if !has_own(&repositories) {
        return Err(no_repository());
    }
    let settings = here.all_projects()?.settings_for(project);
    let mut mains = Vec::new();
    // every one has a name before any remote is asked
    for repository in repositories {
        let is_own = repository.place().is_empty();
        let name = if is_own {
            main_of(&settings, Some(&repository))?
        } else {
            repository.main()?
        };
        let Some(name) = name else {
            let text = if is_own {
                "Cadence couldn't tell which branch is your main one, so it can't make a patch branch. Set git.base_branch with /cad-config, then pick it again.".to_owned()
            } else {
                let at = repository.name();
                format!(
                    "Cadence couldn't tell which branch is the main one in {at}, so it can't make a patch branch. Give it a branch called main or master, then pick it again."
                )
            };
            return Err(Refusal::complete("no-main", text));
        };
        mains.push(MainBranch { name, repository });
    }
    for main in &mains {
        main.check_patchable()?;
    }
    Ok(mains)
}

/// Why a patch branch wasn't made.
pub enum NotMade {
    /// Git wouldn't make the branch.
    Git(GitError),
    /// Something stood in the way of it, or it couldn't be saved.
    Refused(Refusal),
}

impl From<GitError> for NotMade {
    fn from(cause: GitError) -> Self {
        Self::Refused(cause.into())
    }
}

/// The branch where fixes collect until they're released.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PatchBranch {
    pub name: BranchName,
    /// The branch each repository inside the project was on before, by its place.
    pub came_from: BTreeMap<String, BranchName>,
}

impl PatchBranch {
    /// Make it off each repository's own main, switch to it and have `save` keep it, in all of them or in
    /// none. A main that was brought up to date stays that way when the branch can't be made after all.
    pub fn make(
        project: &Project,
        name: BranchName,
        mains: &[MainBranch],
        save: impl FnOnce(&Self) -> Outcome<()>,
    ) -> Result<Self, NotMade> {
        let all: Vec<&Repository> = mains.iter().map(|main| &main.repository).collect();
        check_clean(&all).map_err(|why| NotMade::Refused(why.refusal(project, NOT_SWITCHED)))?;
        let mut came_from = BTreeMap::new();
        for repository in all.iter().filter(|one| !one.place().is_empty()) {
            let back = way_back(project, repository).map_err(NotMade::Refused)?;
            if let Some(back) = back.or(repository.current()?) {
                came_from.insert(repository.place().to_owned(), back);
            }
        }
        for main in mains {
            main.catch_up().map_err(|error| {
                let what = format!(
                    "bring {} in {} up to date",
                    main.name,
                    main.repository.name()
                );
                NotMade::Refused(git_refused(&what, error))
            })?;
        }
        let patch = Self { name, came_from };
        let before = Before::of_all(&all, &[&patch.name])?;
        in_all_or_none(&all, &[&patch.name], |at, repository| {
            repository.make(&patch.name, Some(&mains[at].name))
        })
        .map_err(NotMade::Git)?;
        if let Err(why) = save(&patch) {
            Before::put_all_back(&before);
            return Err(NotMade::Refused(why));
        }
        Ok(patch)
    }

    /// Merge this commit of it into a working branch, and put you back where you were. Only a clash that's
    /// left open keeps you on that branch.
    pub fn bring_into(
        &self,
        repository: &Repository,
        commit: &str,
        branch: &BranchName,
        on_clash: OnClash,
    ) -> Result<Merged, GitError> {
        let before = Before::of(repository, [])?;
        // what git writes when it merges the branch itself
        let message = format!("Merge branch '{}' into {branch}", self.name);
        let merged = repository.switch_to(branch);
        let merged = merged.and_then(|_| repository.merge_commit(commit, &message));
        let merged = match merged {
            Ok(Merged::Clashed(files)) => match on_clash {
                OnClash::LeaveOpen => return Ok(Merged::Clashed(files)),
                OnClash::Undo => repository.abort_merge().map(|()| Merged::Clashed(files)),
            },
            merged => merged,
        };
        before.put_back();
        merged
    }
}

/// What happens to a merge of a patch that clashes.
#[derive(Clone, Copy, PartialEq)]
pub enum OnClash {
    Undo,
    LeaveOpen,
}

// --- taking a release into main ---

/// Why main didn't take a release.
#[derive(Debug)]
pub enum NotReleased {
    /// What git couldn't do, such as "tag v7.0.0".
    Git { what: String, error: GitError },
    /// The version couldn't be set in the project's files, and what would help.
    Files { detail: String, hint: String },
    /// The items weren't saved.
    Save(SaveError),
}

impl NotReleased {
    fn git(what: impl Into<String>) -> impl FnOnce(GitError) -> Self {
        let what = what.into();
        |error| Self::Git { what, error }
    }
}

impl From<SaveError> for NotReleased {
    fn from(cause: SaveError) -> Self {
        Self::Save(cause)
    }
}

/// Your main branch and the repository it's in.
pub struct MainBranch {
    pub name: BranchName,
    pub repository: Repository,
}

impl MainBranch {
    /// Whether the branch is here, or else at the remote when there is one.
    pub fn is_anywhere(&self) -> Result<bool, RemoteError> {
        if self.repository.has_here(&self.name)? {
            return Ok(true);
        }
        if self.repository.address()?.is_none() {
            return Ok(false);
        }
        let there = self.repository.on_remote(&whole_ref(&self.name))?;
        Ok(there.is_some())
    }

    /// Why a patch branch can't come off it: the remote can't be asked, it has commits the remote doesn't,
    /// or there's no such branch.
    fn check_patchable(&self) -> Outcome<()> {
        let (main, at) = (&self.name, self.repository.name());
        let not_asked = |error| match error {
            RemoteError::Unreachable(error) => {
                let text = format!(
                    "Cadence couldn't reach the remote of {at}, so it can't make a patch branch. Git said:\n{error}\nPick it again once that's working."
                );
                Refusal::complete("unreachable", text)
            }
            RemoteError::Git(error) => error.into(),
        };
        let own = self.own_commits(None).map_err(not_asked)?;
        if !own.is_empty() {
            let own = own.join("\n");
            let text = format!(
                "{main} in {at} has commits that aren't on the remote, so Cadence can't make a patch branch from it yet:\n{own}\nPush them or move them to another branch, then pick it again."
            );
            return Err(Refusal::complete("own-commits", text));
        }
        if !self.is_anywhere().map_err(not_asked)? {
            // only the project's own main can be named in the config
            let fix = if self.repository.place().is_empty() {
                "Make that branch or set git.base_branch with /cad-config"
            } else {
                "Make that branch"
            };
            let text = format!(
                "There's no branch {main} in {at} or on its remote, so Cadence can't make a patch branch from it. {fix}, then pick it again."
            );
            return Err(Refusal::complete("no-main", text));
        }
        Ok(())
    }

    /// The commits on your main that the remote doesn't have, leaving out the unpublished release it's
    /// handed. When the remote has no main yet, that's all of them. It asks the remote to tell.
    pub fn own_commits(&self, unpublished: Option<&Release>) -> Result<Vec<String>, RemoteError> {
        if self.repository.address()?.is_none() {
            return Ok(Vec::new());
        }
        let there = self.repository.fetch(&self.name)?;
        if !self.repository.has_here(&self.name)? {
            return Ok(Vec::new());
        }
        let tagged = unpublished.map(|release| tag_ref(&release.version));
        let known: Vec<&str> = there.iter().chain(&tagged).map(String::as_str).collect();
        let main = whole_ref(&self.name);
        Ok(self.repository.commits_beside(&main, &known)?)
    }

    /// Put your main where the remote has it. Your files follow when you're on it.
    pub fn catch_up(&self) -> Result<(), GitError> {
        let repository = &self.repository;
        if repository.address()?.is_none() {
            return Ok(());
        }
        let Some(there) = repository.fetch(&self.name)? else {
            return Ok(());
        };
        if repository.commit_at(&whole_ref(&self.name))?.as_ref() == Some(&there) {
            return Ok(());
        }
        if repository.current()?.as_ref() != Some(&self.name) {
            return repository.move_branch(&self.name, &there);
        }
        // moving a branch leaves your files as they are, so step off it first
        let was = repository.head()?;
        repository.detach(&was)?;
        let moved = repository
            .move_branch(&self.name, &there)
            .and_then(|()| repository.switch_to(&self.name).map(drop));
        if moved.is_err() {
            let _ = repository.move_branch(&self.name, &was);
            let _ = repository.switch_to(&self.name);
        }
        moved
    }

    /// Merge this commit of the released branch into main, tag it and save the release, all of it or
    /// nothing. It merges on no branch, main moves last, and you end up where you were.
    /// A release that has no tag yet sets the version in the files first, which takes being on its branch.
    pub fn take(
        &self,
        here: &Here,
        release: &mut Release,
        commit: &str,
    ) -> Result<(), NotReleased> {
        let (branch, main) = (release.branch.clone(), &self.name);
        let merging = format!("merge {branch} into {main}");
        self.catch_up()
            .map_err(NotReleased::git(format!("bring {main} up to date")))?;
        let before = Before::of(&self.repository, []).map_err(NotReleased::git(merging.clone()))?;
        let tag = tag_ref(&release.version);
        let was = self.repository.target(&tag);
        let was = was.map_err(NotReleased::git(merging.clone()))?;
        let main_was = self.repository.target(&whole_ref(main));
        let main_was = main_was.map_err(NotReleased::git(merging.clone()))?;
        let files = match was {
            Some(_) => Vec::new(),
            None => self.set_files(here, &release.version)?,
        };
        let taken = self.merge_and_save(here, release, commit, &files, &merging);
        if taken.is_err() {
            // whatever git says now, you've already got the refusal that counts
            let _ = self.repository.abort_merge();
            let _ = self.repository.set_ref(&tag, was.as_deref());
            let _ = self
                .repository
                .set_ref(&whole_ref(main), main_was.as_deref());
        }
        before.put_back();
        if taken.is_err() && !files.is_empty() {
            let _ = self.repository.set_ref(&whole_ref(&branch), Some(commit));
            let _ = self.repository.restore(&files);
        }
        taken
    }

    /// Set the version in the project's files, when the project asks for that. Gives back what changed.
    fn set_files(&self, here: &Here, version: &Version) -> Result<Vec<String>, NotReleased> {
        let all = here.all_projects().map_err(SaveError::from)?;
        let project = here.look().map_err(SaveError::from)?;
        if !all.settings_for(&project).release_files() {
            return Ok(Vec::new());
        }
        let args = ["--version", version.number()];
        let folder = self.repository.folder();
        let answer = (here.outside.script)(folder, "release-files.mjs", &args, None);
        if answer["ok"] == true
            && let Ok(changed) = Vec::<String>::deserialize(&answer["changed"])
        {
            return Ok(changed);
        }
        let words = |name: &str, or: &str| answer[name].as_str().unwrap_or(or).to_owned();
        Err(NotReleased::Files {
            detail: words("detail", "release-files.mjs gave no answer"),
            hint: words("hint", "Fix that"),
        })
    }

    fn merge_and_save(
        &self,
        here: &Here,
        release: &mut Release,
        commit: &str,
        files: &[String],
        merging: &str,
    ) -> Result<(), NotReleased> {
        let mut commit = commit.to_owned();
        if !files.is_empty() {
            let (version, branch) = (&release.version, &release.branch);
            let message = format!("chore: set release {version} files");
            commit = self
                .repository
                .commit_files(files, &message)
                .and_then(|()| self.repository.head())
                .map_err(NotReleased::git(format!(
                    "commit the new version on {branch}"
                )))?;
        }
        self.repository
            .detach(&whole_ref(&self.name))
            .and_then(|()| self.repository.merge_as(&commit, &release.title()))
            .map_err(NotReleased::git(merging))?;
        here.change(|_, db| {
            release.save(db)?;
            // the tag and main come last, so the items can't be saved without them
            let tagged = self.repository.tag(&release.version, &release.notes());
            tagged.map_err(NotReleased::git(format!("tag {}", release.version)))?;
            let head = self.repository.head();
            let moved = head.and_then(|head| self.repository.move_branch(&self.name, &head));
            moved.map_err(NotReleased::git(merging))
        })
    }
}

/// Where a repository was.
pub enum WasOn {
    Branch(BranchName),
    /// It was on no branch.
    Commit(String),
}

impl WasOn {
    pub fn of(repository: &Repository) -> Result<Self, GitError> {
        Ok(match repository.current()? {
            Some(branch) => Self::Branch(branch),
            None => Self::Commit(repository.commit()?),
        })
    }
}

/// The branch, or the commit.
impl fmt::Display for WasOn {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Branch(branch) => branch.fmt(f),
            Self::Commit(commit) => f.write_str(commit),
        }
    }
}

/// How a repository stood before it was touched.
struct Before<'a> {
    repository: &'a Repository,
    on: WasOn,
    /// The branches it didn't have yet.
    missing: Vec<&'a BranchName>,
}

impl<'a> Before<'a> {
    /// `names` are the branches that might turn up, so putting it back takes the new ones away again.
    fn of(
        repository: &'a Repository,
        names: impl IntoIterator<Item = &'a BranchName>,
    ) -> Result<Self, GitError> {
        let on = WasOn::of(repository)?;
        let mut missing = Vec::new();
        for name in names {
            if !repository.has_here(name)? {
                missing.push(name);
            }
        }
        Ok(Self {
            repository,
            on,
            missing,
        })
    }

    /// How each of these stands.
    fn of_all(
        repositories: &[&'a Repository],
        names: &[&'a BranchName],
    ) -> Result<Vec<Self>, GitError> {
        let each = repositories
            .iter()
            .map(|repository| Self::of(repository, names.iter().copied()));
        each.collect()
    }

    /// The last one touched goes back first.
    fn put_all_back(all: &[Self]) {
        all.iter().rev().for_each(Self::put_back);
    }

    /// Git can refuse here too, say in a hook. You've already got the first refusal, which is the one that counts.
    fn put_back(&self) {
        let _ = match &self.on {
            WasOn::Branch(branch) => self.repository.switch_to(branch).map(drop),
            WasOn::Commit(commit) => self.repository.detach(commit),
        };
        for name in &self.missing {
            let _ = self.repository.delete(name);
        }
    }
}
