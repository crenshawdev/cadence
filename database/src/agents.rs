//! The agents a run starts: the model each runs on, the command it's given, its order and what it hands in.

use std::{collections::BTreeSet, env, path::Path};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    branch,
    database::{self, Choice, Plan, Stuck, Thing, Unsettled, unsettled},
    edit::{ITEM_TEXTS, texts_of},
    review::{
        self, BUILDER, OUTSIDE, PLANNER, VERIFIER, check_choices, is_empty, read_result, refuse,
    },
    round::{Asked, Here, Outcome, Refusal, Round, its_epic, open_one, rows},
};
/// The one command an agent is given. It gets the order with it and hands in with it.
fn command(role: &str, id: &str) -> String {
    let program = env::current_exe().unwrap_or_default();
    let input = json!({"typed": id, "role": role});
    let program = program.display();
    format!("\"{program}\" cad-next agent <<'CADENCE'\n{input}\nCADENCE")
}

/// What Claude has to start: each agent's type, its model when there's one, and its prompt.
pub fn start(
    here: &Here,
    looked: &Value,
    roles: &[&str],
    id: &str,
    round: &mut Round,
) -> Outcome<()> {
    let folder = here.project_folder(looked);
    let mut agents = Vec::new();
    for role in roles {
        if *role == OUTSIDE {
            round.told.insert("run".into(), command(role, id).into());
            continue;
        }
        let route = (here.outside.route)(&folder, role);
        let Some(kind) = route["agent_type"].as_str() else {
            let detail = route["detail"]
                .as_str()
                .unwrap_or("route.mjs gave no answer");
            let detail = format!("there's no agent for {role}: {detail}");
            return Err(
                Refusal::new("no-agent", detail, "sort that out, then pick it again").into(),
            );
        };
        let mut agent = json!({"type": kind, "prompt": command(role, id)});
        if let Some(model) = route["model"].as_str() {
            agent["model"] = model.into();
        }
        agents.push(agent);
        for warning in route["warnings"].as_array().into_iter().flatten() {
            let line = warning.as_str().unwrap_or_default().to_owned();
            if !round.saved.contains(&line) {
                round.saved.push(line);
            }
        }
    }
    round.told.insert("agents".into(), agents.into());
    Ok(())
}

/// An agent calling: without a result it wants its order, with one it hands in.
pub fn call(here: &Here, asked: &Asked, role: &str, result: Option<Value>) -> Outcome<Round> {
    let id = asked.typed.trim();
    let item = open_one(rows(&asked.looked, "items"), id, "item")?;
    let state = unsettled(item)?;
    if !state.started.iter().any(|started| started == role) {
        let detail = format!("Item {id} isn't waiting for {role}");
        return Err(Refusal::new("not-waiting", detail, "stop here").into());
    }
    let mut round = Round::done();
    if role == OUTSIDE {
        review_outside(here, &asked.looked, item, state)?;
        round.saved.push("Saved.".to_owned());
        return Ok(round);
    }
    match result {
        None => {
            let folder = here.project_folder(&asked.looked);
            if let Value::Object(mut order) = order(&asked.looked, item, &folder, role, state) {
                order.insert("hand_in".into(), HAND_IN.into());
                round.told = order;
            }
        }
        Some(result) if role == BUILDER => {
            let line = take_report(here, &asked.looked, item, state, result)?;
            round.saved.push(line);
        }
        Some(result) => {
            here.settle(id, |transaction, item, state| {
                if role == PLANNER {
                    take_plan(read_plan(result, state.is_whole)?, state);
                } else if role == VERIFIER {
                    let mut criteria = rows(item, "acceptance_criteria").to_vec();
                    state.seen = review::check(&mut state.look, result, &mut criteria)?;
                    database::save_criteria(transaction, &item["id"], &criteria)?;
                } else {
                    review::take(&mut state.look, role, result, state.plan.as_ref())?;
                }
                state.started.retain(|started| started != role);
                Ok(())
            })?;
            round.saved.push("Saved.".to_owned());
        }
    }
    Ok(round)
}

const HAND_IN: &str = "Run the same command again, with your result under \"result\" in its JSON.";

