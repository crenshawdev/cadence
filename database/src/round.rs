//! One round of a command: the JSON that comes in, the questions, the answers and the four forms they go out in.

use std::{
    cell::OnceCell,
    collections::BTreeMap,
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
};

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned, de::Error as _};
use serde_json::{Map, Value, json};

use crate::{
    all_projects::AllProjects,
    building::Doing,
    clearing::{Fill, SafePoint},
    database::{Database, DatabaseError, Save, SaveError, Transaction},
    design::DesignError,
    epic::Epic,
    github::Gh,
    item::{Item, Stage},
    look::{Review, Unavailable},
    outside::{Session, ToReview},
    progress::Follow,
    project::{self, Places, Project},
    repository::{GitError, Repository, Who},
    settings::{ALONE, Reviewer, Settings},
    text::{BranchName, SpikeAnswer, Texts, not_blank, paragraphs, some},
};

pub type Answers = BTreeMap<String, String>;

/// Why what was typed gave a question no answer.
pub type Doubts = BTreeMap<&'static str, String>;

pub type Outcome<T> = Result<T, Refusal>;

/// Says why an answer can't be used.
pub type WhyNot = Rc<dyn Fn(&str) -> Option<String>>;

/// The calls, one for each form an answer goes out in.
/// The last one is an agent's own.
const CALLS: [&str; 5] = ["panel", "box", "print", "line", "agent"];

/// The setup questions, in the order their answers are saved.
pub const SETUP_NAMES: [&str; 7] = [
    "Reviewers",
    "Code host",
    "Forgejo address",
    "Tests",
    "Designs",
    "Git name",
    "Git email",
];

/// What review-provider.mjs printed about each reviewer.
pub type Lookups = Vec<(Reviewer, Value)>;

pub const EDIT_NAMES: [&str; 2] = ["Change", "Save this"];

/// The choice that makes something new, such as a branch or an initiative.
pub const NEW_ONE: &str = "A new one";

/// What a refusal ends with once something is saved before it.
pub const NOTHING_ELSE: &str = "nothing else was saved";

/// What comes in on standard input. Any name can be left out, but null isn't the same as leaving it out.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub typed: String,
    #[serde(deserialize_with = "some")]
    pub answers: Option<Map<String, Value>>,
    #[serde(deserialize_with = "new_object")]
    pub text: Option<Texts>,
    /// What the last answer about a release said to send along.
    #[serde(deserialize_with = "new_object")]
    pub follow: Option<Follow>,
    #[serde(deserialize_with = "new_drafts")]
    pub drafts: Option<Vec<SentDraft>>,
    #[serde(deserialize_with = "new_object")]
    pub spike: Option<SentSpike>,
    pub hash: String,
    pub is_busy: bool,
    /// Claude's first call of a run.
    pub is_first: bool,
    /// What panel.tsx says about its session: its ID, and whether a Cadence agent works in it.
    pub session: String,
    pub agents_working: bool,
    /// Which agent is calling, and what it hands in.
    pub role: String,
    #[serde(deserialize_with = "some")]
    pub result: Option<Value>,
}

/// One story Claude drafted for /cad-next, and where it goes: `item 12`, `before 31` or `bottom`.
pub struct SentDraft {
    pub place: String,
    pub text: Texts,
}

/// What Claude sends about a spike.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentSpike {
    /// What it will try.
    #[serde(deserialize_with = "not_blank")]
    pub attempt: String,
    /// What it found out, once it has.
    #[serde(default, deserialize_with = "some")]
    pub answer: Option<SpikeAnswer>,
}

/// serde would read a struct out of a list too, so it has to be an object first.
fn from_object<T: DeserializeOwned>(object: Map<String, Value>) -> serde_json::Result<T> {
    serde_json::from_value(Value::Object(object))
}

fn new_object<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    given: D,
) -> Result<Option<T>, D::Error> {
    from_object(Map::deserialize(given)?)
        .map(Some)
        .map_err(D::Error::custom)
}

fn new_drafts<'de, D: Deserializer<'de>>(given: D) -> Result<Option<Vec<SentDraft>>, D::Error> {
    let read = |mut object: Map<String, Value>| {
        let place = serde_json::from_value(object.remove("place").unwrap_or_default())?;
        let text = from_object(object)?;
        Ok(SentDraft { place, text })
    };
    let drafts = Vec::<Map<String, Value>>::deserialize(given)?;
    let drafts = drafts.into_iter().map(read);
    let drafts: serde_json::Result<_> = drafts.collect();
    drafts.map(Some).map_err(D::Error::custom)
}

