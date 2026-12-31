//! What belongs to /cad-backlog.

use serde_json::json;

use crate::{
    agile::{EPIC_NAMES, epic_saved, read_epic},
    branch::ItemBranch,
    database::{ItemId, Save, is_number_of, number_of},
    edit::{Edit, Flagged, not_edited, read_edit, read_wanted},
    epic::Epic,
    initiative::Initiative,
    item::{Item, ItemType, Stage},
    list::{item_line, window},
    project::{MoveError, Project},
    round::{
        Answers, Asked, Command, Doubts, EDIT_NAMES, FIX_IT, Flags, Found, Here, Outcome, Question,
        Refusal, Round, SETUP_NAMES, Setup, answered, check_nobody_works, choices, is_number,
        number, read_flags, settle, still_open, which_of,
    },
    setup::set_up,
    text::Title,
};

pub const COMMAND: Command = Command {
    names: &[&EPIC_NAMES, &["Item", "Type", "Epic", "Drop"], &EDIT_NAMES],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved,
    round,
};

const LINES: &str = "Nothing was changed. These lines work:
/cad-backlog
/cad-backlog add Reset links expire too early, with --story, --bug, --spike or --epic 3 before your line
/cad-backlog 12 to top
/cad-backlog 12 to 5
/cad-backlog 12 before 9
/cad-backlog 12 after 9
/cad-backlog drop 12
/cad-backlog edit 12 --bug --epic 3 and what should change, in your own words";

/// The line after add, which keeps its words exactly as typed.
fn added(typed: &str) -> Option<&str> {
    let line = typed.trim_start().strip_prefix("add")?;
    let is_whole = line.is_empty() || line.starts_with(char::is_whitespace);
    is_whole.then_some(line)
}

fn unsaved(typed: &str, project: Option<&Project>) -> &'static str {
    if let Some((_, line)) = read_edit(typed) {
        not_edited(line, FLAGS)
    } else if added(typed).is_none() {
        "no change was saved"
    } else if project.is_some_and(|project| project.epics.all().is_ok_and(<[_]>::is_empty)) {
        "no epic or item was saved"
    } else {
        "no item was saved"
    }
}

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    if let Some(line) = added(&asked.typed) {
        return add_item(here, &asked, line);
    }
    if let Some((number, line)) = read_edit(&asked.typed) {
        return edit_item(here, &asked, &asked.project, number, line);
    }
    let words: Vec<&str> = asked.typed.split_whitespace().collect();
    if words.is_empty() {
        return list(&asked.project);
    }
    if let Some(moving) = Move::read(&words) {
        return moving.make(here, &asked.project);
    }
    if let ["drop", item] = words[..]
        && is_number(item)
    {
        return drop_item(here, &asked, number(item));
    }
    let detail = format!("I can't read \"{}\"", asked.typed);
    Err(Refusal::new("unreadable", detail, LINES))
}

// --- the list ---

const EMPTY: &str = "The backlog is empty. /cad-backlog add and your line adds an item.";

fn list(project: &Project) -> Outcome<Round> {
    let backlog = project.backlog()?.into_iter();
    let lines: Vec<String> = backlog.map(|(epic, item)| item_line(epic, item)).collect();
    let text = if lines.is_empty() {
        EMPTY.to_owned()
    } else {
        lines.join("\n")
    };
    Ok(Round {
        window: Some(window(project)?),
        ..Round::saying(text)
    })
}

// --- move ---

/// A line that moves an item: "12 to top", "12 to 5", "12 before 9" or "12 after 9".
struct Move<'a> {
    number: &'a str,
    to: To<'a>,
}