/// The item as an agent reads it.
fn item_of(item: &Value) -> Value {
    let mut shown = Value::from(texts_of(item, &ITEM_TEXTS));
    shown["id"] = item["id"].clone();
    shown["type"] = item["type"].clone();
    shown
}

/// What an agent works from, straight from the database.
fn order(looked: &Value, item: &Value, here_folder: &Path, role: &str, state: Unsettled) -> Value {
    let epic = its_epic(looked, item);
    let mut order = json!({
        "item": item_of(item),
        "epic": {"title": epic["title"], "description": epic["description"]},
    });
    if role == BUILDER {
        return build_order(looked, item, here_folder, order, state);
    }
    if !rows(item, "tasks").is_empty() {
        return code_order(here_folder, item, role, order, state);
    }
    let plan = state.plan.clone().unwrap_or_default();
    if !plan.tasks.is_empty() {
        order["plan"] = json!({"tasks": plan.tasks, "choices": plan.choices});
    }
    if role == PLANNER {
        let others: Vec<&Value> = rows(looked, "items")
            .iter()
            .filter(|one| one["epic"]["id"] == epic["id"] && one["id"] != item["id"])
            .map(|one| &one["title"])
            .collect();
        order["other_items"] = json!(others);
        order["write_tests"] = (looked["settings"]["testing.write_tests"] != false).into();
        if plan.is_revising {
            order["fix"] = json!(plan.fix);
            order["left_out"] = json!(plan.add);
        }
        if state.is_whole {
            order["plan_as_one"] = true.into();
        }
        return order;
    }
    order["settled"] = state.kept.clone().into();
    if review::is_judging(&state.look, role) {
        order["findings"] = findings_of(&state);
    } else if role == review::CHECKER && state.look.count > 0 {
        order["asked_for"] = json!(plan.asked_for);
    }
    order
}

/// Ask the outside models about the work. They see the brief, the item and the work, and nothing else.
fn review_outside(here: &Here, looked: &Value, item: &Value, state: Unsettled) -> Outcome<()> {
    let brief = include_str!("../../cadence-core/references/reviewer-brief.md");
    let instruction = format!("{brief}\n## The item\n\n{}", item_text(item));
    // once there are tasks, it's what was built from them that's reviewed
    let (trigger, work) = match &state.plan {
        Some(plan) if rows(item, "tasks").is_empty() => ("plan", plan_text(plan)),
        _ => (
            "diff",
            code_text(&here.project_folder(looked), item, &state),
        ),
    };
    let (found, missed) = review::ask_outside(here, looked, trigger, &instruction, &work);
    let id = item["id"].to_string();
    here.settle(&id, |_, _, state| {
        state.look.found.extend(found);
        state.look.handed_in.push(OUTSIDE.to_owned());
        state.notes.extend(missed);
        state.started.retain(|started| started != OUTSIDE);
        Ok(())
    })
}

/// The item as an outside model reads it.
fn item_text(item: &Value) -> String {
    let text = |field: &str| item[field].as_str().unwrap_or_default();
    let criteria: String = rows(item, "acceptance_criteria")
        .iter()
        .map(|one| format!("\n- {}", one["text"].as_str().unwrap_or_default()))
        .collect();
    let (title, description) = (text("title"), text("description"));
    format!("{title}\n\n{description}\n\nAcceptance criteria:{criteria}")
}

fn numbered<'a>(tasks: impl Iterator<Item = &'a str>) -> impl Iterator<Item = String> {
    (1..)
        .zip(tasks)
        .map(|(number, task)| format!("Task {number}:\n{task}"))
}

/// The tasks, and the diff of each repository that has something on the item's branch.
fn code_text(folder: &Path, item: &Value, state: &Unsettled) -> String {
    let tasks = rows(item, "tasks").iter();
    let tasks = numbered(tasks.filter_map(|task| task["description"].as_str()));
    let name = branch::item_branch(item);
    let diffs = state.branches.iter().filter_map(|(repo, back)| {
        let diff = branch::diff(&folder.join(repo), back, &name);
        let inside = if repo.is_empty() {
            String::new()
        } else {
            format!("In the repository {repo}/:\n")
        };
        (!diff.is_empty()).then(|| format!("{inside}{diff}"))
    });
    tasks.chain(diffs).collect::<Vec<_>>().join("\n\n")
}

