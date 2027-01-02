//! The agents a run starts: the command each is given, what it works from and what it hands in.

use std::{env, path::Path};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    branch::{ItemBranch, NotCounted},
    building::{About, Building, Fix, Job, Report, ReportError, SentReport},
    case::Case,
    database::{DatabaseError, ItemId, number_of},
    epic::{AnsweredSpike, Epic},
    item::{AfterReport, Criterion, Item, ItemType, NotTaken},
    item_design::{
        DesignAnswer, DesignNotTaken, DesignQuestion, DesignState, ItemDesign, NewDesign,
    },
    look::{
        Correction, CriterionCheck, Finding, LeftOut, Look, PlanCheck, Problem, Review, Role,
        Unavailable, Verdict,
    },
    outside::{Piece, ToReview},
    plan::{AddChoiceError, Choice, Pick, PickError, Plan},
    planning::Planning,
    program::at_once,
    project::Project,
    project_code::LookAlikes,
    repository::{GitError, Repository, since_left},
    round::{Asked, Here, Outcome, Refusal, Round, open_item},
    settings::{AgentModel, CommandLine, ReviewDepth, Reviewer, Settings},
    text::{Editable, Texts, in_one_line},
};

// --- starting them ---

/// The one command an agent is given. The plugin puts its order under it, and it hands in with it.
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
    /// None when it runs on the session's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<AgentModel>,
    prompt: String,
}

/// Tell Claude who to start for this item.
pub fn start(
    here: &Here,
    project: &Project,
    roles: &[Role],
    number: &str,
    round: &mut Round,
) -> Outcome<()> {
    let settings = here.all_projects()?.settings_for(project);
    let mut agents = Vec::new();
    for &role in roles {
        let Some((model, effort)) = role.runs_on(&settings) else {
            let run = command(role, number);
            round.told.insert("run".into(), run.into());
            continue;
        };
        agents.push(Agent {
            agent_type: format!("cadence:{}", role.agent_file(effort)),
            model: Some(model).filter(|model| *model != AgentModel::Session),
            prompt: command(role, number),
        });
    }
    round.told.insert("agents".into(), json!(agents));
    Ok(())
}

// --- when one calls ---

/// What an agent is there for.
#[derive(Clone, Copy)]
enum Errand {
    Plan,
    Check,
    ReviewPlan,
    ReviewCode,
    /// Read the code against the page on how to write code.
    ReadAgainstPage,
    /// Try to prove the findings wrong.
    Judge,
    Build,
    /// Check the criteria.
    Verify,
}

impl Errand {
    /// The texts of the pages this job goes by, so nobody has to open them.
    fn pages(self) -> &'static [&'static str] {
        const HOW_TO_WRITE: &str =
            include_str!("../../cadence-core/references/how-to-write-the-code.md");
        const BUILDING_SMALL: &str = include_str!("../../cadence-core/references/lean-build.md");
        match self {
            Self::Plan | Self::Check | Self::ReviewPlan | Self::ReadAgainstPage | Self::Judge => {
                &[HOW_TO_WRITE]
            }
            Self::Build => &[HOW_TO_WRITE, BUILDING_SMALL],
            Self::ReviewCode | Self::Verify => &[],
        }
    }
}

/// What somebody hands in, once it's read.
enum HandedIn {
    Plan(Plan),
    Design(NewDesign),
    TooBig(String),
    Check(PlanCheck),
    Reviews(Vec<Result<Review, Unavailable>>),
    PageReview(Vec<Finding>),
    Verdicts(Vec<Verdict>),
    Report(Report),
    Criteria(Vec<CriterionCheck>),
}

fn not_waiting(number: &str, role: &str) -> Refusal {
    let detail = format!("Item {number} isn't waiting for {role}");
    Refusal::new("not-waiting", detail, "stop here")
}

