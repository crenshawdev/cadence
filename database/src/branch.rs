//! Getting onto a branch, making one, and what git says about the repositories inside the project.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
};

use serde_json::{Value, json};

use crate::{
    database::{self, unsettled},
    list::{is_carried_on, one_line},
    project,
    round::{
        Asked, Doubts, Here, NEW_ONE, Outcome, Outside, Question, Refusal, Round, answered,
        choices, its_epic, rows, still_open,
    },
    setup,
};

const NOT_SWITCHED: &str = "nothing was switched";

/// Why nothing can be built here.
pub const NO_REPOSITORY: &str =
    "There's no git repository with a commit here, so nothing can be built";

/// The repositories of a project, each by its folder under the project's, which is "" for the project itself.
/// Inside it, it's the ones the project ignores. One without a commit is left alone.
pub fn repositories(project: &Path) -> Vec<String> {
    let listed = said(
        project,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ],
    );
    let inside = listed.lines().filter_map(|line| line.strip_suffix('/'));
    let inside = inside.filter(|folder| project.join(folder).join(".git").exists());
    [""].into_iter()
        .chain(inside)
        .filter(|repo| has_commit(&project.join(repo)))
        .map(str::to_owned)
        .collect()
}

/// What git printed, or nothing when it failed.
fn said(folder: &Path, args: &[&str]) -> String {
    project::said(project::git(folder, args)).unwrap_or_default()
}

fn has_commit(folder: &Path) -> bool {
    project::said(project::git(
        folder,
        &["rev-parse", "--verify", "--quiet", "HEAD"],
    ))
    .is_some()
}

/// The branch a folder is on, which is empty when it's on none.
pub fn current(folder: &Path) -> String {
    said(folder, &["branch", "--show-current"])
}

/// Which branch is main in one of the project's repositories. The setting is the project's own,
/// so a repository inside it goes by its own remote.
pub fn main_of(outside: &Outside, project: &Path, repo: &str) -> Option<String> {
    let setting = repo.is_empty();
    let setting = setting.then(|| setup::setting(outside, project, "git.base_branch"));
    project::main_branch(&project.join(repo), setting.flatten())
}

/// The commit each repository is at.
pub fn heads(project: &Path, repos: &[String]) -> BTreeMap<String, String> {
    let head = |repo: &String| {
        (
            repo.clone(),
            said(&project.join(repo), &["rev-parse", "HEAD"]),
        )
    };
    repos.iter().map(head).collect()
}

/// The files one git command lists in each repository, named from the project's folder.
fn files(project: &Path, repos: &[String], args: &[&str]) -> Vec<String> {
    let in_one = |repo: &String| {
        let listed = said(&project.join(repo), args);
        let files = listed.split('\0').filter(|file| !file.is_empty());
        let named = files.map(|file| {
            if repo.is_empty() {
                file.to_owned()
            } else {
                format!("{repo}/{file}")
            }
        });
        named.collect::<Vec<_>>()
    };
    repos.iter().flat_map(in_one).collect()
}

/// The repositories with a merge that stopped and is still open.
pub fn merging(project: &Path, repos: &[String]) -> Vec<String> {
    let is_open = |repo: &&String| {
        let args = ["rev-parse", "--verify", "--quiet", "MERGE_HEAD"];
        !said(&project.join(repo), &args).is_empty()
    };
    repos.iter().filter(is_open).cloned().collect()
}

/// The files a stopped merge left for someone to settle.
pub fn clashing(project: &Path, repo: &str) -> Vec<String> {
    let args = ["diff", "--name-only", "--diff-filter=U", "-z"];
    files(project, &[repo.to_owned()], &args)
}

/// Merge in what the branch each repository merges back into has gained. A clash is left open for the
/// builder. Git's words come back when it won't even start.
pub fn bring_in(
    project: &Path,
    branches: &BTreeMap<String, String>,
    name: &str,
) -> Result<(), String> {
    for (repo, back) in branches {
        let folder = project.join(repo);
        if has_nothing(&folder, name, back) {
            continue;
        }
        let args = ["merge", "--no-edit", "--no-overwrite-ignore", back];
        if let Err(words) = git_says(&folder, &args)
            && merging(project, std::slice::from_ref(repo)).is_empty()
        {
            return Err(words);
        }
    }
    Ok(())
}