fn plan_text(plan: &Plan) -> String {
    let tasks = numbered(plan.tasks.iter().map(String::as_str));
    let choices = plan.choices.iter().map(|choice| {
        let answer = choice.ruling.as_ref().or(choice.pick.as_ref());
        let answer = answer.map_or("not answered yet", String::as_str);
        format!(
            "Choice in task {}: {} {answer}",
            choice.task, choice.question
        )
    });
    tasks.chain(choices).collect::<Vec<_>>().join("\n\n")
}

fn findings_of(state: &Unsettled) -> Value {
    let findings = (1..).zip(&state.look.found).map(|(number, finding)| {
        json!({"finding": number, "where": finding.place, "what": finding.what, "fails": finding.fails})
    });
    findings.collect()
}

/// The git commands that show the work, one for each repository that has commits to look at: everything
/// on the item's branch the first time, and what came after the last look later.
fn commands(item: &Value, folder: &Path, state: &Unsettled) -> Vec<String> {
    let name = branch::item_branch(item);
    let repos: Vec<String> = state.branches.keys().cloned().collect();
    let heads = branch::heads(folder, &repos);
    let mut commands = Vec::new();
    for (repo, back) in &state.branches {
        let at = folder.join(repo);
        let at = at.display();
        let since = state
            .looked
            .as_ref()
            .and_then(|looked| looked.commits.get(repo));
        let command = match since {
            Some(since) if heads.get(repo) == Some(since) => continue,
            Some(since) => format!("git -C '{at}' log -p --cc --first-parent {since}..{name}"),
            None if branch::has_nothing(&folder.join(repo), back, &name) => continue,
            None => format!("git -C '{at}' diff {back}...{name}"),
        };
        commands.push(command);
    }
    commands
}

/// What the reviewer and the check work from once the tasks are built.
fn code_order(
    folder: &Path,
    item: &Value,
    role: &str,
    mut order: Value,
    state: Unsettled,
) -> Value {
    let tasks = rows(item, "tasks")
        .iter()
        .map(|task| task["description"].clone());
    order["tasks"] = tasks.collect();
    order["settled"] = state.kept.clone().into();
    if role == VERIFIER {
        let criteria = (1..).zip(review::criteria_of(item));
        order["item"]["acceptance_criteria"] = criteria
            .map(|(number, text)| json!({"criterion": number, "text": text}))
            .collect();
    } else if review::is_judging(&state.look, role) {
        order["findings"] = findings_of(&state);
    } else {
        order["commands"] = json!(commands(item, folder, &state));
        if !state.fix.is_empty() {
            let fixed = state.fix.iter();
            order["to_fix"] = fixed
                .map(|thing| json!({"what": thing.what, "do": thing.would}))
                .collect();
        }
    }
    order
}

/// What the builder works from: every task, where it goes, and what you've ruled.
fn build_order(
    looked: &Value,
    item: &Value,
    folder: &Path,
    mut order: Value,
    state: Unsettled,
) -> Value {
    let tasks = (1..).zip(rows(item, "tasks")).map(|(number, task)| {
        let is_done = task["state"] != "open";
        json!({"task": number, "text": task["description"], "done": is_done})
    });
    order["tasks"] = tasks.collect();
    let name = branch::item_branch(item);
    let repositories = state.branches.keys().map(|repo| {
        let folder = if repo.is_empty() { "." } else { repo };
        json!({"folder": folder, "branch": name})
    });
    order["repositories"] = repositories.collect();
    order["write_tests"] = (looked["settings"]["testing.write_tests"] != false).into();
    order["settled"] = state.kept.into();
    let fix = (1..).zip(&state.fix).filter(|(_, thing)| !thing.is_done);
    order["fix"] = fix
        .map(|(number, thing)| json!({"fix": number, "what": thing.what, "do": thing.would}))
        .collect();
    order["told"] = state.told.into();
    let repos: Vec<String> = state.branches.keys().cloned().collect();
    let merging = branch::merging(folder, &repos);
    if !merging.is_empty() {
        let files = merging
            .iter()
            .flat_map(|repo| branch::clashing(folder, repo));
        order["clash"] = files.collect();
    }
    if state.is_committing {
        order["commit_what_was_left"] = true.into();
    }
    order
}

