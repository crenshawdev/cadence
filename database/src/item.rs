//! An item of the backlog: a story, a bug or a spike.

use std::collections::BTreeSet;

use crate::{
    branch::PatchBranch,
    building::{
        About, Answered, Building, Commits, Doing, Done, Fix, ItemChange, Job, LastLook, Report,
        ReportError, Standing, numbered,
    },
    clearing::Fill,
    database::{
        Database, DatabaseError, EpicId, ItemId, Json, List, Listed, Row, Save, SaveError,
        Transaction, is_number_of, is_open, number_of,
    },
    item_design::{DesignNotTaken, ItemDesign, NewDesign},
    look::{Correction, CriterionCheck, DecidedBy, Look, Problem, Role, Work},
    plan::Plan,
    planning::{Open, Planning, Step, Unsettled},
    settings::{Settings, named},
    task::Task,
    text::{
        BranchName, Editable, OLD_TEXT_IS_GONE, SpikeAnswer, Texts, Title, Version, in_one_line,
        one_line,
    },
};
use rusqlite::{
    Connection,
    types::{FromSql, FromSqlError, FromSqlResult, ValueRef},
};
use serde::{Deserialize, Serialize};

named!(ItemType { Story = "story", Bug = "bug", Spike = "spike" });

impl ItemType {
    /// As you see it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Story => "Story",
            Self::Bug => "Bug",
            Self::Spike => "Spike",
        }
    }

    /// Where a new one goes in the backlog. The rest go at the bottom.
    pub fn goes_on_top(self) -> bool {
        self == Self::Bug
    }
}

impl FromSql for ItemType {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Self::named(value.as_str()?).ok_or(FromSqlError::InvalidType)
    }
}

/// How far an open item is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// It has to be refined first.
    NotReady,
    Ready,
    /// It's being planned or built.
    Started,
}

/// What comes after a report of the builder's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AfterReport {
    /// The same builder carries on by itself.
    GoesOn,
    /// It's too full for another task, so a fresh one builds the ones that are left.
    FreshBuilder,
    /// It's stuck, or there's nothing left for it to do.
    IsDone,
}

/// Why something can't be started. The numbers are what it's about.
#[derive(Debug, PartialEq)]
pub enum CantStart {
    /// It isn't open, or isn't this project's.
    NotOpen(String),
    /// It was planned or built before it became a spike, and nobody would finish its tasks and its branch.
    PlannedBefore(Option<ItemId>),
    /// Its items come one at a time.
    CatchAll(Option<EpicId>),
    /// It's broken up already.
    HasStories(Option<EpicId>),
}

/// Only a spike takes an answer. This is what the item is instead.
#[derive(Debug, PartialEq)]
pub struct NotASpike {
    pub item: Option<ItemId>,
    pub item_type: ItemType,
}

/// Something that has to be true when the item is done.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Criterion {
    pub text: String,
    pub is_met: bool,
}

/// Which release a bug goes in, once you've said so.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum GoesIn {
    ThisRelease,
    Patch(PatchBranch),
}

impl GoesIn {
    pub fn patch(&self) -> Option<&PatchBranch> {
        match self {
            Self::ThisRelease => None,
            Self::Patch(patch) => Some(patch),
        }
    }
}

/// Why a report of the builder's wasn't taken.
#[derive(Debug)]
pub enum NotTaken {
    Report(ReportError),
    Database(DatabaseError),
}

impl From<ReportError> for NotTaken {
    fn from(why: ReportError) -> Self {
        Self::Report(why)
    }
}

impl From<DatabaseError> for NotTaken {
    fn from(cause: DatabaseError) -> Self {
        Self::Database(cause)
    }
}

/// How a criterion stands once the item is finished.
#[derive(Debug, PartialEq)]
pub enum CriterionEnd {
    /// With what the check saw.
    Met(String),
    FixedAfterCheck,
    /// You gave it other words, so nobody has checked these.
    ChangedAfterCheck,
}

/// What an item came to. Finishing empties the item, so this is where it all goes.
pub struct Finished {
    pub item: Option<ItemId>,
    /// The branch it went into in the project. None when it was never built.
    pub into: Option<BranchName>,
    /// In the words they have now.
    pub criteria: Vec<(String, CriterionEnd)>,
    pub left_as_it_is: Vec<String>,
    /// What held up and was dropped as rare.
    pub dropped: Vec<String>,
    /// The new files that aren't the item's.
    pub new_files: Vec<String>,
    /// What a spike found out.
    pub answer: Option<SpikeAnswer>,
}

