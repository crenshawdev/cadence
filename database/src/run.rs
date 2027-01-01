//! What a ready item goes through to get its tasks. What's saved says which step is next, so a run can be cut off anywhere.

use serde_json::json;

use crate::{
    agents,
    branch::{self, EpicSettled, ItemBranch},
    building::{Answered, Building, Doing, Instead, Job, Reply},
    design::Design,
    edit::{Verdict, verdict},
    epic::Epic,
    item::Item,
    item_design::{ItemDesign, WaitingDesign},
    look::{Look, Problem, Role},
    plan::Plan,
    planning::{Open, Ruled, Step},
    project::Project,
    repository::GitError,
    round::{
        Answers, Asked, Here, Outcome, Question, Round, check_nobody_works, choices, hash_of,
        open_item,
    },
    settings::Settings,
    text::{Editable, in_one_line, paragraphs},
};

/// Whether a pick may start anything. `is_planned` says that it goes to the planner, and not to be refined.
/// `picked` is None for an epic. After Cadence's own clear it's still the same run, and that was checked
/// when it started, so nothing is checked again.
pub fn check_pick(
    here: &Here,
    asked: &Asked,
    project: &Project,
    is_planned: bool,
    picked: Option<&Item>,
) -> Outcome<()> {
    if here.outside.is_after_clear {
        return Ok(());
    }
    check_nobody_works(here, asked, project)?;
    branch::check_pick(here, project, is_planned, picked)
}

