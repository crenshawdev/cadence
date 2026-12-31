//! What belongs to /cad-next: what can be started, and picking something.

use std::rc::Rc;

use serde_json::{Value, json};

use crate::{
    agents,
    branch::{BRANCH_NAMES, NotMade, PatchBranch, every_main},
    database::number_of,
    item::{CantStart, GoesIn, Item, ItemType, Stage},
    list::{epic_line, item_line, window},
    project::Project,
    refine::{Refining, run_or_split},
    round::{
        Answers, Asked, Command, Doubts, Here, NOTHING_ELSE, Outcome, Question, Refusal, Round,
        answered, choices, is_number, number, open_item, still_open,
    },
    run::{Run, check_pick},
    spike::{PickedSpike, TRY},
    text::BranchName,
};

const PATCH_NAMES: [&str; 2] = ["Release", "Patch branch"];
const THIS_RELEASE: &str = "This release";

pub const COMMAND: Command = Command {
    names: &[&BRANCH_NAMES, &PATCH_NAMES, &["Start", "Design", TRY]],
    numbered: &["Draft", "Choice", "Left", "Criterion", "Different"],
    takes_agents: true,
    takes_picks: true,
    unsaved: |_, _| "nothing was saved",
    round,
};

pub const NO_PROJECT: &str = "There's no project here yet. /cad-agile adds your first epic.";
const NOTHING: &str = "There's nothing to start. /cad-agile adds an epic, and /cad-backlog add and your line adds an item.";

const LINES: &str = "Nothing was started. These lines work:
/cad-next
/cad-next 12
/cad-next epic 3";

/// What was typed after /cad-next. The numbers are as they were typed.
enum Pick<'a> {
    Nothing,
    Item(&'a str),
    Epic(&'a str),
}

impl<'a> Pick<'a> {
    fn read(typed: &'a str) -> Option<Self> {
        let words: Vec<&str> = typed.split_whitespace().collect();
        match words[..] {
            [] => Some(Self::Nothing),
            [item] if is_number(item) => Some(Self::Item(number(item))),
            ["epic", epic] if is_number(epic) => Some(Self::Epic(number(epic))),
            _ => None,
        }
    }
}

fn round(here: &Here, mut asked: Asked) -> Outcome<Round> {
    if let Some((role, result)) = asked.agent.take() {
        return agents::call(here, &asked, &role, result);
    }
    let pick = Pick::read(&asked.typed).ok_or_else(|| {
        let detail = format!("I can't read \"{}\"", asked.typed);
        Refusal::new("unreadable", detail, LINES)
    })?;
    match pick {
        Pick::Nothing => nothing_typed(here, &asked),
        Pick::Item(number) => start_item(here, &asked, &asked.project, number),
        Pick::Epic(number) => start_epic(here, &asked, &asked.project, number),
    }
}

/// With one item to carry on with, plain /cad-next goes on with it. Otherwise it's the list.
fn nothing_typed(here: &Here, asked: &Asked) -> Outcome<Round> {
    let project = &asked.project;
    let [item] = project.to_carry_on()?[..] else {
        return list(project);
    };
    let number = number_of(item.id);
    let mut round = start_item(here, asked, project, &number)?;
    // Claude sends it as typed from here on
    round.told.insert("typed".into(), number.into());
    Ok(round)
}

/// Go on with a picked item. Claude sends every answer along, so a later call of a run can still hold the one
/// about the release for a bug that has it saved, and then nothing may say that nothing was saved.
fn start_item(here: &Here, asked: &Asked, project: &Project, number: &str) -> Outcome<Round> {
    let Some((_, item)) = project.item_with_epic(number)? else {
        // reading an answer starts nothing, so nothing about the pick is checked
        // and what Claude sends about a spike is never answered with an earlier answer
        let answer = project.answer_of(number)?;
        return match answer.filter(|_| asked.spike.is_none()) {
            Some(answer) => Ok(Round::saying(answer.shown_for(number))),
            None => Err(Refusal::not_open(number, "item")),
        };
    };
    let given = asked.given.as_ref();
    let is_saved =
        item.goes_in.is_some() && given.is_some_and(|given| given.contains_key("Release"));
    let went = go_on_with(here, asked, project, number);
    if !is_saved {
        return went;
    }
    went.map(|mut round| {
        round.unsaved.get_or_insert_with(|| NOTHING_ELSE.into());
        round
    })
    .map_err(|why| why.ending_with(NOTHING_ELSE))
}

/// A bug without an answer about its release gets that first. A ready item goes on to be built, and the rest
/// get refined first.
fn go_on_with(here: &Here, asked: &Asked, project: &Project, number: &str) -> Outcome<Round> {
    let (epic, item) = open_item(project, number)?;
    if asked.is_pick {
        check_pick(here, asked, project, item.can_be_planned(), Some(&item))?;
    }
    let refining = Refining {
        here,
        asked,
        project,
        epic,
        item: Some(&item),
    };
    // drafts that come in are about what was picked, even when it has changed since
    if let Some(sent) = &asked.drafts {
        return match refining.answer(sent)? {
            Some(round) => Ok(round),
            None => start_item(here, asked, &here.look()?, number),
        };
    }
    item.check_start()
        .map_err(|why| refused("item", why, &[]))?;
    // one that's something else by now is refused there, when what's about a spike comes in
    if item.item_type == ItemType::Spike || asked.spike.is_some() {
        let spike = PickedSpike {
            here,
            asked,
            epic,
            item: &item,
        };
        return match spike.go_on()? {
            Some(round) => Ok(round),
            None => start_item(here, asked, &here.look()?, number),
        };
    }
    if item.is_unanswered() {
        let mut round = Round::started(format!("Item {number}"));
        let bug = PickedBug {
            here,
            asked,
            project,
            item: &item,
        };
        if !bug.settle(&mut round)? {
            return Ok(round);
        }
        // the answer is saved, so it goes on from what's there now
        let project = here
            .look()
            .map_err(|error| round.stopped_by(error.into()))?;
        return match start_item(here, asked, &project, number) {
            Ok(mut went) => {
                went.saved.splice(0..0, round.saved);
                Ok(went)
            }
            Err(why) => Err(round.stopped_by(why)),
        };
    }
    if item.stage() == Stage::NotReady {
        let mut round = refining.round();
        refining.begin(None, &mut round)?;
        return Ok(round);
    }
    if asked.is_pick {
        let run = Run {
            here,
            asked,
            number,
        };
        run.forget_waiting()?;
    }
    let mut round = Round::started(format!("Item {number}"));
    // the typed line ends here, and Claude's own call goes on
    if !asked.is_line {
        run_or_split(here, asked, number, &mut round)?;
    }
    Ok(round)
}

/// A bug you picked that has no answer yet about which release it goes in.
struct PickedBug<'a> {
    here: &'a Here<'a>,
    asked: &'a Asked,
    project: &'a Project,
    item: &'a Item,
}

