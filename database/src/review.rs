//! Looking at a piece of work: who looks, proving what they find wrong, and what holds up.

use std::thread;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    database::{Choice, Finding, Look, Looked, Plan, Thing, Unsettled},
    edit::go_through,
    list::one_line,
    round::{Asked, Here, Question, Refusal, Round, rows},
    setup::{self, TIERS},
};

pub const PLANNER: &str = "cad-planner";
pub const BUILDER: &str = "cad-executor";
pub const CHECKER: &str = "cad-plan-checker";
pub const REVIEWER: &str = "cad-reviewer";
pub const VERIFIER: &str = "cad-verifier";
/// Not an agent but a command, which asks every outside model.
pub const OUTSIDE: &str = "outside";

pub const LEAVE_IT: &str = "Leave it as it is";
pub const CHANGE_IT: &str = "Change the criterion";

/// What's looked at.
#[derive(Clone, Copy)]
pub enum Work {
    Plan,
    /// After the first look, the reviewer only comes back when the code changed or a finding was to be fixed.
    Code {
        has_fixes: bool,
    },
}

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

/// The plan gets the checker and the reviewer, and then the checker alone. The code gets the reviewer
/// and the check. The outside models only look the first time.
fn lookers(look: &Look, settings: &Value, work: Work) -> Vec<&'static str> {
    let is_first = look.count == 0;
    let mut lookers = match work {
        Work::Plan if is_first => vec![CHECKER, REVIEWER],
        Work::Plan => vec![CHECKER],
        Work::Code { has_fixes } if is_first || has_fixes => vec![REVIEWER, VERIFIER],
        Work::Code { .. } => vec![VERIFIER],
    };
    if is_first && !outside_names(settings).is_empty() {
        lookers.push(OUTSIDE);
    }
    lookers
}

fn has_handed_in(look: &Look, role: &str) -> bool {
    look.handed_in.iter().any(|one| one == role)
}