/// What a look at the item comes to.
enum Next {
    Step(Step),
    /// Something was saved that everything else goes by.
    LookAgain,
    /// There's a question first.
    Asking,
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
            if is_waiting(&item, round) {
                return Ok(None);
            }
            let settings = self.here.all_projects()?.settings_for(&project);
            let step = match self.what_next(&project, &settings, epic, &item, round)? {
                Next::Step(step) => step,
                Next::LookAgain => continue,
                Next::Asking => return Ok(None),
            };
            // what's being looked at, and whose branch they have to be on to read it
            let look = item.look();
            let reads = item.own_building().is_none().then_some((epic, &item));
            let goes_on = match step {
                Step::Split(why) => return Ok(Some(why)),
                Step::Ask(open) if item.has_tasks => self.ask_about_build(&item, open, round)?,
                Step::Ask(open) => self.ask_about_plan(open, round)?,
                Step::AskDesign(design) => self.ask_about_design(&item, design, round)?,
                Step::CloseLook => self.close_look(&item, look, round)?,
                Step::SaveTasks => {
                    self.save_tasks(round)?;
                    if round.reach(self.here.safe_point(Some(self.number))) {
                        return Ok(None);
                    }
                    // the lines about the tasks are only said once, so a refusal keeps them
                    let went = self.go_on(round);
                    return went.map_err(|why| round.stopped_by(why));
                }
                Step::Plan => {
                    let line = self.plan_line(&item, &settings);
                    self.start(&project, reads, &[Role::Planner], line, round)?
                }
                Step::Look(roles) => {
                    // built in this run and not reviewed yet. A pick didn't just build it
                    let is_built = item.has_tasks && !self.asked.is_pick;
                    if is_built && round.reach(self.here.safe_point(Some(self.number))) {
                        let line = format!("Item {} is built. The review comes next.", self.number);
                        round.saved.push(line);
                        return Ok(None);
                    }
                    let what = if item.has_tasks {
                        "Reviewing and checking"
                    } else {
                        "Looking over the plan of"
                    };
                    let line = format!("{what} item {}.", self.number);
                    self.start(&project, reads, &roles, line, round)?
                }
                Step::Judge => {
                    name_unavailable(look, round);
                    let line = judge_line(look);
                    self.start(&project, reads, &[Role::Judge], line, round)?
                }
                Step::Build(job) => {
                    let line = self.build_line(&item, job)?;
                    self.change_building(|building| building.job = job)?;
                    self.start(&project, None, &[Role::Builder], line, round)?
                }
                Step::Merge => {
                    self.finish(&project, &item, round)?;
                    round.end();
                    false
                }
            };
            if !goes_on {
                return Ok(None);
            }
        }
    }

    /// Get onto the branch the item is worked on, and see what comes next there. Without one of its own it's
    /// planned on the one its work goes on, and gets its own once it has tasks.
    fn what_next(
        &self,
        project: &Project,
        settings: &Settings,
        epic: &Epic,
        item: &Item,
        round: &mut Round,
    ) -> Outcome<Next> {
        let Some(building) = item.own_building() else {
            if !item.has_tasks {
                return Ok(Next::Step(item.next_to_plan(settings)));
            }
            if !branch::onto_epic(self.here, self.asked, epic, Some(item), round)? {
                return Ok(Next::Asking);
            }
            self.make_branch(project, item, round)?;
            return Ok(Next::LookAgain);
        };
        let branch = self.item_branch(project, item, building)?;
        if let Some(first) = self.onto_its_branch(epic, item, &branch, building, round)? {
            return Ok(first);
        }
        if item.has_tasks {
            self.what_to_build(settings, item, building, &branch)
        } else {
            // nothing gets merged in under the planner's feet
            Ok(Next::Step(item.next_to_plan(settings)))
        }
    }

    /// Get onto the item's own branch, with the one it goes back into settled first. None means you're on it.
    fn onto_its_branch(
        &self,
        epic: &Epic,
        item: &Item,
        branch: &ItemBranch,
        building: &Building,
        round: &mut Round,
    ) -> Outcome<Option<Next>> {
        match branch::settle_epic(self.here, self.asked, epic, item, &branch.name, round)? {
            EpicSettled::Asking => return Ok(Some(Next::Asking)),
            EpicSettled::NoRepository => {}
            // the item goes back into its patch's branch, or that of the epic it's in now
            EpicSettled::Branch(epic_branch) => {
                let places = branch.places_with(&epic_branch)?;
                if building.goes_back_elsewhere(&epic_branch, &places) {
                    self.change_building(|saved| saved.follow(&epic_branch, &places))?;
                    return Ok(Some(Next::LookAgain));
                }
            }
        }
        round.saved.extend(branch.get_onto(&self.asked.project)?);
        Ok(None)
    }

    /// Bring in what the epic's branch gained, and see what the build needs on the commits it's at then.
    fn what_to_build(
        &self,
        settings: &Settings,
        item: &Item,
        building: &Building,
        branch: &ItemBranch,
    ) -> Outcome<Next> {
        // what you answered gets saved before a merge can clash and take the question away
        let is_answering = self.asked.given.is_some()
            && (!item.still_failing().is_empty() || building.stuck.is_some());
        if !is_answering {
            branch.bring_in()?;
        }
        let standing = branch.standing()?;
        if building.looking_at != standing.commits {
            self.change_building(|building| building.look_at(&standing.commits))?;
            return Ok(Next::LookAgain);
        }
        Ok(Next::Step(item.next(settings, &standing)?))
    }

    /// Merge the item back and close it. When git won't merge, you just hear why.
    fn finish(&self, project: &Project, item: &Item, round: &mut Round) -> Outcome<()> {
        let branch = self.item_branch(project, item, &item.building())?;
        if let Err(error) = branch.merge_back(&item.merge_message()) {
            round.saved.extend(self.not_merged(&error));
            return Ok(());
        }
        // saved before the branch goes, so a refusal here still leaves you something to go back to
        let finished = self
            .here
            .change_item(self.number, |item| Ok(item.finish()))?;
        branch.delete();
        self.here.forget_design(self.number);
        round.saved.extend(finished.lines());
        round.reach(self.here.safe_point(None));
        Ok(())
    }

    fn not_merged(&self, error: &GitError) -> [String; 2] {
        let number = self.number;
        [
            format!("Item {number} isn't merged. Git said:\n{error}"),
            format!("/cad-next {number} merges it once that's sorted out."),
        ]
    }

    /// The item's branch, in the repositories it was made in.
    fn item_branch(
        &self,
        project: &Project,
        item: &Item,
        building: &Building,
    ) -> Outcome<ItemBranch> {
        let folder = self.here.project_folder(project);
        Ok(ItemBranch::new(&folder, item.branch(), Some(building))?)
    }

    fn change_building(&self, change: impl FnOnce(&mut Building)) -> Outcome<()> {
        self.here.change_item(self.number, |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            change(unsettled.building.get_or_insert_default());
            Ok(())
        })
    }

    fn build_line(&self, item: &Item, job: Job) -> Outcome<String> {
        let number = self.number;
        Ok(match job {
            Job::Clash => format!("Settling a clash in item {number}."),
            Job::Leftovers => format!("Committing what was left of item {number}."),
            Job::Tasks => {
                let tasks = item.tasks.all()?;
                let done = tasks.iter().filter(|task| task.is_done).count();
                let all = tasks.len();
                format!("Building item {number}: {done} of {all} tasks are done.")
            }
            Job::Fixes => {
                let fixes = item.building().to_fix;
                let broken = fixes.iter().filter(|fix| !fix.is_done).count();
                let things = if broken == 1 { "thing" } else { "things" };
                format!("Fixing {broken} {things} in item {number}.")
            }
            Job::Suite => format!("Running the test suite for item {number}."),
        })
    }

    /// Make the item's branch off the one its work goes on, and save what it came off.
    fn make_branch(&self, project: &Project, item: &Item, round: &mut Round) -> Outcome<()> {
        let folder = self.here.project_folder(project);
        let branch = ItemBranch::new(&folder, item.branch(), None)?;
        // the epic's branch may have been asked for just now, so read it again
        let project = self.here.look()?;
        let (epic, item) = open_item(&project, self.number)?;
        // an epic only goes without one when there's no repository to put it in
        let onto = epic.branch_of(&item).ok_or_else(branch::no_repository)?;
        let merges_into = branch.make(&project, onto)?;
        let new = Building::new(merges_into, branch.untracked()?);
        self.change_building(|building| *building = new)?;
        let line = format!("Made {} and switched to it", branch.name);
        round.saved.push(line);
        Ok(())
    }

    fn plan_line(&self, item: &Item, settings: &Settings) -> String {
        let design = item.design(settings);
        let what = if design.is_some_and(ItemDesign::has_to_change) {
            "Changing the design of"
        } else if item.planning().plan.is_some() {
            "Changing the plan of"
        } else {
            "Planning"
        };
        format!("{what} item {}.", self.number)
    }

    fn close_look(&self, item: &Item, look: &Look, round: &mut Round) -> Outcome<bool> {
        // with findings, they were named before those were judged
        if look.findings().next().is_none() {
            name_unavailable(look, round);
        }
        let has_tasks = item.has_tasks;
        self.here.change_item(self.number, |item| {
            if has_tasks {
                item.close_look();
            } else {
                item.unsettled.get_or_insert_default().close_plan_look();
            }
            Ok(())
        })?;
        Ok(true)
    }

    /// Have Claude start them, and the run waits for them from there. `reads` says whose branch they read the
    /// code on, and you're put on it first. With a building there's none, you're on the item's already.
    fn start(
        &self,
        project: &Project,
        reads: Option<(&Epic, &Item)>,
        roles: &[Role],
        line: String,
        round: &mut Round,
    ) -> Outcome<bool> {
        if let Some((epic, item)) = reads
            && !branch::onto_epic(self.here, self.asked, epic, Some(item), round)?
        {
            return Ok(false);
        }
        agents::start(self.here, project, roles, self.number, round)?;
        let doing = self.here.change_item(self.number, |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.waiting_for = roles.to_vec();
            Ok(item.doing()?)
        })?;
        let doing = doing.as_ref().map(Doing::in_words);
        round.told.insert("doing".into(), json!(doing));
        round.saved.push(line);
        Ok(false)
    }

    /// Ask what's open about the plan, and save your rulings once each has one.
    /// False means the run ends here, on a question.
    fn ask_about_plan(&self, open: Vec<Open>, round: &mut Round) -> Outcome<bool> {
        let questions = questions(&open);
        let hash = hash_of(&json!([self.number, questions]));
        let Some(answers) = self.answers(hash, questions, "ruling", round) else {
            return Ok(false);
        };
        let ruled = open.into_iter().zip(&answers);
        let ruled = ruled.filter_map(|(one, answer)| match one {
            Open::Choice(choice) => Some(Ruled::Choice {
                question: choice.question,
                ruling: answer.clone(),
            }),
            Open::StillWrong(problem) => Some(read_ruling(problem, answer)),
            // these are only open once it's being built
            Open::Failing(_) | Open::Stuck(..) => None,
        });
        let ruled: Vec<Ruled> = ruled.collect();
        self.here.change_item(self.number, |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            let planning = unsettled.planning.get_or_insert_default();
            planning.rule(ruled, &mut unsettled.left_as_it_is);
            Ok(())
        })?;
        Ok(true)
    }

    /// Show you the design that waits, ask what's open about it and whether it's how you'd do it.
    /// False means the run ends here, on a question.
    fn ask_about_design(
        &self,
        item: &Item,
        design: WaitingDesign,
        round: &mut Round,
    ) -> Outcome<bool> {
        let number = self.number;
        let open = &design.questions;
        let choices_left = open.iter().map(|one| Open::Choice(one.choice.clone()));
        let mut questions = questions(&choices_left.collect::<Vec<_>>());
        // the program can't tell whether the sentence says what the pick does, but you can
        for (question, one) in questions.iter_mut().zip(open) {
            if let Some(sentence) = &one.sentence {
                let reasons = question.reasons.take().unwrap_or_default();
                let says = format!("The design says: {sentence}");
                question.reasons = Some(paragraphs([reasons, says]));
            }
        }
        questions.push(design_question(design.number, design.was_wrong.as_deref()));
        // new text starts the versions at 1 again, so the item's own goes in too
        let shown = json!([number, item.texts(), design.number, design.text, questions]);
        let hash = hash_of(&shown);
        let answered = self.asked.given_for(&hash);
        let answered = answered.and_then(|given| given.get(DESIGN));

        if !self.asked.waits && self.asked.hash != hash {
            self.here.show_design(number, &design.text)?;
            let line = format!("The design of item {number} is open in its own window.");
            round.saved.push(line);
        } else if self.asked.waits && answered.is_none() {
            let file = self.here.write_design(number, &design.text)?;
            round
                .saved
                .push(Design::without_diagrams(&design.text, &file));
        }

        // your words are only asked for after a no
        if answered.is_some_and(|answer| matches!(verdict(answer), Verdict::No)) {
            questions.push(different_question(design.number));
        }
        let Some(mut answers) = self.answers(hash, questions, "answer", round) else {
            return Ok(false);
        };
        let rest = answers.split_off(open.len());
        let words = match verdict(&rest[0]) {
            Verdict::Yes => None,
            Verdict::No => rest.get(1).cloned(),
            Verdict::Words(words) => Some(words.to_owned()),
        };
        self.here.change_item(number, |item| {
            let design = item.unsettled.as_mut().and_then(|one| one.design.as_mut());
            if let Some(design) = design {
                design.answer(answers, words);
            }
            Ok(())
        })?;
        Ok(true)
    }

    /// Ask what's open about the build, and carry out your answers once each has one.
    /// False means the run ends here, on a question or because you stopped it.
    fn ask_about_build(&self, item: &Item, open: Vec<Open>, round: &mut Round) -> Outcome<bool> {
        let number = self.number;
        let mut questions = questions(&open);
        // what you've answered on this build is in it, so an old answer doesn't count for the same words later
        let decided = item.own_building().map(|building| &building.decided);
        let left = item.unsettled.as_ref().map(|one| &one.left_as_it_is);
        let hash = hash_of(&json!([number, decided, left, questions]));
        // a criterion's new words are asked once you've said you'd change it, under the same hash,
        // or your first answer would stop counting and you'd be asked forever
        if let Some(given) = self.asked.given_for(&hash) {
            let changed = (1..).zip(open.iter().zip(&questions));
            let changed = changed.filter_map(|(at, (one, first))| {
                let Open::Stuck(_, instead @ Instead::Reword(old)) = one else {
                    return None;
                };
                (given.get(&first.name)? == instead.choice()).then(|| reword_question(at, old))
            });
            let changed: Vec<Question> = changed.collect();
            questions.extend(changed);
        }
        let Some(answers) = self.answers(hash, questions, "answer", round) else {
            return Ok(false);
        };
        let (answers, new_words) = answers.split_at(open.len());
        let mut new_words = new_words.iter();
        let replies = open.into_iter().zip(answers);
        let replies = replies.filter_map(|(one, answer)| match one {
            Open::Failing(problem) => {
                let reply = read_reply(&problem, &FOR_A_TEST, answer, &mut new_words);
                Some(Answered::Failing(problem, reply))
            }
            Open::Stuck(stuck, instead) => {
                let reply = read_reply(&stuck.problem, &instead, answer, &mut new_words);
                Some(Answered::Stuck(stuck, reply))
            }
            // and these only while it's being planned
            Open::Choice(_) | Open::StillWrong(_) => None,
        });
        let replies: Vec<Answered> = replies.collect();
        let is_stopping = replies
            .iter()
            .any(|one| matches!(one, Answered::Stuck(_, Reply::Stop)));
        self.here.change_item(number, |item| {
            item.rule(replies);
            Ok(())
        })?;
        if is_stopping {
            let line = format!("Stopped. /cad-next {number} starts the builder again.");
            round.end_with(line);
        }
        Ok(!is_stopping)
    }

    /// The answers to these, which only count for what this hash names. None while one is still open.
    fn answers(
        &self,
        hash: String,
        questions: Vec<Question>,
        what: &str,
        round: &mut Round,
    ) -> Option<Vec<String>> {
        let none = Answers::new();
        let given = self.asked.given_for(&hash).unwrap_or(&none);
        let mut answers = Vec::new();
        for question in questions {
            match given.get(&question.name) {
                Some(answer) => answers.push(answer.clone()),
                None => round.questions.push(question),
            }
        }
        if round.questions.is_empty() {
            return Some(answers);
        }
        round.told.insert("hash".into(), hash.into());
        round.unsaved = Some(format!(
            "no {what} was saved, and /cad-next {} asks again",
            self.number
        ));
        None
    }

    /// Save the plan's tasks as the item's, and say so.
    fn save_tasks(&self, round: &mut Round) -> Outcome<()> {
        let number = self.number;
        let plan = self
            .here
            .change_item(number, |item| Ok(item.save_tasks()?))?;
        let count = plan.as_ref().map_or(0, |plan| plan.tasks.len());
        let tasks = if count == 1 { "task" } else { "tasks" };
        let line = format!("Saved {count} {tasks} for item {number}.");
        round.saved.push(line);
        let picks = plan.iter().flat_map(Plan::rare_picks);
        round.saved.extend(picks.map(|choice| {
            let question = &choice.question;
            let answer = choice.answer().unwrap_or_default();
            let line = format!("Rare case, so the planner's pick counts: {question} {answer}");
            in_one_line(&line)
        }));
        Ok(())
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

/// What you can do about a failing test beside Claude's fix. It's asked and read back from here.
const FOR_A_TEST: Instead = Instead::LeaveIt;

/// One for each, numbered in order.
fn questions(open: &[Open]) -> Vec<Question> {
    let open = (1..).zip(open);
    open.map(|(at, one)| question(at, one)).collect()
}

/// The pick comes first, so it's the one recommended.
fn question(at: usize, open: &Open) -> Question {
    let (name, ask) = match open {
        Open::Choice(choice) => ("Choice", &choice.question),
        Open::StillWrong(problem) => ("Choice", &problem.what),
        Open::Failing(problem) => ("Left", &problem.what),
        Open::Stuck(stuck, _) => ("Left", &stuck.problem.what),
    };
    let question = Question {
        title: Some(ask.clone()),
        ..Question::new(format!("{name} {at}"), ask)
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
        Open::StillWrong(problem) => offering(
            question,
            problem,
            &Instead::LeaveIt,
            "The plan checker still finds this after the plan was changed.",
        ),
        Open::Failing(problem) => offering(
            question,
            problem,
            &FOR_A_TEST,
            "This test still fails, so the item isn't merged yet.",
        ),
        Open::Stuck(stuck, instead) => offering(
            question,
            &stuck.problem,
            instead,
            "The builder can't go on until this is settled.",
        ),
    }
}

/// Claude's fix, or the other thing you can do about it.
fn offering(question: Question, problem: &Problem, instead: &Instead, why: &str) -> Question {
    Question {
        choices: choices(&[&problem.fix, instead.choice()]),
        reasons: Some(why.into()),
        downside: Some(problem.downside.clone()),
        ..question
    }
}

const DESIGN: &str = "Design";

fn design_question(version: u32, was_wrong: Option<&str>) -> Question {
    let why = match was_wrong {
        Some(wrong) => {
            format!("You had said yes to it, and then this turned out to be wrong: {wrong}")
        }
        None if version == 1 => "It's made from the story and the code.".to_owned(),
        None => "It's changed to what you said.".to_owned(),
    };
    Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some(why),
        downside: Some("The tasks are written from it, and the builder keeps to it.".into()),
        ..Question::new(DESIGN, "Is this how you'd do it?")
    }
}

