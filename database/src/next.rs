//! What belongs to /cad-next: what can be started, and picking something.

use serde_json::{Value, json};

use crate::{
    agents,
    branch::BRANCH_NAMES,
    database::number_of,
    item::{CantStart, Item, Stage},
    list::{epic_line, item_line, window},
    project::Project,
    refine::{Refining, run_or_split},
    round::{Asked, Command, Here, Outcome, Refusal, Round, is_number, number, open_item},
    run::{Run, check_pick},
};

pub const COMMAND: Command = Command {
    names: &[&BRANCH_NAMES, &["Start", "Design"]],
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

/// A ready item goes on to be built, and the rest get refined first.
fn start_item(here: &Here, asked: &Asked, project: &Project, number: &str) -> Outcome<Round> {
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
        CantStart::Spike(item) => {
            let id = number_of(item);
            let detail = format!("Item {id} is a spike, and a spike can't run yet");
            Refusal::new("cant-run", detail, "pick something else")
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