/// What a round gets from outside it, so a test can hand in its own.
pub struct Outside<'a> {
    /// Where the command was typed.
    pub folder: &'a Path,
    /// Where the database is.
    pub cadence: &'a Path,
    /// What git says about who commits in a folder.
    pub who: &'a dyn Fn(&Repository) -> Result<Option<Who>, GitError>,
    /// What review-provider.mjs says for one of its calls, by these settings.
    pub reviewers: &'a dyn Fn(&Settings, &str) -> Lookups,
    /// What an outside model finds, in the project's folder.
    pub review: &'a (dyn Fn(&Path, &Settings, &ToReview) -> Result<Review, Unavailable> + Sync),
    /// The Claude Code sessions there are, when that can be read.
    pub sessions: &'a dyn Fn() -> Option<Vec<Session>>,
    /// The ID of the session Claude runs this in, when it does.
    pub session: Option<String>,
    /// How full the session is, when a safe point can clear it.
    pub fill: Option<Fill>,
    /// How full the builder is as of its last answer. None when nobody can say.
    pub builder_fill: Option<Fill>,
    /// Whether Cadence started this run itself, after its own clear.
    pub is_after_clear: bool,
    /// What one of the plugin's scripts prints.
    pub script: &'a Script,
    /// Wait a moment before looking again. False once the call has run long enough.
    pub wait: &'a dyn Fn() -> bool,
    /// What gh says.
    pub gh: &'a Gh,
    /// Open a design's file in a window.
    pub window: &'a Window,
}

/// A script's run: the folder, its name, its arguments and its input.
pub type Script = dyn Fn(&Path, &str, &[&str], Option<&str>) -> Value;

/// Comes back as soon as the window is open.
pub type Window = dyn Fn(&Path) -> Result<(), DesignError>;

/// The database, as this project sees it.
pub struct Here<'a> {
    pub outside: &'a Outside<'a>,
    /// A line that was just typed gets its answer at once, so no models are looked up for it.
    pub is_line: bool,
    places: Places,
    /// Opened once, and kept open for whatever is read later.
    database: OnceCell<Database>,
}

impl<'a> Here<'a> {
    pub fn new(outside: &'a Outside<'a>, is_line: bool) -> Result<Self, GitError> {
        Ok(Self {
            outside,
            is_line,
            places: project::places(outside.folder)?,
            database: OnceCell::new(),
        })
    }

    /// The project this was typed in, or a new one. Looking saves nothing.
    pub fn look(&self) -> Result<Project, DatabaseError> {
        match self.saved()? {
            Some(database) => self.project(database),
            None => Ok(Project::new(&self.places)),
        }
    }

    /// The settings for all projects. Looking saves nothing here either.
    pub fn all_projects(&self) -> Result<AllProjects, DatabaseError> {
        match self.saved()? {
            Some(database) => AllProjects::find(database),
            None => Ok(AllProjects::default()),
        }
    }

    /// Change the project whole or not at all. It's read again first, so nobody can get in between.
    pub fn change<T, E: From<SaveError>>(
        &self,
        make: impl FnOnce(&mut Project, &Transaction) -> Result<T, E>,
    ) -> Result<T, E> {
        let database = self.database().map_err(SaveError::from)?;
        database.change(|db| {
            let mut project = self.project(db).map_err(SaveError::from)?;
            make(&mut project, db)
        })
    }

