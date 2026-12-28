//! What a ready item goes through to get its tasks. What's saved says which step is next, so a run can be cut off anywhere.

use serde_json::json;

use crate::{
    agents, branch,
    epic::Epic,
    item::{Item, Stage},
    look::{Look, Problem, Role},
    planning::{Open, Planning, Ruled, Step},
    project::Project,
    round::{Answers, Asked, Here, Outcome, Question, Refusal, Round, choices, hash_of, open_item},
};

/// The answer that leaves something wrong the way it is.
const LEAVE_IT: &str = "Leave it as it is";

/// Another session only counts while an item is started.
fn check_nobody_works(here: &Here, asked: &Asked, project: &Project) -> Outcome<()> {
    let refuse = |detail: &str| {
        let hint = "wait for it to finish, then try again";
        Err(Refusal::new("busy", detail, hint))
    };
    if asked.agents_working {
        return refuse("A Cadence agent is still working in this session");
    }
    let mut backlog = project.backlog()?.into_iter();
    if !backlog.any(|(_, item)| item.stage() == Stage::Started) {
        return Ok(());
    }
    let own = Some(&asked.session).filter(|session| !session.is_empty());
    let own = own.or(here.outside.session.as_ref());
    let folder = here.project_folder(project);
    let sessions = (here.outside.sessions)().unwrap_or_default();
    let mut others = sessions.iter().filter(|one| Some(&one.session_id) != own);
    if others.any(|one| one.is_at_work_in(&folder)) {
        return refuse("Another Claude Code session is busy in this project");
    }
    Ok(())
}

/// Whether a pick may start anything. `is_planned` says that it goes to the planner, and not to be refined.
pub fn check_pick(here: &Here, asked: &Asked, project: &Project, is_planned: bool) -> Outcome<()> {
    check_nobody_works(here, asked, project)?;
    branch::check_pick(here, project, is_planned)
}

/// One run of one item.
pub struct Run<'a> {
    pub here: &'a Here<'a>,
    pub asked: &'a Asked,
    pub number: &'a str,
}

impl Run<'_> {
    /// A pick starts again whoever didn't hand in.
    pub fn forget_waiting(&self) -> Outcome<()> {
        self.here.change_item(self.number, |item| {
            if let Some(unsettled) = &mut item.unsettled {
                unsettled.waiting_for.clear();
            }
            Ok(())
        })
    }

    /// Take the item as far as it goes before an agent or you have to do something.
    /// Gives the reason back when the story has to be split first.
    pub fn go_on(&self, round: &mut Round) -> Outcome<Option<String>> {
        loop {
            let project = self.here.look()?;
            let (epic, item) = open_item(&project, self.number)?;
            if item.has_tasks {
                // nothing builds them yet
                round.end();
                return Ok(None);
            }
            if is_waiting(&item, round) {
                return Ok(None);
            }
            let planning = item.planning();
            let goes_on = match planning.next(&project.settings) {
                Step::Split(why) => return Ok(Some(why)),
                Step::Ask(open) => self.ask(open, round)?,
                Step::CloseLook => self.close_look(&planning.look, round)?,
                Step::SaveTasks => self.save_tasks(round)?,
                Step::Plan => {
                    let line = self.plan_line(&planning);
                    self.start(&project, epic, &[Role::Planner], line, round)?
                }
                Step::Look(roles) => {
                    let line = format!("Looking over the plan of item {}.", self.number);
                    self.start(&project, epic, &roles, line, round)?
                }
                Step::Judge => {
                    name_unavailable(&planning.look, round);
                    let line = judge_line(&planning.look);
                    self.start(&project, epic, &[Role::Reviewer], line, round)?
                }
            };
            if !goes_on {
                return Ok(None);
            }
        }
    }

    fn plan_line(&self, planning: &Planning) -> String {
        let what = match planning.plan {
            Some(_) => "Changing the plan of",
            None => "Planning",
        };
        format!("{what} item {}.", self.number)
    }

    fn close_look(&self, look: &Look, round: &mut Round) -> Outcome<bool> {
        // with findings, they were named before those were judged
        if look.findings().next().is_none() {
            name_unavailable(look, round);
        }
        self.here.change_item(self.number, |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.planning.get_or_insert_default().close_look();
            Ok(())
        })?;
        Ok(true)
    }

    /// Get onto the branch the agents read, then have Claude start them. The run waits for them from there.
    fn start(
        &self,
        project: &Project,
        epic: &Epic,
        roles: &[Role],
        line: String,
        round: &mut Round,
    ) -> Outcome<bool> {
        if !branch::onto_epic(self.here, self.asked, epic, round)? {
            return Ok(false);
        }
        agents::start(self.here, project, roles, self.number, round)?;
        self.here.change_item(self.number, |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.waiting_for = roles.to_vec();
            Ok(())
        })?;
        round.saved.push(line);
        Ok(false)
    }

    /// Ask what has no ruling yet, and save your rulings once each has one. False means there's still a question.
    fn ask(&self, open: Vec<Open>, round: &mut Round) -> Outcome<bool> {
        let number = self.number;
        let questions = (1..).zip(&open);
        let questions: Vec<Question> = questions.map(|(at, one)| question(at, one)).collect();
        let hash = hash_of(&json!([number, questions]));
        let none = Answers::new();
        let given = self.asked.given_for(&hash).unwrap_or(&none);
        let mut ruled = Vec::new();
        for (one, question) in open.into_iter().zip(questions) {
            match given.get(&question.name) {
                Some(answer) => ruled.push(read_ruling(one, answer)),
                None => round.questions.push(question),
            }
        }
        if !round.questions.is_empty() {
            round.told.insert("hash".into(), hash.into());
            round.unsaved = Some(format!(
                "no ruling was saved, and /cad-next {number} asks again"
            ));
            return Ok(false);
        }
        self.here.change_item(number, |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            let planning = unsettled.planning.get_or_insert_default();
            planning.rule(ruled, &mut unsettled.left_as_it_is);
            Ok(())
        })?;
        Ok(true)
    }

    /// False when Headroom gets to clear here.
    fn save_tasks(&self, round: &mut Round) -> Outcome<bool> {
        let number = self.number;
        let count = self
            .here
            .change_item(number, |item| Ok(item.save_tasks()?))?;
        let tasks = if count == 1 { "task" } else { "tasks" };
        let line = format!("Saved {count} {tasks} for item {number}.");
        round.saved.push(line);
        let is_marked = self.here.mark(&format!("/cadence:cad-next {number}"))?;
        if is_marked {
            round.end();
        }
        Ok(!is_marked)
    }
}