/// An agent calling: without a result it wants its order, with one it hands in.
pub fn call(here: &Here, asked: &Asked, role: &str, result: Option<Value>) -> Outcome<Round> {
    let number = asked.typed.trim();
    let (epic, item) = open_item(&asked.project, number)?;
    let caller = Role::named(role).filter(|&role| item.waits_for(role));
    let caller = caller.ok_or_else(|| not_waiting(number, role))?;
    let planning = item.planning();
    let building = item.building();
    let look = item.look();
    let errand = match caller {
        Role::Planner => Some(Errand::Plan),
        Role::PlanChecker => Some(Errand::Check),
        Role::Reviewer if item.has_tasks => Some(Errand::ReviewCode),
        Role::Reviewer => Some(Errand::ReviewPlan),
        Role::PageReviewer => Some(Errand::ReadAgainstPage),
        Role::Judge => Some(Errand::Judge),
        Role::Builder => Some(Errand::Build),
        Role::Verifier => Some(Errand::Verify),
        Role::Outside => None,
    };
    let settings = here.all_projects()?.settings_for(&asked.project);
    let mut round = Round::done();
    let handed_in = match (errand, result) {
        (None, _) => {
            let (depth, pieces) = if item.has_tasks {
                let folder = here.project_folder(&asked.project);
                let code = code_pieces(&folder, &item, &building, &settings)?;
                (settings.diff_review(), code)
            } else {
                let plan = planning.plan.iter();
                let plan = plan.map(|plan| piece(&item, &settings, None, &plan_text(plan)));
                (settings.plan_review(), plan.collect())
            };
            let reviews = ask_outside(here, &asked.project, &settings, depth, &pieces, look);
            HandedIn::Reviews(reviews)
        }
        (Some(errand), Some(result)) => read(errand, result, &planning, look, &item.criteria)?,
        (Some(errand), None) => {
            let folder = here.project_folder(&asked.project);
            let order = Order::new(
                errand, &settings, epic, &item, &planning, &building, &folder,
            )?;
            if let Value::Object(order) = json!(order) {
                round.told = order;
            }
            return Ok(round);
        }
    };
    let mut saved = vec!["Saved.".to_owned()];
    if let HandedIn::Reviews(reviews) = &handed_in {
        let unavailable = reviews.iter().filter_map(|review| review.as_ref().err());
        saved.extend(unavailable.map(ToString::to_string));
    }
    if let HandedIn::Report(report) = handed_in {
        let after = take_report(here, &asked.project, &settings, &item, report)?;
        if after == AfterReport::FreshBuilder {
            saved.push("A fresh builder builds the tasks that are left, so stop here.".into());
        }
    } else {
        here.change_item(number, |item| {
            // new text can have thrown the plan away while it was at work
            if !item.waits_for(caller) {
                return Err(not_waiting(number, role));
            }
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.waiting_for.retain(|&role| role != caller);
            take(handed_in, item, &settings).map_err(BadResult::from)?;
            Ok(())
        })?;
    }
    round.saved = saved;
    Ok(round)
}

/// Take a report of the builder's, once its repositories are in order.
fn take_report(
    here: &Here,
    project: &Project,
    settings: &Settings,
    item: &Item,
    report: Report,
) -> Outcome<AfterReport> {
    let folder = here.project_folder(project);
    let branch = ItemBranch::new(&folder, item.branch(), Some(&item.building()))?;
    let stuck = report.stuck.as_ref();
    let is_about_design = stuck.is_some_and(|stuck| stuck.about == About::Design);
    // naming files says nothing about the work, so only work has to be committed. A design report
    // sends the item to the planner, so it can't leave a merge half done either.
    if report.done.is_some() || is_about_design {
        let checked = branch.check_committed(report.stuck.is_some());
        checked.map_err(BadResult::from)?;
    }
    let commits = branch.standing()?.commits;
    let untracked = branch.untracked()?;
    let number = number_of(item.id);
    let fill = here.outside.builder_fill.as_ref();
    here.change_item(&number, |item| {
        if !item.waits_for(Role::Builder) {
            return Err(not_waiting(&number, Role::Builder.name()));
        }
        Ok(item.take(report, fill, &commits, &untracked, settings)?)
    })
}

fn take(handed_in: HandedIn, item: &mut Item, settings: &Settings) -> Result<(), DesignNotTaken> {
    match handed_in {
        // it's taken with what git says, in take_report
        HandedIn::Report(_) => {}
        HandedIn::Plan(plan) => {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.take_plan(plan, settings)?;
        }
        HandedIn::Design(design) => item.take_design(design, settings)?,
        HandedIn::TooBig(why) => {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.planning.get_or_insert_default().too_big = Some(why);
        }
        HandedIn::Check(check) => {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.take_plan_check(check)?;
        }
        HandedIn::Criteria(checks) => {
            item.take_check(&checks);
            item.look_mut().criteria = Some(checks);
        }
        HandedIn::PageReview(findings) => item.look_mut().page_review = Some(findings),
        HandedIn::Verdicts(verdicts) => item.look_mut().judge(verdicts),
        HandedIn::Reviews(reviews) => {
            let look = item.look_mut();
            for review in reviews {
                match review {
                    Ok(review) => look.reviews.push(review),
                    Err(unavailable) => look.unavailable.push(unavailable),
                }
            }
        }
    }
    Ok(())
}

// --- what they work from ---

const HAND_IN: &str =
    "Run the command you were given, with your result under \"result\" in its JSON.";

/// What an agent works from, straight from the database.
#[derive(Serialize)]
struct Order<'a> {
    item: ItemToRead<'a>,
    epic: Texts,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<SentPlan>,
    /// The design's text.
    #[serde(skip_serializing_if = "Option::is_none")]
    design: Option<&'a str>,
    #[serde(flatten)]
    job: JobOrder<'a>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pages: &'static [&'static str],
    hand_in: &'static str,
}

#[derive(Serialize)]
struct ItemToRead<'a> {
    id: Option<ItemId>,
    #[serde(rename = "type")]
    item_type: ItemType,
    #[serde(flatten)]
    texts: Texts,
    /// The criteria the verifier rules on, in place of the plain ones.
    #[serde(
        rename = "acceptance_criteria",
        skip_serializing_if = "Option::is_none"
    )]
    numbered: Option<Vec<Numbered<'a>>>,
}