impl Finished {
    /// What you get to read about it.
    pub fn lines(&self) -> Vec<String> {
        let number = number_of(self.item);
        let mut lines = vec![match (&self.answer, &self.into) {
            (Some(answer), _) => answer.shown_for(&number),
            (None, Some(into)) => format!("Item {number} is finished and merged into {into}."),
            (None, None) => format!("Item {number} is finished."),
        }];
        let criteria = self.criteria.iter().map(|(criterion, end)| {
            in_one_line(&match end {
                CriterionEnd::Met(saw) => format!("Met: {criterion} - {saw}"),
                CriterionEnd::FixedAfterCheck => format!("Fixed after the check: {criterion}"),
                CriterionEnd::ChangedAfterCheck => format!("Changed after the check: {criterion}"),
            })
        });
        lines.extend(criteria);
        let left = self.left_as_it_is.iter();
        lines.extend(left.map(|what| in_one_line(&format!("Left as it is: {what}"))));
        let dropped = self.dropped.iter().map(|what| {
            in_one_line(&format!(
                "Dropped, because it would hardly ever happen: {what}"
            ))
        });
        lines.extend(dropped);
        let new = self.new_files.iter();
        lines.extend(new.map(|file| format!("New file, not committed: {file}")));
        lines
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    /// None until it's saved.
    pub id: Option<ItemId>,
    /// None until it's in a saved epic.
    pub epic: Option<EpicId>,
    pub item_type: ItemType,
    pub title: Title,
    pub description: String,
    pub criteria: Vec<Criterion>,
    pub tasks: List<Task>,
    /// Known without reading them, for the backlog.
    pub has_tasks: bool,
    pub is_finished: bool,
    /// The version it shipped in. None until it has.
    pub released_in: Option<Version>,
    /// Where it is in the backlog, lowest first. None until the project gives it a place.
    pub order: Option<i64>,
    /// None until it's started.
    pub unsettled: Option<Unsettled>,
    /// None until you've said so.
    pub goes_in: Option<GoesIn>,
    /// None until a spike is closed with one.
    pub answer: Option<SpikeAnswer>,
    /// As it was when it was read, without its tasks. None for a new one.
    was: Option<Box<Self>>,
}

impl Item {
    pub fn new(item_type: ItemType, title: Title) -> Self {
        Self {
            id: None,
            epic: None,
            item_type,
            title,
            description: String::new(),
            criteria: Vec::new(),
            tasks: List::default(),
            has_tasks: false,
            is_finished: false,
            released_in: None,
            order: None,
            unsettled: None,
            goes_in: None,
            answer: None,
            was: None,
        }
    }

    /// The patch it goes in. Only a bug goes in one.
    pub fn patch(&self) -> Option<&PatchBranch> {
        let patch = self.patch_put_in();
        patch.filter(|_| self.item_type == ItemType::Bug)
    }

    /// The patch it was put in, whatever it has been turned into since. Unlike `patch`, this is for knowing
    /// the patch itself, which a bug that's a story by now still keeps known.
    pub fn patch_put_in(&self) -> Option<&PatchBranch> {
        self.goes_in.as_ref().and_then(GoesIn::patch)
    }

    /// Whether a release still has to take it, once it's finished. All a spike leaves is its answer, so
    /// there's never anything of it to release.
    pub fn still_to_ship(&self) -> bool {
        self.item_type != ItemType::Spike && self.released_in.is_none()
    }

    pub fn stage(&self) -> Stage {
        if self.has_tasks || self.unsettled.is_some() {
            Stage::Started
        } else if self.item_type == ItemType::Spike || !self.criteria.is_empty() {
            Stage::Ready
        } else {
            Stage::NotReady
        }
    }

    pub fn check_start(&self) -> Result<(), CantStart> {
        if self.item_type == ItemType::Spike && self.stage() == Stage::Started {
            return Err(CantStart::PlannedBefore(self.id));
        }
        Ok(())
    }