impl PickedBug<'_> {
    /// Ask which release it goes in, have the branch made for a new patch and save the answer. False means
    /// there's a question first, and nothing was saved.
    fn settle(&self, round: &mut Round) -> Outcome<bool> {
        let answers = self.asked.given.clone().unwrap_or_default();
        round.questions = still_open(vec![release_question()], &answers, &Doubts::new());
        if !round.questions.is_empty() {
            return Ok(false);
        }
        let number = number_of(self.item.id);
        if answered(&answers, "Release") == THIS_RELEASE {
            self.save(GoesIn::ThisRelease)?;
            round
                .saved
                .push(format!("Item {number} goes in this release."));
            return Ok(true);
        }
        let patch = match self.project.patch_to_release()? {
            Some(patch) => {
                let patch = patch.clone();
                self.save(GoesIn::Patch(patch.clone()))?;
                patch
            }
            None => match self.new_patch(&answers, round)? {
                Some(patch) => patch,
                None => return Ok(false),
            },
        };
        let line = format!("Item {number} goes in the patch on {}.", patch.name);
        round.saved.push(line);
        Ok(true)
    }

    /// Ask what the new patch's branch is called, have it made and save the bug in it. None means there's a
    /// question first.
    fn new_patch(&self, answers: &Answers, round: &mut Round) -> Outcome<Option<PatchBranch>> {
        // before the name is asked for, and again before it's used
        let mains = every_main(self.here, self.project)?;
        let main = &mains[0].name;
        let name = answers
            .get("Patch branch")
            .and_then(|name| BranchName::new(name));
        // looked up here, because a question's own check can't say that the database failed
        let taken = match &name {
            Some(name) => self.why_taken(name)?,
            None => None,
        };
        let reasons = format!(
            "It comes off {main}, and bug fixes collect there until you release it. Don't give it the name of the version, because git would mix the two up."
        );
        let question = Question {
            required: true,
            reasons: Some(reasons),
            why_not: Some(Rc::new(move |_| taken.clone())),
            ..Question::new("Patch branch", "What should the patch branch be called?")
        };
        round.questions = still_open(vec![question.clone()], answers, &Doubts::new());
        let Some(name) = name.filter(|_| round.questions.is_empty()) else {
            return Ok(None);
        };
        let save = |patch: &PatchBranch| self.save(GoesIn::Patch(patch.clone()));
        match PatchBranch::make(self.project, name, &mains, save) {
            Ok(patch) => {
                round.saved.push(format!("Made {} from {main}", patch.name));
                Ok(Some(patch))
            }
            // git has something against that name, so it's asked again with git's words
            Err(NotMade::Git(error)) => {
                round.questions = vec![question.asked_again(&error.to_string())];
                Ok(None)
            }
            Err(NotMade::Refused(why)) => Err(why),
        }
    }

    /// Why a new patch can't have this name. An epic's branch counts even when it's gone, because it can be
    /// made again.
    fn why_taken(&self, name: &BranchName) -> Outcome<Option<String>> {
        if self.project.patch_called(name)?.is_some() {
            let why = format!("There was a patch on {name} already, so pick another name.");
            return Ok(Some(why));
        }
        let mut epics = self.project.epics.all()?.iter();
        let epic = epics.find(|epic| epic.branch.as_ref() == Some(name));
        Ok(epic.map(|epic| {
            let epic = epic.in_a_sentence();
            format!("{name} is the branch of {epic}, so pick another name.")
        }))
    }

    fn save(&self, goes_in: GoesIn) -> Outcome<()> {
        self.here.change_item(&number_of(self.item.id), |item| {
            item.goes_in = Some(goes_in);
            Ok(())
        })
    }
}

