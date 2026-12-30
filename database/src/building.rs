//! What's saved with an item from the day it gets its branch until it's ready to merge.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    look::{Look, Problem, Work},
    text::{BranchName, in_one_line},
};

/// The commit each repository is on, by its place.
pub type Commits = BTreeMap<String, String>;

/// What git says about the item's branch, over all its repositories.
pub struct Standing {
    pub uncommitted: bool,
    /// A merge stopped on a clash and is still open.
    pub has_clash: bool,
    pub commits: Commits,
}

/// Why the builder runs.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Job {
    /// Settle where merging the epic's branch in stopped.
    Clash,
    /// Commit what a cut-off build left lying around, and nothing more.
    Leftovers,
    #[default]
    Tasks,
    Fixes,
    Suite,
}

/// What a fix is for, which decides what you're offered when it's left to you.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum WhatFor {
    Finding,
    /// Something against the page on how to write code. Nobody checks whether it got fixed.
    Page,
    Test,
    /// The criterion, the way it was worded.
    Criterion(String),
}

/// Something wrong with what was built.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Fix {
    pub problem: Problem,
    pub what_for: WhatFor,
    pub is_done: bool,
}

/// What you're offered beside what Claude would do.
#[derive(Clone, PartialEq, Debug)]
pub enum Instead {
    LeaveIt,
    /// Change the criterion, which says this now.
    Reword(String),
    Stop,
}

impl Instead {
    /// As the question lists it.
    pub fn choice(&self) -> &'static str {
        match self {
            Self::LeaveIt => "Leave it as it is",
            Self::Reword(_) => "Change the criterion",
            Self::Stop => "Stop here",
        }
    }
}

impl Fix {
    /// A criterion can't be left, only fixed or worded another way.
    pub fn instead(&self) -> Instead {
        match &self.what_for {
            WhatFor::Criterion(text) => Instead::Reword(text.clone()),
            WhatFor::Finding | WhatFor::Page | WhatFor::Test => Instead::LeaveIt,
        }
    }
}

/// What the builder's stuck on is about.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum About {
    /// By its number, the same for a fix.
    Task(usize),
    Fix(usize),
    /// The design itself, which the planner has to change.
    Design,
    Neither,
}

/// The one thing the builder can't get past.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stuck {
    pub problem: Problem,
    pub about: About,
}

/// What you said to do about one thing.
#[derive(Debug)]
pub enum Reply {
    /// What Claude would do, or your own words.
    Do(String),
    LeaveIt,
    /// The criterion's new words.
    Reword(String),
    Stop,
}

/// One thing you were asked about, with your reply.
#[derive(Debug)]
pub enum Answered {
    StillWrong(Fix, Reply),
    Stuck(Stuck, Reply),
}

/// What a ruling changes of the item's own.
pub enum ItemChange {
    LeaveIt(String),
    /// A criterion, in your words.
    Reword {
        old: String,
        new: String,
    },
}

/// The one with this number, counted from 1.
pub fn numbered<T>(list: &mut [T], number: usize) -> Option<&mut T> {
    number.checked_sub(1).and_then(|at| list.get_mut(at))
}

/// Your answer to something, the way the agents read it.
fn do_this(what: &str, would: &str) -> String {
    format!("{what} Do this: {would}")
}

/// What the builder's told about a task or a fix it isn't going to finish.
fn clean_up(what: String) -> String {
    format!("{what}: commit what works of it and take out the rest of your own work")
}

/// Only a fix for a criterion has words to change.
fn reword(what_for: &WhatFor, new: String) -> Option<ItemChange> {
    let WhatFor::Criterion(old) = what_for else {
        return None;
    };
    let old = old.clone();
    Some(ItemChange::Reword { old, new })
}

/// The test suite, the last time it ran.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SuiteRun {
    pub at: Commits,
    pub failing: Vec<Problem>,
}

/// What the last look that got closed was at.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LastLook {
    pub at: Commits,
    /// As they were worded.
    pub criteria: Vec<String>,
    /// What each check saw, in the same order.
    pub saw: Vec<String>,
}

/// The new files that aren't held against the builder.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct NewFiles {
    /// Untracked before the builder touched anything.
    before: BTreeSet<String>,
    /// The ones it says aren't the item's, kept apart so finishing can name them.
    named: Vec<String>,
}

impl NewFiles {
    /// The ones the builder says aren't the item's.
    pub fn named(self) -> Vec<String> {
        self.named
    }

    fn knows(&self, file: &String) -> bool {
        self.before.contains(file) || self.named.contains(file)
    }