/// What only one job needs.
#[derive(Serialize)]
#[serde(untagged)]
enum JobOrder<'a> {
    Plan {
        other_items: Vec<String>,
        answered_spikes: Vec<AnsweredSpike>,
        write_tests: bool,
        show_designs: bool,
        #[serde(flatten)]
        changes: Option<Changes<'a>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        plan_as_one: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        design_changed: bool,
        settled: Vec<&'a String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        change_design: Option<ChangeDesign<'a>>,
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        answered: &'a [DesignAnswer],
    },
    Check {
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        answered: &'a [DesignAnswer],
        #[serde(flatten)]
        decided: Decided<'a>,
        #[serde(skip_serializing_if = "Option::is_none")]
        asked_for: Option<&'a [Problem]>,
    },
    Review {
        #[serde(skip_serializing_if = "Option::is_none")]
        tasks: Option<Vec<&'a str>>,
        #[serde(flatten)]
        decided: Decided<'a>,
        /// What shows the code. None for a plan.
        #[serde(skip_serializing_if = "Option::is_none")]
        commands: Option<Vec<String>>,
    },
    ReadAgainstPage {
        tasks: Vec<&'a str>,
        settled: Vec<&'a String>,
        commands: Vec<String>,
        against_page: bool,
        write_tests: bool,
        #[serde(flatten)]
        look_alikes: Option<LookAlikes>,
    },
    Judge {
        #[serde(skip_serializing_if = "Option::is_none")]
        tasks: Option<Vec<&'a str>>,
        #[serde(flatten)]
        decided: Decided<'a>,
        #[serde(skip_serializing_if = "Option::is_none")]
        asked_for: Option<&'a [Problem]>,
        findings: Vec<ToJudge<'a>>,
        write_tests: bool,
    },
    Verify {
        tasks: Vec<&'a str>,
        settled: Vec<&'a String>,
    },
    Build {
        tasks: Vec<ToBuild<'a>>,
        repositories: Vec<InRepository<'a>>,
        write_tests: bool,
        /// Without these two the builder finds the project's own.
        #[serde(skip_serializing_if = "Option::is_none")]
        test_command: Option<&'a CommandLine>,
        #[serde(skip_serializing_if = "Option::is_none")]
        lint_command: Option<&'a CommandLine>,
        settled: Vec<&'a String>,
        fix: Vec<ToFix<'a>>,
        told: &'a [String],
        #[serde(skip_serializing_if = "Option::is_none")]
        clash: Option<Vec<String>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        commit_what_was_left: bool,
    },
}

/// What was already decided about earlier findings, for whoever could raise one again or judges it.
#[derive(Serialize)]
struct Decided<'a> {
    settled: Vec<&'a String>,
    dropped: &'a [String],
}

#[derive(Serialize)]
struct Numbered<'a> {
    criterion: usize,
    text: &'a str,
}

#[derive(Serialize)]
struct ToBuild<'a> {
    task: usize,
    text: &'a str,
    done: bool,
}

#[derive(Serialize)]
struct ToFix<'a> {
    /// Its number, which is how the builder reports it.
    fix: usize,
    what: &'a str,
    #[serde(rename = "do")]
    would: &'a str,
}

#[derive(Serialize)]
struct InRepository<'a> {
    folder: &'a str,
    branch: String,
}

/// Why the planner has to change the design.
#[derive(Serialize)]
#[serde(untagged)]
enum ChangeDesign<'a> {
    /// You want it some other way.
    Different {
        answers: &'a [DesignAnswer],
        #[serde(skip_serializing_if = "Option::is_none")]
        words: Option<&'a str>,
    },
    /// The builder found it can't work.
    Wrong { wrong: &'a Problem },
}

impl<'a> ChangeDesign<'a> {
    fn of(design: &'a ItemDesign) -> Option<Self> {
        match &design.state {
            DesignState::Different { answers, words } => Some(Self::Different {
                answers,
                words: words.as_deref(),
            }),
            DesignState::Wrong(problem) => Some(Self::Wrong { wrong: problem }),
            DesignState::Waiting { .. } | DesignState::Agreed => None,
        }
    }
}

/// What the planner has to put right, in the plan there is or in what's built.
#[derive(Serialize)]
struct Changes<'a> {
    fix: &'a [Correction],
    left_out: Vec<SentChoice>,
}

#[derive(Serialize)]
struct ToJudge<'a> {
    finding: usize,
    #[serde(rename = "where")]
    place: &'a str,
    what: &'a str,
    fails: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<&'a str>,
}

