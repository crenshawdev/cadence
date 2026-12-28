//! The agents a run starts: the command each is given, what it works from and what it hands in.

use std::env;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    database::ItemId,
    epic::Epic,
    item::{Item, ItemType},
    look::{Finding, LeftOut, PlanCheck, Problem, Review, Role, Unavailable, Verdict},
    outside::{NoRoute, ToReview},
    plan::{AddChoiceError, Choice, Pick, PickError, Plan},
    planning::Planning,
    program::at_once,
    project::Project,
    round::{Asked, Here, Outcome, Refusal, Round, open_item},
    settings::{OutsideReviewer, Reviewer},
    text::{Editable, Texts},
};

// --- starting them ---

/// The one command an agent is given. It gets its order with it and hands in with it.
fn command(role: Role, number: &str) -> String {
    let program = env::current_exe().unwrap_or_default();
    let input = json!({"typed": number, "role": role});
    let program = program.display();
    format!("\"{program}\" cad-next agent <<'CADENCE'\n{input}\nCADENCE")
}

/// An agent for Claude to start.
#[derive(Serialize)]
struct Agent {
    #[serde(rename = "type")]
    agent_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    prompt: String,
}

fn no_agent(role: Role, NoRoute(why): NoRoute) -> Refusal {
    let detail = format!("there's no agent for {}: {why}", role.name());
    Refusal::new("no-agent", detail, "sort that out, then pick it again")
}

/// Tell Claude who to start for this item.
pub fn start(
    here: &Here,
    project: &Project,
    roles: &[Role],
    number: &str,
    round: &mut Round,
) -> Outcome<()> {
    let folder = here.project_folder(project);
    let mut agents = Vec::new();
    for &role in roles {
        if role == Role::Outside {
            let run = command(role, number);
            round.told.insert("run".into(), run.into());
            continue;
        }
        let route = (here.outside.route)(&folder, role).map_err(|why| no_agent(role, why))?;
        agents.push(Agent {
            agent_type: route.agent_type,
            model: route.model,
            prompt: command(role, number),
        });
        for warning in route.warnings {
            if !round.saved.contains(&warning) {
                round.saved.push(warning);
            }
        }
    }
    round.told.insert("agents".into(), json!(agents));
    Ok(())
}

// --- when one calls ---

/// What an agent is there for.
#[derive(Clone, Copy)]
enum Job {
    Plan,
    Check,
    Review,
    /// Try to prove the findings wrong.
    Judge,
}

/// What somebody hands in, once it's read.
enum HandedIn {
    Plan(Plan),
    TooBig(String),
    Check(PlanCheck),
    Reviews(Vec<Result<Review, Unavailable>>),
    Verdicts(Vec<Verdict>),
}

/// An agent calling: without a result it wants its order, with one it hands in.
pub fn call(here: &Here, asked: &Asked, role: &str, result: Option<Value>) -> Outcome<Round> {
    let number = asked.typed.trim();
    let (epic, item) = open_item(&asked.project, number)?;
    let not_waiting = || {
        let detail = format!("Item {number} isn't waiting for {role}");
        Refusal::new("not-waiting", detail, "stop here")
    };
    let caller = Role::named(role).filter(|&role| item.waits_for(role));
    let caller = caller.ok_or_else(not_waiting)?;
    let planning = item.planning();
    let job = match caller {
        Role::Planner => Some(Job::Plan),
        Role::PlanChecker => Some(Job::Check),
        // one that has reviewed already is here to prove the findings wrong
        Role::Reviewer if planning.look.has_heard_from(Reviewer::Claude) => Some(Job::Judge),
        Role::Reviewer => Some(Job::Review),
        Role::Outside => None,
    };
    let mut round = Round::done();
    let handed_in = match (job, result) {
        (None, _) => HandedIn::Reviews(ask_outside(here, &asked.project, &item, &planning)?),
        (Some(job), Some(result)) => read(job, result, &planning)?,
        (Some(job), None) => {
            let order = Order::new(job, &asked.project, epic, &item, &planning)?;
            if let Value::Object(order) = json!(order) {
                round.told = order;
            }
            return Ok(round);
        }
    };
    here.change_item(number, |item| {
        // new text can have thrown the plan away while it was at work
        if !item.waits_for(caller) {
            return Err(not_waiting());
        }
        let unsettled = item.unsettled.get_or_insert_default();
        unsettled.waiting_for.retain(|&role| role != caller);
        take(handed_in, unsettled.planning.get_or_insert_default());
        Ok(())
    })?;
    round.saved.push("Saved.".to_owned());
    Ok(round)
}