    /// Started, and nothing's stopping it from going on.
    pub fn can_go_on(&self) -> bool {
        self.stage() == Stage::Started && self.check_start().is_ok()
    }

    /// Whether it can go to the planner as it is. A spike never does.
    pub fn can_be_planned(&self) -> bool {
        self.item_type != ItemType::Spike && self.stage() != Stage::NotReady
    }

    pub fn check_spike(&self) -> Result<(), NotASpike> {
        if self.item_type != ItemType::Spike {
            return Err(NotASpike {
                item: self.id,
                item_type: self.item_type,
            });
        }
        Ok(())
    }

    pub fn waits_for(&self, role: Role) -> bool {
        let unsettled = self.unsettled.as_ref();
        unsettled.is_some_and(|unsettled| unsettled.waiting_for.contains(&role))
    }

    /// The branch it's built on.
    pub fn branch(&self) -> BranchName {
        let name = format!("cadence/{}", number_of(self.id));
        BranchName::new(&name).expect("cadence/ isn't blank")
    }

    fn saved_or_new<T: Clone + Default>(&self, part: fn(&Unsettled) -> &Option<T>) -> T {
        let unsettled = self.unsettled.as_ref();
        let saved = unsettled.and_then(|unsettled| part(unsettled).clone());
        saved.unwrap_or_default()
    }

    /// Its planning as it stands, or a new one.
    pub fn planning(&self) -> Planning {
        self.saved_or_new(|unsettled| &unsettled.planning)
    }

    /// Its design, unless it has none or designs are turned off.
    pub fn design(&self, settings: &Settings) -> Option<&ItemDesign> {
        self.unsettled.as_ref()?.design(settings)
    }

    /// What happens next while it has no tasks.
    pub fn next_to_plan(&self, settings: &Settings) -> Step {
        let unsettled = self.unsettled.clone().unwrap_or_default();
        unsettled.next(settings)
    }

    /// A bug you still have to be asked about, which release it goes in. One that's being planned or built
    /// already belongs to its epic's branch.
    pub fn is_unanswered(&self) -> bool {
        self.item_type == ItemType::Bug && self.goes_in.is_none() && self.stage() != Stage::Started
    }

    /// Its building, once it has a branch of its own.
    pub fn own_building(&self) -> Option<&Building> {
        self.unsettled.as_ref()?.building.as_ref()
    }

    /// Its building as it stands, or a new one.
    pub fn building(&self) -> Building {
        self.saved_or_new(|unsettled| &unsettled.building)
    }

    /// What its builder is doing. None when it isn't waiting for one.
    pub fn doing(&self) -> Result<Option<Doing>, DatabaseError> {
        let building = self.own_building();
        let Some(building) = building.filter(|_| self.waits_for(Role::Builder)) else {
            return Ok(None);
        };
        Ok(Some(match building.job {
            Job::Clash => Doing::Clash,
            Job::Leftovers => Doing::Leftovers,
            Job::Tasks => self.tasks.on_task()?.map_or(Doing::Suite, Doing::Task),
            Job::Fixes if building.has_left_to_fix() => Doing::Fixes,
            Job::Fixes | Job::Suite => Doing::Suite,
        }))
    }

    /// The look under way: at the code once there are tasks, and at the plan until then.
    pub fn look(&self) -> &Look {
        static NEW: Look = Look::numbered(1);
        let saved = if self.has_tasks {
            self.own_building().map(|building| &building.look)
        } else {
            let unsettled = self.unsettled.as_ref();
            let planning = unsettled.and_then(|one| one.planning.as_ref());
            planning.map(|planning| &planning.look)
        };
        saved.unwrap_or(&NEW)
    }

    /// The same one, to change.
    pub fn look_mut(&mut self) -> &mut Look {
        let unsettled = self.unsettled.get_or_insert_default();
        if self.has_tasks {
            &mut unsettled.building.get_or_insert_default().look
        } else {
            &mut unsettled.planning.get_or_insert_default().look
        }
    }

    /// Mark each criterion met or not, the way the check saw it. It gives one for each, in order.
    pub fn take_check(&mut self, checks: &[CriterionCheck]) {
        for (criterion, check) in self.criteria.iter_mut().zip(checks) {
            criterion.is_met = check.problem.is_none();
        }
    }

