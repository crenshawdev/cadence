//! Looking at a piece of work: who looks, proving what they find wrong, and what holds up.

use std::thread;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    database::{Choice, Finding, Look, Thing},
    list::one_line,
    round::{Here, Refusal},
    setup::{self, TIERS},
};

pub const PLANNER: &str = "cad-planner";
pub const BUILDER: &str = "cad-executor";
pub const CHECKER: &str = "cad-plan-checker";
pub const REVIEWER: &str = "cad-reviewer";
/// Not an agent but a command, which asks every outside model.
pub const OUTSIDE: &str = "outside";

/// The outside models this project has saved to review.
pub fn outside_names(settings: &Value) -> Vec<&str> {
    let saved = settings["review.reviewers"]
        .as_array()
        .into_iter()
        .flatten();
    saved
        .filter_map(Value::as_str)
        .filter(|&name| name != "claude-subagent")
        .collect()
}

/// The first look is the checker, the reviewer and the outside models, and the later ones the checker alone.
fn lookers(look: &Look, settings: &Value) -> Vec<&'static str> {
    if look.count > 0 {
        return vec![CHECKER];
    }
    let mut lookers = vec![CHECKER, REVIEWER];
    if !outside_names(settings).is_empty() {
        lookers.push(OUTSIDE);
    }
    lookers
}

fn has_handed_in(look: &Look, role: &str) -> bool {
    look.handed_in.iter().any(|one| one == role)
}

/// Who has to hand in before this look is done. Findings get someone who tries to prove them wrong.
pub fn waiting(look: &Look, settings: &Value) -> Vec<&'static str> {
    let mut missing = lookers(look, settings);
    missing.retain(|role| !has_handed_in(look, role));
    if missing.is_empty() && !look.found.is_empty() && !look.is_judged {
        vec![REVIEWER]
    } else {
        missing
    }
}

/// A reviewer that has reviewed already is here to prove the findings wrong.
pub fn is_judging(look: &Look, role: &str) -> bool {
    role == REVIEWER && has_handed_in(look, REVIEWER)
}

pub fn refuse(detail: impl Into<String>) -> Refusal {
    let hint = "correct the result, then hand it in again";
    Refusal::new("bad-result", detail, hint)
}

/// A result of the shape asked for, or why it isn't one.
pub fn read_result<T: DeserializeOwned>(result: Value) -> Result<T, Refusal> {
    serde_json::from_value(result).map_err(|error| refuse(error.to_string()))
}

pub fn is_empty(text: &str) -> bool {
    text.trim().is_empty()
}

