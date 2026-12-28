//! Getting onto the branch an epic's work goes on, and what can be in the way.

use std::{path::Path, rc::Rc};

use crate::{
    database::{Save, number_of},
    epic::Epic,
    project::Project,
    repository::{GitError, Repository, is_released},
    round::{
        Answers, Asked, Doubts, Here, NEW_ONE, Outcome, Outside, Question, Refusal, Round,
        answered, choices, still_open,
    },
    setup::base_branch,
    text::{BranchName, in_one_line},
};

pub const BRANCH_NAMES: [&str; 2] = ["Branch", "New branch"];

// --- what can be in the way ---

/// Why Cadence can't switch, or can't start anything.
#[derive(Debug)]
pub enum Blocked {
    /// These files have changes nobody committed.
    Uncommitted(Vec<String>),
    /// A merge stopped in this repository and is still open.
    OpenMerge(String),
    Git(GitError),
}

impl From<GitError> for Blocked {
    fn from(cause: GitError) -> Self {
        Self::Git(cause)
    }
}

impl Blocked {
    /// `so` says what didn't happen because of it.
    fn refusal(self, so: &str) -> Refusal {
        match self {
            Self::Uncommitted(files) => {
                let files = files.join("\n");
                let detail = format!("There are uncommitted changes, so {so}:\n{files}");
                let hint = "commit or stash them, then pick it again";
                Refusal::new("uncommitted", detail, hint)
            }
            // it can't be committed or stashed away, so it gets advice of its own
            Self::OpenMerge(repository) => {
                let detail = format!("There's a merge open in {repository}, so {so}.");
                let hint = "git merge --abort there undoes it and throws away changes in the files that clash.";
                Refusal::new("uncommitted", detail, hint)
            }
            Self::Git(error) => error.into(),
        }
    }
}

/// An open merge comes first, because its files count as uncommitted too.
fn check_clean(repositories: &[Repository]) -> Result<(), Blocked> {
    for repository in repositories {
        if repository.has_open_merge()? {
            return Err(Blocked::OpenMerge(repository.name()));
        }
    }
    let mut files = Vec::new();
    for repository in repositories {
        files.extend(repository.uncommitted()?);
    }
    if files.is_empty() {
        Ok(())
    } else {
        Err(Blocked::Uncommitted(files))
    }
}

/// Why nothing can be built here.
pub const NO_REPOSITORY: &str =
    "There's no git repository with a commit here, so nothing can be built";

/// A pick starts nothing while something is uncommitted, in the project or in a repository inside it.
/// One that goes to the planner needs a repository to be built in too.
pub fn check_pick(here: &Here, project: &Project, is_planned: bool) -> Outcome<()> {
    let mut repositories = Vec::new();
    let mut has_own = false;
    if let Some(own) = Repository::at(&here.project_folder(project))? {
        repositories = own.inside()?;
        has_own = own.has_commit()?;
        if has_own {
            repositories.insert(0, own);
        }
    }
    check_clean(&repositories).map_err(|why| why.refusal("nothing was started"))?;
    if is_planned && !has_own {
        let hint = "make one and commit what's there, then pick it again";
        return Err(Refusal::new("no-repository", NO_REPOSITORY, hint));
    }
    Ok(())
}

// --- which branch can be an epic's ---

