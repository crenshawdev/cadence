//! One look at a piece of work: who has to look, what they find, and what of it holds up.

use std::{fmt, mem};

use serde::{Deserialize, Serialize};

use crate::{
    case::Case,
    plan::Choice,
    settings::{AgentModel, Effort, Reviewer, Settings, named},
    text::in_one_line,
};

named!(
    /// Who works on an item. Most have an agent of their own, and `agent()` covers the rest.
    /// Outside isn't an agent but a command, which asks every outside model.
    Role {
        Planner = "cad-planner",
        PlanChecker = "cad-plan-checker",
        Reviewer = "cad-reviewer",
        PageReviewer = "page-reviewer",
        Judge = "judge",
        Builder = "cad-executor",
        Verifier = "cad-verifier",
        Outside = "outside"
    }
);

impl Role {
    /// Whose agent does the work. The page reviewer and the judge borrow the reviewer's.
    pub fn agent(self) -> Self {
        match self {
            Self::PageReviewer | Self::Judge => Self::Reviewer,
            own => own,
        }
    }

    /// The name of its agent's file in agents/ that thinks this hard.
    pub fn agent_file(self, effort: Effort) -> String {
        let agent = self.agent();
        let without_suffix = match agent {
            Self::PlanChecker => Effort::Low,
            _ => Effort::High,
        };
        if effort == without_suffix {
            agent.name().to_owned()
        } else {
            format!("{}-{}", agent.name(), effort.name())
        }
    }

    /// What its agent runs on and how hard that thinks. None for the outside models, which have no agent.
    pub fn runs_on(self, settings: &Settings) -> Option<(AgentModel, Effort)> {
        let (model, effort) = match self.agent() {
            Self::Planner => (settings.planner_model(), settings.planner_effort()),
            Self::PlanChecker => (
                settings.plan_checker_model(),
                settings.plan_checker_effort(),
            ),
            Self::Reviewer | Self::PageReviewer | Self::Judge => {
                (settings.reviewer_model(), settings.reviewer_effort())
            }
            Self::Builder => (settings.executor_model(), settings.executor_effort()),
            Self::Verifier => (settings.verifier_model(), settings.verifier_effort()),
            Self::Outside => return None,
        };
        Some((model, effort))
    }
}

/// Something that's wrong, what Claude would do about it, and what that costs.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Problem {
    pub what: String,
    #[serde(rename = "would")]
    pub fix: String,
    pub downside: String,
}

impl Problem {
    /// You can't rule on one that leaves any of the three out.
    pub fn is_whole(&self) -> bool {
        let all = [&self.what, &self.fix, &self.downside];
        all.iter().all(|text| !text.trim().is_empty())
    }

    /// What you said to do about it, the way the agents read it.
    pub fn do_this(&self, would: &str) -> String {
        format!("{} Do this: {would}", self.what)
    }
}

/// Who decided how something wrong with the plan or the code gets fixed.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum DecidedBy {
    /// It comes straight from whoever looked at it, so you haven't read it.
    #[default]
    #[serde(rename = "check")]
    Check,
    #[serde(rename = "user")]
    You,
}

/// Something wrong with the plan or the code that has to be fixed, and who decided how.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Correction {
    #[serde(flatten)]
    pub problem: Problem,
    /// Left out in what was saved before it was kept.
    #[serde(default)]
    pub decided_by: DecidedBy,
}

/// What a reviewer found. Empty means there's nothing wrong, and never that it couldn't look.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Review {
    pub by: Reviewer,
    pub findings: Vec<Finding>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub place: String,
    pub what: String,
    /// How it goes wrong.
    pub fails: String,
    /// The line of the page on how to write code that it goes against. None for a bug.
    pub rule: Option<String>,
    /// None until somebody has tried to prove it wrong.
    pub verdict: Option<Verdict>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Verdict {
    ProvedWrong,
    Holds {
        fix: String,
        downside: String,
        #[serde(default)]
        case: Case,
    },
}

impl Finding {
    /// Where it is, what's wrong and how it fails, as you read it.
    fn in_words(&self) -> String {
        let Self {
            place,
            what,
            fails,
            rule,
            ..
        } = self;
        let against = rule
            .as_ref()
            .map(|line| format!(" It goes against: {line}"));
        let against = against.unwrap_or_default();
        in_one_line(&format!("{place}: {what} {fails}{against}"))
    }

    /// What you get to read about one that holds up and is dropped, because it would hardly ever happen.
    /// What goes against the page never is.
    pub fn dropped(&self) -> Option<String> {
        let is_rare = matches!(
            self.verdict,
            Some(Verdict::Holds {
                case: Case::Rare,
                ..
            })
        );
        (is_rare && self.rule.is_none()).then(|| self.in_words())
    }

    /// None when it doesn't hold up, or is dropped.
    fn problem(&self) -> Option<Problem> {
        let Some(Verdict::Holds { fix, downside, .. }) = &self.verdict else {
            return None;
        };
        if self.dropped().is_some() {
            return None;
        }
        Some(Problem {
            what: self.in_words(),
            fix: in_one_line(fix),
            downside: downside.clone(),
        })
    }
}

/// An outside model that couldn't review, and why.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Unavailable {
    pub by: Reviewer,
    /// Whose change it couldn't review. None when it's about no single one.
    #[serde(default)]
    pub repository: Option<String>,
    pub why: String,
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} can't review", self.by.name())?;
        if let Some(repository) = &self.repository {
            write!(f, " the change in {repository}")?;
        }
        write!(f, ": {}", self.why)
    }
}