/// The changes nobody committed, in the files git tracks.
pub fn uncommitted(project: &Path, repos: &[String]) -> Vec<String> {
    files(project, repos, &["diff", "--name-only", "-z", "HEAD"])
}

/// The files git doesn't track and doesn't ignore.
pub fn untracked(project: &Path, repos: &[String]) -> BTreeSet<String> {
    let args = ["ls-files", "--others", "--exclude-standard", "-z"];
    files(project, repos, &args).into_iter().collect()
}

/// Everything a branch changed since it left another.
pub fn diff(folder: &Path, back: &str, name: &str) -> String {
    said(folder, &["diff", &format!("{back}...{name}")])
}

/// Whether a branch has no commit of its own beside another.
pub fn has_nothing(folder: &Path, back: &str, name: &str) -> bool {
    said(folder, &["rev-list", "--count", &format!("{back}..{name}")]) == "0"
}

/// Merge the item's branch back in every repository that has it, or in none of them. The ones inside the
/// project go first. A refusal gives back git's words, with everything on the item's branch again.
pub fn merge_back(
    project: &Path,
    branches: &BTreeMap<String, String>,
    name: &str,
    message: &str,
) -> Result<(), String> {
    let mut repos: Vec<(&String, &String)> = branches.iter().collect();
    repos.sort_by_key(|(repo, _)| repo.is_empty());
    let mut merged: Vec<(PathBuf, &String, String)> = Vec::new();
    // the whole ref, so a tag of the same name can't be merged in its place
    let merged_in = format!("refs/heads/{name}");
    for (repo, back) in repos {
        let folder = project.join(repo);
        let before = said(&folder, &["rev-parse", &format!("refs/heads/{back}")]);
        let args = [
            "merge",
            "--no-ff",
            "--no-overwrite-ignore",
            "-m",
            message,
            &merged_in,
        ];
        let done = git_switch(&folder, &[back]).and_then(|_| git_says(&folder, &args));
        if let Err(words) = done {
            // there's nothing to abort when git refused before it began
            let _ = git_says(&folder, &["merge", "--abort"]);
            switch_back(&folder, name)?;
            for (folder, back, before) in merged {
                switch_back(&folder, name)?;
                let back = format!("refs/heads/{back}");
                git_says(&folder, &["update-ref", &back, &before])?;
            }
            return Err(words);
        }
        merged.push((folder, back, before));
    }
    Ok(())
}

/// The newest tag on main, when it has one.
pub fn last_tag(folder: &Path, main: &str) -> Option<String> {
    let main = format!("refs/heads/{main}");
    project::said(project::git(
        folder,
        &["describe", "--tags", "--abbrev=0", &main],
    ))
}

/// Tag main with a version, keeping every line of the message.
pub fn tag(folder: &Path, main: &str, version: &str, message: &str) -> Result<(), String> {
    let main = format!("refs/heads/{main}");
    let args = [
        "tag",
        "-a",
        "--cleanup=whitespace",
        "-m",
        message,
        version,
        &main,
    ];
    git_says(folder, &args).map(drop)
}

/// Switch back while undoing. A hook can fail a switch that has happened, so where you end up counts.
pub fn switch_back(folder: &Path, name: &str) -> Result<(), String> {
    let said = git_switch(folder, &[name]);
    if current(folder) == name {
        return Ok(());
    }
    said.map(drop)
}

/// Delete the item's branch once it's merged, which git only does when it is.
pub fn delete_merged(project: &Path, branches: &BTreeMap<String, String>, name: &str) {
    for repo in branches.keys() {
        // one that's still there does no harm
        let _ = git_says(&project.join(repo), &["branch", "-q", "-d", name]);
    }
}

/// The repositories that aren't on this branch.
pub fn off(project: &Path, repos: &[String], name: &str) -> Vec<String> {
    let is_off = |repo: &&String| current(&project.join(repo)) != name;
    repos.iter().filter(is_off).cloned().collect()
}