    /// Save a changed copy and give it back. None when somebody else changed it after it was read.
    pub fn save<T: Save>(&self, mut changed: T) -> Outcome<Option<T>> {
        match self.change(|_, db| changed.save(db)) {
            Ok(()) => Ok(Some(changed)),
            Err(SaveError::Changed) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Change one open item and save it. What two agents hand in at the same moment both gets in.
    pub fn change_item<T>(
        &self,
        number: &str,
        make: impl FnOnce(&mut Item) -> Outcome<T>,
    ) -> Outcome<T> {
        self.change(|project, db| {
            let (_, mut item) = open_item(project, number)?;
            let made = make(&mut item)?;
            item.save(db)?;
            Ok(made)
        })
    }

    /// None when there's no database yet, so nothing is saved.
    fn saved(&self) -> Result<Option<&Database>, DatabaseError> {
        let is_there = self.outside.cadence.join("cadence.db").exists();
        is_there.then(|| self.database()).transpose()
    }

    fn database(&self) -> Result<&Database, DatabaseError> {
        if let Some(database) = self.database.get() {
            return Ok(database);
        }
        let database = Database::open(self.outside.cadence)?;
        Ok(self.database.get_or_init(|| database))
    }

    fn project(&self, db: &Database) -> Result<Project, DatabaseError> {
        let found = Project::find(db, &self.places)?;
        Ok(found.unwrap_or_else(|| Project::new(&self.places)))
    }

    /// Where git runs: the folder the project was found at, not a repository inside it.
    pub fn project_folder(&self, project: &Project) -> PathBuf {
        let mut places = self.places.from_here_up.iter();
        let up = places.position(|place| project.is_at(place));
        project::above(self.outside.folder, up.unwrap_or_default())
    }

    /// What the push check has to know about the folder.
    pub fn guard_answer(&self) -> Result<GuardAnswer, DatabaseError> {
        let project = self.look()?;
        let settings = self.all_projects()?.settings_for(&project);
        Ok(GuardAnswer {
            project: self.in_project(&project),
            protected_branches: settings.protected_branches(),
            guard_bypass: settings.guard_bypass(),
        })
    }

    /// What the builder of an open item is doing. None when the item isn't waiting for one.
    pub fn doing(&self, number: &str) -> Outcome<Option<Doing>> {
        let project = self.look()?;
        let (_, item) = open_item(&project, number)?;
        Ok(item.doing()?)
    }

    /// Where the folder is in this project, and whether that's its own repository. None when it isn't saved.
    fn in_project(&self, project: &Project) -> Option<InProject> {
        project.id?;
        let folder = self.project_folder(project);
        // a repository below the project's folder is one inside it, not its own
        let top = self.places.top.as_ref();
        let is_inside = top.is_some_and(|top| *top != folder && top.starts_with(&folder));
        Some(InProject {
            folder: folder.to_string_lossy().into_owned(),
            is_own_repository: !is_inside,
        })
    }

    /// The place a run got to, with the item that goes on after a clear there.
    pub fn safe_point(&self, item: Option<&str>) -> SafePoint {
        SafePoint::new(self.outside.fill.as_ref(), item)
    }

    /// Where the window reads an item's design from. The database has the design, so it's only a copy.
    pub fn design_file(&self, number: &str) -> PathBuf {
        let designs = self.outside.cadence.join("designs");
        designs.join(format!("item-{number}.md"))
    }

    pub fn write_design(&self, number: &str, text: &str) -> Result<PathBuf, DesignError> {
        let file = self.design_file(number);
        let written = fs::create_dir_all(file.parent().expect("it's in designs/"))
            .and_then(|()| fs::write(&file, text));
        match written {
            Ok(()) => Ok(file),
            Err(error) => Err(DesignError::NotWritten { file, error }),
        }
    }

    pub fn show_design(&self, number: &str, text: &str) -> Result<(), DesignError> {
        let file = self.write_design(number, text)?;
        (self.outside.window)(&file)
    }

    pub fn forget_design(&self, number: &str) {
        // the item is finished or dropped by now, so a leftover file isn't worth a fuss
        let _ = fs::remove_file(self.design_file(number));
    }
}

/// Where a folder is in a project. The guard reads these names.
#[derive(Serialize, PartialEq, Debug)]
pub struct InProject {
    pub folder: String,
    pub is_own_repository: bool,
}

/// The project a folder is in, if any, and the settings that count there. The guard reads these names.
#[derive(Serialize, PartialEq, Debug)]
pub struct GuardAnswer {
    pub project: Option<InProject>,
    pub protected_branches: Vec<BranchName>,
    pub guard_bypass: bool,
}

/// What the builder is doing, in the program's words. The plugin reads this name.
#[derive(Serialize)]
pub struct BuilderAnswer {
    pub doing: Option<String>,
}

/// What `cadence-database project` prints for the folder in `outside`. It saves nothing.
pub fn which_project(outside: &Outside) -> Value {
    let found = || Ok(Here::new(outside, false)?.guard_answer()?);
    answer_to(found())
}

/// What `cadence-database doing` prints for an item's number. It saves nothing either.
pub fn doing(outside: &Outside, number: &str) -> Value {
    let found = || {
        let doing = Here::new(outside, false)?.doing(number)?;
        Ok(BuilderAnswer {
            doing: doing.map(|doing| doing.in_words()),
        })
    };
    answer_to(found())
}

/// What was found as JSON, or why it wasn't.
fn answer_to(found: Outcome<impl Serialize>) -> Value {
    match found {
        Ok(found) => {
            let mut answer = json!(found);
            answer["ok"] = true.into();
            answer
        }
        Err(refusal) => refusal.to_json(),
    }
}

/// The open item somebody means with this number, and the epic it's in.
pub fn open_item<'a>(project: &'a Project, number: &str) -> Outcome<(&'a Epic, Item)> {
    let found = project.item_with_epic(number)?;
    found.ok_or_else(|| Refusal::not_open(number, "item"))
}

/// Another session only counts while an item is started.
pub fn check_nobody_works(here: &Here, asked: &Asked, project: &Project) -> Outcome<()> {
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

/// Why nothing happened, and what to do about it.
#[derive(Debug)]
pub struct Refusal {
    reason: &'static str,
    detail: String,
    hint: String,
    /// The detail is the whole text, so nothing goes behind it.
    is_complete: bool,
    /// What goes behind the hint in place of the command's own ending.
    ending: Option<String>,
}

impl Refusal {
    pub fn new(reason: &'static str, detail: impl Into<String>, hint: &str) -> Self {
        Self {
            reason,
            detail: detail.into(),
            hint: hint.to_owned(),
            is_complete: false,
            ending: None,
        }
    }

    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub fn ending_with(mut self, ending: impl Into<String>) -> Self {
        self.ending = Some(ending.into());
        self
    }

    /// Put these lines, which say what was saved before it, above the detail.
    pub fn after(mut self, saved: &[String]) -> Self {
        let lines = saved.iter().chain([&self.detail]);
        self.detail = lines.map(String::as_str).collect::<Vec<_>>().join("\n");
        self
    }

    pub fn complete(reason: &'static str, text: impl Into<String>) -> Self {
        Self {
            is_complete: true,
            ..Self::new(reason, text, "")
        }
    }

    /// A line the command can't read, with the lines that work.
    pub fn unreadable(line: &str, lines: &str) -> Self {
        Self::new("unreadable", format!("I can't read \"{line}\""), lines)
    }

    /// Numbers are shared across projects, so one typed here can belong to another.
    pub fn not_open(number: impl fmt::Display, kind: &str) -> Self {
        let detail = format!("{number} isn't an open {kind} of this project");
        Self::new("not-open", detail, "use the number of an open one")
    }

    pub fn to_json(&self) -> Value {
        let Self {
            reason,
            detail,
            hint,
            ..
        } = self;
        json!({"ok": false, "reason": reason, "detail": detail, "hint": hint})
    }
}

pub const FIX_IT: &str = "fix what the detail names, then try again";

impl From<DatabaseError> for Refusal {
    fn from(error: DatabaseError) -> Self {
        Self::new("database", error.to_string(), FIX_IT)
    }
}

impl From<GitError> for Refusal {
    fn from(error: GitError) -> Self {
        Self::new("git", error.to_string(), FIX_IT)
    }
}

impl From<SaveError> for Refusal {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::InitiativeNotOpen(id) => Self::not_open(id, "initiative"),
            SaveError::EpicNotOpen(id) => Self::not_open(id, "epic"),
            SaveError::ItemNotOpen(id) => Self::not_open(id, "item"),
            SaveError::Changed => {
                let detail = "somebody else changed it in the meantime";
                Self::new("changed", detail, "look at it again, then try again")
            }
            SaveError::Database(error) => error.into(),
        }
    }
}