impl<'a> Order<'a> {
    fn new(
        errand: Errand,
        settings: &'a Settings,
        epic: &Epic,
        item: &'a Item,
        planning: &'a Planning,
        building: &'a Building,
        folder: &Path,
    ) -> Outcome<Self> {
        let unsettled = item.unsettled.as_ref();
        let settled = unsettled.into_iter();
        let settled = settled.flat_map(|one| one.left_as_it_is.iter().chain(&one.decided));
        let decided = Decided {
            settled: settled.collect(),
            dropped: unsettled.map_or(&[][..], |unsettled| &unsettled.dropped),
        };
        let write_tests = settings.writes_tests != Some(false);
        // there are none while it's being planned
        let tasks = item.tasks.all()?.iter();
        let tasks: Vec<&str> = tasks.map(|task| task.description.as_str()).collect();
        let tasks = Some(tasks).filter(|tasks| !tasks.is_empty());
        let plan = planning.plan.as_ref().filter(|_| !item.has_tasks);
        // without a plan there can still be fixes the builder hadn't done
        let has_changes = planning.plan.is_some() || !planning.to_fix.is_empty();
        let look = item.look();
        // what the first look at a plan had fixed, for whoever looks at it the second time
        let is_replanned = !item.has_tasks && look.number > 1;
        let asked_for = is_replanned.then_some(&look.asked_for[..]);
        let mut texts = item.texts();
        let mut numbered = None;
        let design = item.design(settings);
        let agreed = agreed_design(item, settings);
        // an answer still counts when designs have been turned off since
        let answered = unsettled.and_then(|unsettled| unsettled.design.as_ref());
        let answered = answered.map_or(&[][..], |design| &design.answered);
        let shown = match errand {
            // the planner works on it before you've said yes
            Errand::Plan => design,
            Errand::Check
            | Errand::ReviewPlan
            | Errand::ReviewCode
            | Errand::ReadAgainstPage
            | Errand::Judge
            | Errand::Build => agreed,
            Errand::Verify => None,
        };
        let job = match errand {
            Errand::Plan => JobOrder::Plan {
                other_items: epic.titles_beside(item.id)?,
                answered_spikes: epic.answered_spikes()?,
                write_tests,
                show_designs: settings.shows_designs(),
                change_design: design.and_then(ChangeDesign::of),
                changes: has_changes.then(|| {
                    let left_out = planning.left_out.iter();
                    let left_out = left_out.map(|one| SentChoice::of(one.task, &one.choice));
                    Changes {
                        fix: &planning.to_fix,
                        left_out: left_out.collect(),
                    }
                }),
                plan_as_one: planning.as_one,
                design_changed: planning.design_changed,
                settled: decided.settled,
                answered,
            },
            Errand::Check => JobOrder::Check {
                answered,
                decided,
                asked_for,
            },
            Errand::ReviewPlan => JobOrder::Review {
                tasks,
                decided,
                commands: None,
            },
            Errand::ReviewCode => JobOrder::Review {
                tasks,
                decided,
                commands: Some(commands(folder, item, building)?),
            },
            Errand::ReadAgainstPage => JobOrder::ReadAgainstPage {
                tasks: tasks.unwrap_or_default(),
                settled: decided.settled,
                commands: commands(folder, item, building)?,
                against_page: true,
                write_tests,
                // only this order searches for them
                look_alikes: ItemBranch::new(folder, item.branch(), Some(building))?
                    .look_alikes()?,
            },
            Errand::Verify => {
                texts.acceptance_criteria = None;
                let criteria = (1..).zip(&item.criteria);
                let criteria = criteria.map(|(criterion, one)| Numbered {
                    criterion,
                    text: &one.text,
                });
                numbered = Some(criteria.collect());
                JobOrder::Verify {
                    tasks: tasks.unwrap_or_default(),
                    settled: decided.settled,
                }
            }
            Errand::Judge => {
                let findings = (1..).zip(look.findings());
                let findings = findings.map(|(number, finding)| ToJudge {
                    finding: number,
                    place: &finding.place,
                    what: &finding.what,
                    fails: &finding.fails,
                    rule: finding.rule.as_deref(),
                });
                JobOrder::Judge {
                    tasks,
                    decided,
                    asked_for,
                    findings: findings.collect(),
                    write_tests,
                }
            }
            Errand::Build => JobOrder::Build {
                tasks: to_build(item)?,
                repositories: repositories(item, building),
                write_tests,
                test_command: settings.test_command.as_ref(),
                lint_command: settings.lint_command.as_ref(),
                settled: decided.settled,
                fix: to_fix(building),
                told: &building.told,
                clash: ItemBranch::new(folder, item.branch(), Some(building))?.clashing()?,
                commit_what_was_left: building.job == Job::Leftovers,
            },
        };
        Ok(Self {
            item: ItemToRead {
                id: item.id,
                item_type: item.item_type,
                texts,
                numbered,
            },
            epic: epic.texts(),
            // whoever builds or looks at the code only gets the tasks
            plan: plan.map(SentPlan::of),
            design: shown.map(|design| design.text.as_str()),
            job,
            pages: errand.pages(),
            hand_in: HAND_IN,
        })
    }
}