/// A build needs a repository with a commit.
fn check_repository(repos: &[String]) -> Result<(), Refusal> {
    if repos.iter().any(String::is_empty) {
        return Ok(());
    }
    let hint = "make one and commit what's there, then pick it again";
    Err(Refusal::new("no-repository", NO_REPOSITORY, hint))
}

/// Whether one of these repositories has the branch.
pub fn is_taken(project: &Path, repos: &[String], name: &str) -> bool {
    repos
        .iter()
        .any(|repo| project::has_local_branch(&project.join(repo), name))
}

/// What git has to say before a pick starts anything. `item` is the picked one, when it's an item.
pub fn check_pick(project: &Path, looked: &Value, item: Option<&Value>) -> Result<(), Refusal> {
    let repos = repositories(project);
    let name = item.map(item_branch);
    // on the item's own branch, what's uncommitted is the builder's
    if name.as_ref().is_none_or(|name| current(project) != *name) {
        // so is a merge it stopped on in a repository that's still on its branch
        let open = merging(project, &repos);
        let is_own =
            |repo: &&String| open.contains(repo) && Some(current(&project.join(repo))) == name;
        let others = repos.iter().filter(|repo| !is_own(repo));
        let others: Vec<String> = others.cloned().collect();
        check_clean(looked, project, &others, "nothing was started")?;
    }
    let Some((item, name)) = item.zip(name) else {
        return Ok(());
    };
    if item["is_ready"] == true && item["type"] != "spike" {
        check_repository(&repos)?;
    }
    if item["is_started"] != true && is_taken(project, &repos, &name) {
        let detail = format!(
            "{name} exists already, and item {} was never started",
            item["id"]
        );
        let hint = "rename or delete that branch, then pick it again";
        return Err(Refusal::new("branch-taken", detail, hint));
    }
    Ok(())
}

/// A merge that stopped can't be committed or stashed away, so it gets advice of its own.
fn check_no_merge(
    looked: &Value,
    project: &Path,
    repos: &[String],
    so: &str,
) -> Result<(), Refusal> {
    let Some(repo) = merging(project, repos).into_iter().next() else {
        return Ok(());
    };
    let on = current(&project.join(&repo));
    let item = rows(looked, "items")
        .iter()
        .find(|item| item_branch(item) == on);
    let whose = item.map_or_else(
        || "There's".to_owned(),
        |item| format!("Item {} has", item["id"]),
    );
    let place = if repo.is_empty() {
        "the project".to_owned()
    } else {
        format!("{repo}/")
    };
    let goes_on = item.filter(|item| is_carried_on(item));
    let goes_on = goes_on.map_or_else(String::new, |item| {
        format!("/cad-next {} goes on with it. ", item["id"])
    });
    let hint = format!(
        "{goes_on}git merge --abort there undoes it and throws away changes in the files that clash."
    );
    let detail = format!("{whose} a merge open in {place}, so {so}.");
    // it stops things the way uncommitted changes do, after things may have been saved
    Err(Refusal::new("uncommitted", detail, &hint))
}

/// Nothing happens while one of these repositories has changes nobody committed. `so` says what didn't.
fn check_clean(looked: &Value, project: &Path, repos: &[String], so: &str) -> Result<(), Refusal> {
    check_no_merge(looked, project, repos, so)?;
    let changed = uncommitted(project, repos);
    if changed.is_empty() {
        return Ok(());
    }
    let detail = format!(
        "There are uncommitted changes, so {so}:\n{}",
        changed.join("\n")
    );
    Err(Refusal::new(
        "uncommitted",
        detail,
        "commit or stash them, then pick it again",
    ))
}

pub fn git_refused(what: &str, said: &str) -> Refusal {
    let detail = format!("Cadence couldn't {what}. Git said:\n{said}");
    Refusal::new("git-refused", detail, "Sort that out, then pick it again.")
}

/// The branch an item is built on.
pub fn item_branch(item: &Value) -> String {
    format!("cadence/{}", item["id"])
}