/// The branch that holds what's released: the one the config names, else the one git knows.
pub fn main_of(
    outside: &Outside,
    folder: &Path,
    repository: Option<&Repository>,
) -> Outcome<Option<BranchName>> {
    match (base_branch(outside, folder)?, repository) {
        (Some(main), _) => Ok(Some(main)),
        (None, Some(repository)) => Ok(repository.main()?),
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

/// Getting onto the branch of one epic.
struct EpicBranch<'a> {
    here: &'a Here<'a>,
    epic: &'a Epic,
    repository: Repository,
    /// The one you're on. None when you're on none.
    current: Option<BranchName>,
}

impl<'a> EpicBranch<'a> {
    /// None without a repository, or before its first commit, because then there's nothing to switch.
    fn new(here: &'a Here, project: &Project, epic: &'a Epic) -> Result<Option<Self>, GitError> {
        let Some(repository) = Repository::with_commit(&here.project_folder(project))? else {
            return Ok(None);
        };
        Ok(Some(Self {
            here,
            epic,
            current: repository.current()?,
            repository,
        }))
    }

    /// The epic's own branch, while it's still there.
    fn find(&self) -> Result<Option<&BranchName>, GitError> {
        match &self.epic.branch {
            Some(branch) if self.repository.has(branch)? => Ok(Some(branch)),
            _ => Ok(None),
        }
    }

    /// What there is to ask with these answers. The last one is the one that names the branch.
    fn questions(
        &self,
        answers: &Answers,
        main: Option<&BranchName>,
    ) -> Result<Vec<Question>, GitError> {
        let gone = self.epic.branch.as_ref();
        let gone = gone.map(|branch| format!("The epic's branch, {branch}, is gone."));
        let mut questions = Vec::new();
        let current = self.current.as_ref();
        if let Some(current) = current.filter(|current| !is_released(main, current)) {
            let answer = answers.get("Branch").filter(|answer| *answer != NEW_ONE);
            // git looks at it here already, because a question's own check can't say that git failed
            let why_not = match answer.and_then(|answer| BranchName::new(answer)) {
                Some(branch) => why_not_branch(Some(&self.repository), main, &branch)?,
                None => None,
            };
            let reasons = format!(
                "You're on {current} now. Finished items collect there until the release, and Cadence switches to it for this epic from now on."
            );
            questions.push(Question {
                choices: choices(&[&current.to_string(), NEW_ONE]),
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
            self.epic_name()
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

    /// The epic the way a sentence names it: epic 3, Reports.
    fn epic_name(&self) -> String {
        let id = number_of(self.epic.id);
        in_one_line(&format!("epic {id}, {}", self.epic.title))
    }

    /// Switch to a branch, or make it first when there's no such branch. Gives back what happened, if anything did.
    fn get_onto(
        &self,
        branch: &BranchName,
        main: Option<&BranchName>,
    ) -> Result<Option<String>, Blocked> {
        if self.current.as_ref() == Some(branch) {
            return Ok(None);
        }
        check_clean(std::slice::from_ref(&self.repository))?;
        if self.repository.has(branch)? {
            let said = self.repository.switch_to(branch)?;
            return Ok(Some(match self.current {
                Some(_) => format!("Switched to {branch}"),
                // leaving no branch, git warns about the commits that stay behind
                None => format!("Switched to {branch}\n{said}"),
            }));
        }
        // on no branch, it's the commit you're on that you want to go on with
        let main = main.filter(|_| self.current.is_some());
        let from = match main {
            Some(main) if self.repository.has_here(main)? => Some(main),
            _ => None,
        };
        let came_from = match from {
            Some(from) => from.to_string(),
            None => self.repository.commit()?,
        };
        self.repository.make(branch, from)?;
        Ok(Some(format!(
            "Made {branch} from {came_from} and switched to it"
        )))
    }

    /// Get onto the branch the epic has already.
    fn go_back_to(&self, branch: &BranchName) -> Outcome<Option<String>> {
        self.get_onto(branch, None).map_err(|why| match why {
            Blocked::Git(error) => {
                let name = self.epic_name();
                let detail = format!(
                    "Cadence couldn't switch to {branch}, the branch for {name}. Git said:\n{error}"
                );
                Refusal::new("git-refused", detail, "Sort that out, then pick it again.")
            }
            why => why.refusal(NOT_SWITCHED),
        })
    }

    /// Ask which branch it is, get onto it and save it. False means there's a question first.
    fn choose(&self, asked: &Asked, round: &mut Round) -> Outcome<bool> {
        let answers = asked.given.clone().unwrap_or_default();
        let folder = self.here.project_folder(&asked.project);
        let main = main_of(self.here.outside, &folder, Some(&self.repository))?;
        let mut questions = self.questions(&answers, main.as_ref())?;
        round.questions = still_open(questions.clone(), &answers, &Doubts::new());
        let named = questions.last().map(|last| answered(&answers, &last.name));
        let named = named.filter(|_| round.questions.is_empty());
        let Some(branch) = named.and_then(BranchName::new) else {
            return Ok(false);
        };
        match self.get_onto(&branch, main.as_ref()) {
            Ok(line) => round.saved.extend(line),
            // git has something against that name, so it's asked again with git's words
            Err(Blocked::Git(error)) => {
                let last = questions.pop();
                let again = last.map(|last| last.asked_again(&error.to_string()));
                round.questions.extend(again);
                return Ok(false);
            }
            Err(why) => return Err(why.refusal(NOT_SWITCHED)),
        }
        let line = format!("Saved Branch: {branch}");
        self.save(branch)?;
        round.saved.push(line);
        Ok(true)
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

/// Get onto the epic's branch before anyone reads its code. False means there's a question first.
pub fn onto_epic(here: &Here, asked: &Asked, epic: &Epic, round: &mut Round) -> Outcome<bool> {
    // a panel is open already, so nothing switches under it
    if asked.is_busy {
        return Ok(true);
    }
    let Some(own) = EpicBranch::new(here, &asked.project, epic)? else {
        return Ok(true);
    };
    match own.find()? {
        Some(branch) => {
            round.saved.extend(own.go_back_to(branch)?);
            Ok(true)
        }
        None => own.choose(asked, round),
    }
}