    /// What happens next in building it, going by what's saved and what git says.
    pub fn next(&self, settings: &Settings, standing: &Standing) -> Result<Step, DatabaseError> {
        let building = self.building();
        if let Some(stuck) = &building.stuck {
            let instead = building.instead_of(stuck);
            return Ok(Step::Ask(vec![Open::Stuck(stuck.clone(), instead)]));
        }
        if standing.has_clash {
            return Ok(Step::Build(Job::Clash));
        }
        let job = if standing.uncommitted {
            Job::Leftovers
        } else if !self.tasks.are_done()? {
            Job::Tasks
        } else if building.has_left_to_fix() {
            Job::Fixes
        } else if !building.has_run_suite_on(&standing.commits) {
            Job::Suite
        } else if building.last_look.is_none() {
            return Ok(building.look.next(settings, Work::Code).into());
        } else {
            let failing = self.still_failing();
            return Ok(if failing.is_empty() {
                Step::Merge
            } else {
                Step::Ask(failing.into_iter().map(Open::Failing).collect())
            });
        };
        Ok(Step::Build(job))
    }

    /// The tests that still fail once the look is closed and every fix is done, without the ones you left.
    pub fn still_failing(&self) -> Vec<Problem> {
        let building = self.own_building();
        let fixed =
            building.filter(|building| building.last_look.is_some() && !building.has_left_to_fix());
        let failing = fixed.into_iter().flat_map(Building::failing);
        let unsettled = self.unsettled.as_ref();
        let failing =
            failing.filter(|problem| unsettled.is_none_or(|one| !one.is_left(&problem.what)));
        failing.cloned().collect()
    }

    /// Take what the builder reports, and stop waiting for it once it's done or a fresh one takes over.
    /// One that's refused isn't to be saved.
    pub fn take(
        &mut self,
        report: Report,
        builder_fill: Option<&Fill>,
        commits: &Commits,
        untracked: &BTreeSet<String>,
        settings: &Settings,
    ) -> Result<AfterReport, NotTaken> {
        let stuck = report.stuck.as_ref();
        let design_stuck = stuck.filter(|stuck| stuck.about == About::Design);
        let design_stuck = design_stuck.map(|stuck| stuck.problem.clone());
        if design_stuck.is_some() && self.design(settings).is_none() {
            return Err(ReportError::NoDesign.into());
        }
        let are_built = self.tasks.are_done()?;
        let tasks = self.tasks.all_mut()?;
        if let Some(About::Task(number)) = report.stuck.as_ref().map(|stuck| stuck.about)
            && numbered(tasks, number).is_none()
        {
            return Err(ReportError::NoSuchThing.into());
        }
        let finished = match report.done {
            Some(Done::Task(number)) => Some(number),
            _ => None,
        };
        let unsettled = self.unsettled.get_or_insert_default();
        let building = unsettled.building.get_or_insert_default();
        let is_done = building.take(report, are_built, commits, untracked)?;
        // only now, because a new file nobody has spoken for comes first
        if let Some(number) = finished {
            let task = numbered(tasks, number).ok_or(ReportError::NoSuchTask(number))?;
            task.is_done = true;
        }
        let is_full = builder_fill.is_some_and(Fill::is_enough_for_a_fresh_builder);
        let after = if is_done {
            AfterReport::IsDone
        } else if finished.is_some() && is_full && !self.tasks.are_done()? {
            AfterReport::FreshBuilder
        } else {
            AfterReport::GoesOn
        };
        if after != AfterReport::GoesOn {
            unsettled.waiting_for.retain(|&role| role != Role::Builder);
        }
        // the whole report has been taken by now, so the item can go back to the planner
        if let Some(problem) = design_stuck
            && let Some(design) = &mut unsettled.design
        {
            design.turn_out_wrong(problem);
            let planning = unsettled.planning.as_mut();
            if let Some(plan) = planning.and_then(|planning| planning.plan.as_mut()) {
                plan.mark_built(self.tasks.all()?);
            }
            unsettled.replan();
            self.clear_tasks();
        }
        Ok(after)
    }