/// The item's design, once you've said yes to it.
fn agreed_design<'a>(item: &'a Item, settings: &Settings) -> Option<&'a ItemDesign> {
    let design = item.design(settings);
    design.filter(|design| design.is_agreed())
}

/// Every task, done or not, under its number.
fn to_build(item: &Item) -> Result<Vec<ToBuild<'_>>, DatabaseError> {
    let tasks = (1..).zip(item.tasks.all()?);
    let tasks = tasks.map(|(task, one)| ToBuild {
        task,
        text: &one.description,
        done: one.is_done,
    });
    Ok(tasks.collect())
}

/// What's left to fix, each under its place in the list.
fn to_fix(building: &Building) -> Vec<ToFix<'_>> {
    let fixes = (1..).zip(&building.to_fix);
    let left = fixes.filter(|(_, fix)| !fix.is_done);
    left.map(|(number, fix)| ToFix::of(number, fix)).collect()
}

impl<'a> ToFix<'a> {
    fn of(number: usize, fix: &'a Fix) -> Self {
        Self {
            fix: number,
            what: &fix.correction.problem.what,
            would: &fix.correction.problem.fix,
        }
    }
}

/// The git commands that show everything that was built, one for each repository with something to look at.
fn commands(folder: &Path, item: &Item, building: &Building) -> Result<Vec<String>, GitError> {
    let branch = item.branch();
    let mut commands = Vec::new();
    for (place, back) in &building.merges_into {
        let repository = Repository::placed(folder, place);
        if !repository.diff(back, &branch)?.is_empty() {
            let at = repository.folder().display();
            commands.push(format!("git -C '{at}' diff {}", since_left(back, &branch)));
        }
    }
    Ok(commands)
}

/// Where the builder works, each repository with the item's branch.
fn repositories<'a>(item: &Item, building: &'a Building) -> Vec<InRepository<'a>> {
    let branch = item.branch().to_string();
    let places = building.merges_into.keys();
    places
        .map(|place| InRepository {
            folder: if place.is_empty() { "." } else { place },
            branch: branch.clone(),
        })
        .collect()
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

/// Something that's wrong came in without one of its three.
fn not_whole() -> BadResult {
    BadResult::new("each thing that's wrong needs what, would and downside")
}

impl From<ReportError> for BadResult {
    fn from(why: ReportError) -> Self {
        Self::new(match why {
            ReportError::NotOneThing => "report one thing at a time".to_owned(),
            ReportError::BadSuite => {
                "suite is \"passed\" or \"none\", and failing tests go in failing".to_owned()
            }
            ReportError::NotWhole => return not_whole(),
            ReportError::NotStuck => {
                "say what you're stuck on, what you would do and the downside".to_owned()
            }
            ReportError::NoSuchTask(number) => format!("there's no task {number}"),
            ReportError::NoSuchFix(number) => format!("there's no fix {number}"),
            ReportError::NoSuchThing => "there's no such task or fix".to_owned(),
            ReportError::NoDesign => "this item has no design to be stuck on".to_owned(),
            ReportError::NotNew(file) => {
                format!("{file} under not_mine isn't a new file git sees, so take it off the list")
            }
            ReportError::NewFile(file) => format!(
                "{file} is new and not committed. Commit it, delete it if a command of yours made it, or report it under not_mine."
            ),
        })
    }
}

/// In words the planner can go by.
impl From<DesignNotTaken> for BadResult {
    fn from(why: DesignNotTaken) -> Self {
        Self::new(match why {
            DesignNotTaken::TurnedOff => {
                "designs are turned off here, so hand in tasks".to_owned()
            }
            DesignNotTaken::NoText => {
                "the design is blank, so hand it in again with its text".to_owned()
            }
            DesignNotTaken::PickNotInText(question) => format!(
                "\"{question}\" has a pick, so hand in the design with a sentence for it that's in the text word for word"
            ),
            DesignNotTaken::NoReason => "the user had agreed to that design, so hand in the changed one with wrong, which says what turned out wrong".to_owned(),
            DesignNotTaken::NoYesYet => {
                "the user hasn't said yes to the design, so hand in the design, not tasks"
                    .to_owned()
            }
            DesignNotTaken::Answered(DesignAnswer { question, answer }) => {
                return answered_already(&question, &answer);
            }
        })
    }
}

impl From<NotTaken> for Refusal {
    fn from(why: NotTaken) -> Self {
        match why {
            NotTaken::Report(why) => BadResult::from(why).into(),
            NotTaken::Database(error) => error.into(),
        }
    }
}

impl From<NotCounted> for BadResult {
    fn from(why: NotCounted) -> Self {
        Self::new(match why {
            NotCounted::OpenMerge => {
                "a merge is still open: settle the clash and commit it".to_owned()
            }
            NotCounted::Off { repository, branch } => format!("{repository} isn't on {branch}"),
            NotCounted::Uncommitted(files) => {
                format!("commit these first:\n{}", files.join("\n"))
            }
            NotCounted::Git(error) => error.to_string(),
        })
    }
}