/// What the plan checker found.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlanCheck {
    pub findings: Vec<Finding>,
    pub left_out: Vec<LeftOut>,
}

/// What the check saw of one criterion.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CriterionCheck {
    pub saw: String,
    /// None when it's met.
    pub problem: Option<Problem>,
}

/// What's being looked at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Work {
    Plan,
    Code,
}

/// What a look comes to next.
pub enum LookStep {
    Look(Vec<Role>),
    /// Somebody tries to prove the findings wrong.
    Judge,
    Close,
}

/// A choice the plan makes without saying so, and the number of its task.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LeftOut {
    pub task: usize,
    pub choice: Choice,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Look {
    /// 1 is the first, and the only one everybody looks at.
    pub number: u32,
    /// What had to be fixed before it, so the checker can tell whether it was.
    pub asked_for: Vec<Problem>,
    /// What changed in the plan before it. None when the checker has to go through the whole plan.
    #[serde(default)]
    pub plan_changes: Option<String>,
    /// None until the plan checker has handed in.
    pub plan_check: Option<PlanCheck>,
    /// One for each criterion of the code. None until the verifier has handed in, and an item without
    /// criteria hands in an empty list.
    pub criteria: Option<Vec<CriterionCheck>>,
    pub reviews: Vec<Review>,
    pub unavailable: Vec<Unavailable>,
    /// What the page look found, or none until it hands in. Each build only gets the one.
    pub page_review: Option<Vec<Finding>>,
}

impl Default for Look {
    fn default() -> Self {
        Self::numbered(1)
    }
}

/// A look's findings, through `iter` or `iter_mut`: the bugs, then what's against the page, then what
/// the plan checker found. Verdicts are matched to findings by this order.
macro_rules! findings_of {
    ($look:expr, $iter:ident) => {
        $look
            .reviews
            .$iter()
            .flat_map(|review| review.findings.$iter())
            .chain($look.page_review.$iter().flatten())
            .chain(
                $look
                    .plan_check
                    .$iter()
                    .flat_map(|check| check.findings.$iter()),
            )
    };
}

impl Look {
    /// One that nobody has looked at yet.
    pub const fn numbered(number: u32) -> Self {
        Self {
            number,
            asked_for: Vec::new(),
            plan_changes: None,
            plan_check: None,
            criteria: None,
            reviews: Vec::new(),
            unavailable: Vec::new(),
            page_review: None,
        }
    }

    /// Empty it for new commits. What the page look found stays, to be proved wrong again on those.
    pub fn start_over(&mut self) {
        let mut page_review = self.page_review.take();
        for finding in page_review.iter_mut().flatten() {
            finding.verdict = None;
        }
        *self = Self {
            page_review,
            ..Self::numbered(self.number)
        };
    }

    /// The one that goes over all of it. The later ones only follow up.
    pub fn is_first(&self) -> bool {
        self.number == 1
    }

    /// Start the next one, and hand back this one.
    pub fn close(&mut self) -> Self {
        mem::replace(self, Self::numbered(self.number + 1))
    }

    /// Who still has to look, then somebody proves the findings wrong, then it gets closed.
    pub fn next(&self, settings: &Settings, work: Work) -> LookStep {
        let left = self.still_to_look(settings, work);
        if !left.is_empty() {
            LookStep::Look(left)
        } else if self.is_unjudged() {
            LookStep::Judge
        } else {
            LookStep::Close
        }
    }

    /// Whether this one has reviewed, or said that it can't.
    pub fn has_heard_from(&self, reviewer: Reviewer) -> bool {
        let mut reviewed = self.reviews.iter().map(|one| one.by);
        let mut unavailable = self.unavailable.iter().map(|one| one.by);
        reviewed.any(|by| by == reviewer) || unavailable.any(|by| by == reviewer)
    }

    /// Who hasn't handed in yet. After the first look a plan only gets its checker, and code only ever
    /// gets the one.
    fn still_to_look(&self, settings: &Settings, work: Work) -> Vec<Role> {
        let is_first = self.is_first();
        let is_plan = work == Work::Plan;
        let mut outside = settings.reviewers.iter().flatten();
        let is_outside_left = outside.any(|one| !self.has_heard_from(one.name));
        let all = [
            (Role::PlanChecker, is_plan && self.plan_check.is_none()),
            (
                Role::Reviewer,
                is_first && !self.has_heard_from(Reviewer::Claude),
            ),
            (Role::PageReviewer, !is_plan && self.page_review.is_none()),
            (Role::Verifier, !is_plan && self.criteria.is_none()),
            (Role::Outside, is_first && is_outside_left),
        ];
        let left = all.into_iter().filter(|(_, is_left)| *is_left);
        left.map(|(role, _)| role).collect()
    }

    pub fn findings(&self) -> impl Iterator<Item = &Finding> {
        findings_of!(self, iter)
    }

    /// What of all the findings is dropped as rare.
    pub fn dropped(&self) -> impl Iterator<Item = String> {
        self.findings().filter_map(Finding::dropped)
    }

    /// Whether somebody still has to try to prove the findings wrong.
    fn is_unjudged(&self) -> bool {
        self.findings().any(|finding| finding.verdict.is_none())
    }

    /// The verdicts are in the order of the findings, one for each.
    pub fn judge(&mut self, verdicts: Vec<Verdict>) {
        for (finding, verdict) in findings_of!(self, iter_mut).zip(verdicts) {
            finding.verdict = Some(verdict);
        }
    }

    /// What of all the findings held up, in their order.
    pub fn problems(&self) -> Vec<Problem> {
        self.findings().filter_map(Finding::problem).collect()
    }
}