    /// Carry out what you said about everything you were asked about the build.
    pub fn rule(&mut self, answers: Vec<Answered>) {
        let unsettled = self.unsettled.get_or_insert_default();
        let building = unsettled.building.get_or_insert_default();
        for answer in answers {
            match building.rule(answer) {
                Some(ItemChange::Decide(line)) => unsettled.decided.push(line),
                Some(ItemChange::LeaveIt(what)) => unsettled.left_as_it_is.push(what),
                Some(ItemChange::Reword { old, new }) => {
                    for one in self.criteria.iter_mut().filter(|one| one.text == old) {
                        // nobody has seen it met in these words
                        *one = Criterion {
                            text: new.clone(),
                            is_met: false,
                        };
                    }
                }
                None => {}
            }
        }
    }

    /// Close the look at the code, and sort out what's wrong with it. What you left as it is doesn't count.
    pub fn close_look(&mut self) {
        let unsettled = self.unsettled.get_or_insert_default();
        let done = unsettled.building.get_or_insert_default().look.close();
        let checks = done.criteria.as_deref().unwrap_or_default();
        let found = done.problems().into_iter().map(|problem| (problem, None));
        let unmet = self.criteria.iter().zip(checks).filter_map(|(one, check)| {
            let problem = check.problem.clone()?;
            Some((problem, Some(one.text.clone())))
        });
        let failing = unsettled.building.iter().flat_map(Building::failing);
        let failing = failing.map(|problem| (problem.clone(), None));
        let wrong = found.chain(unmet).chain(failing);
        let wrong = wrong.filter(|(problem, _)| !unsettled.is_left(&problem.what));
        let wrong: Vec<Fix> = wrong
            .map(|(problem, criterion)| Fix {
                correction: Correction {
                    problem,
                    decided_by: DecidedBy::Check,
                },
                criterion,
                is_done: false,
            })
            .collect();
        let last = LastLook {
            criteria: self.criteria.iter().map(|one| one.text.clone()).collect(),
            saw: checks.iter().map(|check| check.saw.clone()).collect(),
        };
        let building = unsettled.building.get_or_insert_default();
        building.keep_look(last, wrong);
        unsettled.keep_dropped(&done);
    }

    /// What the commit is called that merges it back.
    pub fn merge_message(&self) -> String {
        in_one_line(&format!(
            "Merge item {}: {}",
            number_of(self.id),
            self.title
        ))
    }

    /// Close it. There's no checking here: `next` has already said nothing's left.
    pub fn finish(&mut self) -> Finished {
        self.is_finished = true;
        let unsettled = self.unsettled.take().unwrap_or_default();
        let mut building = unsettled.building.unwrap_or_default();
        let last = building.last_look.into_iter();
        let checked = last.flat_map(|last| last.criteria.into_iter().zip(last.saw));
        let criteria = self.criteria.iter().zip(checked).map(|(one, (old, saw))| {
            let end = if one.text != old {
                CriterionEnd::ChangedAfterCheck
            } else if one.is_met {
                CriterionEnd::Met(saw)
            } else {
                CriterionEnd::FixedAfterCheck
            };
            (one.text.clone(), end)
        });
        Finished {
            item: self.id,
            into: building.merges_into.remove(""),
            criteria: criteria.collect(),
            left_as_it_is: unsettled.left_as_it_is,
            dropped: unsettled.dropped,
            new_files: building.new_files.named(),
            answer: self.answer.clone(),
        }
    }

    /// Close a spike with what it found out.
    pub fn close_with(&mut self, answer: SpikeAnswer) -> Result<Finished, NotASpike> {
        self.check_spike()?;
        self.answer = Some(answer);
        Ok(self.finish())
    }

    /// The plan's tasks become the item's own, each with its answers under it. Gives back a copy of the plan,
    /// which stays with the item.
    pub fn save_tasks(&mut self) -> Result<Option<Plan>, DatabaseError> {
        let plan = self.planning().plan;
        for (order, planned) in (1..).zip(plan.iter().flat_map(|plan| &plan.tasks)) {
            let mut task = Task::new(planned.with_rulings(), order);
            task.is_done = planned.is_built;
            self.tasks.add(task)?;
        }
        self.has_tasks = !self.tasks.all()?.is_empty();
        Ok(plan)
    }

    /// A plan only holds for the description and criteria it was made for.
    fn needs_new_plan(&self, changed: &Self) -> bool {
        self.description != changed.description || self.criteria != changed.criteria
    }

