//! What a ready item goes through to get built. What's saved says which step is next, so a run can be cut off anywhere.

use std::{collections::BTreeMap, fs};

use serde_json::{Value, json};

use crate::{
    agents, branch,
    database::{self, Choice, Look, Looked, Stuck, Thing, Unsettled},
    edit::go_through,
    list::{is_carried_on, one_line},
    review::{self, Answered, LEAVE_IT, Work},
    round::{Asked, Here, Outcome, Question, Refusal, Round, open_one, rows},
};

const STOP_HERE: &str = "Stop here";

enum Step {
    Split(String),
    Plan(bool),
    Look(Vec<&'static str>, usize),
    Conclude,
    ConcludeCode(Looked),
    Left(Vec<Thing>, u32),
    Rule(Vec<Choice>),
    SaveTasks,
    Build,
    Stuck(Stuck),
    Merge,
}

/// What git says about the item's branch, in every repository that has it.
struct Standing {
    uncommitted: bool,
    /// A merge stopped on a clash and is still open.
    merging: bool,
    heads: BTreeMap<String, String>,
}

/// Why something is still at work on this project, when something is. Another session only counts while
/// an item is started.
pub fn why_busy(here: &Here, asked: &Asked) -> Option<Refusal> {
    let refuse = |detail| {
        let hint = "wait for it to finish, then try again";
        Some(Refusal::new("busy", detail, hint))
    };
    if asked.agents_working {
        return refuse("A Cadence agent is still working in this session");
    }
    let is_started = |item: &Value| item["is_started"] == true;
    if !rows(&asked.looked, "items").iter().any(is_started) {
        return None;
    }
    let own = Some(asked.session.as_str()).filter(|session| !session.is_empty());
    let own = own.or(here.outside.session.as_deref()).unwrap_or_default();
    let project = here.project_folder(&asked.looked);
    let is_here = |folder: &str| {
        let folder = dunce::canonicalize(folder).unwrap_or_else(|_| folder.into());
        folder.starts_with(&project)
    };
    let is_at_work = |session: &Value| {
        // one without a pid is a job that's long gone
        session["pid"].is_number()
            && session["sessionId"] != own
            && session["status"] == "busy"
            && session["cwd"].as_str().is_some_and(is_here)
    };
    if (here.outside.sessions)()?.iter().any(is_at_work) {
        return refuse("Another Claude Code session is busy in this project");
    }
    None
}

/// Whether a pick may start anything. `item` is the picked one, when it's an item.
pub fn check_pick(here: &Here, asked: &Asked, item: Option<&Value>) -> Outcome<()> {
    if let Some(why) = why_busy(here, asked) {
        return Err(why.into());
    }
    let folder = here.project_folder(&asked.looked);
    branch::check_pick(&folder, &asked.looked, item)?;
    Ok(())
}

/// Mark a safe point for Headroom to clear at, with the command that carries on. True means the run ends here.
pub fn mark(here: &Here, next: &str, round: &mut Round) -> Outcome<bool> {
    let Some(file) = &here.outside.clear_point else {
        return Ok(false);
    };
    fs::write(file, json!({"next": next}).to_string())?;
    round.is_done = true;
    round.needs_claude = false;
    Ok(true)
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
            let name = branch::item_branch(item);
            let repos: Vec<String> = state.branches.keys().cloned().collect();
            let under_way = state.look.at;
            // what you've answered is saved before the merge, which may clash and take the question away
            let is_answering =
                asked.given.is_some() && (!state.left.is_empty() || state.stuck.is_some());
            // what the epic's branch gained comes in first, once nothing is left uncommitted
            if !is_answering
                && branch::uncommitted(&folder, &repos).is_empty()
                && branch::merging(&folder, &repos).is_empty()
            {
                branch::bring_in(&folder, &state.branches, &name)
                    .map_err(|words| branch::git_refused("merge the epic's branch in", &words))?;
            }
            let heads = branch::heads(&folder, &repos);
            // what was looked at before the commits changed doesn't count for them
            if under_way != heads {
                here.settle(id, |_, _, state| {
                    state.look = Look {
                        count: state.look.count,
                        at: heads,
                        ..Look::default()
                    };
                    Ok(())
                })?;
                continue;
            }
            standing = Some(Standing {
                uncommitted: !branch::uncommitted(&folder, &repos).is_empty(),
                merging: !branch::merging(&folder, &repos).is_empty(),
                heads,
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
                    0 if !rows(item, "tasks").is_empty() => {
                        format!("Reviewing and checking item {id}.")
                    }
                    0 => format!("Looking over the plan of item {id}."),
                    1 => "Trying to prove 1 finding wrong.".to_owned(),
                    many => format!("Trying to prove {many} findings wrong."),
                };
                start(here, asked, &looked, item, &roles, line, round)?;
                return Ok(None);
            }
            Step::Conclude => here.settle(id, |_, _, state| Ok(review::conclude_plan(state)?))?,
            Step::ConcludeCode(at) => here.settle(id, |_, _, state| {
                review::conclude_code(state, at);
                Ok(())
            })?,
            Step::Left(things, look) => {
                if !settle_left(here, asked, id, &things, look, round)? {
                    return Ok(None);
                }
            }
            Step::Rule(choices) => {
                if !rule(here, asked, id, &choices, round)? {
                    return Ok(None);
                }
            }
            Step::SaveTasks => {
                save_tasks(here, id, round)?;
                if mark(here, &format!("/cadence:cad-next {id}"), round)? {
                    return Ok(None);
                }
            }
            Step::Build => {
                build(here, asked, &looked, item, round)?;
                return Ok(None);
            }
            Step::Stuck(stuck) => {
                if !settle_stuck(here, asked, id, item, stuck, round)? {
                    return Ok(None);
                }
            }
            Step::Merge => {
                merge(here, &looked, item, round)?;
                return Ok(None);
            }
        }
    }
}