/// Get onto the branch an item's code is read on: its own once it has one, its epic's until then. It gets
/// its own when its tasks are saved. False means there's a question first.
pub fn onto_item(
    here: &Here,
    asked: &Asked,
    looked: &Value,
    item: &Value,
    round: &mut Round,
) -> Outcome<bool> {
    if asked.is_busy {
        return Ok(true);
    }
    let epic = its_epic(looked, item);
    let folder = here.project_folder(looked);
    let state = unsettled(item)?;
    if state.branches.is_empty() {
        if !onto_epic(here, asked, epic, round)? {
            return Ok(false);
        }
        if !rows(item, "tasks").is_empty() {
            make_item_branch(here, &folder, item, round)?;
        }
        return Ok(true);
    }
    let name = item_branch(item);
    let Some(target) = epic_branch(here, asked, epic, Some(&name), round)? else {
        return Ok(false);
    };
    let repos: Vec<String> = state.branches.keys().cloned().collect();
    // it goes back into the branch of the epic it's in now
    let mut branches = state.branches.clone();
    for (repo, back) in &mut branches {
        if repo.is_empty() || project::has_local_branch(&folder.join(repo), &target) {
            back.clone_from(&target);
        }
    }
    if branches != state.branches {
        here.settle(&item["id"].to_string(), |_, _, state| {
            state.branches = branches;
            Ok(())
        })?;
    }
    let off = off(&folder, &repos, &name);
    check_clean(looked, &folder, &off, NOT_SWITCHED)?;
    for repo in &off {
        git_switch(&folder.join(repo), &[&name])
            .map_err(|said| git_refused(&format!("switch to {name}"), &said))?;
    }
    if !off.is_empty() {
        round.saved.push(format!("Switched to {name}"));
    }
    Ok(true)
}

/// Make the item's branch off its epic's, in the project and in every repository inside it, and switch to it.
fn make_item_branch(here: &Here, project: &Path, item: &Value, round: &mut Round) -> Outcome<()> {
    let repos = repositories(project);
    check_repository(&repos)?;
    // it may have just been asked for, so it's read again
    let looked = here.look()?;
    let target = its_epic(&looked, item)["branch"].as_str();
    let target = target.map_or_else(|| current(project), str::to_owned);
    let name = item_branch(item);
    check_clean(&looked, project, &repos, NOT_SWITCHED)?;
    let mut branches = BTreeMap::new();
    let mut tried = Vec::new();
    for repo in &repos {
        let folder = project.join(repo);
        let before = Before::of(&folder, [&target, &name]);
        let back = branch_off(here.outside, project, repo, &target, &name);
        tried.push((folder, before));
        match back {
            Ok(back) => branches.insert(repo.clone(), back),
            // all of them or none, so the next pick just tries again
            Err(said) => {
                tried
                    .iter()
                    .rev()
                    .for_each(|(folder, before)| before.put_back(folder));
                return Err(git_refused(&format!("make {name}"), &said).into());
            }
        };
    }
    let new = untracked(project, &repos);
    here.settle(&item["id"].to_string(), |_, _, state| {
        state.branches = branches;
        state.untracked = new;
        Ok(())
    })?;
    round.saved.push(format!("Made {name} and switched to it"));
    Ok(())
}

/// Make the item's branch in one repository, and give the branch it came off.
fn branch_off(
    outside: &Outside,
    project: &Path,
    repo: &str,
    target: &str,
    name: &str,
) -> Result<String, String> {
    let folder = &project.join(repo);
    let now = current(folder);
    // one inside the project without a branch of that name keeps the one it's on, unless that's released
    let is_own = !repo.is_empty() && !project::has_branch(folder, target);
    let is_released = || project::is_released(main_of(outside, project, repo).as_deref(), &now);
    let back = if is_own && !now.is_empty() && !is_released() {
        now.clone()
    } else {
        if is_own {
            let made = project::git(folder, &["branch", target]);
            if made.is_none_or(|run| !run.status.success()) {
                return Err(format!("{repo} has no branch {target}"));
            }
        }
        target.to_owned()
    };
    if now != back {
        git_switch(folder, &[&back])?;
    }
    git_switch(folder, &["--no-track", "-c", name])?;
    Ok(back)
}

