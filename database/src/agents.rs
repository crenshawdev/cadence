//! The agents a run starts: the model each runs on, the command it's given, its order and what it hands in.

use std::env;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    database::{Choice, Plan, Unsettled, unsettled},
    edit::{ITEM_TEXTS, texts_of},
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
    match result {
        None => {
            if let Value::Object(mut order) = order(&asked.looked, item, state) {
                order.insert("hand_in".into(), HAND_IN.into());
                round.told = order;
            }
        }
        Some(result) => {
            let planned = read_plan(result, state.is_whole)?;
            here.settle(id, |_, _, state| {
                state.started.retain(|started| started != role);
                take_plan(planned, state);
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

/// What the planner works from.
fn order(looked: &Value, item: &Value, state: Unsettled) -> Value {
    let epic = its_epic(looked, item);
    let others: Vec<&Value> = rows(looked, "items")
        .iter()
        .filter(|one| one["epic"]["id"] == epic["id"] && one["id"] != item["id"])
        .map(|one| &one["title"])
        .collect();
    let mut order = json!({
        "item": item_of(item),
        "epic": {"title": epic["title"], "description": epic["description"]},
        "other_items": others,
        "write_tests": looked["settings"]["testing.write_tests"] != false,
    });
    if let Some(plan) = state.plan {
        order["plan"] = json!({"tasks": plan.tasks, "choices": plan.choices});
    }
    if state.is_whole {
        order["plan_as_one"] = true.into();
    }
    order
}

/// What the planner hands in: a plan, or why the story is too big for one.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Planned {
    tasks: Vec<String>,
    choices: Vec<Choice>,
    too_big: Option<String>,
}

fn refuse(detail: impl Into<String>) -> Refusal {
    let hint = "correct the result, then hand it in again";
    Refusal::new("bad-result", detail, hint)
}

/// A result of the shape asked for, or why it isn't one.
fn read_result<T: serde::de::DeserializeOwned>(result: Value) -> Result<T, Refusal> {
    serde_json::from_value(result).map_err(|error| refuse(error.to_string()))
}

fn is_empty(text: &str) -> bool {
    text.trim().is_empty()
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
    let tasks = planned.tasks.len();
    for choice in &mut planned.choices {
        check_choice(choice)?;
        if !(1..=tasks).contains(&choice.task) {
            let question = &choice.question;
            return Err(refuse(format!(
                "\"{question}\" belongs to no task of the plan"
            )));
        }
    }
    Ok(planned)
}

/// A choice is answered by picking, so its texts have to come back exactly: one line each, no two alike.
fn check_choice(choice: &mut Choice) -> Result<(), Refusal> {
    choice.ruling = None;
    for text in choice.pick.iter_mut().chain(&mut choice.others) {
        *text = text.trim().to_owned();
    }
    let question = &choice.question;
    let why_not = |what: &str| Err(refuse(format!("\"{question}\" {what}")));
    if is_empty(question) {
        return why_not("is a choice without its question");
    }
    let Some(pick) = &choice.pick else {
        return if choice.others.is_empty() {
            Ok(())
        } else {
            why_not("has no pick, so it has no other answers either")
        };
    };
    let all: Vec<&String> = [pick].into_iter().chain(&choice.others).collect();
    let is_line = |text: &&String| !text.is_empty() && !text.contains(['\r', '\n']);
    let is_distinct = (1..all.len()).all(|at| !all[..at].contains(&all[at]));
    if !(2..=4).contains(&all.len()) || !all.iter().all(is_line) || !is_distinct {
        return why_not(
            "needs one to three other answers beside the pick, each one line and no two alike",
        );
    }
    if is_empty(&choice.why) || is_empty(&choice.downside) {
        return why_not("needs why and the downside of the pick");
    }
    Ok(())
}

/// A new plan in place of the old one. What you've ruled stays ruled.
fn take_plan(planned: Planned, state: &mut Unsettled) {
    if planned.too_big.is_some() {
        state.too_big = planned.too_big;
        return;
    }
    state.too_big = None;
    let old = state.plan.take().unwrap_or_default();
    let mut choices = planned.choices;
    let last = planned.tasks.len();
    for mut ruled in old.choices.into_iter().filter(|one| one.ruling.is_some()) {
        match choices
            .iter_mut()
            .find(|one| one.question == ruled.question)
        {
            Some(kept) => kept.ruling = ruled.ruling,
            None => {
                ruled.task = ruled.task.min(last);
                choices.push(ruled);
            }
        }
    }
    state.plan = Some(Plan {
        tasks: planned.tasks,
        choices,
        is_revising: false,
    });
}