/// What the builder reports, one thing at a time.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Report {
    /// The number of a task it finished, or of a fix.
    task: Option<usize>,
    fix: Option<usize>,
    /// What a cut-off build left is committed.
    committed: bool,
    /// The clash is settled and the merge is committed.
    settled: bool,
    /// How the suite went: passed, or none there.
    suite: Option<String>,
    /// The tests that still fail.
    failing: Vec<Thing>,
    stuck: Option<Stuck>,
    /// New files that aren't the item's.
    not_mine: Vec<String>,
}

/// Take a report of the builder's, once its repositories are in order. Gives the line to tell it.
fn take_report(
    here: &Here,
    looked: &Value,
    item: &Value,
    state: Unsettled,
    result: Value,
) -> Outcome<String> {
    let mut report: Report = read_result(result)?;
    report
        .failing
        .iter_mut()
        .for_each(|thing| thing.criterion = None);
    let id = item["id"].to_string();
    let folder = here.project_folder(looked);
    let repos: Vec<String> = state.branches.keys().cloned().collect();
    if let Some(stuck) = &report.stuck {
        let all = [&stuck.what, &stuck.would, &stuck.downside];
        if all.iter().any(|text| is_empty(text)) {
            return Err(
                refuse("say what you're stuck on, what you would do and the downside").into(),
            );
        }
        let is_one =
            |number: Option<usize>, of: usize| number.is_none_or(|n| (1..=of).contains(&n));
        if !is_one(stuck.task, rows(item, "tasks").len()) || !is_one(stuck.fix, state.fix.len()) {
            return Err(refuse("there's no such task or fix").into());
        }
    }
    let is_suite = report.suite.is_some() || !report.failing.is_empty();
    let each = [
        report.stuck.is_some(),
        report.task.is_some(),
        report.fix.is_some(),
        report.committed,
        report.settled,
        is_suite,
    ];
    // a finished task or fix can come with what the builder is stuck on
    let is_stuck = report.stuck.is_some();
    let is_beside = is_stuck && (report.task.is_some() || report.fix.is_some());
    // files that aren't the item's can go along with any of these, or come alone
    let things = each.iter().filter(|&&is| is).count() - usize::from(is_beside);
    if things > 1 || (things == 0 && report.not_mine.is_empty()) {
        return Err(refuse("report one thing at a time").into());
    }
    if report
        .suite
        .as_ref()
        .is_some_and(|suite| !report.failing.is_empty() || (suite != "passed" && suite != "none"))
    {
        return Err(
            refuse("suite is \"passed\" or \"none\", and failing tests go in failing").into(),
        );
    }
    report.failing.iter().try_for_each(review::check_thing)?;
    let number = report.task.map(|number| {
        let task = number
            .checked_sub(1)
            .and_then(|at| rows(item, "tasks").get(at));
        task.ok_or_else(|| refuse(format!("there's no task {number}")))
    });
    let task = number.transpose()?;
    // being stuck can always be said, and naming files says nothing about the work
    let is_work = things == 1 && (!is_stuck || is_beside);
    if is_work {
        check_committed(item, &folder, &repos, is_stuck)?;
    }
    here.settle(&id, |transaction, item, state| {
        let new = branch::untracked(&folder, &repos);
        leave_out(state, &new, report.not_mine)?;
        if is_stuck {
            state.stuck = report.stuck;
            state.started.retain(|started| started != BUILDER);
        }
        if !is_work {
            return Ok(());
        }
        if let Some(file) = new.difference(&state.untracked).next() {
            let what = format!(
                "{file} is new and not committed. Commit it, delete it if a command of yours made it, or report it under not_mine."
            );
            return Err(refuse(what).into());
        }
        if let Some(task) = task {
            database::close(transaction, "task", &task["id"])?;
            return Ok(());
        }
        if let Some(number) = report.fix {
            let fix = number.checked_sub(1).and_then(|at| state.fix.get_mut(at));
            fix.ok_or_else(|| refuse(format!("there's no fix {number}")))?.is_done = true;
            state.is_fixed = true;
            return Ok(());
        }
        // the suite comes next, from the same builder
        if report.settled {
            return Ok(());
        }
        if is_suite {
            state.suite = branch::heads(&folder, &repos);
            let failing = report.failing.into_iter();
            state.failing = failing.map(|thing| Thing { is_test: true, ..thing }).collect();
        }
        // what you said can be about anything still to be built, so it stays until that's done
        if !database::is_unbuilt(item, state) {
            state.told.clear();
        }
        state.is_committing = false;
        state.started.retain(|started| started != BUILDER);
        Ok(())
    })?;
    Ok("Saved.".to_owned())
}