fn take(handed_in: HandedIn, planning: &mut Planning) {
    match handed_in {
        HandedIn::Plan(plan) => planning.take_plan(plan),
        HandedIn::TooBig(why) => planning.too_big = Some(why),
        HandedIn::Check(check) => planning.look.check = Some(check),
        HandedIn::Verdicts(verdicts) => planning.look.judge(verdicts),
        HandedIn::Reviews(reviews) => {
            for review in reviews {
                match review {
                    Ok(review) => planning.look.reviews.push(review),
                    Err(unavailable) => planning.look.unavailable.push(unavailable),
                }
            }
        }
    }
}

// --- what they work from ---

const HAND_IN: &str = "Run the same command again, with your result under \"result\" in its JSON.";

/// What an agent works from, straight from the database.
#[derive(Serialize)]
struct Order<'a> {
    item: ItemToRead,
    epic: Texts,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<SentPlan>,
    #[serde(flatten)]
    job: JobOrder<'a>,
    hand_in: &'static str,
}

#[derive(Serialize)]
struct ItemToRead {
    id: Option<ItemId>,
    #[serde(rename = "type")]
    item_type: ItemType,
    #[serde(flatten)]
    texts: Texts,
}

/// What only one job needs.
#[derive(Serialize)]
#[serde(untagged)]
enum JobOrder<'a> {
    Plan {
        other_items: Vec<String>,
        write_tests: bool,
        #[serde(flatten)]
        changes: Option<Changes<'a>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        plan_as_one: bool,
    },
    Check {
        settled: &'a [String],
        #[serde(skip_serializing_if = "Option::is_none")]
        asked_for: Option<&'a [Problem]>,
    },
    Review {
        settled: &'a [String],
    },
    Judge {
        settled: &'a [String],
        findings: Vec<ToJudge<'a>>,
    },
}

/// What the planner has to change in the plan there is.
#[derive(Serialize)]
struct Changes<'a> {
    fix: &'a [Problem],
    left_out: Vec<SentChoice>,
}

#[derive(Serialize)]
struct ToJudge<'a> {
    finding: usize,
    #[serde(rename = "where")]
    place: &'a str,
    what: &'a str,
    fails: &'a str,
}

impl<'a> Order<'a> {
    fn new(
        job: Job,
        project: &Project,
        epic: &Epic,
        item: &'a Item,
        planning: &'a Planning,
    ) -> Outcome<Self> {
        let unsettled = item.unsettled.as_ref();
        let settled = unsettled.map_or(&[][..], |unsettled| &unsettled.left_as_it_is);
        let look = &planning.look;
        let job = match job {
            Job::Plan => JobOrder::Plan {
                other_items: epic.titles_beside(item.id)?,
                write_tests: project.settings.writes_tests != Some(false),
                changes: planning.plan.as_ref().map(|_| {
                    let left_out = planning.left_out.iter();
                    let left_out = left_out.map(|one| SentChoice::of(one.task, &one.choice));
                    Changes {
                        fix: &planning.to_fix,
                        left_out: left_out.collect(),
                    }
                }),
                plan_as_one: planning.as_one,
            },
            Job::Check => JobOrder::Check {
                settled,
                asked_for: (look.number > 1).then_some(&look.asked_for),
            },
            Job::Review => JobOrder::Review { settled },
            Job::Judge => {
                let findings = (1..).zip(look.findings());
                let findings = findings.map(|(number, finding)| ToJudge {
                    finding: number,
                    place: &finding.place,
                    what: &finding.what,
                    fails: &finding.fails,
                });
                JobOrder::Judge {
                    settled,
                    findings: findings.collect(),
                }
            }
        };
        Ok(Self {
            item: ItemToRead {
                id: item.id,
                item_type: item.item_type,
                texts: item.texts(),
            },
            epic: epic.texts(),
            plan: planning.plan.as_ref().map(SentPlan::of),
            job,
            hand_in: HAND_IN,
        })
    }
}

// --- what they hand in ---

/// A result that can't be used, and what's wrong with it.
struct BadResult(String);

impl BadResult {
    fn new(why: impl Into<String>) -> Self {
        Self(why.into())
    }
}

impl From<BadResult> for Refusal {
    fn from(BadResult(why): BadResult) -> Self {
        let hint = "correct the result, then hand it in again";
        Self::new("bad-result", why, hint)
    }
}

