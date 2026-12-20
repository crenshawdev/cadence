// kinds.rs - what each type of record is: its name, its ID, its fields and what it points to; a new type is added here
use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::Refusal;
use crate::records::MAX_NUMBER;
use crate::store::Ctx;
use crate::{document, release, review, risk, snapshot, sprint, story};

/// How an ID of a type is written: the prefix, the least digits, the first number and an example, and which field of a record holds it.
pub struct IdForm {
    pub prefix: &'static str,
    pub digits: usize,
    pub first: i64,
    pub example: &'static str,
    pub field: &'static str,
    /// A plain JSON number, not text with a prefix.
    pub bare: bool,
    /// The program gives out new numbers; for a type that doesn't, a record is always sent with its number.
    pub given: bool,
    /// A name that follows the rule of a version git takes as a tag, not a number; the program never gives one out.
    pub named: bool,
}

/// An ID written as text, such as ST-1, in the field `id`, with new ones given out.
const fn text_id(prefix: &'static str, digits: usize, first: i64, example: &'static str) -> IdForm {
    IdForm { prefix, digits, first, example, field: "id", bare: false, given: true, named: false }
}

/// An ID that is a plain number, held in `field`.
const fn number_id(field: &'static str, given: bool) -> IdForm {
    IdForm { prefix: "", digits: 1, first: 1, example: "1", field, bare: true, given, named: false }
}

/// An ID that is a name, held in `field`; a record is always sent with its name.
const fn name_id(field: &'static str, example: &'static str) -> IdForm {
    IdForm { prefix: "", digits: 1, first: 0, example, field, bare: false, given: false, named: true }
}

/// An ID that is the ID of the record of another type, held in `field`: `form` is that type's, and a record is always sent with it.
const fn known_by(field: &'static str, form: IdForm) -> IdForm {
    IdForm { field, given: false, ..form }
}

/// The table that holds the rows of a type.
pub struct Table {
    pub name: &'static str,
    /// The column that holds a record's number or name.
    pub key: &'static str,
    /// Types that share the table are told apart by its column `kind`, which holds the type's name.
    pub shared: bool,
    /// For a type whose record may have several rows, one for each try: the column that is 1 once a try is over, so the one that is still 0 is the open try.
    pub tries: Option<&'static str>,
    /// Every save is a new row and no saved row is changed, so each record may have many; a read gives the one saved last.
    pub append: bool,
}

/// A table of a type's own, with its records' numbers in the column `number`.
const fn own(name: &'static str) -> Option<Table> {
    Some(Table { name, key: "number", shared: false, tries: None, append: false })
}

/// A table of a type's own, with its records' names in the column `key`.
const fn keyed(name: &'static str, key: &'static str) -> Option<Table> {
    Some(Table { name, key, shared: false, tries: None, append: false })
}

/// The table `document`, shared by the types that are a name and some text.
const fn document() -> Option<Table> {
    Some(Table { name: "document", key: "name", shared: true, tries: None, append: false })
}

/// The table that holds a list of links in order: one row for each entry, `owner` being the record and `target` the one it names.
pub struct LinkTable {
    pub table: &'static str,
    pub owner: &'static str,
    pub target: &'static str,
}