/// The numbers are as they were typed.
enum To<'a> {
    Place(&'a str),
    Before(&'a str),
    After(&'a str),
}

impl<'a> Move<'a> {
    fn read(words: &[&'a str]) -> Option<Self> {
        let [item, how, place] = words[..] else {
            return None;
        };
        let to = match how {
            "to" if place == "top" => To::Place("1"),
            "to" if is_number(place) => To::Place(number(place)),
            "before" if is_number(place) => To::Before(number(place)),
            "after" if is_number(place) => To::After(number(place)),
            _ => return None,
        };
        is_number(item).then(|| Self {
            number: number(item),
            to,
        })
    }

    fn make(&self, here: &Here, seen: &Project) -> Outcome<Round> {
        // refused before there's a change, which would make a database where there's none
        open_item(seen, self.number)?;
        here.change(|project, db| {
            let (id, item) = open_item(project, self.number)?;
            let title = item.title.clone();
            let place = self.place(project, id)?;
            project
                .move_item(id, place)
                .map_err(|error| self.refused(error))?;
            project.save(db)?;
            let moved = format!("Moved item {id} to place {place}: {title}");
            Ok(Round {
                saved: vec![moved],
                window: Some(window(project)?),
                ..Round::done()
            })
        })
    }

    /// Before or after another item comes to a place too, counted without the item that moves.
    fn place(&self, project: &Project, id: ItemId) -> Outcome<usize> {
        let (other, further) = match self.to {
            // one too big to read is past the end of any list
            To::Place(place) => return Ok(place.parse().unwrap_or(usize::MAX)),
            To::Before(other) => (other, 0),
            To::After(other) => (other, 1),
        };
        if other == self.number {
            let detail = "an item can't go before or after itself";
            return Err(Refusal::new("no-such-place", detail, FIX_IT));
        }
        let (other, _) = open_item(project, other)?;
        let backlog = project.backlog()?.into_iter();
        let others = backlog
            .filter_map(|(_, item)| item.id)
            .filter(|one| *one != id);
        let above = others.take_while(|one| *one != other).count();
        Ok(above + 1 + further)
    }

    fn refused(&self, error: MoveError) -> Refusal {
        match error {
            MoveError::NotOpen(id) => Refusal::not_open(id, "item"),
            MoveError::NoSuchPlace { last } => {
                let (To::Place(place) | To::Before(place) | To::After(place)) = self.to;
                let detail = format!("the list has no place {place}, it ends at {last}");
                Refusal::new("no-such-place", detail, FIX_IT)
            }
            MoveError::Database(error) => error.into(),
        }
    }
}

/// The open item with this number, as somebody typed it.
fn open_item(project: &Project, number: &str) -> Outcome<(ItemId, Item)> {
    let found = project.item(number)?;
    let found = found.and_then(|item| Some((item.id?, item)));
    found.ok_or_else(|| Refusal::not_open(number, "item"))
}

// --- drop ---

/// Shows the title, and deletes only after a yes.
fn drop_item(here: &Here, asked: &Asked, number: &str) -> Outcome<Round> {
    let (id, item) = open_item(&asked.project, number)?;
    // those two can switch repositories
    if item.stage() == Stage::Started || asked.project.is_last_in_patch(&item)? {
        check_nobody_works(here, asked, &asked.project)?;
    }
    let name = format!("{id}, \"{}\"", item.title);
    let answers = asked.given.clone().unwrap_or_default();
    let open = still_open(vec![drop_question(&item, &name)], &answers, &Doubts::new());
    let round = Round {
        title: format!("Drop item {id}"),
        ..Round::done()
    };
    let answered = if open.is_empty() {
        Ok(answered(&answers, "Drop") == "Yes")
    } else {
        Err(open)
    };
    round.ask_or_save(answered, |is_dropped, round| {
        if !is_dropped {
            round.saved = vec![format!("Item {name}, stays in the backlog")];
            round.window = Some(window(&asked.project)?);
            return Ok(());
        }
        // off its branch first, because when git says no, the item has to still be there, and once it's
        // gone nothing knows its patch
        let folder = here.project_folder(&asked.project);
        let branch = ItemBranch::new(&folder, item.branch(), Some(&item.building()))?;
        let left = branch.leave(&asked.project, &item)?;
        here.change(|project, db| -> Outcome<_> {
            let (_, item) = open_item(project, number)?;
            Ok(item.delete(db)?)
        })?;
        here.forget_design(number);
        round.saved = vec![format!("Dropped item {name}")];
        round.saved.extend(left);
        round.window = Some(window(&here.look()?)?);
        Ok(())
    })
}

fn drop_question(item: &Item, name: &str) -> Question {
    let going = if item.stage() == Stage::Started {
        " It's planned or partly built, and its tasks go too."
    } else {
        ""
    };
    Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some("You asked to drop it.".into()),
        downside: Some("It can't be brought back.".into()),
        ..Question::new("Drop", format!("Drop item {name}?{going} This deletes it."))
    }
}

// --- add ---

const FLAGS: Flags = &[
    ("--story", None),
    ("--bug", None),
    ("--spike", None),
    ("--epic", Some(is_number)),
];

fn add_item(here: &Here, asked: &Asked, line: &str) -> Outcome<Round> {
    let adding = Adding::new(asked, line)?;
    let round = Round {
        title: adding.title().into(),
        setup: adding.set_up(here, asked)?,
        ..Round::done()
    };
    round.ask_or_save(adding.describe(), |(epic, item), round| {
        let (epic, item) = here.change(|project, db| -> Outcome<_> {
            let (epic_at, item_at) = project.add_item(epic, item)?;
            project.save(db)?;
            let mut epic = project.epics.all_mut()?.remove(epic_at);
            let item = epic.items.all_mut()?.remove(item_at);
            Ok((epic, item))
        })?;
        round.saved = adding.saved(&epic, &item);
        round.told.insert("item".into(), json!(item.id));
        Ok(())
    })
}

/// One item on its way into the backlog, as the line and the answers so far describe it.
struct Adding<'a> {
    said: Said<'a>,
    initiatives: &'a [Initiative],
    /// Its epic is new too.
    is_epic_new: bool,
}

impl<'a> Adding<'a> {
    fn new(asked: &'a Asked, line: &str) -> Outcome<Self> {
        let project = &asked.project;
        // answers about a new epic count even when another session has just added one
        let is_epic_new = project.epics.all()?.is_empty() || is_given(asked, &EPIC_NAMES);
        let (found, words) = read_flags(line, FLAGS);
        let mut said = Said::new(project, &found, asked.given.as_ref())?;
        if !words.trim().is_empty() {
            let answers = &mut said.answers;
            answers.entry("Item".into()).or_insert(words.to_owned());
        }
        let epics = found.get("--epic").filter(|epics| !epics.is_empty());
        if let Some(epics) = epics.filter(|_| is_epic_new) {
            let numbers = epics.join(" and ");
            let why = format!(
                "{numbers} isn't an open epic of this project, and it has none yet, so this one is new."
            );
            said.doubts.insert("Title", why);
        }
        Ok(Self {
            said,
            initiatives: project.initiatives.all()?,
            is_epic_new,
        })
    }

    fn title(&self) -> &'static str {
        if self.is_epic_new {
            "Add an epic and an item"
        } else {
            "Add an item"
        }
    }

    fn set_up(&self, here: &Here, asked: &Asked) -> Outcome<Setup> {
        if asked.project.id.is_none() || is_given(asked, &SETUP_NAMES) {
            set_up(here, &asked.project.settings, asked.given.as_ref())
        } else {
            Ok(Setup::default())
        }
    }

    /// The item and the epic it goes in, or the questions that are still open.
    fn describe(&self) -> Result<(Epic, Item), Vec<Question>> {
        // a new epic is asked about before its item, and which one it goes in after it
        if self.is_epic_new {
            let Said {
                answers, doubts, ..
            } = &self.said;
            both(read_epic(answers, doubts, self.initiatives), self.item())
        } else {
            let (item, epic) = both(self.item(), self.said.epic())?;
            Ok((epic.clone(), item))
        }
    }

    fn item(&self) -> Result<Item, Vec<Question>> {
        let title = Title::new(answered(&self.said.answers, "Item"));
        let title = title.ok_or_else(|| self.said.ask(item_question()));
        let (title, item_type) = both(title, self.said.item_type())?;
        Ok(Item::new(item_type, title))
    }

    fn saved(&self, epic: &Epic, item: &Item) -> Vec<String> {
        let mut lines = vec![
            format!("Saved item {}: {}", number_of(item.id), item.title),
            type_saved(item),
        ];
        if self.is_epic_new {
            lines.extend(epic_saved(epic, self.initiatives));
        } else {
            lines.push(self.said.epic_saved(epic));
        }
        lines
    }
}