/// A choice is answered by picking, so its texts have to come back exactly: one line each, no two alike.
pub fn check_choice(choice: &mut Choice, tasks: usize) -> Result<(), Refusal> {
    choice.ruling = None;
    choice.is_finding = false;
    for text in choice.pick.iter_mut().chain(&mut choice.others) {
        *text = text.trim().to_owned();
    }
    let question = &choice.question;
    let why_not = |what: &str| Err(refuse(format!("\"{question}\" {what}")));
    if is_empty(question) {
        return why_not("is a choice without its question");
    }
    if !(1..=tasks).contains(&choice.task) {
        return why_not("belongs to no task of the plan");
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

pub fn check_thing(thing: &Thing) -> Result<(), Refusal> {
    let all = [&thing.what, &thing.would, &thing.downside];
    if all.iter().any(|text| is_empty(text)) {
        return Err(refuse(
            "each thing that's wrong needs what, would and downside",
        ));
    }
    Ok(())
}

/// What the plan checker hands in.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Checked {
    wrong: Vec<Thing>,
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reviewed {
    findings: Vec<Found>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Found {
    #[serde(rename = "where")]
    place: String,
    what: String,
    fails: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Judged {
    verdicts: Vec<Verdict>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Verdict {
    finding: usize,
    wrong: bool,
    #[serde(default)]
    would: String,
    #[serde(default)]
    downside: String,
}

/// Send the work to every outside model at once. What they found goes beside Claude's, and each one
/// that gave nothing is named. `trigger` is the kind of review route.mjs knows: plan or diff.
pub fn ask_outside(
    here: &Here,
    looked: &Value,
    trigger: &str,
    instruction: &str,
    artifact: &str,
) -> (Vec<Finding>, Vec<String>) {
    let folder = here.project_folder(looked);
    let settings = &looked["settings"];
    let route = (here.outside.route)(&folder, REVIEWER);
    let tier = route["reviewer_tiers"][trigger].as_str();
    let effort = route["reviewer_efforts"][trigger].as_str();
    let work = json!({"instruction": instruction, "artifact": artifact}).to_string();
    let review = here.outside.review;
    let ask = |name: &str| {
        let saved = |tier: &str| settings[format!("review.providers.{name}.tiers.{tier}")].as_str();
        let model = tier
            .and_then(saved)
            .or_else(|| TIERS.into_iter().find_map(saved));
        let Some(model) = model else {
            return json!({"ok": false, "detail": "no model is saved for it"});
        };
        let mut args = vec!["review", "--provider", name, "--model", model];
        if let Some(effort) = effort {
            args.extend(["--effort", effort]);
        }
        review(&folder, &args, &work)
    };
    let answers: Vec<(&str, Value)> = thread::scope(|scope| {
        let asked: Vec<_> = outside_names(settings)
            .into_iter()
            .map(|name| (name, scope.spawn(move || ask(name))))
            .collect();
        asked
            .into_iter()
            .map(|(name, answer)| (name, answer.join().expect("a review doesn't panic")))
            .collect()
    });
    let mut found = Vec::new();
    let mut missed = Vec::new();
    for (name, answer) in answers {
        let Some(findings) = answer["findings"]
            .as_array()
            .filter(|_| answer["ok"] == true)
        else {
            let why = setup::why_missing(&answer);
            missed.push(format!("{name} can't review: {why}"));
            continue;
        };
        found.extend(findings.iter().map(|finding| {
            let text = |field: &str| finding[field].as_str().unwrap_or_default().to_owned();
            Finding {
                place: format!("{}:{}", text("file"), finding["line"]),
                what: text("claim"),
                fails: text("failure_scenario"),
                ..Finding::default()
            }
        }));
    }
    (found, missed)
}

/// Take what one of the lookers hands in. `tasks` is how many the plan has.
pub fn take(look: &mut Look, role: &str, result: Value, tasks: usize) -> Result<(), Refusal> {
    if is_judging(look, role) {
        judge(look, read_result(result)?)?;
    } else if role == CHECKER {
        let mut checked: Checked = read_result(result)?;
        checked.wrong.iter().try_for_each(check_thing)?;
        for choice in &mut checked.choices {
            check_choice(choice, tasks)?;
        }
        look.wrong = checked.wrong;
        look.added = checked.choices;
        look.handed_in.push(role.to_owned());
    } else {
        let reviewed: Reviewed = read_result(result)?;
        if reviewed.findings.iter().any(|found| is_empty(&found.what)) {
            return Err(refuse("each finding says what is wrong"));
        }
        let found = reviewed.findings.into_iter().map(|found| Finding {
            place: found.place,
            what: found.what,
            fails: found.fails,
            ..Finding::default()
        });
        look.found.extend(found);
        look.handed_in.push(role.to_owned());
    }
    Ok(())
}

/// A finding holds up unless it was proved wrong.
fn judge(look: &mut Look, judged: Judged) -> Result<(), Refusal> {
    let mut verdicts: Vec<Option<Verdict>> = look.found.iter().map(|_| None).collect();
    for verdict in judged.verdicts {
        let slot = verdict
            .finding
            .checked_sub(1)
            .and_then(|at| verdicts.get_mut(at));
        match slot {
            Some(slot) if slot.is_none() => *slot = Some(verdict),
            _ => {
                return Err(refuse(
                    "give one verdict for each finding, under its number",
                ));
            }
        }
    }
    let mut holds = Vec::new();
    for (finding, verdict) in look.found.iter().zip(verdicts) {
        let Some(verdict) = verdict else {
            return Err(refuse(
                "give one verdict for each finding, under its number",
            ));
        };
        if verdict.wrong {
            continue;
        }
        if is_empty(&verdict.would) || is_empty(&verdict.downside) {
            return Err(refuse("a finding that holds needs would and downside"));
        }
        holds.push(Finding {
            would: verdict.would,
            downside: verdict.downside,
            ..finding.clone()
        });
    }
    look.found = holds;
    look.is_judged = true;
    Ok(())
}

/// Close this look: everything that's wrong, and the choices that were left out.
pub fn conclude(look: &mut Look) -> (Vec<Thing>, Vec<Choice>) {
    let done = std::mem::take(look);
    look.count = done.count + 1;
    let held = done.found.into_iter().map(|finding| {
        let Finding {
            place,
            what,
            fails,
            would,
            downside,
        } = finding;
        Thing {
            what: one_line(&format!("{place}: {what} {fails}")),
            would: one_line(&would),
            downside,
        }
    });
    (held.chain(done.wrong).collect(), done.added)
}