/// The answer to a command or a call that isn't one of these.
pub fn usage(what: &str, known: &[&str]) -> Value {
    let detail = format!("the {what} are {}", known.join(", "));
    json!({"ok": false, "reason": "usage", "detail": detail})
}

/// What a command brings to its round: the line, the answers so far if there are any, and the project.
pub struct Asked {
    pub typed: String,
    pub given: Option<Answers>,
    pub project: Project,
    /// The new text Claude wrote for an edit, and the hash that came with the question about it.
    pub text: Option<Texts>,
    /// The stories Claude drafted, with the same kind of hash.
    pub drafts: Option<Vec<SentDraft>>,
    /// What Claude will try on a spike, and the answer once it has one. The same kind of hash again.
    pub spike: Option<SentSpike>,
    pub hash: String,
    /// A panel is open already, so a line that isn't finished by itself saves nothing.
    pub is_busy: bool,
    /// The typed line, or Claude's first call of a run. Both forget which agents were started before.
    pub is_pick: bool,
    /// Typed, and Claude hasn't heard of it yet.
    pub is_line: bool,
    /// An agent's role and what it hands in.
    pub agent: Option<(String, Option<Value>)>,
    /// A release that's under way, which this call only looks at.
    pub follow: Option<Follow>,
    /// Claude's own call, which stays while there's something to wait for.
    pub waits: bool,
    /// The session this was typed in, and whether a Cadence agent works in it.
    pub session: String,
    pub agents_working: bool,
}

impl Asked {
    /// The answers so far. They only count for what was shown when they were given, which this hash names.
    pub fn given_for(&self, hash: &str) -> Option<&Answers> {
        self.given.as_ref().filter(|_| self.hash == hash)
    }
}

#[derive(Serialize, Clone, Default)]
pub struct Question {
    pub name: String,
    /// What the panel lists it under, in place of the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub ask: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    /// More than one can be picked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub several: bool,
    /// The choice that means none of the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub none: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasons: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downside: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// The old and new text, which go above the reasons.
    #[serde(skip)]
    pub versions: Option<String>,
    #[serde(skip)]
    pub why_not: Option<WhyNot>,
}

impl Question {
    pub fn new(name: impl Into<String>, ask: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ask: ask.into(),
            ..Self::default()
        }
    }

    pub fn asked_again(mut self, why: &str) -> Self {
        self.reasons = Some(paragraphs([
            why,
            self.reasons.as_deref().unwrap_or_default(),
        ]));
        self
    }
}

pub fn choices(choices: &[&str]) -> Option<Vec<String>> {
    Some(choices.iter().map(|&choice| choice.to_owned()).collect())
}

/// The questions without an answer that can be used.
pub fn still_open(questions: Vec<Question>, answers: &Answers, doubts: &Doubts) -> Vec<Question> {
    let open = |question: Question| {
        let Some(answer) = answers.get(&question.name) else {
            return Some(match doubts.get(question.name.as_str()) {
                Some(doubt) => question.asked_again(doubt),
                None => question,
            });
        };
        // a question with its own check takes words beside its choices
        let why = match (&question.why_not, &question.choices) {
            (Some(why_not), _) => why_not(answer),
            (None, Some(choices)) if !choices.contains(answer) => {
                Some(format!("\"{answer}\" isn't one of the choices."))
            }
            _ => None,
        };
        why.map(|why| question.asked_again(&why))
    };
    questions.into_iter().filter_map(open).collect()
}

/// A question for the number of one of these open ones, which are listed under it.
pub fn which_of(
    name: &str,
    kind: &'static str,
    open: impl IntoIterator<Item = (impl fmt::Display, impl fmt::Display)>,
) -> Question {
    let (mut numbers, mut listed) = (Vec::new(), Vec::new());
    for (number, title) in open {
        // the bullet keeps Markdown from renumbering them
        listed.push(format!("- {number}: {title}"));
        numbers.push(number.to_string());
    }
    let why_not = move |answer: &str| {
        let is_open = numbers.iter().any(|number| number == answer);
        (!is_open)
            .then(|| format!("\"{answer}\" isn't the number of an open {kind} of this project."))
    };
    Question {
        required: true,
        reasons: Some(listed.join("\n")),
        why_not: Some(Rc::new(why_not)),
        ..Question::new(name, format!("Which {kind}? Type its number."))
    }
}