/// Both of them, or the questions of both.
fn both<A, B>(
    one: Result<A, Vec<Question>>,
    other: Result<B, Vec<Question>>,
) -> Result<(A, B), Vec<Question>> {
    match (one, other) {
        (Ok(one), Ok(other)) => Ok((one, other)),
        (one, other) => {
            let open = [one.err(), other.err()];
            Err(open.into_iter().flatten().flatten().collect())
        }
    }
}

// --- edit ---

/// Change one open item: its flags at once, and its text once the user said yes to it.
fn edit_item(
    here: &Here,
    asked: &Asked,
    project: &Project,
    number: &str,
    line: &str,
) -> Outcome<Round> {
    let (_, seen) = &open_item(project, number)?;
    let edit = Edit {
        here,
        asked,
        title: format!("Edit item {number}"),
        seen,
        wanted: read_wanted(line, FLAGS),
    };
    // until Claude has written it, nobody knows that only the title will change
    let is_about_text = asked.text.is_some() || edit.wanted.needs_text;
    if is_about_text && seen.stage() == Stage::Started {
        check_nobody_works(here, asked, project)?;
    }
    let flags = &edit.wanted.flags;
    let said = Said::new(project, flags, asked.given.as_ref())?;
    let edited = edit.make(
        || Ok(said.flagged(seen, flags)),
        |saved| said.flags_saved(seen, saved),
    )?;
    match edited {
        Some(round) => Ok(round),
        // somebody got there first, so start over with what they made of it
        None => edit_item(here, asked, &here.look()?, number, line),
    }
}

