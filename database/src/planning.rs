//! What a started item still has to settle, from picking it to saving its tasks.

use std::mem;

use serde::{Deserialize, Serialize};

use crate::{
    building::{Building, Instead, Job, Stuck},
    item_design::{DesignNotTaken, ItemDesign, WaitingDesign},
    look::{LeftOut, Look, LookStep, PlanCheck, Problem, Role, Work},
    plan::{Choice, Plan},
    settings::Settings,
};

/// What's saved with an item while it's started.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Unsettled {
    /// Who was started and hasn't handed in.
    pub waiting_for: Vec<Role>,
    /// What's wrong that you ruled to leave. The builder has to know it too.
    pub left_as_it_is: Vec<String>,
    /// What you said to do about the plan or the build, oldest first, so no agent goes against it.
    #[serde(default)]
    pub decided: Vec<String>,
    /// What held up and was dropped as rare. You read it once the item is finished.
    #[serde(default)]
    pub dropped: Vec<String>,
    /// Kept once its tasks are saved, in case the design turns out wrong while they're built.
    pub planning: Option<Planning>,
    /// None until the item has its branch.
    pub building: Option<Building>,
    /// Read it through `design`, so it doesn't count while designs are turned off.
    pub design: Option<ItemDesign>,
}

impl Unsettled {
    pub fn design(&self, settings: &Settings) -> Option<&ItemDesign> {
        self.design.as_ref().filter(|_| settings.shows_designs())
    }

    /// What has to happen next while it has no tasks. A design that waits for you comes first.
    pub fn next(&self, settings: &Settings) -> Step {
        let design = self.design(settings);
        if let Some(waiting) = design.and_then(ItemDesign::waiting) {
            return Step::AskDesign(waiting);
        }
        let planning = self.planning.clone().unwrap_or_default();
        planning.next(settings)
    }

    /// Take the planner's plan, which there's none to write while a design still needs your yes.
    pub fn take_plan(&mut self, plan: Plan, settings: &Settings) -> Result<(), DesignNotTaken> {
        let design = self.design(settings);
        if design.is_some_and(|design| !design.is_agreed()) {
            return Err(DesignNotTaken::NoYesYet);
        }
        // what you've ruled on in the plan has to come back, so only what you said about the design counts
        let design = self.design.as_ref();
        // and the planner doesn't hand in the built tasks
        let built = plan.built();
        let handed_in = plan.choices().filter(|(task, _)| *task > built);
        let asked = handed_in.map(|(_, choice)| &choice.question);
        DesignNotTaken::if_answered(asked.map(|question| {
            let answer = design.and_then(|design| design.answer_to(question));
            (question.as_str(), answer)
        }))?;
        self.planning.get_or_insert_default().take_plan(plan);
        Ok(())
    }

    /// Take what the plan checker found. A choice you've answered already wasn't left out.
    pub fn take_plan_check(&mut self, check: PlanCheck) -> Result<(), DesignNotTaken> {
        let asked = check.left_out.iter().map(|one| &one.choice.question);
        DesignNotTaken::if_answered(
            asked.map(|question| (question.as_str(), self.answer_to(question))),
        )?;
        self.planning.get_or_insert_default().look.plan_check = Some(check);
        Ok(())
    }

    /// What you said to this question, about the design or the plan. It counts while designs are turned off too.
    pub fn answer_to(&self, question: &str) -> Option<&str> {
        let on_design = self.design.as_ref();
        let on_design = on_design.and_then(|design| design.answer_to(question));
        on_design.or_else(|| {
            let plan = self.planning.as_ref()?.plan.as_ref()?;
            let mut choices = plan.choices().map(|(_, choice)| choice);
            let choice = choices.find(|choice| choice.question == question)?;
            choice.ruling.as_deref()
        })
    }

    /// Take what you said about the design. A choice left out of the plan that's answered by it isn't asked again.
    pub fn answer_design(&mut self, answers: Vec<String>, words: Option<String>) {
        let Some(design) = &mut self.design else {
            return;
        };
        design.answer(answers, words);
        if let Some(planning) = &mut self.planning {
            let left_out = &mut planning.left_out;
            left_out.retain(|one| design.answer_to(&one.choice.question).is_none());
        }
    }