fn release_question() -> Question {
    Question {
        choices: choices(&[THIS_RELEASE, "A patch release"]),
        reasons: Some("A patch interrupts what you're working on.".into()),
        downside: Some("Whoever hits this bug keeps hitting it until the release.".into()),
        ..Question::new(
            "Release",
            "Does this go in this release, or do we need to make this a patch release?",
        )
    }
}

/// An epic without stories gets broken up into them.
fn start_epic(here: &Here, asked: &Asked, project: &Project, number: &str) -> Outcome<Round> {
    if asked.is_pick {
        check_pick(here, asked, project, false, None)?;
    }
    let epic = project.epics.one(number)?;
    let epic = epic.ok_or_else(|| refused("epic", CantStart::NotOpen(number.into()), &[]))?;
    let refining = Refining {
        here,
        asked,
        project,
        epic: &epic,
        item: None,
    };
    // it's broken up already, so drafts sent along again aren't saved twice
    let given = asked.given.as_ref();
    if given.is_some_and(|given| given.contains_key("Start")) {
        return refining.which_story(refining.round());
    }
    if let Some(sent) = &asked.drafts {
        return match refining.answer(sent)? {
            Some(round) => Ok(round),
            None => start_epic(here, asked, &here.look()?, number),
        };
    }
    let stories = epic.open_stories()?;
    epic.check_break_up()
        .map_err(|why| refused("epic", why, &stories))?;
    let mut round = refining.round();
    refining.begin(None, &mut round)?;
    Ok(round)
}

/// `kind` is what was picked, an item or an epic, and `stories` are the epic's open ones.
fn refused(kind: &str, why: CantStart, stories: &[&Item]) -> Refusal {
    match why {
        CantStart::NotOpen(number) => Refusal::not_open(number, kind),
        CantStart::PlannedBefore(item) => {
            let id = number_of(item);
            let detail = format!(
                "Item {id} was planned or built before it became a spike, so it can't run: nobody would finish its tasks and its branch"
            );
            let hint = format!(
                "turn it back with /cad-backlog edit {id} --story or --bug, then pick it again"
            );
            Refusal::new("cant-run", detail, &hint)
        }
        CantStart::CatchAll(epic) => {
            let id = number_of(epic);
            let detail = format!("Epic {id} is a catch-all, so its items come one at a time");
            let hint = "add one with /cad-backlog add and your line";
            Refusal::new("catch-all", detail, hint)
        }
        CantStart::HasStories(epic) => {
            let id = number_of(epic);
            let open: Vec<String> = stories.iter().map(|story| number_of(story.id)).collect();
            let open = if open.is_empty() {
                "none is open".to_owned()
            } else {
                format!("these are open: {}", open.join(", "))
            };
            let detail = format!("Epic {id} has stories already, and {open}");
            let hint = "add another with /cad-backlog add and your line";
            Refusal::new("has-stories", detail, hint)
        }
    }
}

// --- the list ---

/// What can be started, in your order, with what's ready marked.
fn list(project: &Project) -> Outcome<Round> {
    let items = project.backlog()?.into_iter().map(|(epic, item)| {
        let mark = match item.stage() {
            Stage::Started => "▶",
            Stage::Ready => "✓",
            Stage::NotReady => " ",
        };
        format!("{mark} {}", item_line(epic, item))
    });
    let epics = project.to_break_up()?;
    let lines = epics.iter().map(|epic| format!("  {}", epic_line(epic)));
    let lines: Vec<String> = items.chain(lines).collect();
    let text = match recommended(project)? {
        _ if project.id.is_none() => NO_PROJECT.to_owned(),
        None => NOTHING.to_owned(),
        Some(first) => format!("{}\n\n/cad-next {first}", lines.join("\n")),
    };
    let rows = epics.iter().map(|epic| {
        json!({"id": epic.id, "title": epic.title.to_string(), "description": epic.description})
    });
    let mut window = window(project)?;
    window["epics"] = rows.collect::<Vec<Value>>().into();
    Ok(Round {
        window: Some(window),
        ..Round::saying(text)
    })
}

/// What to pick, and why that one. None when there's nothing to start.
fn recommended(project: &Project) -> Outcome<Option<String>> {
    if let Some(item) = project.to_carry_on()?.first() {
        let id = number_of(item.id);
        return Ok(Some(format!(
            "{id} carries on with the highest one that's started, which is recommended."
        )));
    }
    if let Some((_, item)) = project.backlog()?.first() {
        let id = number_of(item.id);
        return Ok(Some(format!(
            "{id} starts the one on top, which is recommended because it's first in your backlog."
        )));
    }
    let epics = project.to_break_up()?;
    Ok(epics.first().map(|epic| {
        let id = number_of(epic.id);
        format!("epic {id} starts the first one, which is recommended.")
    }))
}