fn parse<T: DeserializeOwned>(result: Value) -> Result<T, BadResult> {
    serde_json::from_value(result).map_err(|error| BadResult::new(error.to_string()))
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

fn read(job: Job, result: Value, planning: &Planning) -> Result<HandedIn, BadResult> {
    match job {
        Job::Plan => read_plan(parse(result)?, planning.as_one),
        Job::Check => read_check(parse(result)?, planning.plan.as_ref()),
        Job::Review => read_review(parse(result)?),
        Job::Judge => read_verdicts(parse(result)?, planning.look.findings().count()),
    }
}

/// A plan as the agents write and read it, with its choices beside the tasks.
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct SentPlan {
    tasks: Vec<String>,
    choices: Vec<SentChoice>,
    #[serde(skip_serializing)]
    too_big: Option<String>,
}

impl SentPlan {
    fn of(plan: &Plan) -> Self {
        let tasks = plan.tasks.iter().map(|task| task.text.clone());
        let choices = plan.choices();
        Self {
            tasks: tasks.collect(),
            choices: choices
                .map(|(task, choice)| SentChoice::of(task, choice))
                .collect(),
            too_big: None,
        }
    }
}

fn read_plan(sent: SentPlan, as_one: bool) -> Result<HandedIn, BadResult> {
    if let Some(why) = sent.too_big {
        if as_one {
            let why = "this story is planned as one, so it takes a plan";
            return Err(BadResult::new(why));
        }
        if is_blank(&why) || !sent.tasks.is_empty() || !sent.choices.is_empty() {
            let why = "too_big says why and where to split, and comes without a plan";
            return Err(BadResult::new(why));
        }
        return Ok(HandedIn::TooBig(why));
    }
    let no_tasks = || BadResult::new("a plan has at least one task, and each task has its text");
    let mut plan = Plan::new(sent.tasks).ok_or_else(no_tasks)?;
    for choice in sent.choices {
        choice.add_to(&mut plan)?;
    }
    Ok(HandedIn::Plan(plan))
}

/// A choice as the agents write and read it, with the number of its task.
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct SentChoice {
    question: String,
    pick: Option<String>,
    others: Vec<String>,
    why: String,
    downside: String,
    task: usize,
    /// They see yours, and one that comes back with it doesn't count.
    ruling: Option<String>,
}

impl SentChoice {
    fn of(task: usize, choice: &Choice) -> Self {
        let sent = Self {
            question: choice.question.clone(),
            why: choice.why.clone(),
            task,
            ruling: choice.ruling.clone(),
            ..Self::default()
        };
        match choice.pick.clone() {
            Some(pick) => Self {
                pick: Some(pick.answer),
                others: pick.others,
                downside: pick.downside,
                ..sent
            },
            None => sent,
        }
    }

    /// Gives back what was added.
    fn add_to(self, plan: &mut Plan) -> Result<LeftOut, BadResult> {
        let Self { question, task, .. } = self;
        let bad = |what: &str| BadResult::new(format!("\"{question}\" {what}"));
        if is_blank(&question) {
            return Err(bad("is a choice without its question"));
        }
        let no_reasons = "needs why and the downside of the pick";
        let pick = match self.pick {
            Some(answer) => {
                let pick = Pick::new(&answer, &self.others, self.downside);
                Some(pick.map_err(|why| bad(match why {
                    PickError::Answers => "needs one to three other answers beside the pick, each one line and no two alike",
                    PickError::NoDownside => no_reasons,
                }))?)
            }
            None if self.others.is_empty() => None,
            None => return Err(bad("has no pick, so it has no other answers either")),
        };
        let choice = Choice::new(question.clone(), self.why, pick);
        let choice = choice.ok_or_else(|| bad(no_reasons))?;
        let added = plan.add(task, choice.clone());
        added.map_err(|why| {
            bad(match why {
                AddChoiceError::NoSuchTask => "belongs to no task of the plan",
                AddChoiceError::SameQuestion => {
                    "is already the question of a choice, so each one takes its own"
                }
            })
        })?;
        Ok(LeftOut { task, choice })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentCheck {
    wrong: Vec<Problem>,
    choices: Vec<SentChoice>,
}

fn read_check(sent: SentCheck, plan: Option<&Plan>) -> Result<HandedIn, BadResult> {
    for Problem {
        what,
        fix,
        downside,
    } in &sent.wrong
    {
        if [what, fix, downside].into_iter().any(|text| is_blank(text)) {
            let why = "each thing that's wrong needs what, would and downside";
            return Err(BadResult::new(why));
        }
    }
    // tried on a copy, because the planner gets to add them first
    let mut plan = plan
        .cloned()
        .ok_or_else(|| BadResult::new("there's no plan to check"))?;
    let left_out = sent.choices.into_iter();
    let left_out: Result<_, _> = left_out.map(|choice| choice.add_to(&mut plan)).collect();
    Ok(HandedIn::Check(PlanCheck {
        wrong: sent.wrong,
        left_out: left_out?,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentReview {
    findings: Vec<SentFinding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentFinding {
    #[serde(rename = "where")]
    place: String,
    what: String,
    fails: String,
}

fn read_review(sent: SentReview) -> Result<HandedIn, BadResult> {
    if sent.findings.iter().any(|one| is_blank(&one.what)) {
        return Err(BadResult::new("each finding says what is wrong"));
    }
    let findings = sent.findings.into_iter().map(|one| Finding {
        place: one.place,
        what: one.what,
        fails: one.fails,
        verdict: None,
    });
    Ok(HandedIn::Reviews(vec![Ok(Review {
        by: Reviewer::Claude,
        findings: findings.collect(),
    })]))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentVerdicts {
    verdicts: Vec<SentVerdict>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentVerdict {
    finding: usize,
    wrong: bool,
    #[serde(default)]
    would: String,
    #[serde(default)]
    downside: String,
}

/// They come by the number of the finding, and go on in the order of the findings.
fn read_verdicts(sent: SentVerdicts, findings: usize) -> Result<HandedIn, BadResult> {
    let not_each = || BadResult::new("give one verdict for each finding, under its number");
    let mut each: Vec<Option<SentVerdict>> = (0..findings).map(|_| None).collect();
    for one in sent.verdicts {
        let at = one.finding.checked_sub(1);
        match at.and_then(|at| each.get_mut(at)) {
            Some(slot) if slot.is_none() => *slot = Some(one),
            _ => return Err(not_each()),
        }
    }
    let mut verdicts = Vec::new();
    for one in each {
        let one = one.ok_or_else(not_each)?;
        verdicts.push(if one.wrong {
            Verdict::ProvedWrong
        } else if is_blank(&one.would) || is_blank(&one.downside) {
            let why = "a finding that holds needs would and downside";
            return Err(BadResult::new(why));
        } else {
            Verdict::Holds {
                fix: one.would,
                downside: one.downside,
            }
        });
    }
    Ok(HandedIn::Verdicts(verdicts))
}

// --- the outside models ---

/// The kind of review, as route.mjs knows it.
const PLAN_REVIEW: &str = "plan";

/// Have every outside model that hasn't answered yet review the plan. They see the brief, the item and
/// the plan, and nothing else.
fn ask_outside(
    here: &Here,
    project: &Project,
    item: &Item,
    planning: &Planning,
) -> Outcome<Vec<Result<Review, Unavailable>>> {
    let folder = here.project_folder(project);
    let route = (here.outside.route)(&folder, Role::Reviewer);
    let route = route.map_err(|why| no_agent(Role::Reviewer, why))?;
    let tier = route.reviewer_tiers.get(PLAN_REVIEW).copied().flatten();
    let effort = route.reviewer_efforts.get(PLAN_REVIEW);
    let effort = effort.and_then(|effort| effort.as_deref());
    let brief = include_str!("../../cadence-core/references/reviewer-brief.md");
    let instruction = format!("{brief}\n## The item\n\n{}", item_text(item));
    let plan = planning.plan.as_ref().map(plan_text);
    let work = json!({"instruction": instruction, "artifact": plan}).to_string();
    let left = project.settings.reviewers.iter().flatten();
    let left = left.filter(|one| !planning.look.has_heard_from(one.name));
    let left: Vec<&OutsideReviewer> = left.collect();
    let review = here.outside.review;
    Ok(at_once(&left, |reviewer| {
        let by = reviewer.name;
        let Some(model) = reviewer.model_at(tier) else {
            let why = "no model is saved for it".to_owned();
            return Err(Unavailable { by, why });
        };
        let ask = ToReview {
            by,
            model: &model.id,
            effort,
            work: &work,
        };
        review(&folder, &ask)
    }))
}

fn item_text(item: &Item) -> String {
    let criteria = item.criteria.iter().map(|one| format!("\n- {}", one.text));
    let criteria: String = criteria.collect();
    let Item {
        title, description, ..
    } = item;
    format!("{title}\n\n{description}\n\nAcceptance criteria:{criteria}")
}

fn plan_text(plan: &Plan) -> String {
    let tasks = (1..).zip(&plan.tasks);
    let tasks = tasks.map(|(number, task)| format!("Task {number}:\n{}", task.text));
    let choices = plan.choices().map(|(task, choice)| {
        let pick = choice.pick.as_ref().map(|pick| &pick.answer);
        let answer = choice.ruling.as_ref().or(pick);
        let answer = answer.map_or("not answered yet", String::as_str);
        format!("Choice in task {task}: {} {answer}", choice.question)
    });
    tasks.chain(choices).collect::<Vec<_>>().join("\n\n")
}