// --- an item's flags ---

/// What the flags of a line and the answers so far say about an item.
struct Said<'a> {
    /// The project's open ones.
    epics: &'a [Epic],
    answers: Answers,
    /// Why a flag gives no answer.
    doubts: Doubts,
}

impl<'a> Said<'a> {
    fn new(project: &'a Project, found: &Found, given: Option<&Answers>) -> Outcome<Self> {
        let types = ItemType::ALL
            .iter()
            .filter(|one| found.contains_key(flag_of(**one)))
            .map(|one| one.label());
        let epics = found.get("--epic").cloned().unwrap_or_default();
        let (mut answers, doubts) = settle(&[("Type", types.collect()), ("Epic", epics)]);
        answers.extend(given.cloned().unwrap_or_default());
        Ok(Self {
            epics: project.epics.all()?,
            answers,
            doubts,
        })
    }

    fn item_type(&self) -> Result<ItemType, Vec<Question>> {
        let label = answered(&self.answers, "Type");
        let mut types = ItemType::ALL.iter().copied();
        let item_type = types.find(|one| one.label() == label);
        item_type.ok_or_else(|| self.ask(type_question()))
    }

    /// The only open epic needs no answer.
    fn epic(&self) -> Result<&'a Epic, Vec<Question>> {
        if let [only] = self.epics
            && self.is_epic_unsaid()
            && !self.doubts.contains_key("Epic")
        {
            return Ok(only);
        }
        let number = answered(&self.answers, "Epic");
        let mut epics = self.epics.iter();
        let picked = epics.find(|epic| is_number_of(epic.id, number));
        picked.ok_or_else(|| {
            let open = self
                .epics
                .iter()
                .filter_map(|epic| Some((epic.id?, &epic.title)));
            self.ask(which_of("Epic", "epic", open))
        })
    }

    fn is_epic_unsaid(&self) -> bool {
        !self.answers.contains_key("Epic")
    }

    fn ask(&self, question: Question) -> Vec<Question> {
        still_open(vec![question], &self.answers, &self.doubts)
    }

    /// The item as these flags want it, as far as they can be used.
    fn flagged(&self, seen: &Item, flags: &Found) -> Flagged<Item> {
        let mut changed = seen.clone();
        let mut questions = Vec::new();
        if ItemType::ALL
            .iter()
            .any(|one| flags.contains_key(flag_of(*one)))
        {
            match self.item_type() {
                Ok(item_type) => changed.item_type = item_type,
                Err(open) => questions.extend(open),
            }
        }
        if flags.contains_key("--epic") {
            match self.epic() {
                Ok(epic) => changed.epic = epic.id,
                Err(open) => questions.extend(open),
            }
        }
        Flagged { changed, questions }
    }

    /// A line for each thing the flags changed.
    fn flags_saved(&self, seen: &Item, saved: &Item) -> Vec<String> {
        let mut lines = Vec::new();
        if saved.item_type != seen.item_type {
            lines.push(type_saved(saved));
        }
        let mut epics = self.epics.iter();
        if saved.epic != seen.epic
            && let Some(epic) = epics.find(|epic| epic.id == saved.epic)
        {
            lines.push(self.epic_saved(epic));
        }
        lines
    }

    fn epic_saved(&self, epic: &Epic) -> String {
        let only = if self.is_epic_unsaid() {
            " (the only open one)"
        } else {
            ""
        };
        format!("Saved Epic: {}, {}{only}", number_of(epic.id), epic.title)
    }
}

fn type_saved(item: &Item) -> String {
    format!("Saved Type: {}", item.item_type.label())
}

fn flag_of(item_type: ItemType) -> &'static str {
    match item_type {
        ItemType::Story => "--story",
        ItemType::Bug => "--bug",
        ItemType::Spike => "--spike",
    }
}

fn is_given(asked: &Asked, names: &[&str]) -> bool {
    let mut given = asked.given.iter().flat_map(Answers::keys);
    given.any(|name| names.contains(&name.as_str()))
}

fn item_question() -> Question {
    Question {
        required: true,
        ..Question::new("Item", "What's the item? One line is enough.")
    }
}

fn type_question() -> Question {
    let labels = ItemType::ALL.iter().map(|one| one.label().to_owned());
    Question {
        choices: Some(labels.collect()),
        reasons: Some("Most items are stories. A bug whose cause you don't know yet can go in as a spike, and the answer is then the cause.".into()),
        downside: Some("If it's a bug or a spike, you have to change it later.".into()),
        ..Question::new("Type", "Is it a story, a bug or a spike?")
    }
}
