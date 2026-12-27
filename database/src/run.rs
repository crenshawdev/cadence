//! What a ready item goes through to get built. What's saved says which step is next, so a run can be cut off anywhere.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::{
    agents, branch,
    database::{self, Choice, Thing, Unsettled},
    edit::go_through,
    review,
    round::{Asked, Here, Outcome, Question, Round, open_one, rows},
};

enum Step {
    Split(String),
    Plan(bool),
    Look(Vec<&'static str>, usize),
    Conclude,
    Rule(Vec<Choice>),
    SaveTasks,
    Build,
    Stuck(String),
    Done,
}

/// What git says about the item's branch, in every repository that has it.
struct Standing {
    uncommitted: bool,
    heads: BTreeMap<String, String>,
}

/// Pick up a ready item. A pick starts again whoever didn't hand in.
pub fn picked(here: &Here, asked: &Asked, item: &Value) -> Outcome<Round> {
    let id = item["id"].to_string();
    if asked.is_pick && item["is_started"] == true {
        here.settle(&id, |_, _, state| {
            state.started.clear();
            Ok(())
        })?;
    }
    Ok(Round {
        title: format!("Item {id}"),
        is_done: false,
        needs_claude: true,
        ..Round::done()
    })
}

/// Take the item as far as it goes before an agent or you have to do something.
/// Gives the reason back when the story has to be split first.
pub fn go(here: &Here, asked: &Asked, id: &str, round: &mut Round) -> Outcome<Option<String>> {
    loop {
        let looked = here.look()?;
        let item = open_one(rows(&looked, "items"), id, "item")?;
        let state = database::unsettled(item)?;
        if !state.started.is_empty() && !asked.is_pick {
            let waiting = state.started.join(", ");
            round.saved.push(format!("Waiting for {waiting}."));
            round.told.insert("waiting".into(), state.started.into());
            return Ok(None);
        }
        if !state.notes.is_empty() {
            round.saved.extend(state.notes.clone());
            here.settle(id, |_, _, state| {
                state.notes.clear();
                Ok(())
            })?;
        }
        // with tasks to build, the branch comes before anything is read off git
        let mut standing = None;
        if !rows(item, "tasks").is_empty() {
            if !branch::onto_item(here, asked, &looked, item, round)? {
                return Ok(None);
            }
            let folder = here.project_folder(&looked);
            let state = database::unsettled(item)?;
            if state.branches.is_empty() {
                // the branch was just made
                continue;
            }
            let repos: Vec<String> = state.branches.into_keys().collect();
            standing = Some(Standing {
                uncommitted: !branch::uncommitted(&folder, &repos).is_empty(),
                heads: branch::heads(&folder, &repos),
            });
        }
        match step(item, &looked["settings"], state, standing) {
            Step::Split(why) => return Ok(Some(why)),
            Step::Plan(is_new) => {
                let what = if is_new {
                    "Planning"
                } else {
                    "Changing the plan of"
                };
                let line = format!("{what} item {id}.");
                start(here, asked, &looked, item, &[review::PLANNER], line, round)?;
                return Ok(None);
            }
            Step::Look(roles, findings) => {
                let line = match findings {
                    0 => format!("Looking over the plan of item {id}."),
                    1 => "Trying to prove 1 finding wrong.".to_owned(),
                    many => format!("Trying to prove {many} findings wrong."),
                };
                start(here, asked, &looked, item, &roles, line, round)?;
                return Ok(None);
            }
            Step::Conclude => conclude_plan(here, id)?,
            Step::Rule(choices) => {
                if !rule(here, asked, id, &choices, round)? {
                    return Ok(None);
                }
            }
            Step::SaveTasks => save_tasks(here, id, round)?,
            Step::Build => {
                build(here, asked, &looked, item, round)?;
                return Ok(None);
            }
            Step::Stuck(what) => {
                round.saved.push(format!("The builder is stuck: {what}"));
                return Ok(None);
            }
            Step::Done => {
                round.is_done = true;
                round.needs_claude = false;
                return Ok(None);
            }
        }
    }
}

fn step(item: &Value, settings: &Value, state: Unsettled, standing: Option<Standing>) -> Step {
    if let Some(stuck) = state.stuck {
        return Step::Stuck(stuck.what);
    }
    let tasks = rows(item, "tasks");
    if let Some(standing) = standing {
        let is_open = tasks.iter().any(|task| task["state"] == "open");
        if is_open || standing.uncommitted || state.suite != standing.heads {
            return Step::Build;
        }
        return Step::Done;
    }
    let Some(plan) = state.plan else {
        return match state.too_big {
            Some(why) if !state.is_whole => Step::Split(why),
            _ => Step::Plan(true),
        };
    };
    if plan.is_revising {
        return Step::Plan(false);
    }
    if !plan.is_checked {
        let roles = review::waiting(&state.look, settings);
        if roles.is_empty() {
            return Step::Conclude;
        }
        let is_judging = roles
            .iter()
            .any(|role| review::is_judging(&state.look, role));
        let findings = if is_judging {
            state.look.found.len()
        } else {
            0
        };
        return Step::Look(roles, findings);
    }
    let open: Vec<Choice> = plan
        .choices
        .into_iter()
        .filter(|choice| choice.ruling.is_none())
        .collect();
    if open.is_empty() {
        Step::SaveTasks
    } else {
        Step::Rule(open)
    }
}

/// Get onto the branch the agents read, then have Claude start them.
fn start(
    here: &Here,
    asked: &Asked,
    looked: &Value,
    item: &Value,
    roles: &[&str],
    line: String,
    round: &mut Round,
) -> Outcome<()> {
    if !branch::onto_item(here, asked, looked, item, round)? {
        return Ok(());
    }
    let id = item["id"].to_string();
    agents::start(here, looked, roles, &id, round)?;
    here.settle(&id, |_, _, state| {
        state.started = roles.iter().map(|&role| role.to_owned()).collect();
        Ok(())
    })?;
    round.saved.push(line);
    Ok(())
}

/// Start the builder. What a cut-off build left uncommitted, it commits before anything else.
fn build(
    here: &Here,
    asked: &Asked,
    looked: &Value,
    item: &Value,
    round: &mut Round,
) -> Outcome<()> {
    let id = item["id"].to_string();
    let folder = here.project_folder(looked);
    let state = database::unsettled(item)?;
    let repos: Vec<String> = state.branches.into_keys().collect();
    let is_committing = !branch::uncommitted(&folder, &repos).is_empty();
    here.settle(&id, |_, _, state| {
        state.is_committing = is_committing;
        Ok(())
    })?;
    let tasks = rows(item, "tasks");
    let done = tasks.iter().filter(|task| task["state"] != "open").count();
    let line = if is_committing {
        format!("Committing what was left of item {id}.")
    } else if done < tasks.len() {
        let all = tasks.len();
        format!("Building item {id}: {done} of {all} tasks are done.")
    } else {
        format!("Running the test suite for item {id}.")
    };
    start(here, asked, looked, item, &[review::BUILDER], line, round)
}

const LEAVE_IT: &str = "Leave it as it is";

/// What the first look finds goes to the planner without asking you. Later ones are asked beside the choices.
fn conclude_plan(here: &Here, id: &str) -> Outcome<()> {
    here.settle(id, |_, _, state| {
        let is_first = state.look.count == 0;
        let (things, added) = review::conclude(&mut state.look);
        let plan = state.plan.as_mut().ok_or("the plan is gone")?;
        plan.is_checked = true;
        if is_first {
            plan.is_revising = !things.is_empty() || !added.is_empty();
            plan.fix = things;
            plan.add = added;
            return Ok(());
        }
        let wrong = things.into_iter().map(|thing| Choice {
            question: thing.what,
            pick: Some(thing.would),
            others: vec![LEAVE_IT.to_owned()],
            why: "The plan checker still finds this after the plan was changed.".to_owned(),
            downside: thing.downside,
            is_finding: true,
            ..Choice::default()
        });
        for choice in wrong.chain(added) {
            if !plan
                .choices
                .iter()
                .any(|one| one.question == choice.question)
            {
                plan.choices.push(choice);
            }
        }
        Ok(())
    })
}

/// The pick comes first, so it's the one recommended.
fn choice_question(at: usize, choice: &Choice) -> Question {
    let name = format!("Choice {at}");
    let question = Question {
        title: Some(choice.question.clone()),
        reasons: Some(choice.why.clone()).filter(|why| !why.is_empty()),
        ..Question::new(name, &choice.question)
    };
    match &choice.pick {
        Some(pick) => Question {
            choices: Some([pick].into_iter().chain(&choice.others).cloned().collect()),
            downside: Some(choice.downside.clone()),
            ..question
        },
        None => Question {
            required: true,
            ..question
        },
    }
}

/// Ask what has no ruling yet. False means there's still a question to answer.
fn rule(
    here: &Here,
    asked: &Asked,
    id: &str,
    choices: &[Choice],
    round: &mut Round,
) -> Outcome<bool> {
    let questions: Vec<Question> = (1..)
        .zip(choices)
        .map(|(at, choice)| choice_question(at, choice))
        .collect();
    let gone = go_through(asked, &json!([id, questions]), questions);
    if !gone.open.is_empty() {
        round.questions = gone.open;
        round.told.insert("hash".into(), gone.seen.into());
        round.unsaved = Some(format!(
            "no ruling was saved, and /cad-next {id} asks again"
        ));
        return Ok(false);
    }
    here.settle(id, |_, _, state| {
        let plan = state.plan.as_mut().ok_or("the plan is gone")?;
        for (choice, answer) in choices.iter().zip(gone.answers) {
            let answer = answer.unwrap_or_default();
            let is_it = |one: &Choice| one.question == choice.question;
            if !choice.is_finding {
                plan.is_revising |= choice.pick.as_ref() != Some(&answer);
                if let Some(found) = plan.choices.iter_mut().find(|one| is_it(one)) {
                    found.ruling = Some(answer);
                }
                continue;
            }
            plan.choices.retain(|one| !is_it(one));
            if answer == LEAVE_IT {
                state.kept.push(choice.question.clone());
            } else {
                plan.is_revising = true;
                plan.fix.push(Thing {
                    what: choice.question.clone(),
                    would: answer,
                    downside: choice.downside.clone(),
                });
            }
        }
        Ok(())
    })?;
    Ok(true)
}

/// Each ruling goes under the task it belongs to, so the builder reads them together.
fn save_tasks(here: &Here, id: &str, round: &mut Round) -> Outcome<()> {
    let count = here.settle(id, |transaction, item, state| {
        let plan = state.plan.take().ok_or("the plan is gone")?;
        let texts: Vec<String> = (1..)
            .zip(&plan.tasks)
            .map(|(at, task)| {
                let rulings: String = plan
                    .choices
                    .iter()
                    .filter(|choice| choice.task == at)
                    .filter_map(|choice| {
                        let ruling = choice.ruling.as_ref()?;
                        Some(format!("\n- {} {ruling}", choice.question))
                    })
                    .collect();
                if rulings.is_empty() {
                    task.clone()
                } else {
                    format!("{task}\n\nRulings:{rulings}")
                }
            })
            .collect();
        let number = item["id"].as_i64().unwrap_or_default();
        database::add_tasks(transaction, number, &texts)?;
        Ok(texts.len())
    })?;
    let tasks = if count == 1 { "task" } else { "tasks" };
    round
        .saved
        .push(format!("Saved {count} {tasks} for item {id}."));
    Ok(())
}