/// Numbered by the version, or your words about one would answer it for the next.
fn different_question(version: u32) -> Question {
    let ask = "What would you do differently?";
    Question {
        title: Some(ask.to_owned()),
        required: true,
        ..Question::new(format!("Different {version}"), ask)
    }
}

fn reword_question(at: usize, old: &str) -> Question {
    let ask = format!("What should this criterion say instead?\n\n{old}");
    Question {
        required: true,
        ..Question::new(format!("Criterion {at}"), ask)
    }
}

fn read_ruling(problem: Problem, answer: &str) -> Ruled {
    if answer == Instead::LeaveIt.choice() {
        return Ruled::LeaveIt(problem);
    }
    Ruled::Fix(Problem {
        fix: answer.to_owned(),
        ..problem
    })
}

/// Your own words count the same as taking what Claude would do.
fn read_reply<'a>(
    problem: &Problem,
    instead: &Instead,
    answer: &str,
    new_words: &mut impl Iterator<Item = &'a String>,
) -> Reply {
    if answer == problem.fix || answer != instead.choice() {
        return Reply::Do(answer.to_owned());
    }
    match instead {
        Instead::LeaveIt => Reply::LeaveIt,
        // one was asked for each criterion you're changing, in the same order
        Instead::Reword(_) => Reply::Reword(new_words.next().cloned().unwrap_or_default()),
        Instead::Stop => Reply::Stop,
    }
}
