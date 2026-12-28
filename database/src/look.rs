//! One look at a piece of work: who has to look, what they find, and what of it holds up.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    plan::Choice,
    settings::{Reviewer, Settings, named},
    text::in_one_line,
};

named!(
    /// Who works on an item, by the name route.mjs has for it.
    /// Outside isn't an agent but a command, which asks every outside model.
    Role {
        Planner = "cad-planner",
        PlanChecker = "cad-plan-checker",
        Reviewer = "cad-reviewer",
        Outside = "outside"
    }
);

/// Something that's wrong, what Claude would do about it, and what that costs.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Problem {
    pub what: String,
    #[serde(rename = "would")]
    pub fix: String,
    pub downside: String,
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
    /// None until somebody has tried to prove it wrong.
    pub verdict: Option<Verdict>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Verdict {
    ProvedWrong,
    Holds { fix: String, downside: String },
}

impl Finding {
    /// None when it doesn't hold up.
    fn problem(&self) -> Option<Problem> {
        let Some(Verdict::Holds { fix, downside }) = &self.verdict else {
            return None;
        };
        let Self {
            place, what, fails, ..
        } = self;
        Some(Problem {
            what: in_one_line(&format!("{place}: {what} {fails}")),
            fix: in_one_line(fix),
            downside: downside.clone(),
        })
    }
}

/// An outside model that couldn't review, and why.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Unavailable {
    pub by: Reviewer,
    pub why: String,
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} can't review: {}", self.by.name(), self.why)
    }
}

/// What the plan checker found.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlanCheck {
    pub wrong: Vec<Problem>,
    pub left_out: Vec<LeftOut>,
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
    /// None until the plan checker has handed in.
    pub check: Option<PlanCheck>,
    pub reviews: Vec<Review>,
    pub unavailable: Vec<Unavailable>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            number: 1,
            asked_for: Vec::new(),
            check: None,
            reviews: Vec::new(),
            unavailable: Vec::new(),
        }
    }
}

impl Look {
    /// Whether this one has reviewed, or said that it can't.
    pub fn has_heard_from(&self, reviewer: Reviewer) -> bool {
        let mut reviewed = self.reviews.iter().map(|one| one.by);
        let mut unavailable = self.unavailable.iter().map(|one| one.by);
        reviewed.any(|by| by == reviewer) || unavailable.any(|by| by == reviewer)
    }

    /// Who hasn't handed in yet. After the first look it's the plan checker alone.
    pub fn still_to_look(&self, settings: &Settings) -> Vec<Role> {
        let is_first = self.number == 1;
        let mut outside = settings.reviewers.iter().flatten();
        let is_outside_left = outside.any(|one| !self.has_heard_from(one.name));
        let all = [
            (Role::PlanChecker, self.check.is_none()),
            (
                Role::Reviewer,
                is_first && !self.has_heard_from(Reviewer::Claude),
            ),
            (Role::Outside, is_first && is_outside_left),
        ];
        let left = all.into_iter().filter(|(_, is_left)| *is_left);
        left.map(|(role, _)| role).collect()
    }

    pub fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.reviews.iter().flat_map(|review| &review.findings)
    }

    /// Whether somebody still has to try to prove the findings wrong.
    pub fn is_unjudged(&self) -> bool {
        self.findings().any(|finding| finding.verdict.is_none())
    }

    /// The verdicts are in the order of the findings, one for each.
    pub fn judge(&mut self, verdicts: Vec<Verdict>) {
        let findings = self.reviews.iter_mut();
        let findings = findings.flat_map(|review| &mut review.findings);
        for (finding, verdict) in findings.zip(verdicts) {
            finding.verdict = Some(verdict);
        }
    }

    /// Everything that's wrong: the findings that held up, then what the plan checker found.
    pub fn problems(&self) -> Vec<Problem> {
        let held = self.findings().filter_map(Finding::problem);
        let wrong = self.check.iter().flat_map(|check| check.wrong.clone());
        held.chain(wrong).collect()
    }
}