    /// Take the builder's word for these, as long as git sees them.
    fn name(
        &mut self,
        files: Vec<String>,
        untracked: &BTreeSet<String>,
    ) -> Result<(), ReportError> {
        for file in files {
            if self.knows(&file) {
                continue;
            }
            if !untracked.contains(&file) {
                return Err(ReportError::NotNew(file));
            }
            self.named.push(file);
        }
        Ok(())
    }

    /// No work counts while there's a new file nobody has spoken for.
    fn check(&self, untracked: &BTreeSet<String>) -> Result<(), ReportError> {
        match untracked.iter().find(|file| !self.knows(file)) {
            Some(file) => Err(ReportError::NewFile(file.clone())),
            None => Ok(()),
        }
    }
}

/// What the builder sends, before anybody believes it.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SentReport {
    pub task: Option<usize>,
    pub fix: Option<usize>,
    pub committed: bool,
    /// The clash is settled and the merge is committed.
    pub settled: bool,
    pub suite: Option<String>,
    pub failing: Vec<Problem>,
    pub stuck: Option<SentStuck>,
    pub not_mine: Vec<String>,
}

/// Stuck, the way the builder writes it.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SentStuck {
    pub what: String,
    pub would: String,
    pub downside: String,
    pub task: Option<usize>,
    pub fix: Option<usize>,
    /// It's about the design, whatever task or fix says.
    pub design: bool,
}

/// The one thing the builder got done.
#[derive(Debug, PartialEq)]
pub enum Done {
    /// By its number.
    Task(usize),
    Fix(usize),
    /// What a cut-off build left is committed.
    Leftovers,
    /// The clash is settled.
    Clash,
    /// The suite ran, and these still fail.
    Suite(Vec<Problem>),
}

#[derive(Debug, PartialEq)]
pub struct Report {
    /// None when it's only stuck, or only names files.
    pub done: Option<Done>,
    pub stuck: Option<Stuck>,
    pub not_the_items: Vec<String>,
}

/// Why a report doesn't count.
#[derive(Debug, PartialEq)]
pub enum ReportError {
    NotOneThing,
    BadSuite,
    /// Something's wrong, but it doesn't say all of what, would and downside.
    NotWhole,
    /// The same, for what the builder says it's stuck on.
    NotStuck,
    NoSuchTask(usize),
    NoSuchFix(usize),
    /// Stuck on a task or a fix there isn't.
    NoSuchThing,
    /// Stuck on the design, and there's none that counts.
    NoDesign,
    /// Named as not the item's, and git doesn't see it as new.
    NotNew(String),
    /// New, not committed and not named.
    NewFile(String),
}

impl TryFrom<SentReport> for Report {
    type Error = ReportError;

    fn try_from(sent: SentReport) -> Result<Self, ReportError> {
        let stuck = sent.stuck.map(Stuck::try_from).transpose()?;
        let is_suite = sent.suite.is_some() || !sent.failing.is_empty();
        let suite = sent.suite.as_deref();
        let is_bad_suite = suite
            .is_some_and(|suite| !sent.failing.is_empty() || !["passed", "none"].contains(&suite));
        let is_whole = sent.failing.iter().all(Problem::is_whole);
        let done = [
            sent.task.map(Done::Task),
            sent.fix.map(Done::Fix),
            sent.committed.then_some(Done::Leftovers),
            sent.settled.then_some(Done::Clash),
            is_suite.then_some(Done::Suite(sent.failing)),
        ];
        let mut done: Vec<Done> = done.into_iter().flatten().collect();
        // a finished task or fix can come with what it's stuck on
        let goes_with_stuck = matches!(done[..], [] | [Done::Task(_) | Done::Fix(_)]);
        let is_nothing = done.is_empty() && stuck.is_none() && sent.not_mine.is_empty();
        if done.len() > 1 || (stuck.is_some() && !goes_with_stuck) || is_nothing {
            return Err(ReportError::NotOneThing);
        }
        if is_bad_suite {
            return Err(ReportError::BadSuite);
        }
        if !is_whole {
            return Err(ReportError::NotWhole);
        }
        Ok(Self {
            done: done.pop(),
            stuck,
            not_the_items: sent.not_mine,
        })
    }
}

impl TryFrom<SentStuck> for Stuck {
    type Error = ReportError;