    /// The saved ones get deleted once it's saved.
    fn clear_tasks(&mut self) {
        self.tasks.clear();
        self.has_tasks = false;
    }

    /// It has new text, so its tasks, its plan, its design and your answers go. Its branch doesn't, so git still
    /// has to know where that goes back to.
    fn start_over(&mut self) {
        self.clear_tasks();
        let building = self.unsettled.take().and_then(|one| one.building);
        self.unsettled = building.map(|building| Unsettled {
            building: Some(building.start_over()),
            ..Unsettled::default()
        });
    }

    /// Take the planner's design, the first one or a new version. A first one, or a change to one you had
    /// agreed to, means that the plan has to change too when there is one, and everything that's settled stays.
    pub fn take_design(
        &mut self,
        new: NewDesign,
        settings: &Settings,
    ) -> Result<(), DesignNotTaken> {
        if !settings.shows_designs() {
            return Err(DesignNotTaken::TurnedOff);
        }
        if let Some(unsettled) = &self.unsettled {
            let asked = new.questions().iter().map(|one| &one.choice.question);
            DesignNotTaken::if_answered(
                asked.map(|question| (question.as_str(), unsettled.answer_to(question))),
            )?;
        }
        let unsettled = self.unsettled.get_or_insert_default();
        let Some(design) = &mut unsettled.design else {
            unsettled.design = Some(ItemDesign::first(new));
            unsettled.replan();
            return Ok(());
        };
        let was_agreed = design.is_agreed();
        design.change(new)?;
        if was_agreed {
            unsettled.replan();
        }
        Ok(())
    }

    /// Another epic has to be open.
    fn check_epic(&self, db: &Connection) -> Result<(), SaveError> {
        let was = self.was.as_ref().and_then(|was| was.epic);
        match self.epic {
            Some(id) if was != Some(id) && !is_open(db, "epic", id)? => {
                Err(SaveError::EpicNotOpen(id))
            }
            _ => Ok(()),
        }
    }

    /// One that was met and keeps its words stays met.
    fn criterion(&self, text: &str) -> Result<Criterion, String> {
        let mut met = self.criteria.iter().filter(|one| one.is_met);
        Ok(Criterion {
            text: one_line("acceptance_criteria", text)?,
            is_met: met.any(|one| one.text == text),
        })
    }

    /// Its tasks go with it.
    pub fn delete(&self, db: &Transaction) -> Result<(), SaveError> {
        self.delete_tasks(db)?;
        db.execute("DELETE FROM backlog WHERE id = ?1", [self.id])?;
        Ok(())
    }

    fn delete_tasks(&self, db: &Transaction) -> Result<(), SaveError> {
        db.execute("DELETE FROM task WHERE backlog_id = ?1", [self.id])?;
        Ok(())
    }
}

impl Listed for Item {
    type Parent = EpicId;

    const SELECT: &'static str =
        "SELECT b.id, b.epic_id, t.name, b.title, b.description, b.acceptance_criteria, b.\"order\",
           EXISTS (SELECT 1 FROM task WHERE backlog_id = b.id), b.unsettled, s.name = 'closed',
           b.released_in, b.goes_in, b.answer
         FROM backlog b JOIN type t ON t.id = b.type_id
         JOIN state s ON s.id = b.state_id";
    const ORDER: &'static str = "b.\"order\", b.id";
    const IS_OPEN: &'static str = "s.name = 'open'";
    const PARENT: &'static str = "b.epic_id";
    const NUMBER: &'static str = "b.id";

    fn from_row(db: &Database, row: &rusqlite::Row) -> rusqlite::Result<Self> {
        let id = row.get(0)?;
        let item = Self {
            id: Some(id),
            epic: row.get(1)?,
            item_type: row.get(2)?,
            title: row.get(3)?,
            description: row.get(4)?,
            criteria: row.get::<_, Json<_>>(5)?.0,
            tasks: List::of(db, id),
            has_tasks: row.get(7)?,
            is_finished: row.get(9)?,
            released_in: row.get(10)?,
            order: row.get(6)?,
            unsettled: row.get::<_, Option<Json<_>>>(8)?.map(|json| json.0),
            goes_in: row.get::<_, Option<Json<_>>>(11)?.map(|json| json.0),
            answer: row.get(12)?,
            was: None,
        };
        Ok(item.remembered())
    }