/// Put the files the builder says aren't the item's on the list, so they get named at the end.
fn leave_out(
    state: &mut Unsettled,
    new: &BTreeSet<String>,
    files: Vec<String>,
) -> Result<(), Refusal> {
    for file in files {
        // one from before the build is on it already
        if state.untracked.contains(&file) {
            continue;
        }
        if !new.contains(&file) {
            let what =
                format!("{file} under not_mine isn't a new file git sees, so take it off the list");
            return Err(refuse(what));
        }
        state.untracked.insert(file.clone());
        state.left_out.push(file);
    }
    Ok(())
}

/// A report only counts on the item's branch, with everything committed unless the builder is stuck,
/// which can be why it isn't.
fn check_committed(item: &Value, folder: &Path, repos: &[String], is_stuck: bool) -> Outcome<()> {
    let name = branch::item_branch(item);
    if !branch::merging(folder, repos).is_empty() {
        return Err(refuse("a merge is still open: settle the clash and commit it").into());
    }
    if let Some(repo) = branch::off(folder, repos, &name).first() {
        let repo = if repo.is_empty() { "the project" } else { repo };
        return Err(refuse(format!("{repo} isn't on {name}")).into());
    }
    let changed = branch::uncommitted(folder, repos);
    if !is_stuck && !changed.is_empty() {
        let changed = changed.join("\n");
        return Err(refuse(format!("commit these first:\n{changed}")).into());
    }
    Ok(())
}

/// What the planner hands in: a plan, or why the story is too big for one.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Planned {
    tasks: Vec<String>,
    choices: Vec<Choice>,
    too_big: Option<String>,
}

fn read_plan(result: Value, is_whole: bool) -> Result<Planned, Refusal> {
    let mut planned: Planned = read_result(result)?;
    if let Some(why) = &planned.too_big {
        if is_whole {
            return Err(refuse("this story is planned as one, so it takes a plan"));
        }
        if is_empty(why) || !planned.tasks.is_empty() || !planned.choices.is_empty() {
            return Err(refuse(
                "too_big says why and where to split, and comes without a plan",
            ));
        }
        return Ok(planned);
    }
    if planned.tasks.is_empty() || planned.tasks.iter().any(|task| is_empty(task)) {
        return Err(refuse(
            "a plan has at least one task, and each task has its text",
        ));
    }
    check_choices(&mut planned.choices, planned.tasks.len(), &[])?;
    Ok(planned)
}

/// A new plan in place of the old one. What you've ruled stays ruled, and nothing left out gets lost.
fn take_plan(planned: Planned, state: &mut Unsettled) {
    if planned.too_big.is_some() {
        state.too_big = planned.too_big;
        return;
    }
    state.too_big = None;
    let old = state.plan.take().unwrap_or_default();
    let mut choices = planned.choices;
    let last = planned.tasks.len();
    let ruled = old.choices.into_iter().filter(|one| one.ruling.is_some());
    for mut kept in ruled.chain(old.add) {
        match choices.iter_mut().find(|one| one.question == kept.question) {
            Some(one) => one.ruling = kept.ruling,
            None => {
                kept.task = kept.task.min(last);
                choices.push(kept);
            }
        }
    }
    state.plan = Some(Plan {
        tasks: planned.tasks,
        choices,
        asked_for: old.fix,
        ..Plan::default()
    });
}