/// How a repository stood before its branch was made.
struct Before {
    /// What switches back to where it was.
    at: Vec<String>,
    /// The branches it didn't have yet.
    missing: Vec<String>,
}

impl Before {
    fn of(folder: &Path, names: [&str; 2]) -> Self {
        let at = match current(folder) {
            on if on.is_empty() => {
                vec!["--detach".to_owned(), said(folder, &["rev-parse", "HEAD"])]
            }
            on => vec![on],
        };
        let missing = names
            .into_iter()
            .filter(|name| !project::has_local_branch(folder, name))
            .map(str::to_owned)
            .collect();
        Self { at, missing }
    }

    /// Git may refuse here too: a hook that fails still switches, and a branch that was never made is gone already.
    fn put_back(&self, folder: &Path) {
        let at: Vec<&str> = self.at.iter().map(String::as_str).collect();
        let _ = git_switch(folder, &at);
        for name in &self.missing {
            let _ = git_says(folder, &["branch", "-q", "-D", name]);
        }
    }
}

/// Get onto the epic's branch before anyone reads its code. False means there's a question first.
pub fn onto_epic(here: &Here, asked: &Asked, epic: &Value, round: &mut Round) -> Outcome<bool> {
    if asked.is_busy {
        return Ok(true);
    }
    let Some(target) = epic_branch(here, asked, epic, None, round)? else {
        return Ok(false);
    };
    leave_item_branches(here, &asked.looked, &target, round)?;
    Ok(true)
}

/// The unfinished item whose branch a repository stands on, and where that item goes back to there.
fn standing_on(looked: &Value, folder: &Path, repo: &str) -> Outcome<Option<(String, String)>> {
    let now = current(&folder.join(repo));
    let Some(item) = rows(looked, "items")
        .iter()
        .find(|item| item_branch(item) == now)
    else {
        return Ok(None);
    };
    let back = unsettled(item)?.branches.remove(repo);
    Ok(back.map(|back| (item["id"].to_string(), back)))
}

/// A repository inside the project can still stand on an unfinished item's branch. The next item isn't
/// read there and doesn't come off it: it goes to the epic's branch, or else to where that item goes back to.
fn leave_item_branches(
    here: &Here,
    looked: &Value,
    target: &str,
    round: &mut Round,
) -> Outcome<()> {
    let folder = here.project_folder(looked);
    let mut moves = Vec::new();
    for repo in repositories(&folder) {
        if repo.is_empty() {
            continue;
        }
        let Some((_, back)) = standing_on(looked, &folder, &repo)? else {
            continue;
        };
        let has_target = project::has_branch(&folder.join(&repo), target);
        moves.push((repo, if has_target { target.to_owned() } else { back }));
    }
    switch_each(looked, &folder, moves, NOT_SWITCHED, round)
}

/// Switch each repository to its branch, or none of them while one has changes nobody committed.
fn switch_each(
    looked: &Value,
    project: &Path,
    moves: Vec<(String, String)>,
    so: &str,
    round: &mut Round,
) -> Outcome<()> {
    let repos: Vec<String> = moves.iter().map(|(repo, _)| repo.clone()).collect();
    check_clean(looked, project, &repos, so)?;
    for (repo, to) in moves {
        let what = if repo.is_empty() {
            format!("to {to}")
        } else {
            format!("{repo} to {to}")
        };
        git_switch(&project.join(&repo), &[&to])
            .map_err(|said| git_refused(&format!("switch {what}"), &said))?;
        round.saved.push(format!("Switched {what}"));
    }
    Ok(())
}

/// Every repository on a dropped item's branch goes back to where the item came off there, so the next
/// one doesn't start from it.
pub fn leave_dropped(
    looked: &Value,
    project: &Path,
    item: &Value,
    round: &mut Round,
) -> Outcome<()> {
    let name = item_branch(item);
    let branches = unsettled(item)?.branches.into_iter();
    let moves = branches.filter(|(repo, _)| current(&project.join(repo)) == name);
    switch_each(
        looked,
        project,
        moves.collect(),
        "nothing was dropped",
        round,
    )
}