    fn is_number(&self, number: &str) -> bool {
        is_number_of(self.id, number)
    }
}

impl Row for Item {
    type Id = ItemId;

    fn id(&self) -> Option<ItemId> {
        self.id
    }

    fn was(&mut self) -> &mut Option<Box<Self>> {
        &mut self.was
    }

    fn row(&self) -> Self {
        Self {
            tasks: List::default(),
            has_tasks: false,
            was: None,
            ..self.clone()
        }
    }

    fn read_again(db: &Database, id: ItemId) -> Result<Self, SaveError> {
        // a finished one too, because a release still writes its version on it
        let there = Self::read(db, "b.id = ?1", [id])?.pop();
        there.ok_or(SaveError::ItemNotOpen(id))
    }

    fn write(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.check_epic(db)?;
        let state = if self.is_finished { "closed" } else { "open" };
        self.id = db.query_row(
            "INSERT INTO backlog (id, epic_id, type_id, state_id, \"order\", title, description, acceptance_criteria, unsettled, released_in, goes_in, answer, last_looked_at)
             VALUES (?1, ?2, (SELECT id FROM type WHERE name = ?3), (SELECT id FROM state WHERE name = ?9), ?4, ?5, ?6, ?7, ?8, ?10, ?11, ?12, date('now', 'localtime'))
             ON CONFLICT (id) DO UPDATE SET epic_id = excluded.epic_id, type_id = excluded.type_id,
               state_id = excluded.state_id, \"order\" = excluded.\"order\", title = excluded.title, description = excluded.description,
               acceptance_criteria = excluded.acceptance_criteria, unsettled = excluded.unsettled,
               released_in = excluded.released_in, goes_in = excluded.goes_in, answer = excluded.answer
             RETURNING id",
            (
                self.id,
                self.epic,
                self.item_type.name(),
                self.order,
                &self.title,
                &self.description,
                Json(&self.criteria),
                self.unsettled.as_ref().map(Json),
                state,
                &self.released_in,
                self.goes_in.as_ref().map(Json),
                &self.answer,
            ),
            |row| row.get(0),
        )?;
        Ok(())
    }
}

impl Save for Item {
    fn save(&mut self, db: &Transaction) -> Result<(), SaveError> {
        self.save_row(db)?;
        // the old ones go first, or they'd take the new ones with them
        if self.tasks.is_cleared() {
            self.delete_tasks(db)?;
        }
        let id = self.id;
        self.tasks.save(db, |task| task.item = id)
    }
}

impl Editable for Item {
    fn name(&self) -> String {
        format!("item {}, \"{}\"", number_of(self.id), self.title)
    }

    fn texts(&self) -> Texts {
        let criteria = self.criteria.iter().map(|one| one.text.clone());
        Texts {
            title: Some(self.title.to_string()),
            description: Some(self.description.clone()),
            acceptance_criteria: Some(criteria.collect()),
        }
    }

    /// A plan is made for its description and criteria, so new ones start it over.
    fn with_text(&self, new: &Texts) -> Result<Self, String> {
        let title = new.title_or(&self.title)?;
        let criteria = match &new.acceptance_criteria {
            Some(texts) => texts
                .iter()
                .map(|text| self.criterion(text))
                .collect::<Result<_, _>>()?,
            None => self.criteria.clone(),
        };
        let mut changed = Self {
            title,
            description: new.description_or(&self.description),
            criteria,
            ..self.clone()
        };
        if self.needs_new_plan(&changed) {
            changed.start_over();
        }
        Ok(changed)
    }

    fn downside(&self, changed: &Self) -> String {
        if self.stage() != Stage::Started || !self.needs_new_plan(changed) {
            return OLD_TEXT_IS_GONE.to_owned();
        }
        let number = number_of(self.id);
        let has_design = self
            .unsettled
            .as_ref()
            .is_some_and(|one| one.design.is_some());
        let gone = if has_design {
            "its design, its tasks"
        } else {
            "its tasks"
        };
        format!(
            "The old text is gone, and so are {gone} and the rulings you've given on its plan. The next /cad-next {number} plans it again from the code on its branch."
        )
    }
}