fn read(
    errand: Errand,
    result: Value,
    planning: &Planning,
    look: &Look,
    criteria: &[Criterion],
) -> Result<HandedIn, BadResult> {
    match errand {
        Errand::Plan => read_plan(parse(result)?, planning),
        Errand::Check => read_check(parse(result)?, planning.plan.as_ref()),
        Errand::ReviewPlan => read_review(parse(result)?, NamesLine::Sometimes),
        Errand::ReviewCode => read_review(parse(result)?, NamesLine::Never),
        Errand::ReadAgainstPage => {
            let sent: SentReview = parse(result)?;
            let findings = read_findings(sent.findings, NamesLine::Always)?;
            Ok(HandedIn::PageReview(findings))
        }
        Errand::Judge => read_verdicts(parse(result)?, look.findings().count()),
        Errand::Verify => read_criteria(parse(result)?, criteria),
        Errand::Build => {
            let report = Report::try_from(parse::<SentReport>(result)?)?;
            Ok(HandedIn::Report(report))
        }
    }
}

/// A plan as the agents write and read it, with its choices beside the tasks.
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct SentPlan {
    /// How many of the tasks are built. It only goes out.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    built: Option<usize>,
    tasks: Vec<String>,
    choices: Vec<SentChoice>,
    #[serde(skip_serializing)]
    too_big: Option<String>,
    /// In place of tasks.
    #[serde(skip_serializing)]
    design: Option<SentDesign>,
}

/// A design as the planner writes it.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct SentDesign {
    text: String,
    questions: Vec<SentChoice>,
    wrong: String,
}

impl SentDesign {
    fn read(self) -> Result<NewDesign, BadResult> {
        let questions = self.questions.into_iter().map(|mut one| {
            Ok(DesignQuestion {
                sentence: one.sentence.take(),
                choice: one.choice()?,
            })
        });
        let questions = questions.collect::<Result<_, BadResult>>()?;
        Ok(NewDesign::new(self.text, questions, self.wrong)?)
    }
}

impl SentPlan {
    fn of(plan: &Plan) -> Self {
        let tasks = plan.tasks.iter().map(|task| task.text.clone());
        let choices = plan.choices();
        Self {
            built: Some(plan.built()).filter(|&built| built > 0),
            tasks: tasks.collect(),
            choices: choices
                .map(|(task, choice)| SentChoice::of(task, choice))
                .collect(),
            too_big: None,
            design: None,
        }
    }
}