    /// Take what you said to everything that was open in the plan, and keep it for whoever works on the item later.
    pub fn rule_on_plan(&mut self, ruled: Vec<Ruled>) {
        for one in &ruled {
            match one {
                Ruled::Fix(problem) => self.decided.push(problem.do_this(&problem.fix)),
                Ruled::LeaveIt(problem) => self.left_as_it_is.push(problem.what.clone()),
                // it stays in the plan
                Ruled::Choice { .. } => {}
            }
        }
        self.planning.get_or_insert_default().rule(ruled);
    }

    /// Give the item back to the planner, because its design turned out wrong. What's settled stays.
    pub fn replan(&mut self) {
        let building = self.building.as_mut();
        let fixes = building.map(Building::replan).unwrap_or_default();
        self.planning.get_or_insert_default().replan(fixes);
    }

    /// Close the look at the plan, and keep what it dropped. What you left as it is doesn't count.
    pub fn close_plan_look(&mut self) {
        let done = self.planning.get_or_insert_default().look.close();
        let problems = done.problems().into_iter();
        let problems = problems.filter(|problem| !self.is_left(&problem.what));
        let problems = problems.collect();
        let planning = self.planning.get_or_insert_default();
        planning.keep_look(&done, problems);
        self.keep_dropped(&done);
    }

    /// Whether you left this problem as it is.
    pub fn is_left(&self, what: &str) -> bool {
        self.left_as_it_is.iter().any(|left| left == what)
    }

    /// Save what a closed look dropped, without what's there or left as it is already.
    pub fn keep_dropped(&mut self, look: &Look) {
        for what in look.dropped() {
            if !self.dropped.contains(&what) && !self.is_left(&what) {
                self.dropped.push(what);
            }
        }
    }
}

/// How often a plan gets checked. What's still open after that is yours to settle.
const MOST_CHECKS: u32 = 2;

/// Whose turn it is.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Turn {
    #[default]
    Planner,
    Lookers,
    You,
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

/// Something the planner has to fix in the plan.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlanFix {
    #[serde(flatten)]
    pub problem: Problem,
    /// Left out in what was saved before it was kept.
    #[serde(default)]
    pub decided_by: DecidedBy,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Planning {
    pub turn: Turn,
    /// None until the planner has handed one in.
    pub plan: Option<Plan>,
    /// Why the planner wants the story split.
    pub too_big: Option<String>,
    /// You said no to splitting it.
    pub as_one: bool,
    /// What the planner is sent back with: what to fix, and the choices to add.
    pub to_fix: Vec<PlanFix>,
    pub left_out: Vec<LeftOut>,
    /// The design changed since the plan was written, so each task has to be held against it.
    #[serde(default)]
    pub design_changed: bool,
    /// What's wrong after the planner has had its turn to fix it, so you get asked.
    pub still_wrong: Vec<Problem>,
    pub look: Look,
}

/// What has to happen next.
#[derive(PartialEq, Debug)]
pub enum Step {
    /// The planner writes a plan, or changes the one there is.
    Plan,
    Look(Vec<Role>),
    /// Somebody tries to prove the findings wrong.
    Judge,
    CloseLook,
    /// The story is too big for one plan, and why.
    Split(String),
    Ask(Vec<Open>),
    /// Show you the design and ask whether it's how you'd do it.
    AskDesign(WaitingDesign),
    SaveTasks,
    Build(Job),
    /// Nothing's left to do but merge it.
    Merge,
}

impl From<LookStep> for Step {
    fn from(next: LookStep) -> Self {
        match next {
            LookStep::Look(roles) => Self::Look(roles),
            LookStep::Judge => Self::Judge,
            LookStep::Close => Self::CloseLook,
        }
    }
}

/// Something you haven't ruled on.
#[derive(PartialEq, Debug)]
pub enum Open {
    Choice(Choice),
    StillWrong(Problem),
    /// A test that still fails after the fixes.
    Failing(Problem),
    Stuck(Stuck, Instead),
}

/// What you said to it.
pub enum Ruled {
    Choice {
        question: String,
        ruling: String,
    },
    /// It has to be fixed, the way it says there.
    Fix(Problem),
    LeaveIt(Problem),
}