pub fn answered<'a>(answers: &'a Answers, name: &str) -> &'a str {
    answers.get(name).map_or("", String::as_str)
}

// --- a line's flags ---

/// Each flag, with what its value looks like, or None when it takes none.
pub type Flags = &'static [(&'static str, Option<fn(&str) -> bool>)];

/// The flags a line had, each with the values it was given.
pub type Found<'a> = BTreeMap<&'static str, Vec<&'a str>>;

pub fn is_number(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

fn first_word(text: &str) -> &str {
    text.split(char::is_whitespace).next().unwrap_or_default()
}

/// The flags a line starts with, and the words after them exactly as typed.
pub fn read_flags(line: &str, flags: Flags) -> (Found<'_>, &str) {
    let mut found = Found::new();
    let mut rest = line;
    loop {
        rest = rest.trim_start();
        let word = first_word(rest);
        let Some(&(flag, takes)) = flags.iter().find(|(flag, _)| *flag == word) else {
            return (found, rest);
        };
        rest = &rest[word.len()..];
        let values = found.entry(flag).or_default();
        if let Some(looks_right) = takes {
            // a value has to look like one, or it's the first of the words
            let after = rest.trim_start();
            let value = first_word(after);
            if after.len() < rest.len() && looks_right(value) {
                values.push(value);
                rest = &after[value.len()..];
            }
        }
    }
}

/// The answers the flags give, and why one gives none.
pub fn settle(values: &[(&'static str, Vec<&str>)]) -> (Answers, Doubts) {
    let mut answers = Answers::new();
    let mut doubts = Doubts::new();
    for (name, given) in values {
        let mut different: Vec<&str> = Vec::new();
        for &value in given {
            if !different.contains(&value) {
                different.push(value);
            }
        }
        match different[..] {
            [] => {}
            [one] => {
                answers.insert((*name).to_owned(), one.to_owned());
            }
            _ => {
                doubts.insert(name, format!("You gave {}.", different.join(" and ")));
            }
        }
    }
    (answers, doubts)
}

// --- one round ---

/// What setup comes to in one round.
pub struct Setup {
    /// The command's own questions have an answer, so setup only asks again what it refused.
    pub is_begun: bool,
    pub questions: Vec<Question>,
    pub missing: String,
    pub saved: Vec<String>,
}

impl Default for Setup {
    /// A round that leaves setup alone.
    fn default() -> Self {
        Self {
            is_begun: true,
            questions: Vec::new(),
            missing: String::new(),
            saved: Vec::new(),
        }
    }
}

/// Digits as a number reads them.
pub fn number(digits: &str) -> &str {
    match digits.trim_start_matches('0') {
        "" => "0",
        number => number,
    }
}

/// What one round comes to.
pub struct Round {
    pub setup: Setup,
    pub title: String,
    pub questions: Vec<Question>,
    pub saved: Vec<String>,
    pub is_done: bool,
    pub needs_claude: bool,
    /// The rows the window draws, which only a typed line gets.
    pub window: Option<Value>,
    /// What else the answer says: text, epic, item, write, hash, agents and an agent's order.
    pub told: Map<String, Value>,
    /// What closing these questions leaves unsaved, when it isn't the command's usual.
    pub unsaved: Option<String>,
}

impl Round {
    /// A round that asks nothing and has nothing left to do.
    pub fn done() -> Self {
        Self {
            setup: Setup::default(),
            title: String::new(),
            questions: Vec::new(),
            saved: Vec::new(),
            is_done: true,
            needs_claude: false,
            window: None,
            told: Map::new(),
            unsaved: None,
        }
    }

    /// A round Claude goes on with.
    pub fn started(title: String) -> Self {
        Self {
            title,
            is_done: false,
            needs_claude: true,
            ..Self::done()
        }
    }

    /// End a started one.
    pub fn end(&mut self) {
        self.is_done = true;
        self.needs_claude = false;
    }

    pub fn end_with(&mut self, line: impl Into<String>) {
        self.saved.push(line.into());
        self.end();
    }

    /// Say where the run got to, clearing there or not. True means it ends here, for the clear.
    pub fn reach(&mut self, safe_point: SafePoint) -> bool {
        let clears = safe_point.clears;
        self.told.insert("safe_point".into(), json!(safe_point));
        if clears {
            self.end();
        }
        clears
    }

    /// Say what the builder is doing, for the line under the prompt. None says there's no builder to wait for.
    pub fn tell_doing(&mut self, doing: Option<Doing>) {
        let words = doing.map(|doing| doing.in_words());
        self.told.insert("doing".into(), json!(words));
    }

    /// What it saved goes above why it stopped, because you won't get to read it anywhere else.
    pub fn stopped_by(&self, why: Refusal) -> Refusal {
        why.after(&self.saved).ending_with(NOTHING_ELSE)
    }

    /// Ask what's still open, or save what the answers describe once nothing is.
    pub fn ask_or_save<T>(
        mut self,
        described: Result<T, Vec<Question>>,
        save: impl FnOnce(T, &mut Self) -> Outcome<()>,
    ) -> Outcome<Self> {
        match described {
            Ok(described) if self.setup.questions.is_empty() => save(described, &mut self)?,
            open => {
                self.questions = open.err().unwrap_or_default();
                self.is_done = false;
            }
        }
        Ok(self)
    }

    /// A round that only has this to say.
    pub fn saying(text: impl Into<String>) -> Self {
        let mut round = Self::done();
        round.told.insert("text".into(), text.into().into());
        round
    }
}

pub struct Command {
    /// The names of the command's own questions.
    pub names: &'static [&'static [&'static str]],
    /// Questions it numbers, as Draft 1, Draft 2 and so on.
    pub numbered: &'static [&'static str],
    /// Whether agents call it.
    pub takes_agents: bool,
    /// Whether a line can just pick something to start.
    pub takes_picks: bool,
    /// What wasn't saved, when something goes wrong.
    pub unsaved: fn(&str, Option<&Project>) -> &'static str,
    pub round: fn(&Here, Asked) -> Outcome<Round>,
}

/// One round of a command. It remembers nothing, so what was typed and every answer so far come in each time.
pub fn answer(outside: &Outside, command: &Command, call: &str, input: impl Read) -> Value {
    let calls = &CALLS[..CALLS.len() - usize::from(!command.takes_agents)];
    if !calls.contains(&call) {
        return usage("calls", calls);
    }
    let request = serde_json::from_reader(input).and_then(from_object::<Request>);
    let request = match request {
        Ok(request) => request,
        Err(error) => {
            let hint = "send them as one line of JSON on standard input; nothing was saved";
            return Refusal::new("bad-answers", error.to_string(), hint).to_json();
        }
    };
    let mut unsaved = (command.unsaved)(&request.typed, None);
    let is_only_a_pick = command.takes_picks
        && request.drafts.is_none()
        && request.spike.is_none()
        && request.answers.as_ref().is_none_or(Map::is_empty);
    match round(outside, command, call, request, &mut unsaved) {
        Ok(round) => shaped(call, round, unsaved),
        Err(mut refusal) => {
            // a line nobody can read has nothing to save, and neither does a bare pick. A branch that
            // uncommitted changes stopped may come after things were saved, and a design that couldn't
            // be shown is saved already.
            let saved_or_not = ["unreadable", "uncommitted", "design", "window"];
            let takes_an_ending = !refusal.is_complete
                && (refusal.ending.is_some()
                    || !saved_or_not.contains(&refusal.reason) && !is_only_a_pick);
            if takes_an_ending {
                let ending = refusal.ending.as_deref().unwrap_or(unsaved);
                // the ending carries the hint's sentence on, so its full stop goes
                refusal.hint = format!("{}; {ending}", refusal.hint.trim_end_matches('.'));
            }
            refusal.to_json()
        }
    }
}

fn round(
    outside: &Outside,
    command: &Command,
    call: &str,
    request: Request,
    unsaved: &mut &'static str,
) -> Outcome<Round> {
    let given = request
        .answers
        .map(|answers| read_answers(answers, command));
    let given = given.transpose()?;
    let here = Here::new(outside, call == "line")?;
    let project = here.look()?;
    *unsaved = (command.unsaved)(&request.typed, Some(&project));
    let asked = Asked {
        typed: request.typed,
        given,
        project,
        text: request.text,
        drafts: request.drafts,
        spike: request.spike,
        hash: request.hash,
        is_busy: request.is_busy,
        is_pick: call == "line" || request.is_first,
        is_line: call == "line",
        agent: (call == "agent").then_some((request.role, request.result)),
        follow: request.follow,
        waits: ["box", "print"].contains(&call),
        session: request.session,
        agents_working: request.agents_working,
    };
    (command.round)(&here, asked)
}

const RECOMMENDED: &str = " (recommended)";

fn unmarked(text: &str) -> &str {
    let text = text.trim();
    text.strip_suffix(RECOMMENDED).unwrap_or(text)
}

const OPTIONAL: [&str; 3] = ["Description", "New purpose", "New value"];
const AS_TYPED: [&str; 7] = [
    "Description",
    "New purpose",
    "New value",
    "Title",
    "New title",
    "Item",
    "Change",
];

/// The answers given so far, without the blank ones that aren't answers.
fn read_answers(answers: Map<String, Value>, command: &Command) -> Outcome<Answers> {
    let mut given = Answers::new();
    let mut parts: Vec<String> = Vec::new();
    for (name, answer) in answers {
        let part = part_of(&name);
        let is_numbered = name
            .split_once(' ')
            .is_some_and(|(kind, at)| command.numbered.contains(&kind) && is_number(at));
        let is_own = is_numbered
            || command
                .names
                .iter()
                .any(|some| some.contains(&name.as_str()));
        if part.is_none() && !is_own && !SETUP_NAMES.contains(&name.as_str()) {
            let detail = format!("\"{name}\" isn't one of the questions");
            let hint = "give each answer under its question's name, then try again";
            return Err(Refusal::new("bad-answers", detail, hint));
        }
        let Value::String(answer) = answer else {
            let detail = format!("the answer to \"{name}\" isn't text");
            let hint = "give it as text, then try again";
            return Err(Refusal::new("bad-answers", detail, hint));
        };
        if answer.trim().is_empty() && !OPTIONAL.contains(&name.as_str()) {
            continue;
        }
        if let Some((part, of)) = part {
            parts.resize(parts.len().max(of), String::new());
            if let Some(slot) = part.checked_sub(1).and_then(|at| parts.get_mut(at)) {
                *slot = answer;
            }
            continue;
        }
        let answer = if name == "Reviewers" {
            join_parts(&[answer])
        } else if AS_TYPED.contains(&name.as_str()) || name.starts_with("Criterion ") {
            answer
        } else {
            unmarked(&answer).to_owned()
        };
        given.insert(name, answer);
    }
    // the parts count only when all are there
    if !parts.is_empty() && parts.iter().all(|part| !part.is_empty()) {
        given.insert("Reviewers".into(), join_parts(&parts));
    }
    Ok(given)
}

/// A header in the question box stops at 12 characters, and it carries the count so a missing part shows.
fn part_name(name: &str, part: usize, of: usize) -> String {
    let word = name.split(' ').next().unwrap_or_default();
    format!("{word:.8} {part}/{of}")
}

/// Which part of how many this is, for the one question long enough to have parts.
fn part_of(name: &str) -> Option<(usize, usize)> {
    let (part, of) = name.strip_prefix("Reviewer ")?.split_once('/')?;
    let digit = |text: &str| text.parse().ok().filter(|_| text.len() == 1 && text != "+");
    Some((digit(part)?, digit(of)?))
}

/// The question box joins picks with commas, and some choices hold commas too: one ends a pick only before another choice's name.
fn picks(part: &str) -> Vec<&str> {
    let starts_a_choice = |rest: &str| {
        let rest = rest.trim_start();
        let reviewers = Reviewer::OUTSIDE.iter().map(|one| one.name());
        reviewers.chain([ALONE]).any(|name| {
            rest.strip_prefix(name).is_some_and(|after| {
                let next = after.trim_start();
                after.starts_with(" - ") || next.is_empty() || next.starts_with(['(', ',', ';'])
            })
        })
    };
    let mut picks = Vec::new();
    let mut start = 0;
    for (at, c) in part.char_indices() {
        if c == ';' || (c == ',' && starts_a_choice(&part[at + 1..])) {
            picks.push(&part[start..at]);
            start = at + 1;
        }
    }
    picks.push(&part[start..]);
    let picks = picks.into_iter().map(unmarked);
    picks.filter(|pick| !pick.is_empty()).collect()
}

/// One answer from the parts of a question, joined as the panel joins picks. None in one part doesn't cancel picks in another.
fn join_parts(parts: &[String]) -> String {
    // the box wraps a pick with commas in quotes, and no choice has any of its own, so they all go
    let parts: Vec<String> = parts.iter().map(|part| part.replace('"', "")).collect();
    let picked: Vec<&str> = parts
        .iter()
        .map(|part| picks(part))
        .filter(|some| some.len() > 1 || some.first() != Some(&ALONE))
        .flatten()
        .collect();
    if picked.is_empty() {
        ALONE.to_owned()
    } else {
        picked.join("; ")
    }
}

// --- what goes out ---

/// The choices as they're shown, with the recommended ones marked.
fn marked(question: &Question) -> Vec<String> {
    let choices = question.choices.as_deref().unwrap_or_default();
    let mark = |(at, choice): (usize, &String)| {
        let is_recommended = match &question.recommended {
            Some(recommended) => recommended.contains(choice),
            None => at == 0 && !question.several,
        };
        let mark = if is_recommended { RECOMMENDED } else { "" };
        format!("{choice}{mark}")
    };
    choices.iter().enumerate().map(mark).collect()
}

fn why(question: &Question) -> String {
    let downside = question
        .downside
        .as_ref()
        .map(|downside| format!("Downside: {downside}"));
    paragraphs([
        question.reasons.as_deref().unwrap_or_default(),
        &downside.unwrap_or_default(),
    ])
}

/// The panel and the question box show only the reasons above the choices, so the old and new text goes in with them.
fn with_versions(mut question: Question) -> Question {
    if let Some(versions) = question.versions.take() {
        let reasons = question.reasons.take().unwrap_or_default();
        question.reasons = Some(paragraphs([versions, reasons]));
    }
    question
}

/// One question in full.
fn printed(question: &Question) -> String {
    let is_optional = question.choices.is_none() && !question.required;
    let empty = if is_optional {
        " You can leave this one empty."
    } else {
        ""
    };
    let several = if question.several {
        " You can pick more than one."
    } else {
        ""
    };
    let ask = format!("{}: {}{several}{empty}", question.name, question.ask);
    let listed = marked(question)
        .iter()
        .map(|choice| format!("- {choice}"))
        .collect::<Vec<_>>()
        .join("\n");
    let versions = question.versions.clone().unwrap_or_default();
    paragraphs([ask, versions, listed, why(question)])
}

pub(crate) const MOST: usize = 4; // options in one question, and questions in one AskUserQuestion call

/// One question for the question box, in parts when its list is too long.
fn boxed(question: &Question) -> Vec<Value> {
    let labels = marked(question);
    let mut lists = Vec::new();
    if labels.len() <= MOST {
        lists.push(labels);
    } else {
        // every part ends with the choice that means none
        let none = question.none.unwrap_or_default();
        let choices = question.choices.as_deref().unwrap_or_default();
        let others: Vec<&String> = labels
            .iter()
            .zip(choices)
            .filter(|(_, choice)| *choice != none)
            .map(|(label, _)| label)
            .collect();
        for some in others.chunks(MOST - 1) {
            let mut list: Vec<String> = some.iter().map(|&label| label.clone()).collect();
            list.push(none.to_owned());
            lists.push(list);
        }
    }
    let of = lists.len();
    let part = |(at, list): (usize, Vec<String>)| {
        let (ask, header) = if of > 1 {
            let at = at + 1;
            let ask = format!("{} ({at} of {of})", question.ask);
            (ask, part_name(&question.name, at, of))
        } else {
            (question.ask.clone(), question.name.clone())
        };
        let options: Vec<Value> = list
            .iter()
            .map(|label| json!({"label": label, "description": ""}))
            .collect();
        json!({
            "question": paragraphs([ask, why(question)]),
            "header": header,
            "multiSelect": question.several,
            "options": options,
        })
    };
    lists.into_iter().enumerate().map(part).collect()
}

/// The questions with choices, gathered into as few calls of the question box as they fit.
fn box_calls(asks: &[Question]) -> Vec<Value> {
    let mut calls: Vec<Vec<Value>> = Vec::new();
    for parts in asks.iter().filter(|q| q.choices.is_some()).map(boxed) {
        match calls.last_mut() {
            Some(call) if call.len() + parts.len() <= MOST => call.extend(parts),
            _ => calls.push(parts),
        }
    }
    calls
        .into_iter()
        .map(|questions| json!({"questions": questions}))
        .collect()
}

/// Names everything that was shown, so an answer only counts for that. The panel does the same sum
/// in sealOf to know the program's questions, so change them together.
pub fn hash_of(shown: &Value) -> String {
    // FNV-1a over UTF-16, because that's what JavaScript counts in
    let sum = shown
        .to_string()
        .encode_utf16()
        .fold(0x811c_9dc5_u32, |sum, unit| {
            (sum ^ u32::from(unit)).wrapping_mul(0x0100_0193)
        });
    format!("{sum:08x}")
}

/// Setup comes first, and once the command's own questions are under way they're asked together.
fn asks(round: &Round) -> (&str, Vec<Question>) {
    let setup = &round.setup;
    if !setup.questions.is_empty() && !setup.is_begun {
        return ("Set up this project", setup.questions.clone());
    }
    let all = setup.questions.iter().chain(&round.questions);
    (&round.title, all.cloned().collect())
}

/// What each call gives back.
fn shaped(call: &str, round: Round, unsaved: &str) -> Value {
    let (title, asks) = asks(&round);
    let title = title.to_owned();
    let unsaved = round.unsaved.as_deref().unwrap_or(unsaved);
    let mut out = round.told;
    let text = out
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let missing = round.setup.missing;
    let saved: Vec<String> = round.setup.saved.into_iter().chain(round.saved).collect();
    out.insert("ok".into(), true.into());
    out.insert("saved".into(), saved.join("\n").into());
    // an agent gets its order and no more
    if call == "agent" {
        return Value::Object(out);
    }
    out.insert("missing".into(), missing.clone().into());
    if round.is_done {
        out.insert("done".into(), true.into());
    }
    match call {
        "panel" => {
            // closing the panel would lose drafted text too, so it has to hear of it
            let drafted = asks.iter().any(|question| question.versions.is_some());
            let shown: Vec<Question> = asks.into_iter().map(with_versions).collect();
            let ask = (!shown.is_empty()).then(|| {
                // Claude can't make one up, so this is how the panel knows the program asked
                let named: Vec<_> = shown.iter().map(|q| [&q.name, &q.ask]).collect();
                let seal = hash_of(&json!(named));
                let mut ask =
                    json!({"title": title, "questions": shown, "unsaved": unsaved, "seal": seal});
                if drafted {
                    ask["drafted"] = true.into();
                }
                ask
            });
            out.insert("ask".into(), json!(ask));
            out.insert("unsaved".into(), unsaved.into());
        }
        "box" => {
            let written = asks.iter().filter(|q| q.choices.is_none()).map(printed);
            let text = paragraphs([text].into_iter().chain(written));
            let shown: Vec<Question> = asks.into_iter().map(with_versions).collect();
            out.insert("calls".into(), box_calls(&shown).into());
            out.insert("text".into(), text.into());
        }
        "print" => {
            out.remove("missing");
            let all = round.setup.questions.iter().chain(&round.questions);
            let text = paragraphs([missing, text].into_iter().chain(all.map(printed)));
            out.insert("text".into(), text.into());
        }
        _ => {
            // a release on its way isn't done, and nobody has anything to answer
            if !round.is_done && (!out.contains_key("follow") || !asks.is_empty()) {
                let needs = if round.needs_claude {
                    "claude"
                } else {
                    "questions"
                };
                out.insert("needs".into(), needs.into());
                out.insert("title".into(), title.into());
                out.insert("unsaved".into(), unsaved.into());
            }
            if let Some(Value::Object(rows)) = round.window {
                out.extend(rows);
            }
        }
    }
    Value::Object(out)
}