/// Who has to hand in before this look is done. Findings get someone who tries to prove them wrong.
pub fn waiting(look: &Look, settings: &Value, work: Work) -> Vec<&'static str> {
    let mut missing = lookers(look, settings, work);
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
fn check_choice(choice: &mut Choice, tasks: usize) -> Result<(), Refusal> {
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

/// A ruling finds its choice by the question, so no two share one. `there` are the ones the plan has already.
pub fn check_choices(
    choices: &mut [Choice],
    tasks: usize,
    there: &[Choice],
) -> Result<(), Refusal> {
    for at in 0..choices.len() {
        check_choice(&mut choices[at], tasks)?;
        let question = &choices[at].question;
        let mut others = there.iter().chain(&choices[..at]);
        if others.any(|one| one.question == *question) {
            return Err(refuse(format!(
                "\"{question}\" is already the question of a choice, so each one takes its own"
            )));
        }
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
struct Criteria {
    criteria: Vec<Criterion>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Criterion {
    criterion: usize,
    met: bool,
    saw: String,
    #[serde(default)]
    would: String,
    #[serde(default)]
    downside: String,
}

/// What the check saw of each criterion, which it gives by number. `criteria` gets the met marks.
pub fn check(
    look: &mut Look,
    result: Value,
    criteria: &mut [Value],
) -> Result<Vec<String>, Refusal> {
    let checked: Criteria = read_result(result)?;
    let once = || refuse("rule each criterion once, under its number");
    let mut each: Vec<Option<Criterion>> = criteria.iter().map(|_| None).collect();
    for one in checked.criteria {
        let slot = one.criterion.checked_sub(1).and_then(|at| each.get_mut(at));
        match slot {
            Some(slot) if slot.is_none() => *slot = Some(one),
            _ => return Err(once()),
        }
    }
    let mut seen = Vec::new();
    for (criterion, ruled) in criteria.iter_mut().zip(each) {
        let ruled = ruled.ok_or_else(once)?;
        if is_empty(&ruled.saw) {
            return Err(refuse("say what each check saw"));
        }
        criterion["met"] = ruled.met.into();
        let text = criterion["text"].as_str().unwrap_or_default().to_owned();
        if !ruled.met {
            let thing = Thing {
                what: one_line(&format!("Not met: {text} {}", ruled.saw)),
                would: one_line(&ruled.would),
                downside: ruled.downside,
                criterion: Some(text),
                ..Thing::default()
            };
            check_thing(&thing)?;
            look.wrong.push(thing);
        }
        seen.push(ruled.saw);
    }
    look.handed_in.push(VERIFIER.to_owned());
    Ok(seen)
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

/// Take what one of the lookers hands in. `plan` is the one looked at, when it's a plan.
pub fn take(
    look: &mut Look,
    role: &str,
    result: Value,
    plan: Option<&Plan>,
) -> Result<(), Refusal> {
    if is_judging(look, role) {
        judge(look, read_result(result)?)?;
    } else if role == CHECKER {
        let mut checked: Checked = read_result(result)?;
        checked.wrong.iter().try_for_each(check_thing)?;
        let (tasks, there) =
            plan.map_or((0, &[][..]), |plan| (plan.tasks.len(), &plan.choices[..]));
        check_choices(&mut checked.choices, tasks, there)?;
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
            ..Thing::default()
        }
    });
    (held.chain(done.wrong).collect(), done.added)
}

/// What the first look at a plan finds goes to the planner without asking you. Later ones are asked
/// beside the choices.
pub fn conclude_plan(state: &mut Unsettled) -> Result<(), &'static str> {
    let is_first = state.look.count == 0;
    let (things, added) = conclude(&mut state.look);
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
}

/// Everything wrong with the code goes to the builder once. What's wrong after that is left to you.
pub fn conclude_code(state: &mut Unsettled, at: Looked) {
    let is_first = state.look.count == 0;
    let (mut things, _) = conclude(&mut state.look);
    things.extend(state.failing.clone());
    things.retain(|thing| !state.kept.contains(&thing.what));
    state.looked = Some(at);
    state.is_fixed = false;
    state.fix.clear();
    if is_first {
        state.fix = things;
    } else {
        state.left = things;
    }
}

/// The criteria of an item, as they're worded now.
pub fn criteria_of(item: &Value) -> Vec<String> {
    let texts = rows(item, "acceptance_criteria").iter();
    texts
        .filter_map(|one| one["text"].as_str().map(str::to_owned))
        .collect()
}

/// What you answered about one thing that's wrong.
pub enum Answered {
    /// What Claude would do.
    Pick,
    Words(String),
    /// The other choice: leave it, or stop.
    Other,
    /// The new text of a criterion.
    Criterion(String),
}

fn thing_question(at: usize, thing: &Thing, other: &str, reasons: &str) -> Question {
    let other = if thing.criterion.is_some() {
        CHANGE_IT
    } else {
        other
    };
    Question {
        title: Some(thing.what.clone()),
        choices: Some(vec![thing.would.clone(), other.to_owned()]),
        reasons: Some(reasons.to_owned()),
        downside: Some(thing.downside.clone()),
        ..Question::new(format!("Left {at}"), &thing.what)
    }
}

/// Ask about what's wrong, one thing at a time: take what Claude would do, the other choice, or your
/// own words. A criterion you change is typed in full under the old one. None means there's still a
/// question to answer.
pub fn ask_about(
    asked: &Asked,
    id: &str,
    things: &[Thing],
    other: &str,
    reasons: &str,
    round_number: u32,
    round: &mut Round,
) -> Option<Vec<Answered>> {
    let mut questions: Vec<Question> = (1..)
        .zip(things)
        .map(|(at, thing)| thing_question(at, thing, other, reasons))
        .collect();
    let shown = json!([id, round_number, questions]);
    let first = go_through(asked, &shown, questions.clone());
    let changed = |answer: &Option<String>| answer.as_deref() == Some(CHANGE_IT);
    for (at, (thing, answer)) in (1..).zip(things.iter().zip(&first.answers)) {
        if let Some(old) = thing.criterion.as_ref().filter(|_| changed(answer)) {
            let ask = format!("What should this criterion say instead?\n\n{old}");
            questions.push(Question {
                required: true,
                ..Question::new(format!("Criterion {at}"), ask)
            });
        }
    }
    let gone = go_through(asked, &shown, questions);
    if !gone.open.is_empty() {
        round.questions = gone.open;
        round.told.insert("hash".into(), gone.seen.into());
        round.unsaved = Some(format!(
            "no answer was saved, and /cad-next {id} asks again"
        ));
        return None;
    }
    let mut criteria = gone.answers[things.len()..].iter().flatten();
    let read = |(thing, answer): (&Thing, &Option<String>)| {
        let answer = answer.clone().unwrap_or_default();
        if answer == thing.would {
            Answered::Pick
        } else if thing.criterion.is_some() && answer == CHANGE_IT {
            Answered::Criterion(criteria.next().cloned().unwrap_or_default())
        } else if thing.criterion.is_none() && answer == other {
            Answered::Other
        } else {
            Answered::Words(answer)
        }
    };
    Some(things.iter().zip(&gone.answers).map(read).collect())
}
