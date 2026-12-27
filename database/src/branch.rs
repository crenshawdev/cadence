//! Getting onto a branch, and making one.

use std::{path::Path, rc::Rc};

use serde_json::{Value, json};

use crate::{
    database,
    list::one_line,
    project,
    round::{
        Asked, Doubts, Here, NEW_ONE, Outcome, Question, Refusal, Round, answered, choices,
        its_epic, still_open,
    },
};

/// Get onto the item's branch before anyone reads its code. False means there's a question first.
pub fn onto_item(
    here: &Here,
    asked: &Asked,
    looked: &Value,
    item: &Value,
    round: &mut Round,
) -> Outcome<bool> {
    onto_epic(here, asked, its_epic(looked, item), round)
}

/// Get onto the epic's branch before anyone reads its code.
pub fn onto_epic(here: &Here, asked: &Asked, epic: &Value, round: &mut Round) -> Outcome<bool> {
    if asked.is_busy {
        return Ok(true);
    }
    let folder = here.project_folder(&asked.looked);
    let head = |args: &[&str]| project::said(project::git(&folder, args));
    // nothing to switch without a repository, or before its first commit
    if head(&["rev-parse", "--verify", "--quiet", "HEAD"]).is_none() {
        return Ok(true);
    }
    // empty when you're on no branch
    let current = head(&["branch", "--show-current"]).unwrap_or_default();
    let saved = epic["branch"].as_str();
    if let Some(name) = saved.filter(|name| project::has_branch(&folder, name)) {
        if name != current {
            let line = switch(&folder, name, &current).map_err(|said| {
                let detail = format!(
                    "Cadence couldn't switch to {name}, the branch for {}. Git said:\n{said}",
                    named(epic)
                );
                Refusal::new("git-refused", detail, "Sort that out, then pick it again.")
            })?;
            round.saved.push(line);
        }
        return Ok(true);
    }

    let gone = saved.map(|name| format!("The epic's branch, {name}, is gone."));
    let gone = gone.unwrap_or_default();
    let answers = asked.given.clone().unwrap_or_default();
    let offered =
        Some(current.as_str()).filter(|name| !name.is_empty() && !project::RELEASED.contains(name));
    let is_new = offered.is_none() || answered(&answers, "Branch") == NEW_ONE;
    let existing = offered.map(|current| branch_question(&folder, current, &gone));
    let new = is_new.then(|| new_branch_question(epic, &current, &gone));
    let questions: Vec<Question> = existing.iter().chain(&new).cloned().collect();
    let open = still_open(questions, &answers, &Doubts::new());
    if !open.is_empty() {
        round.questions = open;
        return Ok(false);
    }

    let Some(question) = new.or(existing) else {
        return Ok(true);
    };
    let name = answered(&answers, &question.name);
    let switched = if name == current {
        Ok(None)
    } else if project::has_branch(&folder, name) {
        switch(&folder, name, &current).map(Some)
    } else {
        make_branch(&folder, name, &current).map(Some)
    };
    match switched {
        Ok(line) => round.saved.extend(line),
        Err(said) => {
            round.questions = vec![question.asked_again(&said)];
            return Ok(false);
        }
    }
    let change = json!({"kind": "epic", "id": epic["id"], "fields": {"branch": name}, "was": {}});
    here.change(database::edit, change)?;
    round.saved.push(format!("Saved Branch: {name}"));
    Ok(true)
}

fn branch_question(folder: &Path, current: &str, gone: &str) -> Question {
    let folder = folder.to_path_buf();
    let why_not = move |answer: &str| {
        let is_other = answer != NEW_ONE;
        is_other
            .then(|| project::why_not_branch(&folder, answer))
            .flatten()
    };
    let reasons = format!(
        "You're on {current} now. Finished items collect there until the release, and Cadence switches to it for this epic from now on."
    );
    Question {
        choices: choices(&[current, NEW_ONE]),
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

fn new_branch_question(epic: &Value, current: &str, gone: &str) -> Question {
    let mut ask = format!("What should the branch for {}, be called?", named(epic));
    // only true while you're standing on a released one
    if project::RELEASED.contains(&current) {
        ask = format!(
            "You're on {current}, and new work stays off {current} until it's released. {ask}"
        );
    }
    Question {
        required: true,
        reasons: (!gone.is_empty()).then(|| gone.to_owned()),
        why_not: Some(Rc::new(project::why_released)),
        ..Question::new("New branch", ask)
    }
}

/// git switch that won't write over an ignored file. What git said comes back either way.
fn git_switch(folder: &Path, args: &[&str]) -> Result<String, String> {
    let args = [&["switch", "--no-overwrite-ignore"], args].concat();
    let run = project::git(folder, &args).ok_or("git didn't run")?;
    let said = String::from_utf8_lossy(&run.stderr).trim().to_owned();
    if run.status.success() {
        Ok(said)
    } else {
        // git's hints are for somebody typing git, which you aren't
        let kept = said.lines().filter(|line| !line.starts_with("hint:"));
        Err(kept.collect::<Vec<_>>().join("\n"))
    }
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
fn make_branch(folder: &Path, name: &str, current: &str) -> Result<String, String> {
    let main = project::RELEASED
        .into_iter()
        .filter(|_| !current.is_empty())
        .find(|main| project::has_local_branch(folder, main));
    let from = match main {
        Some(main) => main.to_owned(),
        None => project::said(project::git(folder, &["rev-parse", "--short", "HEAD"]))
            .unwrap_or_default(),
    };
    // the whole ref, so a tag called main can't get in the way
    let base = main.map(|main| format!("refs/heads/{main}"));
    let mut args = vec!["--no-track", "-c", name];
    args.extend(base.as_deref());
    git_switch(folder, &args)?;
    Ok(format!("Made {name} from {from} and switched to it"))
}