pub enum Rule {
    Text,
    /// Text that passes the check; the second says what a value that doesn't must be.
    Checked(fn(&Value) -> bool, &'static str),
    /// True or false, kept as 0 or 1.
    Flag,
    /// A whole number from 1, kept as a number.
    Whole,
    OneOf(&'static [&'static str]),
    /// A list whose every entry passes the check; the text says what a failing entry must be.
    ListOf(fn(&Value) -> bool, &'static str),
    /// Points to one record of this type, or is empty.
    Link(&'static str),
    /// A list of links to records of this type: no entry twice, kept in order in a table of its own.
    Links(&'static str, LinkTable),
    /// A JSON value the check accepts, or says what is wrong with. Kept whole in its column, or by the type's own code when there is none.
    /// The check also says where the value names another record, as a JSON pointer and the type: those are checked as any link is.
    Doc(fn(&Value) -> Result<Places, String>),
    /// The whole order of records of these types, kept in a table of its own.
    Order(&'static [&'static str]),
    /// Changes to that order, made to it as it stands when they are saved.
    Moves(&'static [&'static str]),
}

pub struct Field {
    pub name: &'static str,
    /// The column that holds it; none for a field that is kept in a table of its own or by the type's own code.
    pub column: &'static str,
    pub rule: Rule,
}

/// Where a JSON value names another record: a JSON pointer and the type.
pub type Places = Vec<(String, &'static str)>;
type Keep = fn(&Ctx) -> Result<(), Refusal>;
type Fill = fn(&Connection, i64, &mut Map<String, Value>) -> Result<(), Refusal>;
type Past = fn(&Connection, i64) -> Result<Value, Refusal>;

/// What a type needs beyond plain columns, each step run by the one save and the one read.
pub struct Hooks {
    /// After every row and every list is written, before any `keep`: refuses a save the lists make wrong.
    pub check: Option<Keep>,
    /// After every row and every list is written: writes what the type keeps in tables of its own.
    pub keep: Option<Keep>,
    /// Puts the fields the type keeps in tables of its own into a record being read; the row is the record's.
    pub read: Option<Fill>,
    /// What the type keeps of its past, for a read that asks for it.
    pub history: Option<Past>,
}

const NO_HOOKS: Hooks = Hooks { check: None, keep: None, read: None, history: None };

/// Whether a settled record's field may change from the saved value to the sent one.
pub type Change = fn(saved: &Value, sent: &Value) -> bool;

/// A field a settled record still takes, and when it holds a document the rule of what may change in it.
pub struct Open {
    pub name: &'static str,
    /// The rule and, in words, what it lets through; none when the field may be replaced whole.
    pub only: Option<(Change, &'static str)>,
}

/// When a saved record of a type is settled, and the fields a save may still send it then; any other field is refused as a change of history.
pub struct Settled {
    /// A field and the words it holds once the record is settled; none for a type settled as soon as it is saved.
    pub when: Option<(&'static str, &'static [&'static str])>,
    pub open: &'static [Open],
}

pub struct Kind {
    pub name: &'static str,
    /// How a refusal says it: "an epic".
    pub a: &'static str,
    /// The table that holds its rows; none for a type kept in the tables of its fields, as the backlog's order is.
    pub table: Option<Table>,
    /// None for a type that has one record and no ID.
    pub id: Option<IdForm>,
    /// A record of this type is of the record of that type with the same number, which has to be saved or sent with it.
    pub of: Option<&'static str>,
    /// A record of this type sent with no ID goes to the bottom of the backlog, and the backlog's order can hold records of this type.
    pub joins_backlog: bool,
    /// None for a type whose saved records may always change.
    pub settled: Option<Settled>,
    pub fields: &'static [Field],
    pub hooks: Hooks,
}

const fn field(name: &'static str, column: &'static str, rule: Rule) -> Field {
    Field { name, column, rule }
}

const REQUIREMENTS: Rule = Rule::ListOf(is_requirement, "must be a requirement ID like STORE-01 or #41 in a list");
const DECISIONS: Rule = Rule::ListOf(is_decision, "must be a list of decisions, each holding exactly id, title, kind and text as text");
const TEXTS: Rule = Rule::ListOf(Value::is_string, "must be a list of text");

const STORY_BUILDS_ON: Rule = Rule::Links("story", LinkTable { table: "story_need", owner: "story_id", target: "needs_story_id" });
const SPRINT_STORIES: Rule = Rule::Links("story", LinkTable { table: "sprint_story", owner: "sprint_id", target: "story_id" });
const COMMIT_OR_EMPTY: Rule = Rule::Checked(is_commit_or_empty, "must be a full commit ID (40 or 64 hex characters), or empty");
const FILES: Rule = Rule::ListOf(is_repo_path, "must be a list of repository-relative paths");

/// The severities a finding may be raised at, and a survivor of a review holds; the one list of them.
pub const SEVERITIES: [&str; 4] = ["blocker", "high", "medium", "low"];

/// What a review and a risk check each say they belong to: a sprint, a story of it, or a task's note, and the nested repository it was run in.
const OWNER_SPRINT: Field = field("sprint", "sprint_id", Rule::Link("sprint"));
const OWNER_STORY: Field = field("story", "story_id", Rule::Link("story"));
const OWNER_TASK: Field = field("task", "document_id", Rule::Link("task-note"));
const REPO_OR_EMPTY: Field = field("repo", "repo", Rule::Checked(is_repo_dir_or_empty, "must be a nested repository's directory, or empty"));
/// The range a review or a risk check judged: both ends as the caller typed them, and as full commit IDs.
const BASE: Field = field("base", "base", Rule::Text);
const HEAD: Field = field("head", "head", Rule::Text);
const BASE_ID: Field = field("base_id", "base_id", COMMIT_OR_EMPTY);
const HEAD_ID: Field = field("head_id", "head_id", COMMIT_OR_EMPTY);

/// What a task, a spike and a debugging session each keep: the files of the folder they have today.
const NOTE: &[Field] = &[field("files", "body", Rule::Doc(document::is_files))];
/// What a project has one of: the text of a file, kept whole.
const WHOLE_TEXT: &[Field] = &[field("text", "body", Rule::Text)];

/// In the order they are written: a type comes after the ones it points to.
pub static KINDS: [Kind; 18] = [
    Kind {
        name: "epic",
        table: own("epic"),
        a: "an epic",
        id: Some(text_id("E-", 2, 0, "E-02")),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: &[
            field("name", "name", Rule::Text),
            field("outcome", "outcome", Rule::Text),
            field("status", "status", Rule::OneOf(&["open", "done"])),
            field("requirements", "requirements", REQUIREMENTS),
            field("spine_decisions", "decisions", DECISIONS),
            field("source", "source", Rule::Text),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "item",
        table: own("item"),
        a: "an item",
        id: Some(text_id("BL-", 1, 1, "BL-1")),
        of: None,
        joins_backlog: true,
        settled: None,
        fields: &[
            field("name", "name", Rule::Text),
            field("epic", "epic_id", Rule::Link("epic")),
            field("done_when", "done_when", TEXTS),
            field("outcome", "outcome", Rule::Text),
            field("requirements", "requirements", REQUIREMENTS),
            field("spine_decisions", "decisions", DECISIONS),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "story",
        table: own("story"),
        a: "a story",
        id: Some(text_id("ST-", 1, 1, "ST-1")),
        of: None,
        joins_backlog: true,
        settled: None,
        fields: &[
            field("delivers", "delivers", Rule::Text),
            field("acceptance", "", Rule::Doc(is_texts)),
            field("files", "files", FILES),
            field("builds_on", "", STORY_BUILDS_ON),
            field("epic", "epic_id", Rule::Link("epic")),
            field("size", "size", Rule::OneOf(&["", "S", "M", "L"])),
            field("item", "item_id", Rule::Link("item")),
            field("plan", "plan", Rule::Text),
            field("planned", "planned", Rule::Flag),
            field("status", "status", Rule::OneOf(&["backlog", "ready", "in-progress", "review", "done"])),
            field("held", "held", Rule::Text),
            field("requirements", "requirements", REQUIREMENTS),
            // read from the story's tries at a build, so none of them is a column of the story
            field("range", "", Rule::Doc(is_ranges)),
            field("no_commit", "", Rule::Flag),
            field("result", "", Rule::Text),
            field("went_back", "", Rule::Doc(is_went_back)),
        ],
        hooks: Hooks { check: None, keep: Some(story::keep), read: Some(story::read), history: Some(story::history) },
    },
    Kind {
        name: "sprint",
        table: own("sprint"),
        a: "a sprint",
        id: Some(number_id("number", true)),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: &[
            field("epic", "epic_id", Rule::Link("epic")),
            field("stories", "", SPRINT_STORIES),
            field("status", "status", Rule::OneOf(&["planned", "building", "in-review", "closed"])),
            field("review", "review", Rule::OneOf(&["", "accepted", "sent-back"])),
            field("branch", "branch", Rule::Text),
            field("done_when", "done_when", Rule::Doc(is_done_when)),
        ],
        hooks: Hooks { check: Some(sprint::check), ..NO_HOOKS },
    },
    Kind {
        name: "retro",
        table: own("retro"),
        a: "a retrospective",
        id: Some(number_id("sprint", false)),
        of: Some("sprint"),
        joins_backlog: false,
        settled: None,
        fields: &[
            field("evidence", "evidence", Rule::Doc(is_object)),
            field("went_well", "went_well", TEXTS),
            field("do_better", "do_better", TEXTS),
            field("change_next", "change_next", Rule::Doc(is_change_next)),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "backlog",
        table: None,
        a: "the backlog",
        id: None,
        of: None,
        joins_backlog: false,
        settled: None,
        fields: &[field("order", "", Rule::Order(&["item", "story"])), field("moves", "", Rule::Moves(&["item", "story"]))],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "task-note",
        table: document(),
        a: "a task note",
        id: Some(name_id("name", "E-01-1")),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: NOTE,
        hooks: NO_HOOKS,
    },
    Kind {
        name: "spike-note",
        table: document(),
        a: "a spike note",
        id: Some(name_id("name", "auth-spike")),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: NOTE,
        hooks: NO_HOOKS,
    },
    Kind {
        name: "debug-note",
        table: document(),
        a: "a debug note",
        id: Some(name_id("name", "login-bug")),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: NOTE,
        hooks: NO_HOOKS,
    },
    Kind {
        name: "rules",
        table: document(),
        a: "the standing rules",
        id: None,
        of: None,
        joins_backlog: false,
        settled: None,
        fields: &[field("rules", "body", Rule::Doc(document::is_rules))],
        hooks: NO_HOOKS,
    },
    Kind { name: "requirements", table: document(), a: "the requirements", id: None, of: None, joins_backlog: false, settled: None, fields: WHOLE_TEXT, hooks: NO_HOOKS },
    Kind { name: "project-note", table: document(), a: "the project note", id: None, of: None, joins_backlog: false, settled: None, fields: WHOLE_TEXT, hooks: NO_HOOKS },
    Kind {
        name: "release",
        table: keyed("release", "version"),
        a: "a release",
        id: Some(name_id("version", "7.0.0")),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: &[
            field("title", "title", Rule::Checked(is_one_line, "must be one line of text")),
            field("cut_at", "cut_at", Rule::Checked(is_object_id, "must be a full commit ID (40 or 64 hex characters)")),
            field("epics", "epics", Rule::Doc(release::is_epics)),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "landing",
        table: Some(Table { name: "landing", key: "number", shared: false, tries: Some("dropped"), append: false }),
        a: "a landing",
        id: Some(number_id("sprint", false)),
        of: Some("sprint"),
        joins_backlog: false,
        settled: None,
        fields: &[
            field("release_branch", "release_branch", Rule::Text),
            field("landing_branch", "landing_branch", Rule::Text),
            field("landing_base", "landing_base", COMMIT_OR_EMPTY),
            field("sprint_branch", "sprint_branch", Rule::Text),
            field("sprint_tip", "sprint_tip", Rule::Checked(is_object_id, "must be a full commit ID (40 or 64 hex characters)")),
            field("going_back", "going_back", Rule::Doc(release::is_going_back)),
            field("accepted", "accepted", Rule::Doc(release::is_accepted)),
            field("picked_tip", "picked_tip", COMMIT_OR_EMPTY),
            field("passed", "passed", COMMIT_OR_EMPTY),
            field("failure", "failure", Rule::OneOf(&["", "suite-failed", "suite-killed"])),
            field("not_moved", "not_moved", Rule::Doc(release::is_not_moved)),
            // what the test command printed, kept with the try it belongs to
            field("output", "output", Rule::Text),
            field("dropped", "dropped", Rule::Flag),
        ],
        hooks: Hooks { check: Some(release::check_landing), history: Some(release::history), ..NO_HOOKS },
    },
    Kind {
        name: "answer",
        table: keyed("finding_answer", "fingerprint"),
        a: "an answer",
        id: Some(name_id("fingerprint", "3f9a0c1b2d4e5f60")),
        of: None,
        joins_backlog: false,
        settled: None,
        fields: &[
            field("answer", "answer", Rule::OneOf(&["declined", "filed"])),
            field("provider", "provider", Rule::Text),
            field("tracker", "tracker", Rule::Text),
            field("title", "title", Rule::Checked(is_one_line, "must be one line of text")),
            field("date", "date", Rule::Checked(is_one_line, "must be one line of text")),
            // an issue nobody could confirm was made
            field("unconfirmed", "unconfirmed", Rule::Flag),
        ],
        hooks: NO_HOOKS,
    },
    Kind {
        name: "review",
        table: own("review"),
        a: "a review",
        id: Some(number_id("number", true)),
        of: None,
        joins_backlog: false,
        // the rulings and the write-up come after a review is saved; once it passed, was fixed or was overridden only a later check's mark may be added to the report
        settled: Some(Settled { when: Some(("outcome", &["passed", "fixed", "overridden"])), open: &[Open { name: "report", only: Some((review::report_only_gains_a_recheck, "a report may only gain a recheck on a survivor that has none")) }] }),
        fields: &[
            OWNER_SPRINT,
            OWNER_STORY,
            OWNER_TASK,
            REPO_OR_EMPTY,
            field("trigger", "trigger", Rule::Checked(is_one_line, "must be one line of text")),
            field("discriminator", "discriminator", Rule::Checked(is_one_line, "must be one line of text")),
            field("round", "round", Rule::Whole),
            // a fix gets one second review; true on the first once it has been used
            field("rearmed", "rearmed", Rule::Flag),
            BASE,
            HEAD,
            BASE_ID,
            HEAD_ID,
            field("voices", "voices", Rule::Doc(review::is_voices)),
            field("citations", "citations", Rule::Doc(review::is_citations)),
            field("entries", "entries", Rule::Doc(review::is_entries)),
            field("report", "report", Rule::Doc(review::is_report)),
            field("outcome", "outcome", Rule::OneOf(&["", "advisory", "passed", "fixed", "overridden"])),
            field("outcome_note", "outcome_note", Rule::Text),
            field("authorization", "authorization", Rule::Text),
            field("at", "at", Rule::Text),
        ],
        hooks: Hooks { check: Some(review::check), ..NO_HOOKS },
    },
    Kind {
        name: "risk-check",
        table: own("risk_check"),
        a: "a risk check",
        id: Some(number_id("number", true)),
        of: None,
        joins_backlog: false,
        // a check is history as soon as it is saved: none of its fields changes, and another check is a new record
        settled: Some(Settled { when: None, open: &[] }),
        fields: &[
            OWNER_SPRINT,
            OWNER_STORY,
            OWNER_TASK,
            REPO_OR_EMPTY,
            field("at", "at", Rule::Checked(is_one_line, "must be one line of text")),
            BASE,
            HEAD,
            BASE_ID,
            HEAD_ID,
            // `failed` when the diff couldn't be read, `skipped` for a build with no commits
            field("result", "result", Rule::OneOf(&["checked", "failed", "skipped"])),
            field("categories", "categories", TEXTS),
            field("matches", "matches", TEXTS),
            field("inconclusive", "inconclusive", Rule::Flag),
            field("empty", "empty", Rule::Flag),
            field("detail", "detail", Rule::Text),
        ],
        hooks: Hooks { check: Some(risk::check), ..NO_HOOKS },
    },
    Kind {
        name: "snapshot",
        table: Some(Table { name: "snapshot", key: "number", shared: false, tries: None, append: true }),
        a: "a snapshot",
        // known by the story it was taken for, kept in the column `number` as a landing keeps its sprint's
        id: Some(known_by("story", text_id("ST-", 1, 1, "ST-1"))),
        of: Some("story"),
        joins_backlog: false,
        settled: None,
        fields: &[field("try", "attempt", Rule::Whole), field("paths", "paths", Rule::Doc(snapshot::is_paths))],
        hooks: Hooks { keep: Some(snapshot::keep), history: Some(snapshot::history), ..NO_HOOKS },
    },
];

pub fn kind(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

impl Kind {
    pub fn table(&self) -> &Table {
        self.table.as_ref().expect("a type kept in a table")
    }

    /// What narrows its table to this type's rows: types that share a table are told apart by `kind`.
    pub fn mine(&self) -> String {
        if self.table().shared { format!(" AND kind = '{}'", self.name) } else { String::new() }
    }
}

/// A requirement ID as the scripts spell one: PREFIX-N with a prefix of 2 to 8 capitals and digits holding a capital, or #N.
pub fn is_requirement(v: &Value) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some(id) = v.as_str() else {
        return false;
    };
    if let Some(n) = id.strip_prefix('#') {
        return digits(n);
    }
    let Some((prefix, n)) = id.split_once('-') else {
        return false;
    };
    (2..=8).contains(&prefix.len())
        && prefix.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && prefix.bytes().any(|b| b.is_ascii_uppercase())
        && digits(n)
}

fn is_decision(v: &Value) -> bool {
    const FIELDS: [&str; 4] = ["id", "title", "kind", "text"];
    v.as_object().is_some_and(|d| d.len() == FIELDS.len() && FIELDS.iter().all(|k| d.get(*k).is_some_and(Value::is_string)))
}

/// One line of text: not empty, and holding no line break.
fn is_one_line(v: &Value) -> bool {
    v.as_str().is_some_and(|text| !text.is_empty() && !text.contains(['\r', '\n']))
}

/// A path a record names is inside the repository: not rooted, no `..` step, no control character.
pub fn is_repo_path(v: &Value) -> bool {
    let Some(p) = v.as_str() else {
        return false;
    };
    let drive = p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_alphabetic();
    let rooted = p.starts_with(['/', '\\']) || drive;
    !p.is_empty() && !rooted && !p.chars().any(|c| c < ' ') && !p.split(['/', '\\']).any(|s| s == "..")
}

fn is_texts(v: &Value) -> Result<Places, String> {
    match v.as_array() {
        Some(entries) if entries.iter().all(Value::is_string) => Ok(Vec::new()),
        _ => Err("must be a list of text".to_string()),
    }
}

fn is_object(v: &Value) -> Result<Places, String> {
    if v.is_object() { Ok(Vec::new()) } else { Err("must be a JSON object".to_string()) }
}

/// A sprint's `done_when`: one {item, lines} for each item, no item twice, the lines as text.
fn is_done_when(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {item, lines}, an item ID like BL-1 and its lines as text";
    let entries = v.as_array().ok_or(shape)?;
    let mut places = Vec::new();
    for (at, e) in entries.iter().enumerate() {
        let lines = e.get("lines").and_then(Value::as_array);
        if e.as_object().is_none_or(|o| o.len() != 2 || !o.contains_key("item")) || !lines.is_some_and(|l| l.iter().all(Value::is_string)) {
            return Err(shape.to_string());
        }
        places.push((format!("/{at}/item"), "item"));
    }
    let items: Vec<&Value> = entries.iter().map(|e| &e["item"]).collect();
    if items.iter().enumerate().any(|(at, i)| items[..at].contains(i)) {
        return Err("names an item twice".to_string());
    }
    Ok(places)
}

/// A whole number from 1, as a position, a line or a count is.
pub fn is_whole(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| (1..=MAX_NUMBER as u64).contains(&n))
}

/// The position of a lesson in a retrospective: a whole number from 1.
pub fn is_lesson(v: &Value) -> bool {
    is_whole(v)
}

/// A `repeats` link to a lesson of a sprint, `{sprint, lesson}`; the sprint is a link, which the type's rules check as any other.
pub fn is_repeats(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.len() == 2 && o.contains_key("sprint")) && v.get("lesson").is_some_and(is_lesson)
}

/// A retrospective's `change_next`: each entry a line of text, the item made from it, and at most a link to the lesson it repeats.
fn is_change_next(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {line, item}, a line of text and the item made from it, and at most the repeats link, {sprint, lesson}";
    let entries = v.as_array().ok_or(shape)?;
    let mut places = Vec::new();
    for (at, e) in entries.iter().enumerate() {
        let Some(entry) = e.as_object().filter(|o| o.contains_key("item") && o.keys().all(|k| ["line", "item", "repeats"].contains(&k.as_str()))) else {
            return Err(shape.to_string());
        };
        if entry.get("line").and_then(Value::as_str).is_none_or(|l| l.trim().is_empty()) {
            return Err(shape.to_string());
        }
        places.push((format!("/{at}/item"), "item"));
        if let Some(repeats) = entry.get("repeats") {
            if !is_repeats(repeats) {
                return Err(shape.to_string());
            }
            places.push((format!("/{at}/repeats/sprint"), "sprint"));
        }
    }
    Ok(places)
}

const OBJECT_ID_LENGTHS: [usize; 2] = [40, 64];

/// A full git object ID: 40 hex characters, or 64 under sha256.
pub fn is_object_id(v: &Value) -> bool {
    v.as_str().is_some_and(|id| OBJECT_ID_LENGTHS.contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A full commit ID, or nothing yet.
pub fn is_commit_or_empty(v: &Value) -> bool {
    v == "" || is_object_id(v)
}

/// The object holds all of these keys and no key besides them and the ones that may be left out.
pub fn exactly<'a>(v: &'a Value, keys: &[&str], optional: &[&str]) -> Option<&'a Map<String, Value>> {
    v.as_object().filter(|o| keys.iter().all(|k| o.contains_key(*k)) && o.keys().all(|k| keys.contains(&k.as_str()) || optional.contains(&k.as_str())))
}

/// A nested repository's directory, or empty for the project's own.
fn is_repo_dir_or_empty(v: &Value) -> bool {
    v == "" || is_repo_dir(v)
}

/// A nested repository's directory as a range names it: forward-slashed segments, none empty, `.` or `..`.
pub fn is_repo_dir(v: &Value) -> bool {
    v.as_str().is_some_and(|dir| dir.split('/').all(|s| !s.is_empty() && s != "." && s != ".."))
}

/// A story's list of commit ranges: each `{first, last}` of two full commit IDs, an open range (empty `last`) only at the list's end and one for each
/// repository at most, an open range perhaps holding a `token` of 16 hex characters, and a nested repository's entry also its `repo` directory.
fn is_ranges(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {first, last}, two commit IDs each, and a nested repository's entry also its repo directory";
    let ids = "must hold full commit IDs (40 or 64 hex characters), and only the ranges at its end may be open";
    let mut open: Vec<Option<&Value>> = Vec::new();
    for e in v.as_array().ok_or(shape)? {
        let Some(entry) = e.as_object() else {
            return Err(shape.to_string());
        };
        let (token, repo) = (entry.get("token"), entry.get("repo"));
        let wanted = 2 + usize::from(token.is_some()) + usize::from(repo.is_some());
        if entry.len() != wanted || !entry.contains_key("first") || !entry.contains_key("last") {
            return Err(shape.to_string());
        }
        if repo.is_some_and(|r| !is_repo_dir(r)) {
            return Err("must name a repository by its directory, forward-slashed with no empty, . or .. segment".to_string());
        }
        let (first, last) = (&entry["first"], &entry["last"]);
        let hex16 = |t: &Value| t.as_str().is_some_and(|t| t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit()));
        if token.is_some_and(|t| last != "" || !hex16(t)) {
            return Err("must hold a token of 16 hex characters only on its open range".to_string());
        }
        if !is_object_id(first) {
            return Err("must hold full commit IDs (40 or 64 hex characters), and a range has a first".to_string());
        }
        if last == "" {
            if open.contains(&repo) {
                return Err("must hold at most one open range for each repository".to_string());
            }
            open.push(repo);
        } else if !is_object_id(last) || !open.is_empty() {
            return Err(ids.to_string());
        }
    }
    Ok(Vec::new())
}

/// A story's `went_back`: one `{sprint, range, no_commit, result}` for each time a send-back cleared a build off the story.
fn is_went_back(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {sprint, range, no_commit, result}";
    let mut places = Vec::new();
    for (at, e) in v.as_array().ok_or(shape)?.iter().enumerate() {
        let Some(entry) = e.as_object().filter(|o| o.len() == 4 && ["sprint", "range", "no_commit", "result"].iter().all(|k| o.contains_key(*k))) else {
            return Err(shape.to_string());
        };
        if let Err(bad) = is_ranges(&entry["range"]) {
            return Err(format!("{shape}, and an entry's range {bad}"));
        }
        if !entry["no_commit"].is_boolean() || !entry["result"].is_string() {
            return Err(format!("{shape}, and an entry's no_commit must be true or false and its result text"));
        }
        places.push((format!("/{at}/sprint"), "sprint"));
    }
    Ok(places)
}