fn read_plan(sent: SentPlan, planning: &Planning) -> Result<HandedIn, BadResult> {
    if let Some(design) = sent.design {
        if !sent.tasks.is_empty() || !sent.choices.is_empty() || sent.too_big.is_some() {
            let why = "a design comes without tasks, choices or too_big";
            return Err(BadResult::new(why));
        }
        return Ok(HandedIn::Design(design.read()?));
    }
    if let Some(why) = sent.too_big {
        if planning.as_one {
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
    let plan = match &planning.plan {
        Some(plan) => plan.with_rest(sent.tasks),
        None => Plan::new(sent.tasks),
    };
    let mut plan = plan.ok_or_else(no_tasks)?;
    for choice in sent.choices {
        choice.add_to(&mut plan)?;
    }
    Ok(HandedIn::Plan(plan))
}

/// A choice as the agents write and read it. A plan's has a task, and a design's has a sentence instead.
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
    case: Case,
    /// The sentence of the design's text that has the pick in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    sentence: Option<String>,
}

impl SentChoice {
    fn of(task: usize, choice: &Choice) -> Self {
        let sent = Self {
            question: choice.question.clone(),
            why: choice.why.clone(),
            task,
            ruling: choice.ruling.clone(),
            case: choice.case,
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

    /// The choice it makes, once it's checked.
    fn choice(self) -> Result<Choice, BadResult> {
        let question = self.question;
        let bad = |what: &str| bad_choice(&question, what);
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
        let choice = Choice::new(question.clone(), self.why, pick, self.case);
        choice.ok_or_else(|| bad(no_reasons))
    }

    /// Gives back what was added.
    fn add_to(self, plan: &mut Plan) -> Result<LeftOut, BadResult> {
        let task = self.task;
        let choice = self.choice()?;
        let added = plan.add(task, choice.clone());
        added.map_err(|why| {
            let what = match why {
                AddChoiceError::NoSuchTask => "belongs to no task of the plan",
                AddChoiceError::TaskIsBuilt => {
                    "belongs to a task that's built already, so leave it out or put it under a later one"
                }
                AddChoiceError::SameQuestion => {
                    "is already the question of a choice, so each one takes its own"
                }
                AddChoiceError::Answered(answer) => {
                    return answered_already(&choice.question, &answer);
                }
            };
            bad_choice(&choice.question, what)
        })?;
        Ok(LeftOut { task, choice })
    }
}

fn bad_choice(question: &str, what: &str) -> BadResult {
    BadResult::new(format!("\"{question}\" {what}"))
}

/// The user has answered it, whether that was about the design or the plan.
fn answered_already(question: &str, answer: &str) -> BadResult {
    let what = format!("isn't a question again, because the user answered it: {answer}");
    bad_choice(question, &what)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentCheck {
    findings: Vec<SentFinding>,
    choices: Vec<SentChoice>,
}

fn read_check(sent: SentCheck, plan: Option<&Plan>) -> Result<HandedIn, BadResult> {
    let findings = read_findings(sent.findings, NamesLine::Sometimes)?;
    // tried on a copy, because the planner gets to add them first
    let mut plan = plan
        .cloned()
        .ok_or_else(|| BadResult::new("there's no plan to check"))?;
    let left_out = sent.choices.into_iter();
    let left_out: Result<_, _> = left_out.map(|choice| choice.add_to(&mut plan)).collect();
    Ok(HandedIn::Check(PlanCheck {
        findings,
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
    rule: Option<String>,
    what: String,
    fails: String,
}

impl From<SentFinding> for Finding {
    fn from(sent: SentFinding) -> Self {
        Self {
            place: sent.place,
            what: sent.what,
            fails: sent.fails,
            rule: sent.rule,
            verdict: None,
        }
    }
}

/// Whether a finding names a line of the page on how to write code.
#[derive(Clone, Copy)]
enum NamesLine {
    /// A review of code looks for bugs.
    Never,
    /// A plan can have a task that goes against the page.
    Sometimes,
    /// The page look finds nothing else.
    Always,
}

fn read_review(sent: SentReview, names_line: NamesLine) -> Result<HandedIn, BadResult> {
    let findings = read_findings(sent.findings, names_line)?;
    let by = Reviewer::Claude;
    Ok(HandedIn::Reviews(vec![Ok(Review { by, findings })]))
}

fn read_findings(sent: Vec<SentFinding>, names_line: NamesLine) -> Result<Vec<Finding>, BadResult> {
    let mut findings: Vec<Finding> = sent.into_iter().map(Into::into).collect();
    if findings.iter().any(|one| is_blank(&one.what)) {
        return Err(BadResult::new("each finding says what is wrong"));
    }
    for finding in &mut findings {
        let is_named = finding.rule.as_deref().is_some_and(|line| !is_blank(line));
        match names_line {
            NamesLine::Never if finding.rule.is_some() => {
                let why = "a finding about code names no line of the page, so leave rule out";
                return Err(BadResult::new(why));
            }
            NamesLine::Always if !is_named => {
                let why = "each finding names the line of the page it goes against";
                return Err(BadResult::new(why));
            }
            NamesLine::Sometimes if !is_named => finding.rule = None,
            _ => {}
        }
    }
    Ok(findings)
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
    case: Option<Case>,
}

/// Each comes under a number from 1 to `count`. They go back in that order, one for each, or `why` they don't.
fn in_order<T>(
    sent: Vec<T>,
    count: usize,
    number: impl Fn(&T) -> usize,
    why: &str,
) -> Result<Vec<T>, BadResult> {
    let not_each = || BadResult::new(why);
    let mut each: Vec<Option<T>> = (0..count).map(|_| None).collect();
    for one in sent {
        let at = number(&one).checked_sub(1);
        match at.and_then(|at| each.get_mut(at)) {
            Some(slot) if slot.is_none() => *slot = Some(one),
            _ => return Err(not_each()),
        }
    }
    let each: Option<Vec<T>> = each.into_iter().collect();
    each.ok_or_else(not_each)
}

/// They come by the number of the finding, and go on in the order of the findings.
fn read_verdicts(sent: SentVerdicts, findings: usize) -> Result<HandedIn, BadResult> {
    let why = "give one verdict for each finding, under its number";
    let each = in_order(sent.verdicts, findings, |one| one.finding, why)?;
    let mut verdicts = Vec::new();
    for one in each {
        let has_both = !is_blank(&one.would) && !is_blank(&one.downside);
        verdicts.push(match one.case {
            _ if one.wrong => Verdict::ProvedWrong,
            Some(case) if has_both => Verdict::Holds {
                fix: one.would,
                downside: one.downside,
                case,
            },
            _ => {
                let why = "a finding that holds needs would, downside and case, which is everyday, rare or rare but serious";
                return Err(BadResult::new(why));
            }
        });
    }
    Ok(HandedIn::Verdicts(verdicts))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentCriteria {
    criteria: Vec<SentCriterion>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentCriterion {
    criterion: usize,
    met: bool,
    saw: String,
    #[serde(default)]
    would: String,
    #[serde(default)]
    downside: String,
}

/// What the check saw of each criterion, which it gives by number.
fn read_criteria(sent: SentCriteria, criteria: &[Criterion]) -> Result<HandedIn, BadResult> {
    let why = "rule each criterion once, under its number";
    let each = in_order(sent.criteria, criteria.len(), |one| one.criterion, why)?;
    let mut checks = Vec::new();
    for (criterion, one) in criteria.iter().zip(each) {
        if is_blank(&one.saw) {
            return Err(BadResult::new("say what each check saw"));
        }
        let problem = (!one.met).then(|| Problem {
            what: in_one_line(&format!("Not met: {} {}", criterion.text, one.saw)),
            fix: in_one_line(&one.would),
            downside: one.downside,
        });
        if !problem.iter().all(Problem::is_whole) {
            return Err(not_whole());
        }
        checks.push(CriterionCheck {
            saw: one.saw,
            problem,
        });
    }
    Ok(HandedIn::Criteria(checks))
}

// --- the outside models ---

/// What one review gets to see: the brief, the item, the agreed design and the work, and nothing else.
fn piece(item: &Item, settings: &Settings, repository: Option<String>, work: &str) -> Piece {
    let brief = include_str!("../../cadence-core/references/reviewer-brief.md");
    let instruction = format!("{brief}\n## The item\n\n{}", item_text(item));
    let design = agreed_design(item, settings).map(|design| {
        let text = &design.text;
        format!("The design the user agreed to:\n\n{text}\n\n")
    });
    let artifact = design.unwrap_or_default() + work;
    Piece {
        repository,
        work: json!({"instruction": instruction, "artifact": artifact}).to_string(),
    }
}

/// Have every outside model that hasn't answered yet review each piece, all at the same time.
fn ask_outside(
    here: &Here,
    project: &Project,
    settings: &Settings,
    depth: ReviewDepth,
    pieces: &[Piece],
    look: &Look,
) -> Vec<Result<Review, Unavailable>> {
    let folder = here.project_folder(project);
    let left = settings.reviewers.iter().flatten();
    let left = left.filter(|one| !look.has_heard_from(one.name));
    let mut asks = Vec::new();
    let mut reviews = Vec::new();
    for reviewer in left {
        let by = reviewer.name;
        let Some(model) = reviewer.model_at(depth.tier) else {
            reviews.push(Err(Unavailable {
                by,
                repository: None,
                why: "no model is saved for it".to_owned(),
            }));
            continue;
        };
        asks.extend(pieces.iter().map(|piece| ToReview {
            by,
            model: &model.id,
            effort: depth.effort,
            piece,
        }));
    }
    let review = here.outside.review;
    reviews.extend(at_once(&asks, |ask| review(&folder, settings, ask)));
    reviews
}

fn item_text(item: &Item) -> String {
    let criteria = item.criteria.iter().map(|one| format!("\n- {}", one.text));
    let criteria: String = criteria.collect();
    let Item {
        title, description, ..
    } = item;
    format!("{title}\n\n{description}\n\nAcceptance criteria:{criteria}")
}

/// Each task under its number.
fn numbered<'a>(tasks: impl Iterator<Item = &'a str>) -> impl Iterator<Item = String> {
    let tasks = (1..).zip(tasks);
    tasks.map(|(number, task)| format!("Task {number}:\n{task}"))
}

/// A piece for each repository that has something on the item's branch, with all the tasks. Without any,
/// the tasks go alone.
fn code_pieces(
    folder: &Path,
    item: &Item,
    building: &Building,
    settings: &Settings,
) -> Outcome<Vec<Piece>> {
    let tasks = item.tasks.all()?.iter();
    let tasks = numbered(tasks.map(|task| task.description.as_str()));
    let tasks = tasks.collect::<Vec<_>>().join("\n\n");
    let branch = item.branch();
    let mut changed = Vec::new();
    for (place, back) in &building.merges_into {
        let repository = Repository::placed(folder, place);
        let diff = repository.diff(back, &branch)?;
        if !diff.is_empty() {
            changed.push((repository, diff));
        }
    }
    if changed.is_empty() {
        return Ok(vec![piece(item, settings, None, &tasks)]);
    }
    let pieces = changed.iter().map(|(repository, diff)| {
        let name = repository.name();
        let others = changed.iter().map(|(other, _)| other.name());
        let others: Vec<String> = others.filter(|other| *other != name).collect();
        let mut text = vec![tasks.clone()];
        if !others.is_empty() {
            let others = others.join(", ");
            text.push(format!("Also changed, and reviewed separately: {others}"));
        }
        text.push(if repository.place().is_empty() {
            diff.clone()
        } else {
            format!(
                "In the repository {name}, with its files named from the project's folder:\n{diff}"
            )
        });
        piece(item, settings, Some(name), &text.join("\n\n"))
    });
    Ok(pieces.collect())
}

fn plan_text(plan: &Plan) -> String {
    let tasks = numbered(plan.tasks.iter().map(|task| task.text.as_str()));
    let choices = plan.choices().filter_map(|(task, choice)| {
        let answer = choice.answer()?;
        let is_yours = choice.ruling.is_some();
        let by = if is_yours {
            ", decided by the user"
        } else {
            ""
        };
        Some(format!(
            "Choice in task {task}{by}: {} {answer}",
            choice.question
        ))
    });
    tasks.chain(choices).collect::<Vec<_>>().join("\n\n")
}