/// Say who hasn't handed in, when somebody hasn't.
fn is_waiting(item: &Item, round: &mut Round) -> bool {
    let unsettled = item.unsettled.iter();
    let waiting: Vec<Role> = unsettled.flat_map(|one| one.waiting_for.clone()).collect();
    if waiting.is_empty() {
        return false;
    }
    let names: Vec<&str> = waiting.iter().map(|role| role.name()).collect();
    let line = format!("Waiting for {}.", names.join(", "));
    round.saved.push(line);
    round.told.insert("waiting".into(), json!(waiting));
    true
}

fn judge_line(look: &Look) -> String {
    match look.findings().count() {
        1 => "Trying to prove 1 finding wrong.".to_owned(),
        many => format!("Trying to prove {many} findings wrong."),
    }
}

/// Say which outside models couldn't review, and why.
fn name_unavailable(look: &Look, round: &mut Round) {
    let lines = look.unavailable.iter().map(ToString::to_string);
    round.saved.extend(lines);
}

/// The pick comes first, so it's the one recommended.
fn question(at: usize, open: &Open) -> Question {
    let ask = match open {
        Open::Choice(choice) => &choice.question,
        Open::StillWrong(problem) => &problem.what,
    };
    let question = Question {
        title: Some(ask.clone()),
        ..Question::new(format!("Choice {at}"), ask)
    };
    match open {
        Open::Choice(choice) => {
            let question = Question {
                reasons: Some(choice.why.clone()).filter(|why| !why.is_empty()),
                ..question
            };
            match &choice.pick {
                Some(pick) => Question {
                    choices: Some(
                        [&pick.answer]
                            .into_iter()
                            .chain(&pick.others)
                            .cloned()
                            .collect(),
                    ),
                    downside: Some(pick.downside.clone()),
                    ..question
                },
                None => Question {
                    required: true,
                    ..question
                },
            }
        }
        Open::StillWrong(problem) => Question {
            choices: choices(&[&problem.fix, LEAVE_IT]),
            reasons: Some("The plan checker still finds this after the plan was changed.".into()),
            downside: Some(problem.downside.clone()),
            ..question
        },
    }
}

fn read_ruling(open: Open, answer: &str) -> Ruled {
    match open {
        Open::Choice(choice) => Ruled::Choice {
            question: choice.question,
            ruling: answer.to_owned(),
        },
        Open::StillWrong(problem) if answer == LEAVE_IT => Ruled::LeaveIt(problem),
        Open::StillWrong(problem) => Ruled::Fix(Problem {
            fix: answer.to_owned(),
            ..problem
        }),
    }
}