    fn try_from(sent: SentStuck) -> Result<Self, ReportError> {
        let problem = Problem {
            what: sent.what,
            // it becomes a choice, so it has to fit on one line
            fix: in_one_line(&sent.would),
            downside: sent.downside,
        };
        if !problem.is_whole() {
            return Err(ReportError::NotStuck);
        }
        let about = match (sent.design, sent.fix, sent.task) {
            (true, _, _) => About::Design,
            (false, Some(number), _) => About::Fix(number),
            (false, None, Some(number)) => About::Task(number),
            (false, None, None) => About::Neither,
        };
        Ok(Self { problem, about })
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Building {
    /// The branch the item's own goes back to in each repository, by its place, where "" is the project's own.
    pub merges_into: BTreeMap<String, BranchName>,
    pub new_files: NewFiles,
    pub job: Job,
    /// What the builder has to fix.
    pub to_fix: Vec<Fix>,
    /// Still wrong after the fixes, so you get asked.
    pub still_wrong: Vec<Fix>,
    /// Your answers, for the builder that asked.
    pub told: Vec<String>,
    /// What you said to do, so no agent goes against it.
    pub decided: Vec<String>,
    pub stuck: Option<Stuck>,
    /// None until it has run.
    pub suite_run: Option<SuiteRun>,
    /// The look at the code that's under way.
    pub look: Look,
    /// The commits it's at. New ones start it over.
    pub looking_at: Commits,
    /// None until one is closed.
    pub last_look: Option<LastLook>,
}

impl Building {
    pub fn new(merges_into: BTreeMap<String, BranchName>, untracked: BTreeSet<String>) -> Self {
        Self {
            merges_into,
            new_files: NewFiles {
                before: untracked,
                named: Vec::new(),
            },
            ..Self::default()
        }
    }

    /// Clean slate, except where it goes back to and which new files are none of its business.
    pub fn start_over(self) -> Self {
        Self {
            merges_into: self.merges_into,
            new_files: self.new_files,
            ..Self::default()
        }
    }

    /// Whether it still goes back to some other branch than this one in any of these places.
    pub fn goes_back_elsewhere(&self, epic_branch: &BranchName, places: &[&str]) -> bool {
        let mut back = places
            .iter()
            .filter_map(|&place| self.merges_into.get(place));
        back.any(|back| back != epic_branch)
    }

    /// The epic has this branch now, so that's where it goes back to in these places.
    pub fn follow(&mut self, epic_branch: &BranchName, places: &[&str]) {
        for &place in places {
            if let Some(back) = self.merges_into.get_mut(place) {
                *back = epic_branch.clone();
            }
        }
    }

    pub fn has_run_suite_on(&self, commits: &Commits) -> bool {
        let run = self.suite_run.as_ref();
        run.is_some_and(|run| run.at == *commits)
    }

    /// What was looked at before the commits changed doesn't count for them, but what the page look found
    /// is kept.
    pub fn look_at(&mut self, commits: &Commits) {
        if self.looking_at != *commits {
            self.look.start_over();
            self.looking_at = commits.clone();
        }
    }

    /// The code, as the look under way has to take it.
    pub fn work(&self, commits: &Commits) -> Work {
        let last = self.last_look.as_ref();
        let is_new = last.is_none_or(|last| last.at != *commits);
        let mut fixes = self.to_fix.iter();
        let had_finding = fixes.any(|fix| fix.what_for == WhatFor::Finding);
        Work::Code {
            has_changes: is_new || had_finding,
        }
    }

    /// The last look, while it still says all there is to say about this code: nothing has come in since,
    /// and nothing got fixed.
    pub fn standing_look(&self, commits: &Commits) -> Option<&LastLook> {
        let look = &self.look;
        let is_untouched =
            look.criteria.is_none() && look.reviews.is_empty() && look.unavailable.is_empty();
        let is_fixed = self.to_fix.iter().any(|fix| fix.is_done);
        let last = self.last_look.as_ref();
        last.filter(|last| is_untouched && !is_fixed && last.at == *commits)
    }

    /// The tests that failed the last time the suite ran, as things that are wrong.
    pub fn failing(&self) -> impl Iterator<Item = (Problem, WhatFor)> {
        let run = self.suite_run.iter();
        let failing = run.flat_map(|run| &run.failing);
        failing.map(|problem| (problem.clone(), WhatFor::Test))
    }

    /// Keep what a closed look came to. What's wrong goes to the builder after the first one, and to you
    /// after a later one.
    pub fn keep_look(&mut self, number: u32, last: LastLook, wrong: Vec<Fix>) {
        self.last_look = Some(last);
        self.to_fix.clear();
        if number == 1 {
            self.to_fix = wrong;
        } else {
            self.still_wrong = wrong;
        }
    }

    pub fn has_left_to_fix(&self) -> bool {
        self.to_fix.iter().any(|fix| !fix.is_done)
    }

    /// The building's part of a report. True means the builder's done and isn't waited for anymore.
    /// `are_built` says that every task is done.
    pub fn take(
        &mut self,
        report: Report,
        are_built: bool,
        commits: &Commits,
        untracked: &BTreeSet<String>,
    ) -> Result<bool, ReportError> {
        let is_stuck = report.stuck.is_some();
        if let Some(stuck) = report.stuck {
            // a task is the item's to look for, and it has by now
            if let About::Fix(number) = stuck.about
                && numbered(&mut self.to_fix, number).is_none()
            {
                return Err(ReportError::NoSuchThing);
            }
            self.stuck = Some(stuck);
        }
        self.new_files.name(report.not_the_items, untracked)?;
        let Some(done) = report.done else {
            return Ok(is_stuck);
        };
        self.new_files.check(untracked)?;
        match done {
            // same builder, on to the next one, unless it's stuck. The item closes the task.
            Done::Task(_) => return Ok(is_stuck),
            Done::Fix(number) => {
                let fix = numbered(&mut self.to_fix, number);
                fix.ok_or(ReportError::NoSuchFix(number))?.is_done = true;
                return Ok(is_stuck);
            }
            // the suite comes next, from the same builder. Being stuck from here on is like any other work.
            Done::Clash => {
                self.job = Job::Suite;
                return Ok(false);
            }
            Done::Leftovers => {}
            Done::Suite(failing) => {
                self.suite_run = Some(SuiteRun {
                    at: commits.clone(),
                    failing,
                });
            }
        }
        // what you said can be about anything still to be built, so it stays until that's done
        if are_built && !self.has_left_to_fix() {
            self.told.clear();
        }
        Ok(true)
    }

    /// What you're offered when the builder's stuck. A clash can't be left, and neither can what a cut-off
    /// build left lying around.
    pub fn instead_of(&self, stuck: &Stuck) -> Instead {
        if matches!(self.job, Job::Clash | Job::Leftovers) {
            return Instead::Stop;
        }
        match stuck.about {
            About::Task(_) => Instead::LeaveIt,
            About::Fix(number) => {
                let fix = number.checked_sub(1).and_then(|at| self.to_fix.get(at));
                fix.map_or(Instead::LeaveIt, Fix::instead)
            }
            // a design one never gets asked, because the building starts over
            About::Design | About::Neither => Instead::Stop,
        }
    }

    /// The building's part of what you said about one thing. Gives back what's the item's to change.
    pub fn rule(&mut self, answer: Answered) -> Option<ItemChange> {
        match answer {
            Answered::StillWrong(mut fix, reply) => {
                self.still_wrong.retain(|one| *one != fix);
                match reply {
                    Reply::Do(words) => {
                        self.decided.push(do_this(&fix.problem.what, &words));
                        fix.problem.fix = words;
                        self.to_fix.push(fix);
                        None
                    }
                    Reply::LeaveIt => Some(ItemChange::LeaveIt(fix.problem.what)),
                    Reply::Reword(new) => reword(&fix.what_for, new),
                    // it's never offered for these
                    Reply::Stop => None,
                }
            }
            Answered::Stuck(stuck, reply) => {
                self.stuck = None;
                self.settle(stuck, reply)
            }
        }
    }

    fn settle(&mut self, stuck: Stuck, reply: Reply) -> Option<ItemChange> {
        let what = stuck.problem.what;
        match (reply, stuck.about) {
            (Reply::Do(words), _) => {
                let line = do_this(&what, &words);
                self.told.push(line.clone());
                self.decided.push(line);
                None
            }
            (Reply::LeaveIt, About::Task(number)) => {
                let line = clean_up(format!("Leave task {number} as it is"));
                self.told.push(format!("{line}, then report the task."));
                Some(ItemChange::LeaveIt(format!("Task {number}: {what}")))
            }
            (Reply::LeaveIt, About::Fix(number)) => {
                let line = clean_up(format!("Leave fix {number} as it is"));
                self.told.push(format!("{line}."));
                // nobody works on it anymore, and it stays wrong without being asked about again
                let fix = numbered(&mut self.to_fix, number)?;
                fix.is_done = true;
                Some(ItemChange::LeaveIt(fix.problem.what.clone()))
            }
            (Reply::Reword(new), About::Fix(number)) => {
                let line = clean_up(format!("Fix {number} is off"));
                self.told.push(format!("{line}."));
                let fix = numbered(&mut self.to_fix, number)?;
                fix.is_done = true;
                reword(&fix.what_for, new)
            }
            // stopping only clears it, and the rest is never offered
            (Reply::Stop, _) | (Reply::LeaveIt | Reply::Reword(_), _) => None,
        }
    }
}