/// The branch an epic's work goes on, asked for once. You end up on it, unless an item's own branch is
/// given: then it's only settled. None means there's a question first.
fn epic_branch(
    here: &Here,
    asked: &Asked,
    epic: &Value,
    own: Option<&str>,
    round: &mut Round,
) -> Outcome<Option<String>> {
    let folder = here.project_folder(&asked.looked);
    // nothing to switch without a repository, or before its first commit
    if !has_commit(&folder) {
        return Ok(Some(String::new()));
    }
    // empty when you're on no branch
    let current = current(&folder);
    let is_switching = own.is_none();
    let saved = epic["branch"].as_str();
    if let Some(name) = saved.filter(|name| project::has_branch(&folder, name)) {
        if is_switching && name != current {
            check_clean(&asked.looked, &folder, &[String::new()], NOT_SWITCHED)?;
            let line = switch(&folder, name, &current).map_err(|said| {
                git_refused(
                    &format!("switch to {name}, the branch for {}", named(epic)),
                    &said,
                )
            })?;
            round.saved.push(line);
        }
        return Ok(Some(name.to_owned()));
    }

    let gone = saved.map(|name| format!("The epic's branch, {name}, is gone."));
    let gone = gone.unwrap_or_default();
    let answers = asked.given.clone().unwrap_or_default();
    // on an unfinished item's branch, it's where that one goes back to that's offered
    let item = standing_on(&asked.looked, &folder, "")?;
    let back = item.as_ref().map(|(_, back)| back.as_str());
    let back = back.filter(|name| project::has_local_branch(&folder, name));
    let on = if item.is_some() {
        back
    } else {
        Some(current.as_str())
    };
    let main = main_of(here.outside, &folder, "");
    let offered = on.filter(|&name| {
        !name.is_empty()
            && !project::is_released(main.as_deref(), name)
            && Some(current.as_str()) != own
    });
    let is_new = offered.is_none() || answered(&answers, "Branch") == NEW_ONE;
    let now = item.as_ref().map_or_else(
        || format!("You're on {current} now."),
        |(id, back)| {
            format!("You're on item {id}'s branch now, and that item goes back into {back}.")
        },
    );
    let existing = offered.map(|name| branch_question(&folder, main.clone(), name, &now, &gone));
    let new = is_new.then(|| new_branch_question(epic, main.clone(), &current, &gone));
    let questions: Vec<Question> = existing.iter().chain(&new).cloned().collect();
    let open = still_open(questions, &answers, &Doubts::new());
    if !open.is_empty() {
        round.questions = open;
        return Ok(None);
    }

    let Some(question) = new.or(existing) else {
        return Ok(Some(String::new()));
    };
    let name = answered(&answers, &question.name);
    let switched = if name == current || (!is_switching && project::has_branch(&folder, name)) {
        Ok(None)
    } else {
        // a new one that isn't switched to leaves your files alone
        if is_switching {
            check_clean(&asked.looked, &folder, &[String::new()], NOT_SWITCHED)?;
        }
        if project::has_branch(&folder, name) {
            switch(&folder, name, &current).map(Some)
        } else {
            let main = main.as_deref();
            make_branch(&folder, name, main, &current, back, is_switching).map(Some)
        }
    };
    match switched {
        Ok(line) => round.saved.extend(line),
        Err(said) => {
            round.questions = vec![question.asked_again(&said)];
            return Ok(None);
        }
    }
    let change = json!({"kind": "epic", "id": epic["id"], "fields": {"branch": name}, "was": {}});
    here.change(database::edit, change)?;
    round.saved.push(format!("Saved Branch: {name}"));
    Ok(Some(name.to_owned()))
}