impl Planning {
    pub fn next(&self, settings: &Settings) -> Step {
        match self.turn {
            Turn::Planner => match &self.too_big {
                Some(why) => Step::Split(why.clone()),
                None => Step::Plan,
            },
            Turn::Lookers => self.look.next(settings, Work::Plan).into(),
            Turn::You => {
                let choices = self.plan.iter().flat_map(Plan::open).map(Open::Choice);
                let wrong = self.still_wrong.iter().cloned().map(Open::StillWrong);
                let open: Vec<Open> = choices.chain(wrong).collect();
                if open.is_empty() {
                    Step::SaveTasks
                } else {
                    Step::Ask(open)
                }
            }
        }
    }

    /// A new plan in place of the old one. What you've ruled stays ruled, and nothing left out gets lost, unless
    /// the design changed: that can have settled it, and only the planner knows.
    pub fn take_plan(&mut self, new: Plan) {
        let mut plan = match self.plan.take() {
            Some(mut plan) => {
                plan.replace(new);
                plan
            }
            None => new,
        };
        let left_out = mem::take(&mut self.left_out);
        if !self.design_changed {
            for LeftOut { task, choice } in left_out {
                plan.keep(task, choice);
            }
        }
        self.plan = Some(plan);
        let fixes = mem::take(&mut self.to_fix).into_iter();
        self.look.asked_for = fixes.map(|fix| fix.problem).collect();
        self.design_changed = false;
        self.pass_on();
    }

    /// Back to the planner for a changed design, with these fixes behind the ones there are. A plan that was
    /// looked at gets one more look, by the plan checker only.
    pub fn replan(&mut self, fixes: Vec<PlanFix>) {
        self.to_fix.extend(fixes);
        self.turn = Turn::Planner;
        self.design_changed = self.plan.is_some();
        self.look.number = self.look.number.min(MOST_CHECKS);
    }

    /// Give the turn to whoever's next with a plan that nobody has to change first.
    fn pass_on(&mut self) {
        let has_open = self
            .plan
            .as_ref()
            .is_some_and(|plan| !plan.open().is_empty());
        let is_asked_first = self.look.is_first() && has_open;
        let is_checked_enough = self.look.number > MOST_CHECKS;
        self.turn = if is_asked_first || is_checked_enough {
            Turn::You
        } else {
            Turn::Lookers
        };
    }

    /// You said whether the story gets split.
    pub fn answer_split(&mut self, is_split: bool) {
        self.too_big = None;
        self.as_one = !is_split;
    }

    /// What the first look finds goes to the planner without asking you. What the second one finds, you get asked.
    /// Choices that take their pick don't send it back by themselves.
    pub fn keep_look(&mut self, done: &Look, problems: Vec<Problem>) {
        let checked = done.plan_check.iter();
        let left_out = checked.flat_map(|check| check.left_out.clone());
        let left_out: Vec<LeftOut> = left_out.collect();
        self.turn = Turn::You;
        if done.is_first() {
            let mut choices = left_out.iter().map(|one| &one.choice);
            if !problems.is_empty() || !choices.all(Choice::takes_its_pick) {
                self.turn = Turn::Planner;
                let fixes = problems.into_iter().map(|problem| PlanFix {
                    problem,
                    decided_by: DecidedBy::Check,
                });
                self.to_fix = fixes.collect();
                self.left_out = left_out;
                return;
            }
        } else {
            for problem in problems {
                let mut asked = self.still_wrong.iter();
                if !asked.any(|one| one.what == problem.what) {
                    self.still_wrong.push(problem);
                }
            }
        }
        if let Some(plan) = &mut self.plan {
            for LeftOut { task, choice } in left_out {
                plan.keep(task, choice);
            }
        }
    }

    /// Take what you said to everything that was open. The planner gets another turn when the plan has to change,
    /// and otherwise it's passed on as it is.
    fn rule(&mut self, ruled: Vec<Ruled>) {
        self.still_wrong.clear();
        let mut has_to_change = false;
        for one in ruled {
            match one {
                Ruled::Choice { question, ruling } => {
                    let plan = self.plan.as_mut();
                    let Some(choice) = plan.and_then(|plan| plan.choice_mut(&question)) else {
                        continue;
                    };
                    has_to_change |= !choice.is_pick(&ruling);
                    choice.ruling = Some(ruling);
                }
                Ruled::Fix(problem) => {
                    has_to_change = true;
                    self.to_fix.push(PlanFix {
                        problem,
                        decided_by: DecidedBy::You,
                    });
                }
                Ruled::LeaveIt(_) => {}
            }
        }
        if has_to_change {
            self.turn = Turn::Planner;
        } else {
            self.pass_on();
        }
    }
}
