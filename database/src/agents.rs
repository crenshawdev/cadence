//! The agents a run starts: the model each runs on, the command it's given, its order and what it hands in.

use std::env;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    database::{Choice, Plan, Unsettled, unsettled},
    edit::{ITEM_TEXTS, texts_of},
    review::{self, OUTSIDE, PLANNER, check_choice, is_empty, read_result, refuse},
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
            if let Value::Object(mut order) = order(&asked.looked, item, role, state) {
                order.insert("hand_in".into(), HAND_IN.into());
                round.told = order;
            }
        }
        Some(result) => {
            here.settle(id, |_, _, state| {
                if role == PLANNER {
                    take_plan(read_plan(result, state.is_whole)?, state);
                } else {
                    let tasks = state.plan.as_ref().map_or(0, |plan| plan.tasks.len());
                    review::take(&mut state.look, role, result, tasks)?;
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
fn order(looked: &Value, item: &Value, role: &str, state: Unsettled) -> Value {
    let epic = its_epic(looked, item);
    let mut order = json!({
        "item": item_of(item),
        "epic": {"title": epic["title"], "description": epic["description"]},
    });
    let plan = state.plan.unwrap_or_default();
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
    order["settled"] = state.kept.into();
    if review::is_judging(&state.look, role) {
        let findings = (1..).zip(&state.look.found).map(|(number, finding)| {
            json!({"finding": number, "where": finding.place, "what": finding.what, "fails": finding.fails})
        });
        order["findings"] = findings.collect();
    } else if role == review::CHECKER && state.look.count > 0 {
        order["asked_for"] = json!(plan.asked_for);
    }
    order
}

/// Ask the outside models about the work. They see the brief, the item and the work, and nothing else.
fn review_outside(here: &Here, looked: &Value, item: &Value, state: Unsettled) -> Outcome<()> {
    let brief = include_str!("../../cadence-core/references/reviewer-brief.md");
    let instruction = format!("{brief}\n## The item\n\n{}", item_text(item));
    let plan = state.plan.ok_or("there's no plan to review")?;
    let (found, missed) =
        review::ask_outside(here, looked, "plan", &instruction, &plan_text(&plan));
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

fn plan_text(plan: &Plan) -> String {
    let tasks = (1..).zip(&plan.tasks);
    let tasks = tasks.map(|(number, task)| format!("Task {number}:\n{task}"));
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
    let tasks = planned.tasks.len();
    for choice in &mut planned.choices {
        check_choice(choice, tasks)?;
    }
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