fn step(item: &Value, settings: &Value, state: Unsettled, standing: Option<Standing>) -> Step {
    if let Some(stuck) = state.stuck {
        return Step::Stuck(stuck);
    }
    if let Some(standing) = standing {
        return code_step(item, settings, state, standing);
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
        return look_step(&state.look, settings, Work::Plan, Step::Conclude);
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

/// Start who hasn't handed in for this look, or close it with `conclude`.
fn look_step(look: &Look, settings: &Value, work: Work, conclude: Step) -> Step {
    let roles = review::waiting(look, settings, work);
    if roles.is_empty() {
        return conclude;
    }
    let is_judging = roles.iter().any(|role| review::is_judging(look, role));
    let findings = if is_judging { look.found.len() } else { 0 };
    Step::Look(roles, findings)
}

/// What's next once the tasks are saved: what's left to you, the builder, or a look at what it built.
fn code_step(item: &Value, settings: &Value, state: Unsettled, standing: Standing) -> Step {
    if standing.merging {
        return Step::Build;
    }
    if !state.left.is_empty() {
        return Step::Left(state.left, state.look.count);
    }
    let is_unbuilt = database::is_unbuilt(item, &state);
    if is_unbuilt || standing.uncommitted || state.suite != standing.heads {
        return Step::Build;
    }
    let at = Looked {
        commits: standing.heads,
        criteria: review::criteria_of(item),
    };
    let is_unmet = rows(item, "acceptance_criteria")
        .iter()
        .any(|criterion| criterion["met"] != true);
    let is_under_way = !state.look.handed_in.is_empty();
    if !is_under_way && !state.is_fixed && !is_unmet && state.looked.as_ref() == Some(&at) {
        return Step::Merge;
    }
    let is_new = state
        .looked
        .is_none_or(|looked| looked.commits != at.commits);
    let had_finding = state
        .fix
        .iter()
        .any(|thing| thing.criterion.is_none() && !thing.is_test);
    let work = Work::Code {
        has_fixes: is_new || had_finding,
    };
    look_step(&state.look, settings, work, Step::ConcludeCode(at))
}

/// Do what you answered about each thing that's still wrong.
fn settle_left(
    here: &Here,
    asked: &Asked,
    id: &str,
    things: &[Thing],
    look: u32,
    round: &mut Round,
) -> Outcome<bool> {
    let reasons = "It's still wrong after a round of fixes.";
    let Some(answers) = review::ask_about(asked, id, things, LEAVE_IT, reasons, look, round) else {
        return Ok(false);
    };
    here.settle(id, |transaction, item, state| {
        state.left.clear();
        let mut criteria = rows(item, "acceptance_criteria").to_vec();
        for (thing, answer) in things.iter().zip(answers) {
            let mut thing = thing.clone();
            match answer {
                Answered::Other => state.kept.push(thing.what),
                Answered::Criterion(new) => reword(&mut criteria, &thing, &new),
                answer => {
                    if let Answered::Words(words) = answer {
                        thing.would = words;
                    }
                    state.decided.push(do_this(&thing.what, &thing.would));
                    state.fix.push(thing);
                }
            }
        }
        database::save_criteria(transaction, &item["id"], &criteria)?;
        Ok(())
    })?;
    Ok(true)
}

/// Your answer to something, as the agents read it.
fn do_this(what: &str, would: &str) -> String {
    format!("{what} Do this: {would}")
}

/// The builder gets your answer now, and everyone takes it as settled from then on.
fn tell(state: &mut Unsettled, what: &str, would: &str) {
    let line = do_this(what, would);
    state.decided.push(line.clone());
    state.told.push(line);
}

/// Put a criterion the way you typed it. The check hasn't seen that one met.
fn reword(criteria: &mut [Value], thing: &Thing, new: &str) {
    for criterion in criteria {
        if criterion["text"].as_str() == thing.criterion.as_deref() {
            *criterion = json!({"text": new, "met": false});
        }
    }
}

/// Get what you want done about the thing the builder is stuck on. False ends the run here.
fn settle_stuck(
    here: &Here,
    asked: &Asked,
    id: &str,
    item: &Value,
    stuck: Stuck,
    round: &mut Round,
) -> Outcome<bool> {
    let state = database::unsettled(item)?;
    let repos: Vec<String> = state.branches.keys().cloned().collect();
    let is_merging = !branch::merging(&here.project_folder(&asked.looked), &repos).is_empty();
    // a clash can't be left, and neither can changes that aren't the builder's, which is what it's
    // stuck on while it commits what a cut-off build left. Whatever it names then, you can only stop.
    let is_work = !is_merging && !state.is_committing;
    let fix = stuck.fix.and_then(|fix| state.fix.get(fix.checked_sub(1)?));
    let thing = Thing {
        what: stuck.what.clone(),
        would: one_line(&stuck.would),
        downside: stuck.downside.clone(),
        criterion: fix
            .filter(|_| is_work)
            .and_then(|fix| fix.criterion.clone()),
        ..Thing::default()
    };
    let other = if is_work && (stuck.task.is_some() || stuck.fix.is_some()) {
        LEAVE_IT
    } else {
        STOP_HERE
    };
    let reasons = "The builder can't go on until this is settled.";
    let things = std::slice::from_ref(&thing);
    let look = state.look.count;
    let Some(mut answers) = review::ask_about(asked, id, things, other, reasons, look, round)
    else {
        return Ok(false);
    };
    let answer = answers.pop().ok_or("there's no answer")?;
    let is_stopping = other == STOP_HERE && matches!(answer, Answered::Other);
    here.settle(id, |transaction, item, state| {
        state.stuck = None;
        let clean_up = |what: String| {
            format!("{what}: commit what works of it and take out the rest of your own work")
        };
        match answer {
            Answered::Pick => tell(state, &thing.what, &thing.would),
            Answered::Words(words) => tell(state, &thing.what, &words),
            Answered::Other if is_stopping => {}
            Answered::Other => match (stuck.task, stuck.fix) {
                (Some(task), _) => {
                    let what = clean_up(format!("Leave task {task} as it is"));
                    state.told.push(format!("{what}, then report the task."));
                    state.kept.push(format!("Task {task}: {}", thing.what));
                }
                (None, Some(number)) => {
                    let what = clean_up(format!("Leave fix {number} as it is"));
                    state.told.push(format!("{what}."));
                    leave_fix(state, number, true);
                }
                (None, None) => {}
            },
            Answered::Criterion(new) => {
                let mut criteria = rows(item, "acceptance_criteria").to_vec();
                reword(&mut criteria, &thing, &new);
                database::save_criteria(transaction, &item["id"], &criteria)?;
                let number = stuck.fix.unwrap_or_default();
                let what = clean_up(format!("Fix {number} is off"));
                state.told.push(format!("{what}."));
                leave_fix(state, number, false);
            }
        }
        Ok(())
    })?;
    if is_stopping {
        round
            .saved
            .push(format!("Stopped. /cad-next {id} starts the builder again."));
        round.is_done = true;
        round.needs_claude = false;
    }
    Ok(!is_stopping)
}

/// Nobody works on this fix anymore. One that's left as it is stays wrong, and isn't asked about again.
fn leave_fix(state: &mut Unsettled, number: usize, is_kept: bool) {
    let Some(fix) = number.checked_sub(1).and_then(|at| state.fix.get_mut(at)) else {
        return;
    };
    fix.is_done = true;
    state.is_fixed = true;
    if is_kept {
        state.kept.push(fix.what.clone());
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

/// Merge the item into its epic's branch and close it, then say what it came to.
fn merge(here: &Here, looked: &Value, item: &Value, round: &mut Round) -> Outcome<()> {
    let id = item["id"].to_string();
    let folder = here.project_folder(looked);
    let state = database::unsettled(item)?;
    let name = branch::item_branch(item);
    let title = item["title"].as_str().unwrap_or_default();
    let message = one_line(&format!("Merge item {id}: {title}"));
    round.is_done = true;
    round.needs_claude = false;
    if let Err(words) = branch::merge_back(&folder, &state.branches, &name, &message) {
        let line = format!("Item {id} isn't merged. Git said:\n{words}");
        round.saved.push(line);
        round
            .saved
            .push(format!("/cad-next {id} merges it once that's sorted out."));
        return Ok(());
    }
    here.change(
        |transaction, _| Ok(database::close(transaction, "backlog", &item["id"])?),
        json!({}),
    )?;
    branch::delete_merged(&folder, &state.branches, &name);
    let into = state.branches.get("").cloned().unwrap_or_default();
    round
        .saved
        .push(format!("Item {id} is finished and merged into {into}."));
    let criteria = review::criteria_of(item);
    let seen = criteria.iter().zip(&state.seen);
    round
        .saved
        .extend(seen.map(|(criterion, saw)| one_line(&format!("Met: {criterion} - {saw}"))));
    round.saved.extend(
        state
            .kept
            .iter()
            .map(|what| one_line(&format!("Left as it is: {what}"))),
    );
    let left_out = state.left_out.iter();
    round
        .saved
        .extend(left_out.map(|file| format!("New file, not committed: {file}")));
    // plain /cad-next would go straight on with another started item, so then it's the backlog
    let others = rows(&here.look()?, "items").iter().any(is_carried_on);
    let next = if others {
        "/cadence:cad-backlog"
    } else {
        "/cadence:cad-next"
    };
    mark(here, next, round)?;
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
    let is_merging = !branch::merging(&folder, &repos).is_empty();
    let is_committing = !is_merging && !branch::uncommitted(&folder, &repos).is_empty();
    here.settle(&id, |_, _, state| {
        state.is_committing = is_committing;
        Ok(())
    })?;
    let tasks = rows(item, "tasks");
    let done = tasks.iter().filter(|task| task["state"] != "open").count();
    let broken = database::unsettled(item)?
        .fix
        .iter()
        .filter(|thing| !thing.is_done)
        .count();
    let line = if is_merging {
        format!("Settling a clash in item {id}.")
    } else if is_committing {
        format!("Committing what was left of item {id}.")
    } else if done < tasks.len() {
        let all = tasks.len();
        format!("Building item {id}: {done} of {all} tasks are done.")
    } else if broken > 0 {
        let things = if broken == 1 { "thing" } else { "things" };
        format!("Fixing {broken} {things} in item {id}.")
    } else {
        format!("Running the test suite for item {id}.")
    };
    start(here, asked, looked, item, &[review::BUILDER], line, round)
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
                    ..Thing::default()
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
        // the code gets its own looks, from the first
        state.look = Look::default();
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