fn branch_question(
    folder: &Path,
    main: Option<String>,
    offered: &str,
    now: &str,
    gone: &str,
) -> Question {
    let folder = folder.to_path_buf();
    let why_not = move |answer: &str| {
        let is_other = answer != NEW_ONE;
        is_other
            .then(|| project::why_not_branch(&folder, main.as_deref(), answer))
            .flatten()
    };
    let reasons = format!(
        "{now} Finished items collect there until the release, and Cadence switches to it for this epic from now on."
    );
    Question {
        choices: choices(&[offered, NEW_ONE]),
        reasons: Some(format!("{gone} {reasons}").trim_start().to_owned()),
        downside: Some("Whatever is on it goes out with the same release.".into()),
        why_not: Some(Rc::new(why_not)),
        ..Question::new("Branch", "Which branch does this epic's work go on?")
    }
}

/// The epic the way a sentence names it: epic 3, Reports.
fn named(epic: &Value) -> String {
    let title = epic["title"].as_str().unwrap_or_default();
    one_line(&format!("epic {}, {title}", epic["id"]))
}

fn new_branch_question(epic: &Value, main: Option<String>, current: &str, gone: &str) -> Question {
    let mut ask = format!("What should the branch for {}, be called?", named(epic));
    // only true while you're standing on a released one
    if project::is_released(main.as_deref(), current) {
        ask = format!(
            "You're on {current}, and new work stays off {current} until it's released. {ask}"
        );
    }
    Question {
        required: true,
        reasons: (!gone.is_empty()).then(|| gone.to_owned()),
        why_not: Some(Rc::new(move |answer| {
            project::why_released(main.as_deref(), answer)
        })),
        ..Question::new("New branch", ask)
    }
}

/// git switch that won't write over an ignored file. What git said comes back either way.
fn git_switch(folder: &Path, args: &[&str]) -> Result<String, String> {
    let args = [&["switch", "--no-overwrite-ignore"], args].concat();
    git_says(folder, &args)
}

/// Run git, and keep what it said on its error output, or everything when it failed.
fn git_says(folder: &Path, args: &[&str]) -> Result<String, String> {
    let run = project::git(folder, args).ok_or("git didn't run")?;
    let said = String::from_utf8_lossy(&run.stderr).trim().to_owned();
    if run.status.success() {
        return Ok(said);
    }
    let printed = String::from_utf8_lossy(&run.stdout);
    let all = printed.lines().chain(said.lines());
    // git's hints are for somebody typing git, which you aren't
    let kept = all.filter(|line| !line.starts_with("hint:"));
    Err(kept.collect::<Vec<_>>().join("\n"))
}

/// Switch to a branch that exists, and say so.
fn switch(folder: &Path, name: &str, current: &str) -> Result<String, String> {
    let said = git_switch(folder, &[name])?;
    // leaving no branch, git warns about the commits that stay behind
    Ok(if current.is_empty() {
        format!("Switched to {name}\n{said}")
    } else {
        format!("Switched to {name}")
    })
}

/// Make a branch off your main, or off where you are when you're on no branch or there's none.
/// `back` is where the item whose branch you're on goes back to, which is then where you are.
fn make_branch(
    folder: &Path,
    name: &str,
    main: Option<&str>,
    current: &str,
    back: Option<&str>,
    is_switching: bool,
) -> Result<String, String> {
    let main = main
        .filter(|_| !current.is_empty())
        .filter(|main| project::has_local_branch(folder, main));
    let start = main.or(back);
    let from = match start {
        Some(start) => start.to_owned(),
        None => project::said(project::git(folder, &["rev-parse", "--short", "HEAD"]))
            .unwrap_or_default(),
    };
    // the whole ref, so a tag called main can't get in the way
    let base = start.map(|start| format!("refs/heads/{start}"));
    if !is_switching {
        let args = [
            "branch",
            "--no-track",
            name,
            base.as_deref().unwrap_or("HEAD"),
        ];
        let run = project::git(folder, &args).filter(|run| run.status.success());
        return match run {
            Some(_) => Ok(format!("Made {name} from {from}")),
            None => Err(format!("git didn't make {name}")),
        };
    }
    let mut args = vec!["--no-track", "-c", name];
    args.extend(base.as_deref());
    git_switch(folder, &args)?;
    Ok(format!("Made {name} from {from} and switched to it"))
}
