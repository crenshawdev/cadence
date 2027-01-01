//! One test for each acceptance criterion.

mod clearing;
mod config;
mod in_project;
mod outside;
mod patch;
mod planning;
mod rare;
mod spike;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

use eframe::egui::{Color32, FontFamily, FontId, vec2};
use serde_json::{Value, json};

use crate::{
    agile, answer, backlog,
    branch::{ItemBranch, MainBranch, PatchBranch},
    building::{
        About, Answered, Building, Commits, Done, Fix, Instead, Job, LastLook, Reply, Report,
        ReportError, SentReport, SentStuck, Standing, Stuck, SuiteRun,
    },
    case::Case,
    clearing::Fill,
    database::{ItemId, Save, SaveError},
    design::{BRIGHT, Block, CODE, Design, DesignError, Diagram, INK, shown_size, styled},
    epic::{Epic, EpicKind},
    github::{Gh, GitHub, GitHubError, HostJob, JobState, MainRules, PullRequest, Workflow},
    item::{
        AfterReport, CantStart, Criterion, CriterionEnd, GoesIn, Item, ItemType, NotTaken, Stage,
    },
    item_design::{
        DesignAnswer, DesignNotTaken, DesignQuestion, DesignState, ItemDesign, NewDesign,
    },
    look::{
        CriterionCheck, Finding, LeftOut, Look, PlanCheck, Problem, Review, Role, Unavailable,
        Verdict,
    },
    next,
    outside::{Session, ToReview},
    plan::{AddChoiceError, Choice, Pick, PickError, Plan},
    planning::{DecidedBy, Open, PlanFix, Planning, Ruled, Step, Unsettled},
    progress::{Line, Progress, ReleaseJob, ReleaseStep},
    project::{MoveError, Places, Project},
    project_code::{LookAlikes, Pair, ProjectCode},
    release::Release,
    releasing::{self, Clash, Ending, NotIn, Stop, Unclean},
    repository::{self, GitError, Lines, Pushed, Repository, Who, WhoPart},
    round::{self, Here, Lookups},
    settings::{CodeHost, OutsideReviewer, ReviewEffort, Reviewer, Settings},
    task::Task,
    text::{BranchName, Editable, Texts, Title, Version},
};

/// A test's own folders: a project to type in, and a database beside it.
struct Test {
    base: PathBuf,
    /// What git says about who commits.
    who: fn(&Repository) -> Result<Option<Who>, GitError>,
    /// What the reviewers answer.
    reviewers: fn(&Settings, &str) -> Lookups,
    /// What the plugin's scripts print.
    script: Box<round::Script>,
    /// How full the session is.
    fill: Option<&'static str>,
    /// How full the builder is.
    builder_fill: Option<&'static str>,
    /// Whether Cadence started the run itself, after its own clear.
    is_after_clear: bool,
    /// What an outside model finds.
    review: fn(&Path, &Settings, &ToReview) -> Result<Review, Unavailable>,
    /// The Claude Code sessions there are.
    sessions: Vec<Session>,
    /// What a look that has to wait does in place of waiting.
    wait: Box<dyn Fn() -> bool>,
    /// What gh says.
    gh: Box<Gh>,
    /// What opening a design's window comes to.
    window: Box<round::Window>,
}

/// A session or a builder clearly over its line, and one clearly under. Where the lines are belongs to `Fill`.
const FULL: &str = "90";
const ROOMY: &str = "1";

impl Test {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "cadence-test-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let base = std::env::temp_dir().join(name);
        fs::create_dir_all(base.join("project")).unwrap();
        Self {
            base: dunce::canonicalize(base).unwrap(),
            who: |_| Ok(None),
            reviewers: no_keys,
            script: Box::new(|_, name, args, _| panic!("no script was expected: {name} {args:?}")),
            fill: None,
            builder_fill: None,
            is_after_clear: false,
            review: |_, _, _| panic!("no outside review was expected"),
            sessions: Vec::new(),
            wait: Box::new(|| false),
            gh: Box::new(|_, args| panic!("no gh call was expected: {args:?}")),
            window: Box::new(|file| panic!("no window was expected: {}", file.display())),
        }
    }

    fn project(&self) -> PathBuf {
        self.base.join("project")
    }

    fn cadence(&self) -> PathBuf {
        self.base.join("cadence")
    }

    fn has_database(&self) -> bool {
        self.cadence().join("cadence.db").exists()
    }

    /// One call of a command as main makes it, typed in this folder.
    fn send(&self, folder: &Path, command: &round::Command, call: &str, input: &str) -> Value {
        self.outside(folder, |outside| {
            round::answer(outside, command, call, input.as_bytes())
        })
    }

    /// Run something with what a round gets from outside, as typed in this folder.
    fn outside<T>(&self, folder: &Path, run: impl FnOnce(&round::Outside) -> T) -> T {
        let cadence = self.cadence();
        let outside = round::Outside {
            folder,
            cadence: &cadence,
            who: &self.who,
            reviewers: &self.reviewers,
            review: &self.review,
            sessions: &|| Some(self.sessions.clone()),
            session: None,
            fill: self.fill.and_then(Fill::read),
            builder_fill: self.builder_fill.and_then(Fill::read),
            is_after_clear: self.is_after_clear,
            script: &self.script,
            wait: &self.wait,
            gh: &self.gh,
            window: &self.window,
        };
        run(&outside)
    }

    /// Run something on the project itself, without a command around it.
    fn here<T>(&self, run: impl FnOnce(&Here) -> T) -> T {
        self.outside(&self.project(), |outside| {
            run(&Here::new(outside, false).unwrap())
        })
    }

    /// A panel call typed in the project, which has to work.
    fn panel(&self, command: &round::Command, request: Value) -> Value {
        self.panel_in(&self.project(), command, request)
    }

    fn panel_in(&self, folder: &Path, command: &round::Command, request: Value) -> Value {
        let answer = self.send(folder, command, "panel", &request.to_string());
        assert_eq!(answer["ok"], true, "{answer}");
        answer
    }

    /// Save a setting as you'd type it in the project.
    fn set(&self, line: &str) {
        let saved = self.panel(&crate::config::COMMAND, json!({"typed": line}));
        assert!(saved["saved"] != "", "{saved}");
    }

    /// These columns of every row of a table.
    fn rows(&self, columns: &str, table: &str) -> Vec<Value> {
        if !self.has_database() {
            return Vec::new();
        }
        let database = rusqlite::Connection::open(self.cadence().join("cadence.db")).unwrap();
        let query = format!("SELECT json_array({columns}) FROM {table} ORDER BY id");
        let mut query = database.prepare(&query).unwrap();
        let rows = query.query_map([], |row| row.get::<_, String>(0)).unwrap();
        rows.map(|row| serde_json::from_str(&row.unwrap()).unwrap())
            .collect()
    }

    /// Add an epic with this title that finishes and has no initiative.
    fn epic(&self, title: &str) {
        let answers = json!({"Description": "", "Catch-all": "No", "Initiative": "None"});
        let added = self.panel(&agile::COMMAND, json!({"typed": title, "answers": answers}));
        assert_eq!(added["done"], true, "{added}");
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn every_reviewer(answer: impl Fn(Reviewer) -> Value) -> Lookups {
    let answered = |reviewer| (reviewer, answer(reviewer));
    Reviewer::OUTSIDE.into_iter().map(answered).collect()
}

/// No reviewer has a key.
fn no_keys(_: &Settings, call: &str) -> Lookups {
    every_reviewer(|_| match call {
        "key-check" => json!({"ok": true, "has_key": false}),
        _ => failed("no-key", json!(null)),
    })
}

fn failed(reason: &str, detail: Value) -> Value {
    json!({"ok": false, "reason": reason, "detail": detail})
}

/// OpenAI answers with models of every tier.
fn openai_models() -> Value {
    let model = |id: &str, tier: &str, high_effort: bool| json!({"id": id, "tier": tier, "high_effort": high_effort});
    json!({"ok": true, "models": [
        model("small-1", "cheap", false),
        model("big-1", "flagship", false),
        model("big-2", "flagship", true),
        model("big-3", "flagship", true),
        model("mid-1", "balanced", false),
        model("mid-2", "balanced", false),
    ]})
}

/// What's saved for a reviewer that answered with those.
fn saved_reviewer(name: &str) -> Value {
    json!({"name": name, "models": [
        {"tier": "flagship", "id": "big-2"},
        {"tier": "balanced", "id": "mid-1"},
        {"tier": "cheap", "id": "small-1"},
    ]})
}

/// One reviewer answers, and each of the others fails in its own way.
fn one_answers(_: &Settings, _: &str) -> Lookups {
    every_reviewer(|name| match name {
        Reviewer::OpenAI => openai_models(),
        Reviewer::Gemini => failed(
            "http",
            json!({"status": 400, "body": "reason: API_KEY_INVALID"}),
        ),
        Reviewer::DeepSeek => failed("no-key", json!(null)),
        Reviewer::DeepInfra => failed("http", json!({"status": 503, "body": "down for repairs"})),
        Reviewer::Claude => panic!("Claude isn't an outside model"),
    })
}

fn none_answers(settings: &Settings, call: &str) -> Lookups {
    let mut lookups = one_answers(settings, call);
    lookups[0].1 = failed("http", json!({"status": 401, "body": "bad key"}));
    lookups[3].1 = failed("transport", json!("getaddrinfo ENOTFOUND"));
    lookups
}

/// OpenAI has a key, and it can't be reached.
fn offline(_: &Settings, call: &str) -> Lookups {
    every_reviewer(|name| match call {
        "key-check" => json!({"ok": true, "has_key": name == Reviewer::OpenAI}),
        _ => failed("transport", json!("getaddrinfo ENOTFOUND")),
    })
}

/// Make the folder a repository, with an address when one is given.
fn repository(folder: &Path, address: Option<&str>) {
    fs::create_dir_all(folder).unwrap();
    let git = |args: &[&str]| repository::said(&mut repository::git(folder, args)).unwrap();
    git(&["init", "-q"]);
    if let Some(address) = address {
        git(&["remote", "add", "origin", address]);
    }
}

/// The questions of a panel answer.
fn questions(answer: &Value) -> Vec<Value> {
    let questions = answer["ask"]["questions"].as_array();
    questions.cloned().unwrap_or_default()
}

fn asked(answer: &Value) -> Vec<String> {
    let name = |question: &Value| question["name"].as_str().unwrap().to_owned();
    questions(answer).iter().map(name).collect()
}

fn question(answer: &Value, name: &str) -> Value {
    let mut all = questions(answer).into_iter();
    all.find(|question| question["name"] == name).unwrap()
}

#[test]
fn an_unknown_name_or_a_wrong_type_is_refused_and_nothing_is_saved() {
    let test = Test::new();
    let answers = json!({"Description": "", "Catch-all": "No", "Initiative": "None"});
    let good = json!({"typed": "Exports", "answers": answers});
    let with = |name: &str, value: Value| {
        let mut request = good.clone();
        request[name] = value;
        request.to_string()
    };
    let answering = |name: &str, value: Value| {
        let mut answers = answers.clone();
        answers[name] = value;
        with("answers", answers)
    };
    for input in [
        with("typo", json!(1)),
        with("typed", json!(1)),
        with("typed", json!(null)),
        with("answers", json!(null)),
        with("answers", json!([])),
        answering("Nope", json!("x")),
        answering("Title", json!(1)),
        answering("Title", json!(null)),
        with("text", json!([])),
        with("text", json!({"other": "x"})),
        with("text", json!({"title": null})),
        with("hash", json!(1)),
        with("isBusy", json!("yes")),
        "[]".into(),
        "typed".into(),
    ] {
        let answer = test.send(&test.project(), &agile::COMMAND, "panel", &input);
        assert_eq!(answer["reason"], "bad-answers", "{input}");
        assert_eq!(answer["ok"], false, "{input}");
    }
    assert!(!test.has_database());
    let saved = test.send(&test.project(), &agile::COMMAND, "panel", &good.to_string());
    assert_eq!(saved["epic"], 1);
}

#[test]
fn a_title_is_kept_as_typed_and_an_initiative_is_offered_once_there_is_one() {
    let test = Test::new();
    let title = r#" "Exports" and 'imports' \ $(x)  (recommended) "#;
    let ask = |answers: Value| {
        let request = json!({"typed": title, "answers": answers});
        test.panel(&agile::COMMAND, request)
    };
    let first = ask(json!({"Description": ""}));
    assert_eq!(asked(&first), ["Catch-all", "Initiative"]);
    let offered = |answer: &Value| question(answer, "Initiative")["choices"].clone();
    assert_eq!(offered(&first), json!(["None", "A new one"]));

    let added = ask(json!({"Description": "", "Catch-all": "No (recommended)",
        "Initiative": "A new one", "New title": "Version 7", "New purpose": "The rewrite"}));
    assert_eq!(added["epic"], 1);
    assert_eq!(test.rows("title", "epic"), [json!([title])]);
    let again = ask(json!({"Description": ""}));
    assert_eq!(
        offered(&again),
        json!(["None", "One you already have", "A new one"])
    );
}

#[test]
fn a_catch_all_epic_asks_for_its_date_and_one_that_does_not_exist_saves_nothing() {
    let test = Test::new();
    let mut answers = json!({"Description": "", "Catch-all": "Yes",
        "Initiative": "A new one", "New title": "Upkeep", "New purpose": ""});
    let ask = |answers: &Value| {
        let request = json!({"typed": "Small fixes", "answers": answers});
        test.panel(&agile::COMMAND, request)
    };
    assert_eq!(asked(&ask(&answers)), ["Review date"]);
    answers["Review date"] = json!("2027-02-30");
    let again = ask(&answers);
    assert_eq!(asked(&again), ["Review date"]);
    assert_eq!(
        question(&again, "Review date")["reasons"],
        "\"2027-02-30\" isn't a real date like 2026-12-24."
    );
    assert!(test.rows("title", "epic").is_empty());
    assert!(test.rows("title", "initiative").is_empty());
}

const APP: &str = "https://git.example.com/team/app.git";

/// What setup still asks, out of everything the first round of an epic asks.
fn setup_asked(answer: &Value) -> Vec<String> {
    let epic = ["Title", "Description", "Catch-all", "Initiative"];
    let mut asked = asked(answer);
    asked.retain(|name| !epic.contains(&name.as_str()));
    asked
}

#[test]
fn the_first_look_asks_the_setup_questions_and_no_folder_or_clone_asks_them_again() {
    let mut test = Test::new();
    test.reviewers = one_answers;
    repository(&test.project(), Some(APP));
    let first = test.panel(&agile::COMMAND, json!({}));
    assert_eq!(first["ask"]["title"], "Set up this project");
    assert_eq!(
        asked(&first),
        ["Reviewers", "Code host", "Tests", "Designs"]
    );
    assert!(Settings::default().shows_designs());

    let answers = json!({"Reviewers": "Claude alone", "Code host": "Forgejo", "Forgejo address": "git.example.com", "Tests": "Yes", "Designs": "Yes"});
    let answered = test.panel(&agile::COMMAND, json!({"answers": answers}));
    assert_eq!(
        answered["saved"],
        "Saved Reviewers: Claude alone\nSaved Code host: Forgejo\nSaved Forgejo address: git.example.com\nSaved Tests: Yes\nSaved Designs: Yes"
    );

    let below = test.project().join("src/deep");
    fs::create_dir_all(&below).unwrap();
    let clone = test.base.join("clone");
    repository(&clone, Some("git@git.example.com:team/app.git"));
    for folder in [below, clone] {
        let again = test.panel_in(&folder, &agile::COMMAND, json!({}));
        assert!(setup_asked(&again).is_empty(), "{again}");
    }
}

#[test]
fn a_github_address_is_saved_without_a_question_and_any_other_is_asked_about() {
    let test = Test::new();
    repository(&test.project(), Some("git@github.com:team/app.git"));
    let first = test.panel(&agile::COMMAND, json!({}));
    assert!(!asked(&first).contains(&"Code host".to_owned()));
    test.panel(&agile::COMMAND, json!({"answers": {}}));
    let settings = test.rows("json(settings)", "project");
    assert_eq!(
        settings[0][0]["host"],
        json!({"github": {"repository": "team/app"}})
    );

    let other = test.base.join("other");
    repository(&other, Some("https://git.example.com/team/other.git"));
    let first = test.panel_in(&other, &agile::COMMAND, json!({}));
    assert!(asked(&first).contains(&"Code host".to_owned()));
    test.panel_in(
        &other,
        &agile::COMMAND,
        json!({"answers": {"Code host": "None"}}),
    );
    let settings = test.rows("json(settings)", "project");
    assert_eq!(settings[1][0]["host"], "none");
    let again = test.panel_in(&other, &agile::COMMAND, json!({}));
    assert!(!asked(&again).contains(&"Code host".to_owned()));
}

#[test]
fn when_git_cannot_say_who_commits_its_reason_comes_with_the_question() {
    let mut test = Test::new();
    test.who = |_| {
        Ok(Some(Who {
            problem: "fatal: no email was given".into(),
            missing: WhoPart::ALL.into(),
        }))
    };
    repository(&test.project(), None);
    let inside = test.panel(&agile::COMMAND, json!({}));
    for name in ["Git name", "Git email"] {
        assert_eq!(
            question(&inside, name)["reasons"],
            "Git can't say who commits here: `fatal: no email was given`"
        );
    }

    let folder = test.base.join("plain");
    fs::create_dir(&folder).unwrap();
    let plain = test.panel_in(&folder, &agile::COMMAND, json!({}));
    let asked = asked(&plain);
    assert!(
        !asked.iter().any(|name| name.starts_with("Git ")),
        "{asked:?}"
    );
}

#[test]
fn every_reviewer_that_could_not_be_looked_up_is_named_with_its_reason() {
    let mut test = Test::new();
    test.reviewers = one_answers;
    let some = test.panel(&agile::COMMAND, json!({}));
    assert_eq!(
        some["missing"],
        "gemini can't review: the key was refused\n\
         deepseek can't review: no key\n\
         deepinfra can't review: it answered 503: down for repairs"
    );
    assert!(asked(&some).contains(&"Reviewers".to_owned()));

    test.reviewers = none_answers;
    let none = test.panel(&agile::COMMAND, json!({}));
    assert_eq!(
        none["missing"],
        "openai can't review: the key was refused\n\
         gemini can't review: the key was refused\n\
         deepseek can't review: no key\n\
         deepinfra can't review: no connection"
    );
    assert!(!asked(&none).contains(&"Reviewers".to_owned()));
}

#[test]
fn the_models_shown_are_saved_and_no_keys_saves_claude_alone_and_failed_lookups_nothing() {
    let settings = |test: &Test| test.rows("json(settings)", "project")[0][0].clone();
    let mut test = Test::new();
    test.reviewers = one_answers;
    let choices = question(&test.panel(&agile::COMMAND, json!({})), "Reviewers")["choices"].clone();
    let openai = "openai - flagship big-2, balanced mid-1, cheap small-1";
    assert_eq!(choices, json!([openai, "Claude alone"]));
    test.panel(&agile::COMMAND, json!({"answers": {"Reviewers": openai}}));
    assert_eq!(
        settings(&test)["reviewers"],
        json!([saved_reviewer("openai")])
    );

    let keyless = Test::new();
    let first = keyless.panel(&agile::COMMAND, json!({}));
    assert!(!asked(&first).contains(&"Reviewers".to_owned()));
    keyless.panel(&agile::COMMAND, json!({"answers": {}}));
    assert_eq!(settings(&keyless)["reviewers"], json!([]));

    let mut unreached = Test::new();
    unreached.reviewers = offline;
    unreached.panel(&agile::COMMAND, json!({"answers": {}}));
    assert_eq!(settings(&unreached)["reviewers"], json!(null));
}

#[test]
fn reviewers_picked_in_the_question_box_are_saved_though_it_quotes_their_names() {
    let saved = |first: &str, second: &str| {
        let mut test = Test::new();
        // DeepSeek has just the one model, so its pick has no comma and gets no quotes
        test.reviewers = |_, _| {
            every_reviewer(|name| match name {
                Reviewer::DeepSeek => json!({"ok": true, "models": [
                    {"id": "deep-1", "tier": "flagship", "high_effort": true},
                ]}),
                _ => openai_models(),
            })
        };
        let answers = json!({"Reviewer 1/2": first, "Reviewer 2/2": second});
        let request = json!({"answers": answers}).to_string();
        let answer = test.send(&test.project(), &agile::COMMAND, "box", &request);
        assert_eq!(answer["ok"], true, "{answer}");
        test.rows("json(settings)", "project")[0][0]["reviewers"].clone()
    };
    let openai = r#""openai - flagship big-2, balanced mid-1, cheap small-1 (recommended)""#;
    let gemini = r#""gemini - flagship big-2, balanced mid-1, cheap small-1 (recommended)""#;
    let deepseek = "deepseek - flagship deep-1 (recommended)";
    let deepinfra = r#""deepinfra - flagship big-2, balanced mid-1, cheap small-1 (recommended)""#;

    assert_eq!(
        saved(openai, "Claude alone"),
        json!([saved_reviewer("openai")])
    );
    assert_eq!(
        saved(&[openai, gemini, deepseek].join(", "), deepinfra),
        json!([
            saved_reviewer("openai"),
            saved_reviewer("gemini"),
            {"name": "deepseek", "models": [{"tier": "flagship", "id": "deep-1"}]},
            saved_reviewer("deepinfra"),
        ])
    );
}

#[test]
fn an_edit_saves_its_flags_at_once_and_new_text_only_after_a_yes_to_what_was_shown() {
    let test = Test::new();
    test.epic("Exports");
    test.epic("Logins");
    let ask = |request: Value| test.panel(&agile::COMMAND, request);
    let flagged = ask(json!({"typed": "edit 1 --catch-all yes --review 2027-03-01"}));
    assert_eq!(flagged["done"], true);
    assert_eq!(
        test.rows("catch_all, review_date", "epic")[0],
        json!([1, "2027-03-01"])
    );

    let text = json!({"title": "Sign in", "description": "Everyone gets in."});
    let request = json!({"typed": "edit 2 name it better", "text": text});
    let shown = ask(request.clone());
    let epic = || test.rows("title, description", "epic")[1].clone();
    assert_eq!(epic(), json!(["Logins", ""]));
    let mut yes = request;
    yes["hash"] = shown["hash"].clone();
    yes["answers"] = json!({"Save this": "Yes"});
    assert_eq!(ask(yes)["done"], true);
    assert_eq!(epic(), json!(["Sign in", "Everyone gets in."]));
}

#[test]
fn an_item_is_saved_as_typed_and_only_what_is_missing_is_asked() {
    let test = Test::new();
    let add = |typed: &str| test.panel(&backlog::COMMAND, json!({"typed": typed}));
    test.epic("Exports");
    let spike = add("add --spike Look into CSV");
    let saved = spike["saved"].as_str().unwrap();
    assert!(saved.ends_with("Saved Epic: 1, Exports (the only open one)"));

    test.epic("Logins");
    let line = r#"Reset "links"  expire --bug \ $(too) early "#;
    let bug = add(&format!("add --epic 2 --bug {line}"));
    assert_eq!((asked(&bug), bug["item"].clone()), (vec![], json!(2)));
    add("add --story --epic 1 Export to CSV");
    assert_eq!(
        test.rows("title, epic_id", "backlog"),
        [
            json!(["Look into CSV", 1]),
            json!([line, 2]),
            json!(["Export to CSV", 1]),
        ]
    );

    assert_eq!(asked(&add("add --bug Slow page")), ["Epic"]);
    let typeless = add("add --epic 1 Slow page");
    assert_eq!(asked(&typeless), ["Type"]);
    assert_eq!(
        question(&typeless, "Type")["reasons"],
        "Most items are stories. A bug whose cause you don't know yet can go in as a spike, and the answer is then the cause."
    );
    let foreign = question(&add("add --bug --epic 9 Slow page"), "Epic");
    assert_eq!(
        foreign["reasons"],
        "\"9\" isn't the number of an open epic of this project.\n\n- 1: Exports\n- 2: Logins"
    );
    assert_eq!(test.rows("title", "backlog").len(), 3);
}

#[test]
fn with_no_epic_its_questions_come_with_the_item_and_both_are_saved_together() {
    let test = Test::new();
    let typed = "add --bug Reset links expire too early";
    let ask = |answers: &Value| {
        let request = json!({"typed": typed, "answers": answers});
        test.panel(&backlog::COMMAND, request)
    };
    let first = test.panel(&backlog::COMMAND, json!({"typed": typed}));
    assert_eq!(first["ask"]["title"], "Set up this project");
    assert_eq!(asked(&first), ["Code host", "Tests", "Designs"]);

    let mut answers = json!({"Code host": "None", "Tests": "Yes", "Designs": "Yes"});
    let next = ask(&answers);
    assert_eq!(next["ask"]["title"], "Add an epic and an item");
    assert_eq!(
        asked(&next),
        ["Title", "Description", "Catch-all", "Initiative"]
    );

    for (name, answer) in [
        ("Title", "Logins"),
        ("Description", ""),
        ("Catch-all", "Yes"),
        ("Initiative", "None"),
    ] {
        answers[name] = json!(answer);
    }
    assert_eq!(asked(&ask(&answers)), ["Review date"]);
    assert!(test.rows("title", "epic").is_empty());
    assert!(test.rows("title", "backlog").is_empty());

    answers["Review date"] = json!("2027-03-01");
    assert_eq!(ask(&answers)["done"], true);
    assert_eq!(test.rows("title", "epic"), [json!(["Logins"])]);
    assert_eq!(
        test.rows("title, epic_id", "backlog"),
        [json!(["Reset links expire too early", 1])]
    );
}

fn title(text: &str) -> Title {
    Title::new(text).unwrap()
}

/// One that isn't saved, for what needs no database.
fn new_project() -> Project {
    Project::new(&Places::default())
}

#[test]
fn a_new_bug_goes_on_top_of_the_whole_backlog_and_the_rest_at_the_bottom() {
    let mut project = new_project();
    for (item_type, text) in [
        (ItemType::Story, "Export to CSV"),
        (ItemType::Bug, "Links expire"),
        (ItemType::Spike, "Look into PDF"),
        (ItemType::Bug, "Slow page"),
    ] {
        let epic = Epic::new(
            title("Its own epic"),
            String::new(),
            EpicKind::Finishes(None),
            None,
        );
        let item = Item::new(item_type, title(text));
        project.add_item(epic, item).unwrap();
    }
    assert_eq!(
        order(&project),
        [
            "Slow page",
            "Links expire",
            "Export to CSV",
            "Look into PDF"
        ]
    );
}

#[test]
fn saving_never_undoes_what_somebody_else_saved_in_the_meantime() {
    let test = Test::new();
    test.epic("Exports");
    let saved = || test.rows("title, description", "epic");
    test.here(|here| {
        let [mut mine, mut theirs] = [here.look().unwrap(), here.look().unwrap()];
        theirs.epics.all_mut().unwrap()[0].title = title("Reports");
        here.change(|_, db| theirs.save(db)).unwrap();

        here.change(|_, db| mine.save(db)).unwrap();
        assert_eq!(saved(), [json!(["Reports", ""])]);

        mine.epics.all_mut().unwrap()[0].description = "CSV and PDF".into();
        let refused = here.change(|_, db| mine.save(db));
        assert!(matches!(refused, Err(SaveError::Changed)));
        assert_eq!(saved(), [json!(["Reports", ""])]);
    });
}

/// Add a story for each of these titles, numbered from 1.
fn stories(test: &Test, titles: &[&str]) {
    test.epic("Exports");
    for title in titles {
        let typed = format!("add --story {title}");
        test.panel(&backlog::COMMAND, json!({"typed": typed}));
    }
}

fn order(project: &Project) -> Vec<String> {
    let backlog = project.backlog().unwrap().into_iter();
    backlog.map(|(_, item)| item.title.to_string()).collect()
}

#[test]
fn a_moved_item_gets_its_place_and_the_others_keep_their_order() {
    let test = Test::new();
    stories(&test, &["One", "Two", "Three", "Four"]);
    let mut project = test.here(|here| here.look().unwrap());
    let ids: Vec<ItemId> = project
        .backlog()
        .unwrap()
        .iter()
        .filter_map(|(_, item)| item.id)
        .collect();
    let mut moved = |at: usize, place: usize| {
        let done = project.move_item(ids[at], place);
        (done, order(&project))
    };
    let (done, after) = moved(2, 1);
    assert!(done.is_ok());
    assert_eq!(after, ["Three", "One", "Two", "Four"]);
    let (done, after) = moved(2, 4);
    assert!(done.is_ok());
    assert_eq!(after, ["One", "Two", "Four", "Three"]);
    for place in [0, 5] {
        let (done, after) = moved(0, place);
        assert!(matches!(done, Err(MoveError::NoSuchPlace { last: 4 })));
        assert_eq!(after, ["One", "Two", "Four", "Three"]);
    }
}

#[test]
fn an_inserted_item_goes_before_another_or_at_the_bottom_even_a_bug() {
    let test = Test::new();
    stories(&test, &["One", "Two"]);
    let mut project = test.here(|here| here.look().unwrap());
    let epic = project.epics.all().unwrap()[0].clone();
    let two = epic.items.one("2").unwrap().unwrap().id;
    for (text, before) in [("Before two", two), ("Also before", two), ("Last", None)] {
        let bug = Item::new(ItemType::Bug, title(text));
        project.insert_item(epic.clone(), bug, before).unwrap();
    }
    assert_eq!(
        order(&project),
        ["One", "Before two", "Also before", "Two", "Last"]
    );
}

#[test]
fn an_item_is_ready_with_a_criterion_or_as_a_spike_and_started_once_it_is_planned() {
    let mut story = Item::new(ItemType::Story, title("Export to CSV"));
    assert_eq!(story.stage(), Stage::NotReady);
    story.criteria.push(Criterion {
        text: "The file opens in a spreadsheet".into(),
        is_met: false,
    });
    assert_eq!(story.stage(), Stage::Ready);
    story.unsettled = Some(Unsettled::default());
    assert_eq!(story.stage(), Stage::Started);
    story.unsettled = None;
    story.has_tasks = true;
    assert_eq!(story.stage(), Stage::Started);
    assert_eq!(
        Item::new(ItemType::Spike, title("Look into PDF")).stage(),
        Stage::Ready
    );
}

#[test]
fn the_backlog_is_printed_top_first_and_says_when_it_is_empty() {
    let test = Test::new();
    let print = |typed: &str| {
        let input = json!({"typed": typed}).to_string();
        test.send(&test.project(), &backlog::COMMAND, "print", &input)["text"].clone()
    };
    assert_eq!(
        print(""),
        "The backlog is empty. /cad-backlog add and your line adds an item."
    );
    stories(&test, &["One", "Two"]);
    print("2 to top");
    assert_eq!(
        print(""),
        "2  story  Two  1 Exports\n1  story  One  1 Exports"
    );
}

#[test]
fn one_line_moves_an_item_or_says_why_it_changes_nothing() {
    let test = Test::new();
    let line = |typed: &str| {
        let input = json!({"typed": typed}).to_string();
        test.send(&test.project(), &backlog::COMMAND, "line", &input)
    };
    assert_eq!(line("1 to top")["ok"], false);
    assert!(!test.has_database());
    stories(&test, &["One", "Two", "Three", "Four"]);
    for (typed, saved) in [
        ("3 to top", "Moved item 3 to place 1: Three"),
        ("3 to 3", "Moved item 3 to place 3: Three"),
        ("4 before 2", "Moved item 4 to place 2: Four"),
        ("1 after 2", "Moved item 1 to place 3: One"),
    ] {
        assert_eq!(line(typed)["saved"], saved, "{typed}");
    }
    for (typed, why) in [
        ("5 to top", "5 isn't an open item of this project"),
        ("1 before 5", "5 isn't an open item of this project"),
        ("1 to 5", "the list has no place 5, it ends at 4"),
        ("1 after 1", "an item can't go before or after itself"),
        ("1 up a bit", "I can't read \"1 up a bit\""),
    ] {
        assert_eq!(line(typed)["detail"], why, "{typed}");
    }
    let project = test.here(|here| here.look().unwrap());
    assert_eq!(order(&project), ["Four", "Two", "One", "Three"]);
}

#[test]
fn a_deleted_item_takes_its_tasks_with_it_and_nothing_else() {
    let test = Test::new();
    stories(&test, &["One", "Two"]);
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let tasks = "INSERT INTO task (backlog_id, state_id, description)
                 VALUES (1, 1, 'Measure it'), (1, 2, 'Fix it'), (2, 1, 'Not its own')";
    database.execute_batch(tasks).unwrap();
    test.here(|here| {
        here.change(|project, db| {
            let backlog = project.backlog()?;
            backlog[0].1.delete(db)
        })
        .unwrap();
    });
    assert_eq!(test.rows("title", "backlog"), [json!(["Two"])]);
    assert_eq!(test.rows("description", "task"), [json!(["Not its own"])]);
}

#[test]
fn a_drop_shows_the_title_and_deletes_only_after_a_yes() {
    let test = Test::new();
    stories(&test, &["Reset links expire too early", "Slow page"]);
    let drop = |answers: Value| {
        let request = json!({"typed": "drop 1", "answers": answers});
        test.panel(&backlog::COMMAND, request)
    };
    let left = || test.rows("id", "backlog");
    assert_eq!(
        question(&drop(json!({})), "Drop")["ask"],
        "Drop item 1, \"Reset links expire too early\"? This deletes it."
    );
    drop(json!({"Drop": "No"}));
    assert_eq!(left(), [json!([1]), json!([2])]);
    drop(json!({"Drop": "Yes"}));
    assert_eq!(left(), [json!([2])]);
}

#[test]
fn an_item_only_moves_to_an_open_epic() {
    let test = Test::new();
    stories(&test, &["One"]);
    test.epic("Logins");
    let mut project = test.here(|here| here.look().unwrap());
    let epics = project.epics.all_mut().unwrap();
    let logins = epics[1].id;
    let mut item = epics[0].items.all_mut().unwrap().remove(0);
    item.epic = logins;
    let mut save = || test.here(|here| here.change(|_, db| item.save(db)));

    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let state = |id: i64| database.execute("UPDATE epic SET state_id = ?1 WHERE id = 2", [id]);
    state(2).unwrap();
    assert!(matches!(save(), Err(SaveError::EpicNotOpen(id)) if Some(id) == logins));
    assert_eq!(test.rows("epic_id", "backlog"), [json!([1])]);
    state(1).unwrap();
    save().unwrap();
    assert_eq!(test.rows("epic_id", "backlog"), [json!([2])]);
}

#[test]
fn new_text_keeps_a_met_criterion_met_and_an_empty_or_broken_line_is_refused() {
    let mut item = Item::new(ItemType::Story, title("Reset links"));
    item.criteria.push(Criterion {
        text: "It lasts a day".into(),
        is_met: true,
    });
    let criteria = |texts: &[&str]| Texts {
        acceptance_criteria: Some(texts.iter().map(|&text| text.into()).collect()),
        ..Texts::default()
    };
    let changed = item.with_text(&criteria(&["The mail says so", "It lasts a day"]));
    let met: Vec<bool> = changed
        .unwrap()
        .criteria
        .iter()
        .map(|one| one.is_met)
        .collect();
    assert_eq!(met, [false, true]);

    for text in ["", "Two\nlines"] {
        let titled = Texts {
            title: Some(text.into()),
            ..Texts::default()
        };
        assert!(item.with_text(&titled).is_err(), "{text}");
        assert!(item.with_text(&criteria(&[text])).is_err(), "{text}");
    }
}

#[test]
fn an_edit_of_an_item_saves_its_flags_at_once_and_new_text_only_after_a_yes() {
    let test = Test::new();
    stories(&test, &["Reset links expire too early"]);
    test.epic("Logins");
    let ask = |request: Value| test.panel(&backlog::COMMAND, request);
    let saved = || test.rows("type_id, epic_id, title, description", "backlog")[0].clone();

    let typed = "edit 1 --bug --epic 2 say how long";
    let written = ask(json!({"typed": typed}));
    assert_eq!(saved(), json!([2, 2, "Reset links expire too early", ""]));
    assert_eq!(
        written["write"],
        json!({"words": "say how long", "now": {"title": "Reset links expire too early",
            "description": "", "acceptance_criteria": []}})
    );

    let text =
        json!({"description": "After ten minutes.", "acceptance_criteria": ["The mail says so"]});
    let shown = ask(json!({"typed": typed, "text": text}));
    let reasons = question(&shown, "Save this")["reasons"].to_string();
    assert!(reasons.contains("After ten minutes.") && reasons.contains("- The mail says so"));
    let yes = |text: &Value| {
        ask(json!({"typed": typed, "text": text, "hash": shown["hash"],
            "answers": {"Save this": "Yes"}}))
    };
    // a yes to one text is no yes to another
    assert_eq!(
        asked(&yes(&json!({"description": "Something else"}))),
        ["Save this"]
    );
    assert_eq!(saved()[3], "");
    assert_eq!(yes(&text)["done"], true);
    assert_eq!(saved()[3], "After ten minutes.");
}

#[test]
fn a_list_is_read_when_it_is_first_asked_for_and_kept_from_then_on() {
    let test = Test::new();
    stories(&test, &["One"]);
    let add = |title: &str| {
        let typed = format!("add --story {title}");
        test.panel(&backlog::COMMAND, json!({"typed": typed}));
    };
    let project = test.here(|here| here.look().unwrap());
    let items = &project.epics.all().unwrap()[0].items;
    add("Two");
    let one = items.one("2").unwrap().unwrap();
    assert_eq!(one.title.to_string(), "Two");
    add("Three");
    assert_eq!(items.all().unwrap().len(), 3);
    add("Four");
    assert_eq!(items.all().unwrap().len(), 3);
}

#[test]
fn a_list_that_cannot_be_read_is_an_error_and_never_empty() {
    let test = Test::new();
    stories(&test, &["One"]);
    let project = test.here(|here| here.look().unwrap());
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    database
        .execute_batch("ALTER TABLE backlog RENAME TO gone")
        .unwrap();
    let items = &project.epics.all().unwrap()[0].items;
    assert!(items.all().is_err());
    assert!(items.one("1").is_err());
}

#[test]
fn started_items_carry_on_top_first_except_a_spike() {
    let mut epic = Epic::new(
        title("Exports"),
        String::new(),
        EpicKind::Finishes(None),
        None,
    );
    for (order, item_type, text, has_tasks) in [
        (3, ItemType::Story, "Write CSV", true),
        (1, ItemType::Spike, "Try PDF", true),
        (2, ItemType::Bug, "Broken link", true),
        (4, ItemType::Story, "Pick columns", false),
    ] {
        let mut item = Item::new(item_type, title(text));
        item.order = Some(order);
        item.has_tasks = has_tasks;
        epic.items.add(item).unwrap();
    }
    let mut project = new_project();
    project.epics.add(epic).unwrap();
    let started = project.to_carry_on().unwrap();
    let titles: Vec<String> = started.iter().map(|item| item.title.to_string()).collect();
    assert_eq!(titles, ["Broken link", "Write CSV"]);
}

#[test]
fn an_epic_is_broken_up_once_even_when_its_stories_are_finished() {
    let test = Test::new();
    stories(&test, &["One"]);
    let check = || {
        let project = test.here(|here| here.look().unwrap());
        project.epics.all().unwrap()[0].check_break_up()
    };
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let run = |change: &str| database.execute(change, []).unwrap();
    assert!(matches!(check(), Err(CantStart::HasStories(_))));
    run("UPDATE backlog SET state_id = 2");
    assert!(matches!(check(), Err(CantStart::HasStories(_))));
    run("UPDATE backlog SET type_id = 2");
    assert_eq!(check(), Ok(()));
    run("UPDATE epic SET catch_all = 1, review_date = '2027-03-01'");
    assert!(matches!(check(), Err(CantStart::CatchAll(_))));
}

/// What /cad-next answers to a typed line.
fn next_line(test: &Test, typed: &str) -> Value {
    let input = json!({"typed": typed}).to_string();
    test.send(&test.project(), &next::COMMAND, "line", &input)
}

#[test]
fn what_can_be_started_is_listed_with_the_one_to_pick() {
    let test = Test::new();
    let text = || next_line(&test, "")["text"].clone();
    assert_eq!(
        text(),
        "There's no project here yet. /cad-agile adds your first epic."
    );
    stories(&test, &["Write CSV", "Pick columns"]);
    test.epic("Logins");
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let run = |change: &str| database.execute(change, []).unwrap();
    run(
        r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It opens","is_met":false}]' WHERE id = 2"#,
    );
    let listed =
        "  1  story  Write CSV  1 Exports\n✓ 2  story  Pick columns  1 Exports\n  2  epic  Logins";
    assert_eq!(
        text(),
        format!(
            "{listed}\n\n/cad-next 1 starts the one on top, which is recommended because it's first in your backlog."
        )
    );
    run("INSERT INTO task (backlog_id, state_id, description) VALUES (2, 1, 'Add the boxes')");
    on_main(&test.project());
    assert_eq!(next_line(&test, "")["typed"], "2");
    run("INSERT INTO task (backlog_id, state_id, description) VALUES (1, 1, 'Write the file')");
    let both = text();
    assert!(both.as_str().unwrap().ends_with(
        "/cad-next 1 carries on with the highest one that's started, which is recommended."
    ));
}

#[test]
fn a_pick_that_cannot_start_says_why() {
    let test = Test::new();
    stories(&test, &["Write CSV"]);
    test.panel(
        &backlog::COMMAND,
        json!({"typed": "add --spike --epic 1 Try PDF"}),
    );
    save_a_task(&test, "2");
    for (typed, why) in [
        (
            "2",
            "Item 2 was planned or built before it became a spike, so it can't run: nobody would finish its tasks and its branch",
        ),
        (
            "epic 1",
            "Epic 1 has stories already, and these are open: 1",
        ),
        ("9", "9 isn't an open item of this project"),
        ("epic 9", "9 isn't an open epic of this project"),
        ("1 now", "I can't read \"1 now\""),
    ] {
        let answer = next_line(&test, typed);
        assert_eq!(
            (&answer["ok"], &answer["detail"]),
            (&json!(false), &json!(why))
        );
    }
    assert_eq!(next_line(&test, "1")["title"], "Refine item 1");
}

/// Run git in this folder, which has to work.
fn git(folder: &Path, args: &[&str]) -> String {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    repository::said(&mut repository::git(folder, &[&who, args].concat())).unwrap()
}

/// A repository with one commit, on main.
fn on_main(folder: &Path) {
    repository(folder, None);
    git(folder, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    fs::write(folder.join("notes.txt"), "one").unwrap();
    git(folder, &["add", "."]);
    git(folder, &["commit", "-q", "-m", "start"]);
}

/// What /cad-next asks or says about item 1 with these answers.
fn pick_with(test: &Test, answers: Value) -> Value {
    test.panel(&next::COMMAND, json!({"typed": "1", "answers": answers}))
}

#[test]
fn when_git_fails_that_is_an_error_and_never_no_changes() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    let repository = Repository::at(&project).unwrap().unwrap();
    assert!(repository.uncommitted().unwrap().is_empty());
    fs::remove_file(project.join(".git/HEAD")).unwrap();
    assert!(repository.uncommitted().is_err());
    assert!(repository.current().is_err());
    assert!(repository.has_open_merge().is_err());
}

#[test]
fn an_epics_branch_is_asked_for_once_and_again_when_it_is_gone() {
    let test = Test::new();
    let project = test.project();
    stories(&test, &["One"]);
    on_main(&project);
    let current = || git(&project, &["branch", "--show-current"]);

    assert_eq!(asked(&pick_with(&test, json!({}))), ["New branch"]);
    let released = pick_with(&test, json!({"New branch": "main"}));
    assert_eq!(asked(&released), ["New branch"]);
    let made = pick_with(&test, json!({"New branch": "v7"}));
    assert_eq!(
        made["saved"],
        "Made v7 from main and switched to it\nSaved Branch: v7"
    );
    git(&project, &["switch", "-q", "main"]);
    let back = pick_with(&test, json!({}));
    assert_eq!(
        (&back["saved"], current()),
        (&json!("Switched to v7"), "v7".into())
    );

    git(&project, &["switch", "-q", "-c", "work"]);
    git(&project, &["branch", "-q", "-D", "v7"]);
    let gone = question(&pick_with(&test, json!({})), "Branch");
    assert_eq!(gone["choices"], json!(["work", "A new one"]));
    let reasons = gone["reasons"].as_str().unwrap();
    assert!(reasons.starts_with("The epic's branch, v7, is gone."));
    let picked = pick_with(&test, json!({"Branch": "work"}));
    assert_eq!(picked["saved"], "Saved Branch: work");
    assert_eq!(test.rows("branch", "epic"), [json!(["work"])]);
}

#[test]
fn a_pick_starts_nothing_while_something_is_uncommitted() {
    let test = Test::new();
    let project = test.project();
    stories(&test, &["One"]);
    on_main(&project);
    fs::write(project.join(".gitignore"), "/tests/\n").unwrap();
    git(&project, &["add", "."]);
    git(&project, &["commit", "-q", "-m", "ignore the tests"]);
    let tests = project.join("tests");
    on_main(&tests);
    assert_eq!(next_line(&test, "1")["ok"], true);

    fs::write(tests.join("notes.txt"), "mine").unwrap();
    assert_eq!(
        next_line(&test, "1")["detail"],
        "There are uncommitted changes, so nothing was started:\ntests/notes.txt"
    );
    git(&tests, &["commit", "-q", "-a", "-m", "mine"]);
    git(&tests, &["switch", "-q", "-c", "other", "HEAD~1"]);
    fs::write(tests.join("notes.txt"), "theirs").unwrap();
    git(&tests, &["commit", "-q", "-a", "-m", "theirs"]);
    let _ = repository::git(&tests, &["merge", "main"]).output();
    assert_eq!(
        next_line(&test, "1")["detail"],
        "There's a merge open in tests/, so nothing was started."
    );
}

/// A story as Claude drafts it.
fn draft(place: &str, title: &str) -> Value {
    json!({"place": place, "title": title, "description": format!("About {title}."),
        "acceptance_criteria": [format!("{title} works")]})
}

/// What /cad-next says to these drafts once they have these answers.
fn answer_drafts(test: &Test, typed: &str, drafts: &Value, answers: Value) -> Value {
    let shown = test.panel(&next::COMMAND, json!({"typed": typed, "drafts": drafts}));
    let request =
        json!({"typed": typed, "drafts": drafts, "hash": shown["hash"], "answers": answers});
    test.panel(&next::COMMAND, request)
}

#[test]
fn refining_an_item_saves_only_what_gets_a_yes_and_keeps_its_parts_together() {
    let test = Test::new();
    stories(&test, &["Slow page"]);
    test.panel(
        &backlog::COMMAND,
        json!({"typed": "add --bug Reset links break"}),
    );
    let backlog = || test.here(|here| order(&here.look().unwrap()));

    // a bug is asked about its release first
    let this = json!({"typed": "2", "answers": {"Release": "This release"}});
    let write = test.panel(&next::COMMAND, this)["write"].clone();
    assert_eq!(
        write["epic"],
        json!({"title": "Exports", "description": ""})
    );
    assert_eq!(write["other_items"], json!(["Slow page"]));
    assert_eq!(
        write["drafts"],
        json!([{"place": "item 2", "title": "Reset links break", "description": "",
            "acceptance_criteria": []}])
    );

    let split = json!([
        draft("item 2", "Links last"),
        draft("item 2", "Links work once"),
        draft("item 2", "Links say why"),
    ]);
    let shown = test.panel(&next::COMMAND, json!({"typed": "2", "drafts": split}));
    assert_eq!(asked(&shown), ["Draft 1", "Draft 2", "Draft 3"]);
    let first = question(&shown, "Draft 1");
    assert_eq!(first["ask"], "Change item 2 to this?");
    let text = first["reasons"].as_str().unwrap();
    assert!(
        text.starts_with(
            "Title, old:\n\nReset links break\n\nTitle, new:\n\nLinks last\n\n\
             Description:\n\nAbout Links last.\n\nAcceptance criteria:\n\n- Links last works"
        ),
        "{text}"
    );
    assert_eq!(question(&shown, "Draft 2")["ask"], "Add this as a new bug?");
    assert_eq!(backlog(), ["Reset links break", "Slow page"]);

    let answers = json!({"Draft 1": "Yes", "Draft 2": "say for how long", "Draft 3": "Yes"});
    let some = answer_drafts(&test, "2", &split, answers);
    assert_eq!(
        some["saved"],
        "Saved item 2: Links last\nSaved item 3: Links say why"
    );
    assert_eq!(backlog(), ["Links last", "Links say why", "Slow page"]);
    let mut again = draft("before 3", "Links work once");
    again["words"] = json!("say for how long");
    assert_eq!(some["write"]["drafts"], json!([again]));

    let redraft = json!([draft("before 3", "Links work for a day")]);
    let done = answer_drafts(&test, "2", &redraft, json!({"Draft 1": "Yes"}));
    assert_eq!(
        done["saved"],
        "Saved item 4: Links work for a day\nThere's no git repository with a commit here, so nothing can be built. Make one, then /cad-next 2."
    );
    assert_eq!(done["done"], true);
    assert_eq!(
        backlog(),
        [
            "Links last",
            "Links work for a day",
            "Links say why",
            "Slow page"
        ]
    );
}

#[test]
fn a_yes_only_counts_for_the_drafts_it_was_given_for() {
    let test = Test::new();
    stories(&test, &["Slow page"]);
    let shown = json!([draft("item 1", "Load in a second")]);
    let hash = test.panel(&next::COMMAND, json!({"typed": "1", "drafts": shown}))["hash"].clone();
    let other = json!([draft("item 1", "Something else")]);
    let request =
        json!({"typed": "1", "drafts": other, "hash": hash, "answers": {"Draft 1": "Yes"}});
    assert_eq!(asked(&test.panel(&next::COMMAND, request)), ["Draft 1"]);
    assert_eq!(test.rows("title", "backlog"), [json!(["Slow page"])]);
}

#[test]
fn an_epic_is_broken_up_in_build_order_and_asks_which_story_to_start() {
    let mut test = Test::new();
    on_main(&test.project());
    git(&test.project(), &["switch", "-q", "-c", "v7"]);
    test.fill = Some(FULL);
    test.epic("Exports");
    let ask = |request: Value| test.panel(&next::COMMAND, request);
    let begun = ask(json!({"typed": "epic 1", "answers": {"Branch": "v7"}}));
    assert_eq!(begun["write"]["drafts"], json!([{"place": "bottom"}]));

    let drafts = json!([
        draft("bottom", "Write CSV"),
        draft("bottom", "Pick columns"),
        draft("bottom", "Write PDF"),
        draft("bottom", "Send by mail"),
    ]);
    let answers = json!({"Draft 1": "Yes", "Draft 2": "only the three we use",
        "Draft 3": "No", "Draft 4": "Yes"});
    let some = answer_drafts(&test, "epic 1", &drafts, answers);
    assert_eq!(
        some["saved"],
        "Saved item 1: Write CSV\nSaved item 2: Send by mail"
    );
    assert_eq!(some["write"]["drafts"][0]["place"], "before 2");

    let redraft = json!([draft("before 2", "Pick three columns")]);
    let which = answer_drafts(&test, "epic 1", &redraft, json!({"Draft 1": "Yes"}));
    let which = question(&which, "Start");
    assert_eq!(which["choices"], json!(["1", "None for now"]));
    let reasons = which["reasons"].as_str().unwrap();
    assert!(
        reasons.contains("- 1: Write CSV\n- 3: Pick three columns\n- 2: Send by mail"),
        "{reasons}"
    );

    let start = |answer: &str| {
        ask(json!({"typed": "epic 1", "drafts": redraft, "answers": {"Start": answer}}))
    };
    let none = start("None for now");
    assert_eq!(
        none["saved"],
        "Nothing was started. /cad-next 1 starts the first one."
    );
    assert_eq!(none["safe_point"], Value::Null);
    let started = start("3");
    assert_eq!(started["done"], true);
    assert_eq!(started["safe_point"], json!({"clears": true, "item": "3"}));
    assert_eq!(test.rows("id", "backlog").len(), 3);
}

fn plan(tasks: &[&str]) -> Plan {
    Plan::new(tasks.iter().map(|&text| text.to_owned()).collect()).unwrap()
}

fn choice(question: &str, pick: &str, other: &str) -> Choice {
    let pick = Pick::new(pick, &[other.into()], "It's harder to change.".into()).unwrap();
    let why = "It's less code.".into();
    Choice::new(question.into(), why, Some(pick), Case::Everyday).unwrap()
}

fn problem(what: &str) -> Problem {
    Problem {
        what: what.into(),
        fix: "Write the header.".into(),
        downside: "One more line.".into(),
    }
}

/// Something the plan checker finds in a task.
fn found(what: &str) -> Finding {
    Finding {
        place: "Task 1".into(),
        what: what.into(),
        fails: "The file has no names.".into(),
        rule: None,
        verdict: None,
    }
}

/// The judge's word that a finding holds.
fn holds_as(case: Case) -> Verdict {
    Verdict::Holds {
        fix: "Write the header.".into(),
        downside: "One more line.".into(),
        case,
    }
}

fn to_fix(problem: Problem, decided_by: DecidedBy) -> PlanFix {
    PlanFix {
        problem,
        decided_by,
    }
}

/// Settings with OpenAI beside Claude.
fn with_openai() -> Settings {
    let reviewer = OutsideReviewer::read("openai - flagship big-2, balanced mid-1").unwrap();
    Settings {
        reviewers: Some(vec![reviewer]),
        ..Settings::default()
    }
}

/// The project with those settings saved.
fn save_openai(test: &Test) {
    test.here(|here| {
        here.change(|project, db| {
            project.settings = with_openai();
            project.save(db)
        })
        .unwrap();
    });
}

#[test]
fn a_pick_has_one_to_three_other_answers_and_says_why_and_what_it_costs() {
    let pick = |others: &[&str], downside: &str| {
        let others: Vec<String> = others.iter().map(|&one| one.to_owned()).collect();
        Pick::new("A comma", &others, downside.into())
    };
    for others in [
        &[][..],
        &["A tab", "A pipe", "A colon", "A space"],
        &[" A comma "],
        &["A\ntab"],
        &[""],
    ] {
        assert_eq!(pick(others, "Commas get quoted."), Err(PickError::Answers));
    }
    assert_eq!(pick(&["A tab"], " "), Err(PickError::NoDownside));
    let pick = pick(&["A tab"], "Commas get quoted.").unwrap();
    let with = |why: &str, pick| {
        let question = "Which separator?".into();
        Choice::new(question, why.into(), pick, Case::Everyday)
    };
    assert!(with("It's the default.", Some(pick.clone())).is_some());
    assert!(with(" ", Some(pick)).is_none());
    assert!(with("", None).is_some());
}

#[test]
fn a_choice_goes_under_a_task_there_is_and_no_two_ask_the_same() {
    let mut plan = plan(&["Write the file", "Add the button"]);
    let header = || choice("A header row?", "Yes", "No");
    assert_eq!(plan.add(3, header()), Err(AddChoiceError::NoSuchTask));
    assert_eq!(plan.add(2, header()), Ok(()));
    assert_eq!(plan.add(1, header()), Err(AddChoiceError::SameQuestion));
    assert_eq!(plan.tasks[1].choices, [header()]);
}

#[test]
fn everyone_looks_at_a_plan_first_and_without_choices_its_tasks_are_saved() {
    let settings = with_openai();
    let mut planning = Planning::default();
    assert_eq!(planning.next(&settings), Step::Plan);
    planning.take_plan(plan(&["Write the file"]));
    let all = vec![Role::PlanChecker, Role::Reviewer, Role::Outside];
    assert_eq!(planning.next(&settings), Step::Look(all));
    planning.look.plan_check = Some(PlanCheck {
        findings: Vec::new(),
        left_out: Vec::new(),
    });
    planning.look.reviews.push(Review {
        by: Reviewer::Claude,
        findings: Vec::new(),
    });
    assert_eq!(planning.next(&settings), Step::Look(vec![Role::Outside]));
    planning.look.unavailable.push(Unavailable {
        by: Reviewer::OpenAI,
        repository: None,
        why: "no key".into(),
    });
    assert_eq!(planning.next(&settings), Step::CloseLook);
    planning.close_look();
    assert_eq!(planning.next(&settings), Step::SaveTasks);
}

#[test]
fn saved_tasks_end_the_planning_and_keep_what_you_left() {
    let test = Test::new();
    stories(&test, &["Write CSV"]);
    let unsettled = Unsettled {
        left_as_it_is: vec!["No check.".into()],
        planning: Some(Planning {
            plan: Some(plan(&["Write the file", "Add the button"])),
            ..Planning::default()
        }),
        ..Unsettled::default()
    };
    let saved = test.here(|here| {
        here.change_item("1", |item| {
            item.unsettled = Some(unsettled);
            Ok(())
        })
        .unwrap();
        here.change_item("1", |item| Ok(item.save_tasks()?))
            .unwrap();
        here.look().unwrap().item("1").unwrap().unwrap()
    });
    let left = saved.unsettled.unwrap();
    assert_eq!((left.planning, left.left_as_it_is.len()), (None, 1));
    assert!(saved.has_tasks);
    assert_eq!(
        test.rows("backlog_id, state_id, \"order\", description", "task"),
        [
            json!([1, 1, 1, "Write the file"]),
            json!([1, 1, 2, "Add the button"])
        ]
    );
}

#[test]
fn new_text_throws_the_plan_away_and_a_new_title_does_not() {
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.unsettled = Some(Unsettled::default());
    let with = |new: Texts| item.with_text(&new).unwrap().unsettled.is_some();
    assert!(with(Texts {
        title: Some("Export".into()),
        description: Some(String::new()),
        ..Texts::default()
    }));
    assert!(!with(Texts {
        description: Some("With a header".into()),
        ..Texts::default()
    }));
    assert!(!with(Texts {
        acceptance_criteria: Some(vec!["It opens".into()]),
        ..Texts::default()
    }));
}

/// A repository on v7, and a story in it for each of these titles that's ready to be planned.
fn ready(test: &Test, titles: &[&str]) -> PathBuf {
    let project = test.project();
    on_main(&project);
    git(&project, &["switch", "-q", "-c", "v7"]);
    stories(test, titles);
    test.panel(&agile::COMMAND, json!({"typed": "edit 1 --branch v7"}));
    test.here(|here| {
        for number in 1..=titles.len() {
            here.change_item(&number.to_string(), |item| {
                item.criteria.push(Criterion {
                    text: "It works".into(),
                    is_met: false,
                });
                Ok(())
            })
            .unwrap();
        }
    });
    project
}

/// An agent of item 1 calls, with a result or without.
fn agent(test: &Test, role: &str, result: Option<Value>) -> Value {
    let mut request = json!({"typed": "1", "role": role});
    if let Some(result) = result {
        request["result"] = result;
    }
    let input = request.to_string();
    test.send(&test.project(), &next::COMMAND, "agent", &input)
}

fn hand_in(test: &Test, role: &str, result: Value) {
    let answer = agent(test, role, Some(result));
    assert_eq!(answer["saved"], "Saved.", "{answer}");
}

/// Who Claude has to start.
fn starts(answer: &Value) -> Vec<&str> {
    let agents = answer["agents"].as_array().into_iter().flatten();
    agents.map(|one| one["type"].as_str().unwrap()).collect()
}

/// What an outside model gets to read.
fn artifact_of(ask: &ToReview) -> String {
    let work: Value = serde_json::from_str(&ask.piece.work).unwrap();
    work["artifact"].as_str().unwrap().to_owned()
}

/// OpenAI finds one thing in the plan.
fn no_header(_: &Path, _: &Settings, ask: &ToReview) -> Result<Review, Unavailable> {
    assert_eq!(
        (ask.model.as_str(), ask.effort),
        ("mid-1", ReviewEffort::High)
    );
    assert_eq!(artifact_of(ask), "Task 1:\nWrite the file");
    let finding = Finding {
        place: "plan:1".into(),
        what: "No header.".into(),
        fails: "The columns have no names.".into(),
        rule: None,
        verdict: None,
    };
    Ok(Review {
        by: ask.by,
        findings: vec![finding],
    })
}

#[test]
fn an_item_goes_from_the_planner_to_saved_tasks() {
    let mut test = Test::new();
    test.review = no_header;
    ready(&test, &["Write CSV", "Pick columns"]);
    save_openai(&test);
    test.set("review.triggers.plan.tier=balanced");
    test.set("review.triggers.plan.effort=high");
    let go_on = |request: Value| test.panel(&next::COMMAND, request);
    let typed = || json!({"typed": "1"});

    let first = go_on(json!({"typed": "1", "isFirst": true}));
    assert_eq!(first["saved"], "Planning item 1.");
    assert_eq!(starts(&first), ["cadence:cad-planner"]);
    let prompt = first["agents"][0]["prompt"].as_str().unwrap();
    assert!(prompt.contains(r#"cad-next agent <<'CADENCE'"#), "{prompt}");
    assert!(prompt.contains(r#"{"role":"cad-planner","typed":"1"}"#));
    assert_eq!(go_on(typed())["waiting"], json!(["cad-planner"]));
    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["item"]["acceptance_criteria"], json!(["It works"]));
    assert_eq!(order["other_items"], json!(["Pick columns"]));

    // one that can't be used is refused, and the right one can still come
    let empty = agent(&test, "cad-planner", Some(json!({"tasks": []})));
    assert_eq!(empty["reason"], "bad-result");
    hand_in(
        &test,
        "cad-planner",
        json!({"tasks": ["Write the file"], "choices": []}),
    );
    let twice = agent(&test, "cad-planner", None);
    assert_eq!(twice["detail"], "Item 1 isn't waiting for cad-planner");

    let looking = go_on(typed());
    assert_eq!(
        starts(&looking),
        ["cadence:cad-plan-checker-high", "cadence:cad-reviewer"]
    );
    let run = looking["run"].as_str().unwrap();
    assert!(run.contains(r#"{"role":"outside","typed":"1"}"#), "{run}");
    let nothing = || json!({"findings": [], "choices": []});
    hand_in(&test, "cad-plan-checker", nothing());
    hand_in(&test, "cad-reviewer", json!({"findings": []}));
    assert_eq!(agent(&test, "outside", None)["saved"], "Saved.");
    let judging = go_on(typed());
    assert_eq!(judging["saved"], "Trying to prove 1 finding wrong.");
    assert_eq!(starts(&judging), ["cadence:cad-reviewer"]);
    let order = agent(&test, "judge", None);
    assert_eq!(order["findings"][0]["what"], "No header.");
    let verdict = json!({"finding": 1, "wrong": false, "would": "Write the header.",
        "downside": "One more line.", "case": "everyday"});
    hand_in(&test, "judge", json!({"verdicts": [verdict]}));

    let fixing = go_on(typed());
    assert_eq!(fixing["saved"], "Changing the plan of item 1.");
    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["fix"][0]["would"], "Write the header.");
    let separator = json!({"question": "Which separator?", "pick": "A comma", "others": ["A tab"],
        "why": "It's the default.", "downside": "Commas get quoted.", "task": 1});
    let changed = json!({"tasks": ["Write the file with a header"], "choices": [separator]});
    hand_in(&test, "cad-planner", changed);
    assert_eq!(starts(&go_on(typed())), ["cadence:cad-plan-checker-high"]);
    hand_in(&test, "cad-plan-checker", nothing());

    let asking = go_on(typed());
    let shown = question(&asking, "Choice 1");
    assert_eq!(shown["choices"], json!(["A comma", "A tab"]));
    assert_eq!(shown["reasons"], "It's the default.");
    assert_eq!(shown["downside"], "Commas get quoted.");
    let answers = json!({"Choice 1": "A comma (recommended)"});
    let stale = json!({"typed": "1", "hash": "other", "answers": answers});
    assert_eq!(asked(&go_on(stale)), ["Choice 1"]);
    let saved = go_on(json!({"typed": "1", "hash": asking["hash"], "answers": answers}));
    assert_eq!(
        saved["saved"],
        "Saved 1 task for item 1.\nMade cadence/1 and switched to it\nBuilding item 1: 0 of 1 tasks are done."
    );
    assert_eq!(starts(&saved), ["cadence:cad-executor-medium"]);
    assert_eq!(saved["done"], Value::Null);
    assert_eq!(
        test.rows("description", "task"),
        [json!([
            "Write the file with a header\n\nRulings:\n- Which separator? A comma"
        ])]
    );
}

#[test]
fn a_story_too_big_for_one_plan_is_split_or_planned_as_one() {
    let test = Test::new();
    ready(&test, &["Export"]);
    let too_big = || {
        let request = json!({"typed": "1", "isFirst": true});
        test.panel(&next::COMMAND, request);
        let why = json!({"too_big": "It's two exports."});
        hand_in(&test, "cad-planner", why);
        test.panel(&next::COMMAND, json!({"typed": "1"}))
    };
    let splitting = too_big();
    let write = &splitting["write"]["drafts"][0];
    assert_eq!(write["words"], "It's two exports.");
    assert_eq!(write["place"], "item 1");

    let parts = json!([draft("item 1", "Write CSV"), draft("item 1", "Write PDF")]);
    let answers = json!({"Draft 1": "Yes", "Draft 2": "Yes"});
    let split = answer_drafts(&test, "1", &parts, answers);
    assert_eq!(starts(&split), ["cadence:cad-planner"]);
    assert_eq!(
        split["saved"],
        "Saved item 1: Write CSV\nSaved item 2: Write PDF\nPlanning item 1."
    );

    too_big();
    let one = json!([draft("item 1", "Write rows")]);
    let kept = answer_drafts(&test, "1", &one, json!({"Draft 1": "No"}));
    assert_eq!(kept["done"], true);
    let request = json!({"typed": "1", "isFirst": true});
    let planning = test.panel(&next::COMMAND, request);
    assert_eq!(starts(&planning), ["cadence:cad-planner"]);
    assert_eq!(agent(&test, "cad-planner", None)["plan_as_one"], true);
    let again = agent(&test, "cad-planner", Some(json!({"too_big": "It is."})));
    assert_eq!(again["reason"], "bad-result");
}

/// Another Claude Code session that's busy in this folder.
fn busy_in(folder: &Path) -> Session {
    let busy = json!({"pid": 7, "sessionId": "other", "cwd": folder, "status": "busy"});
    serde_json::from_value(busy).unwrap()
}

#[test]
fn nothing_is_planned_while_somebody_works_or_without_a_repository() {
    let mut test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    let request = json!({"typed": "1", "agentsWorking": true}).to_string();
    let working = test.send(&project, &next::COMMAND, "line", &request);
    assert_eq!(
        working["detail"],
        "A Cadence agent is still working in this session"
    );
    test.sessions = vec![busy_in(&project)];
    // nothing is started yet, so it can't be in the way
    let request = json!({"typed": "1", "isFirst": true});
    test.panel(&next::COMMAND, request);
    assert_eq!(
        next_line(&test, "1")["detail"],
        "Another Claude Code session is busy in this project"
    );
    test.sessions.clear();
    fs::remove_dir_all(project.join(".git")).unwrap();
    assert_eq!(
        next_line(&test, "1")["detail"],
        "There's no git repository with a commit here, so nothing can be built"
    );
}

#[test]
fn a_question_only_you_can_answer_says_why_it_is_asked() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    let why = "The story doesn't say who gets it.";
    let mut plan = plan(&["Write the file"]);
    let who = "Who gets the file?".into();
    let only_you = Choice::new(who, why.into(), None, Case::Everyday);
    plan.add(1, only_you.unwrap()).unwrap();
    with_a_plan(&test, plan);
    let asking = test.panel(&next::COMMAND, json!({"typed": "1"}));
    let shown = question(&asking, "Choice 1");
    assert_eq!(
        (&shown["reasons"], &shown["required"]),
        (&json!(why), &json!(true))
    );
}

/// A file written and committed in a repository.
fn commit(folder: &Path, file: &str, text: &str) {
    fs::write(folder.join(file), text).unwrap();
    git(folder, &["add", file]);
    git(folder, &["commit", "-q", "-m", file]);
}

/// Cadence commits too, when it merges, and it has nobody to say it is.
fn knows_who(folder: &Path) {
    git(folder, &["config", "user.name", "t"]);
    git(folder, &["config", "user.email", "t@example.com"]);
}

/// A repository inside the project that the project ignores, standing on a branch of its own.
fn inside(project: &Path, folder: &str) -> PathBuf {
    let inner = project.join(folder);
    repository(&inner, None);
    git(&inner, &["symbolic-ref", "HEAD", "refs/heads/side"]);
    knows_who(&inner);
    commit(&inner, "start.txt", "one");
    commit(project, ".gitignore", &format!("{folder}/\n"));
    inner
}

/// A git hook of this name in a repository, which says why and refuses.
fn refusing_hook(folder: &Path, name: &str) -> PathBuf {
    let hook = folder.join(".git/hooks").join(name);
    write_hook(&hook, "#!/bin/sh\necho 'not today' >&2\nexit 1\n");
    hook
}

/// A hook that runs this.
fn write_hook(hook: &Path, script: &str) {
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(hook, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn branch_name(name: &str) -> BranchName {
    BranchName::new(name).unwrap()
}

/// The branch a repository is on, and whether it has item 1's.
fn standing_of(folder: &Path) -> (String, bool) {
    let current = git(folder, &["branch", "--show-current"]);
    let has_it = !git(folder, &["branch", "--list", "cadence/1"]).is_empty();
    (current, has_it)
}

#[test]
fn an_items_branch_is_made_in_every_repository_or_in_none() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    git(&project, &["switch", "-q", "-c", "v7"]);
    let inner = inside(&project, "tests");
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), None).unwrap();
    let nothing_in_it = test.here(|here| here.look().unwrap());
    let make = || branch.make(&nothing_in_it, &branch_name("v7"));
    let refused = || {
        let why = make().unwrap_err().to_json();
        let detail = why["detail"].as_str().unwrap().to_owned();
        assert!(
            detail.starts_with("Cadence couldn't make cadence/1. Git said:\n"),
            "{detail}"
        );
        assert_eq!(standing_of(&project), ("v7".into(), false));
        assert_eq!(standing_of(&inner), ("side".into(), false));
    };

    git(&inner, &["branch", "cadence"]);
    refused();
    git(&inner, &["branch", "-q", "-d", "cadence"]);
    // this one fails after git has made the branch and switched to it
    let hook = refusing_hook(&inner, "post-checkout");
    refused();
    fs::remove_file(hook).unwrap();

    let came_off = make().unwrap();
    assert_eq!(
        came_off.into_iter().collect::<Vec<_>>(),
        [
            (String::new(), branch_name("v7")),
            ("tests".to_owned(), branch_name("side"))
        ]
    );
    assert_eq!(standing_of(&project), ("cadence/1".into(), true));
    assert_eq!(standing_of(&inner), ("cadence/1".into(), true));
}

fn files(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

fn read(sent: SentReport) -> Result<Report, ReportError> {
    Report::try_from(sent)
}

#[test]
fn a_report_is_one_thing_at_a_time_and_a_new_file_is_committed_or_named() {
    let sent = SentReport::default;
    let passed = || Some("passed".to_owned());
    for two_or_none in [
        sent(),
        SentReport {
            task: Some(1),
            committed: true,
            ..sent()
        },
        SentReport {
            task: Some(1),
            suite: passed(),
            ..sent()
        },
    ] {
        assert_eq!(read(two_or_none), Err(ReportError::NotOneThing));
    }
    for suite in [
        SentReport {
            suite: Some("failed".into()),
            ..sent()
        },
        SentReport {
            suite: passed(),
            failing: vec![problem("It fails.")],
            ..sent()
        },
    ] {
        assert_eq!(read(suite), Err(ReportError::BadSuite));
    }
    let half = Problem {
        downside: " ".into(),
        ..problem("It fails.")
    };
    let failing = SentReport {
        failing: vec![half],
        ..sent()
    };
    assert_eq!(read(failing), Err(ReportError::NotWhole));

    let before = BTreeSet::from(["old.log".to_owned()]);
    let mut building = Building::new(BTreeMap::new(), before);
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    for (order, text) in [(1, "Write the file"), (2, "Add the button")] {
        item.tasks.add(Task::new(text.into(), order)).unwrap();
    }
    let untracked = BTreeSet::from(["old.log".to_owned(), "stray.log".to_owned()]);
    let commits = Commits::from([(String::new(), "abc".to_owned())]);
    let mut take = |sent: SentReport| {
        let report = read(sent).unwrap();
        let is_done = take_report(&mut item, &mut building, report, &commits, &untracked);
        let tasks = item.tasks.all().unwrap();
        let done = tasks.iter().filter(|task| task.is_done).count();
        (is_done, done, building.has_run_suite_on(&commits))
    };
    let task = |number| SentReport {
        task: Some(number),
        ..sent()
    };
    let named = |names: &[&str]| SentReport {
        not_mine: files(names),
        ..sent()
    };
    let new = ReportError::NewFile("stray.log".into());
    assert_eq!(take(task(1)), (Err(new), 0, false));
    let not_new = ReportError::NotNew("stray.lgo".into());
    assert_eq!(take(named(&["stray.lgo"])), (Err(not_new), 0, false));
    // one from before the build can be named too, and it changes nothing
    let both = SentReport {
        task: Some(1),
        ..named(&["old.log", "stray.log"])
    };
    assert_eq!(take(both), (Ok(false), 1, false));
    let none = ReportError::NoSuchTask(3);
    assert_eq!(take(task(3)), (Err(none), 1, false));
    let committed = SentReport {
        committed: true,
        ..sent()
    };
    assert_eq!(take(committed), (Ok(true), 1, false));
    let suite = SentReport {
        suite: passed(),
        ..sent()
    };
    assert_eq!(take(suite), (Ok(true), 1, true));
    let report = read(SentReport {
        failing: vec![problem("It fails.")],
        ..sent()
    });
    assert_eq!(
        report.unwrap().done,
        Some(Done::Suite(vec![problem("It fails.")]))
    );
}

/// Have the item work on this building while it waits for its builder. Gives back what's unsettled after.
fn with_building<T>(
    item: &mut Item,
    building: &mut Building,
    run: impl FnOnce(&mut Item) -> T,
) -> (T, Unsettled) {
    item.unsettled = Some(Unsettled {
        waiting_for: vec![Role::Builder],
        building: Some(building.clone()),
        ..Unsettled::default()
    });
    let made = run(item);
    let unsettled = item.unsettled.take().unwrap();
    *building = unsettled.building.clone().unwrap();
    (made, unsettled)
}

/// Hand the item a report. True means it isn't waiting for its builder anymore.
fn take_report(
    item: &mut Item,
    building: &mut Building,
    report: Report,
    commits: &Commits,
    untracked: &BTreeSet<String>,
) -> Result<bool, ReportError> {
    let (taken, unsettled) = with_building(item, building, |item| {
        item.take(report, None, commits, untracked, &Settings::default())
    });
    match taken {
        Ok(_) => Ok(unsettled.waiting_for.is_empty()),
        Err(NotTaken::Report(why)) => Err(why),
        Err(why) => panic!("{why:?}"),
    }
}

#[test]
fn a_full_builder_hands_the_tasks_that_are_left_to_a_fresh_one() {
    let after = |fill: Option<&str>, tasks_done: &[bool], sent: SentReport| {
        let mut item = Item::new(ItemType::Story, title("Write CSV"));
        for (order, &is_done) in (1..).zip(tasks_done) {
            let mut task = Task::new("Write the file".into(), order);
            task.is_done = is_done;
            item.tasks.add(task).unwrap();
        }
        let mut building = Building {
            to_fix: vec![fix("No header.", None)],
            ..Building::default()
        };
        let fill = fill.and_then(Fill::read);
        let report = read(sent).unwrap();
        let (after, unsettled) = with_building(&mut item, &mut building, |item| {
            let nothing = BTreeSet::new();
            item.take(
                report,
                fill.as_ref(),
                &Commits::new(),
                &nothing,
                &Settings::default(),
            )
        });
        (after.unwrap(), !unsettled.waiting_for.is_empty())
    };
    let task = |number| SentReport {
        task: Some(number),
        ..SentReport::default()
    };
    let open = [false, false];
    assert_eq!(
        after(Some(FULL), &open, task(1)),
        (AfterReport::FreshBuilder, false)
    );
    assert_eq!(
        after(Some(ROOMY), &open, task(1)),
        (AfterReport::GoesOn, true)
    );
    assert_eq!(after(None, &open, task(1)), (AfterReport::GoesOn, true));
    assert_eq!(
        after(Some(FULL), &[true, false], task(2)),
        (AfterReport::GoesOn, true)
    );
    let a_fix = SentReport {
        fix: Some(1),
        ..SentReport::default()
    };
    assert_eq!(after(Some(FULL), &open, a_fix), (AfterReport::GoesOn, true));
    let stuck = SentReport {
        stuck: Some(SentStuck {
            what: "No key.".into(),
            would: "Skip it.".into(),
            downside: "It isn't run.".into(),
            ..SentStuck::default()
        }),
        ..task(1)
    };
    assert_eq!(
        after(Some(FULL), &open, stuck),
        (AfterReport::IsDone, false)
    );
}

#[test]
fn a_fresh_builder_starts_on_the_tasks_a_full_one_left() {
    let after_task_1 = |builder_fill| {
        let mut test = Test::new();
        let project = ready(&test, &["Write CSV"]);
        knows_who(&project);
        with_a_plan(&test, plan(&["Write the file", "Write the header"]));
        go_on_with(&test, false);
        commit(&project, "export.txt", "rows\n");
        test.builder_fill = Some(builder_fill);
        let answer = agent(&test, "cad-executor", Some(json!({"task": 1})));
        (test, answer["saved"].as_str().unwrap().to_owned())
    };
    let (test, saved) = after_task_1(ROOMY);
    assert_eq!(saved, "Saved.");
    let waiting = go_on_with(&test, false);
    assert!(starts(&waiting).is_empty(), "{waiting}");
    assert_eq!(waiting["saved"], "Waiting for cad-executor.");

    let (test, saved) = after_task_1(FULL);
    assert_eq!(
        saved,
        "Saved.\nA fresh builder builds the tasks that are left, so stop here."
    );
    let refused = agent(&test, "cad-executor", Some(json!({"task": 2})));
    assert_eq!(refused["reason"], "not-waiting", "{refused}");

    let fresh = go_on_with(&test, false);
    assert_eq!(fresh["questions"], Value::Null, "{fresh}");
    assert_eq!(starts(&fresh), ["cadence:cad-executor-medium"]);
    assert_eq!(fresh["saved"], "Building item 1: 1 of 2 tasks are done.");
    assert_eq!(
        agent(&test, "cad-executor", None)["tasks"],
        json!([{"task": 1, "text": "Write the file", "done": true},
            {"task": 2, "text": "Write the header", "done": false}])
    );
}

fn fix(what: &str, criterion: Option<&str>) -> Fix {
    Fix {
        problem: problem(what),
        criterion: criterion.map(str::to_owned),
        is_done: false,
    }
}

/// A story with one criterion nobody has seen met, and one task that's done.
fn built() -> Item {
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.criteria.push(Criterion {
        text: "It works".into(),
        is_met: false,
    });
    let task = Task::new("Write the file".into(), 1);
    item.tasks.add(task).unwrap();
    item.tasks.all_mut().unwrap()[0].is_done = true;
    item
}

fn all_committed(commit: &str) -> Standing {
    Standing {
        uncommitted: false,
        has_clash: false,
        commits: Commits::from([(String::new(), commit.to_owned())]),
    }
}

/// What happens next to an item with this building.
fn next_of(item: &mut Item, building: &Building, standing: &Standing) -> Step {
    item.unsettled = Some(Unsettled {
        building: Some(building.clone()),
        ..Unsettled::default()
    });
    item.next(&Settings::default(), standing).unwrap()
}

#[test]
fn a_stuck_builder_is_asked_about_and_a_criterion_cannot_be_left() {
    let mut item = built();
    let standing = all_committed("abc");
    let reword = || Instead::Reword("It works".into());
    assert_eq!(reword().choice(), "Change the criterion");
    let stuck = |fix, task| {
        Some(SentStuck {
            what: "No key.".into(),
            would: "Skip\nit.".into(),
            downside: "It isn't run.".into(),
            task,
            fix,
            design: false,
        })
    };
    let stuck_on = |about| Stuck {
        problem: Problem {
            what: "No key.".into(),
            fix: "Skip it.".into(),
            downside: "It isn't run.".into(),
        },
        about,
    };
    let unmet = fix("Not met: It works", Some("It works"));
    let long = fix("It does two jobs.", None);
    let mut building = Building {
        to_fix: vec![unmet, long],
        job: Job::Fixes,
        ..Building::default()
    };
    let mut take = |building: &mut Building, sent: SentReport| {
        let report = read(sent)?;
        take_report(
            &mut item,
            building,
            report,
            &Commits::new(),
            &BTreeSet::new(),
        )
    };
    for sent in [stuck(Some(3), None), stuck(None, Some(2))] {
        let sent = SentReport {
            stuck: sent,
            ..SentReport::default()
        };
        assert_eq!(
            take(&mut building.clone(), sent),
            Err(ReportError::NoSuchThing)
        );
    }
    let half = SentReport {
        stuck: Some(SentStuck::default()),
        ..SentReport::default()
    };
    assert_eq!(take(&mut building, half), Err(ReportError::NotStuck));
    let beside = SentReport {
        committed: true,
        stuck: stuck(None, None),
        ..SentReport::default()
    };
    assert_eq!(take(&mut building, beside), Err(ReportError::NotOneThing));
    let with_fix = SentReport {
        fix: Some(2),
        stuck: stuck(Some(1), None),
        ..SentReport::default()
    };
    assert_eq!(take(&mut building, with_fix), Ok(true));
    assert!(building.to_fix[1].is_done);
    let asked = |building: &Building, item: &mut Item| next_of(item, building, &standing);
    let only = |about, instead| Step::Ask(vec![Open::Stuck(stuck_on(about), instead)]);
    assert_eq!(asked(&building, &mut item), only(About::Fix(1), reword()));
    for (about, instead) in [
        (About::Fix(2), Instead::LeaveIt),
        (About::Task(1), Instead::LeaveIt),
        (About::Neither, Instead::Stop),
    ] {
        building.stuck = Some(stuck_on(about));
        assert_eq!(asked(&building, &mut item), only(about, instead));
    }
    let mut cut_off = building.clone();
    cut_off.job = Job::Leftovers;
    cut_off.stuck = Some(stuck_on(About::Fix(1)));
    assert_eq!(
        asked(&cut_off, &mut item),
        only(About::Fix(1), Instead::Stop)
    );

    let mut settle = |about, reply| {
        let mut building = building.clone();
        let answer = Answered::Stuck(stuck_on(about), reply);
        let ((), ruled) = with_building(&mut item, &mut building, |item| item.rule(vec![answer]));
        assert_eq!(building.stuck, None);
        (building, ruled.left_as_it_is)
    };
    let (stopped, left) = settle(About::Neither, Reply::Stop);
    assert_eq!((stopped.told.len(), left.len()), (0, 0));
    let (told, _) = settle(About::Neither, Reply::Do("Use a fake one.".into()));
    assert_eq!(told.told, ["No key. Do this: Use a fake one."]);
    assert_eq!(told.decided, told.told);
    let (task, left) = settle(About::Task(1), Reply::LeaveIt);
    assert_eq!(left, ["Task 1: No key."]);
    assert_eq!(
        task.told,
        [
            "Leave task 1 as it is: commit what works of it and take out the rest of your own work, then report the task."
        ]
    );
    let (reworded, left) = settle(About::Fix(1), Reply::Reword("It writes a file".into()));
    assert!(reworded.to_fix[0].is_done && left.is_empty());
    assert_eq!(
        reworded.told,
        ["Fix 1 is off: commit what works of it and take out the rest of your own work."]
    );
    assert_eq!(item.criteria[0].text, "It writes a file");
}

/// The reviewer and the criteria check hand in. The check says the criterion is met or not.
fn look_at_code(item: &mut Item, look: &mut Look, findings: &[&str], is_met: bool) {
    let found = findings.iter().map(|&what| Finding {
        place: "export.rs:1".into(),
        what: what.into(),
        fails: "The file is empty.".into(),
        rule: None,
        verdict: None,
    });
    look.reviews.push(Review {
        by: Reviewer::Claude,
        findings: found.collect(),
    });
    let check = CriterionCheck {
        saw: "It wrote nothing.".into(),
        problem: (!is_met).then(|| problem("Not met: It works")),
    };
    item.take_check(std::slice::from_ref(&check));
    look.criteria = Some(vec![check]);
}

/// Every finding holds up.
fn holds(look: &mut Look) {
    let verdict = Verdict::Holds {
        fix: "Write the rows.".into(),
        downside: "It takes longer.".into(),
        case: Case::Everyday,
    };
    look.judge(vec![verdict; look.findings().count()]);
}

/// One thing the page look found.
fn against_page(what: &str) -> Finding {
    Finding {
        place: "export.rs:1".into(),
        what: what.into(),
        fails: "A change has to be made twice.".into(),
        rule: Some("A function does one job.".into()),
        verdict: None,
    }
}

#[test]
fn after_the_one_look_come_the_fixes_and_the_suite_and_then_the_merge() {
    let mut item = built();
    item.tasks.all_mut().unwrap()[0].is_done = false;
    let mut building = Building::default();
    let build = |job| Step::Build(job);
    let cut_off = Standing {
        uncommitted: true,
        ..all_committed("one")
    };
    assert_eq!(
        next_of(&mut item, &building, &cut_off),
        build(Job::Leftovers)
    );
    let one = all_committed("one");
    assert_eq!(next_of(&mut item, &building, &one), build(Job::Tasks));
    item.tasks.all_mut().unwrap()[0].is_done = true;
    assert_eq!(next_of(&mut item, &building, &one), build(Job::Suite));
    let suite = |item: &mut Item, building: &mut Building, standing: &Standing| {
        let report = read(SentReport {
            suite: Some("passed".into()),
            ..SentReport::default()
        });
        let commits = &standing.commits;
        let taken = take_report(item, building, report.unwrap(), commits, &BTreeSet::new());
        assert_eq!(taken, Ok(true));
        building.look_at(commits);
    };
    suite(&mut item, &mut building, &one);
    let first = Step::Look(vec![Role::Reviewer, Role::PageReviewer, Role::Verifier]);
    assert_eq!(next_of(&mut item, &building, &one), first);
    look_at_code(&mut item, &mut building.look, &["No header."], false);
    building.look.page_review = Some(vec![against_page("It writes and sends.")]);
    assert_eq!(next_of(&mut item, &building, &one), Step::Judge);
    holds(&mut building.look);
    assert_eq!(next_of(&mut item, &building, &one), Step::CloseLook);

    // what the look finds goes to the builder without asking
    with_building(&mut item, &mut building, Item::close_look);
    let fixes = building.to_fix.iter();
    let criteria: Vec<Option<&str>> = fixes.map(|fix| fix.criterion.as_deref()).collect();
    assert_eq!(criteria, [None, None, Some("It works")]);
    let page = &building.to_fix[1];
    let line = "It goes against: A function does one job.";
    assert!(page.problem.what.ends_with(line), "{}", page.problem.what);
    assert_eq!(next_of(&mut item, &building, &one), build(Job::Fixes));
    for number in 1..=3 {
        let report = read(SentReport {
            fix: Some(number),
            ..SentReport::default()
        });
        let commits = &one.commits;
        let report = report.unwrap();
        let taken = take_report(&mut item, &mut building, report, commits, &BTreeSet::new());
        assert_eq!(taken, Ok(false));
    }

    // the suite is all that's left, also without a new commit and with a criterion that wasn't met
    assert_eq!(next_of(&mut item, &building, &one), build(Job::Suite));
    suite(&mut item, &mut building, &one);
    assert!(!item.criteria[0].is_met);
    assert_eq!(next_of(&mut item, &building, &one), Step::Merge);

    // and that goes for new commits too
    let two = all_committed("two");
    assert_eq!(next_of(&mut item, &building, &two), build(Job::Suite));
    suite(&mut item, &mut building, &two);
    assert_eq!(next_of(&mut item, &building, &two), Step::Merge);
}

#[test]
fn new_commits_keep_what_is_against_the_page_without_its_verdict() {
    let mut item = built();
    let mut building = Building::default();
    look_at_code(&mut item, &mut building.look, &["No header."], true);
    building.look.page_review = Some(vec![against_page("It writes and sends.")]);
    holds(&mut building.look);
    building.look_at(&all_committed("two").commits);
    let left: Vec<&Finding> = building.look.findings().collect();
    assert_eq!(left, [&against_page("It writes and sends.")]);
}

#[test]
fn finishing_an_item_closes_it_and_gives_back_what_it_came_to() {
    let mut item = built();
    let criterion = |text: &str, is_met| Criterion {
        text: text.into(),
        is_met,
    };
    item.criteria = vec![
        criterion("It works", true),
        criterion("It has a header", false),
        criterion("It writes a file", false),
    ];
    let commits = all_committed("abc").commits;
    let mut building = Building {
        last_look: Some(LastLook {
            criteria: files(&["It works", "It has a header", "It prints"]),
            saw: files(&[
                "It wrote the rows.",
                "There's no header.",
                "Nothing came out.",
            ]),
        }),
        ..Building::default()
    };
    let report = read(SentReport {
        not_mine: files(&["notes.txt"]),
        ..SentReport::default()
    });
    let untracked = BTreeSet::from(["notes.txt".to_owned()]);
    let taken = take_report(
        &mut item,
        &mut building,
        report.unwrap(),
        &commits,
        &untracked,
    );
    assert_eq!(taken, Ok(false));
    item.unsettled = Some(Unsettled {
        left_as_it_is: vec!["No header.".into()],
        building: Some(building),
        ..Unsettled::default()
    });

    let finished = item.finish();
    assert_eq!(
        finished.criteria,
        [
            (
                "It works".to_owned(),
                CriterionEnd::Met("It wrote the rows.".into())
            ),
            ("It has a header".to_owned(), CriterionEnd::FixedAfterCheck),
            (
                "It writes a file".to_owned(),
                CriterionEnd::ChangedAfterCheck
            ),
        ]
    );
    assert_eq!(
        finished.lines()[1..4],
        [
            "Met: It works - It wrote the rows.",
            "Fixed after the check: It has a header",
            "Changed after the check: It writes a file",
        ]
    );
    assert_eq!(finished.left_as_it_is, ["No header."]);
    assert_eq!(finished.new_files, ["notes.txt"]);
    assert!(item.is_finished);
    assert_eq!(item.unsettled, None);
}

/// The outside model reads what was built, each repository by itself, and finds nothing.
fn reads_the_code(_: &Path, _: &Settings, ask: &ToReview) -> Result<Review, Unavailable> {
    let artifact = artifact_of(ask);
    let project = ["+++ b/export.txt\n", "+rows"];
    let tests = ["+++ b/tests/export.test\n", "+a test"];
    let (own, others, other) = match ask.piece.repository.as_deref() {
        Some("the project") => (project, tests, "tests/"),
        Some("tests/") => (tests, project, "the project"),
        unknown => panic!("nobody changed {unknown:?}"),
    };
    let separately = format!("reviewed separately: {other}\n");
    for part in ["Task 1:\nWrite the file", &separately, own[0], own[1]] {
        assert!(artifact.contains(part), "{artifact}");
    }
    for part in others {
        assert!(!artifact.contains(part), "{artifact}");
    }
    Ok(Review {
        by: ask.by,
        findings: Vec::new(),
    })
}

/// What a call of /cad-next for item 1 comes to.
fn go_on_with(test: &Test, is_first: bool) -> Value {
    let request = json!({"typed": "1", "isFirst": is_first});
    test.panel(&next::COMMAND, request)
}

/// Item 1 with this plan looked over, so the next call saves its tasks.
fn with_a_plan(test: &Test, written: Plan) {
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            let planning = unsettled.planning.get_or_insert_default();
            planning.take_plan(written);
            planning.close_look();
            Ok(())
        })
        .unwrap();
    });
}

/// Item 1 with one task saved, the way planning leaves it.
fn with_a_task(test: &Test) {
    save_a_task(test, "1");
}

/// The same for any item.
fn save_a_task(test: &Test, number: &str) {
    test.here(|here| {
        here.change_item(number, |item| {
            let task = Task::new("Write the file".into(), 1);
            item.tasks.add(task)?;
            item.unsettled = Some(Unsettled::default());
            Ok(())
        })
        .unwrap();
    });
}

#[test]
fn an_item_goes_from_saved_tasks_to_finished_and_merged() {
    let mut test = Test::new();
    test.review = reads_the_code;
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    let inner = inside(&project, "tests");
    with_a_task(&test);
    save_openai(&test);

    let building = go_on_with(&test, true);
    assert_eq!(
        building["saved"],
        "Made cadence/1 and switched to it\nBuilding item 1: 0 of 1 tasks are done."
    );
    assert_eq!(starts(&building), ["cadence:cad-executor-medium"]);
    let item = json!({"id": 1, "type": "story", "title": "Write CSV", "description": "",
        "acceptance_criteria": ["It works"]});
    let epic = json!({"title": "Exports", "description": ""});
    let hand_in_hint = "Run the same command again, with your result under \"result\" in its JSON.";
    let order = |role| agent(&test, role, None);
    assert_eq!(
        order("cad-executor"),
        json!({"ok": true, "saved": "", "item": item, "epic": epic,
            "tasks": [{"task": 1, "text": "Write the file", "done": false}],
            "repositories": [{"folder": ".", "branch": "cadence/1"},
                {"folder": "tests", "branch": "cadence/1"}],
            "write_tests": true, "settled": [], "fix": [], "told": [], "hand_in": hand_in_hint})
    );

    commit(&project, "export.txt", "rows\n");
    commit(&inner, "export.test", "a test\n");
    fs::write(project.join("export.txt"), "half\n").unwrap();
    let refused = agent(&test, "cad-executor", Some(json!({"task": 1})));
    assert_eq!(refused["detail"], "commit these first:\nexport.txt");
    git(&project, &["checkout", "-q", "export.txt"]);
    fs::write(project.join("scratch.txt"), "mine").unwrap();
    let task = json!({"task": 1, "not_mine": ["scratch.txt"]});
    hand_in(&test, "cad-executor", task);
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));

    let looking = go_on_with(&test, false);
    assert_eq!(looking["saved"], "Reviewing and checking item 1.");
    assert_eq!(
        starts(&looking),
        [
            "cadence:cad-reviewer",
            "cadence:cad-reviewer",
            "cadence:cad-verifier"
        ]
    );
    let prompt = looking["agents"][1]["prompt"].as_str().unwrap();
    assert!(prompt.contains(r#""role":"page-reviewer""#), "{prompt}");
    let diff = |folder: &Path| format!("git -C '{}' diff", folder.display());
    let commands = [
        format!("{} v7...cadence/1", diff(&project.join(""))),
        format!("{} side...cadence/1", diff(&inner)),
    ];
    assert_eq!(
        order("cad-reviewer"),
        json!({"ok": true, "saved": "", "item": item, "epic": epic,
            "tasks": ["Write the file"], "settled": [], "dropped": [], "commands": commands,
            "hand_in": hand_in_hint})
    );
    assert_eq!(
        order("page-reviewer"),
        json!({"ok": true, "saved": "", "item": item, "epic": epic,
            "tasks": ["Write the file"], "settled": [], "commands": commands,
            "against_page": true, "write_tests": true, "hand_in": hand_in_hint})
    );
    let mut numbered = item.clone();
    numbered["acceptance_criteria"] = json!([{"criterion": 1, "text": "It works"}]);
    assert_eq!(
        order("cad-verifier"),
        json!({"ok": true, "saved": "", "item": numbered, "epic": epic,
            "tasks": ["Write the file"], "settled": [], "hand_in": hand_in_hint})
    );
    hand_in(&test, "cad-reviewer", json!({"findings": []}));
    hand_in(&test, "page-reviewer", json!({"findings": []}));
    let met = json!({"criterion": 1, "met": true, "saw": "It wrote the rows."});
    hand_in(&test, "cad-verifier", json!({"criteria": [met]}));
    assert_eq!(agent(&test, "outside", None)["saved"], "Saved.");

    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.left_as_it_is.push("No header.".into());
            Ok(())
        })
        .unwrap();
    });

    let agreed = ItemDesign {
        state: DesignState::Agreed,
        ..shown_design(1, Vec::new())
    };
    put_design(&test, agreed.clone());
    let design_file = test.here(|here| here.write_design("1", &agreed.text).unwrap());

    let hook = refusing_hook(&project, "pre-merge-commit");
    let refused = go_on_with(&test, false);
    assert_eq!(refused["done"], true, "{refused}");
    let said = refused["saved"].as_str().unwrap();
    assert!(
        said.starts_with("Item 1 isn't merged. Git said:\nnot today")
            && said.ends_with("\n/cad-next 1 merges it once that's sorted out."),
        "{said}"
    );
    assert_eq!(standing_of(&project), ("cadence/1".into(), true));
    assert_eq!(standing_of(&inner), ("cadence/1".into(), true));
    let saved = test.rows("state_id, unsettled IS NOT NULL", "backlog");
    assert_eq!(saved, [json!([1, 1])]);
    assert!(design_file.exists());
    fs::remove_file(hook).unwrap();

    let end = go_on_with(&test, true);
    assert!(!design_file.exists());
    let came_to = "Item 1 is finished and merged into v7.\n\
        Met: It works - It wrote the rows.\n\
        Left as it is: No header.\n\
        New file, not committed: scratch.txt";
    assert_eq!(
        (&end["done"], &end["saved"]),
        (&json!(true), &json!(came_to))
    );
    for (folder, back) in [(&project, "v7"), (&inner, "side")] {
        assert_eq!(standing_of(folder), (back.into(), false));
        let last = git(folder, &["log", "-1", "--format=%s"]);
        assert_eq!(last, "Merge item 1: Write CSV");
    }
    let saved = test.rows("state_id, unsettled", "backlog");
    assert_eq!(saved, [json!([2, null])]);
}

/// Item 1 with a task and this building, waiting for one agent.
fn waiting_on(test: &Test, role: Role, building: Building) {
    ready(test, &["Write CSV"]);
    with_a_task(test);
    test.here(|here| {
        here.change_item("1", |item| {
            item.unsettled = Some(Unsettled {
                waiting_for: vec![role],
                building: Some(building),
                ..Unsettled::default()
            });
            Ok(())
        })
        .unwrap();
    });
}

#[test]
fn a_finding_against_the_page_names_its_line_and_says_what_is_wrong() {
    let test = Test::new();
    waiting_on(&test, Role::PageReviewer, Building::default());
    let refused = |rule: &str, what: &str| {
        let finding = json!({"where": "export.rs:1", "rule": rule, "what": what,
            "fails": "A change has to be made twice."});
        let result = json!({"findings": [finding]});
        let answer = agent(&test, "page-reviewer", Some(result));
        (answer["reason"].clone(), answer["detail"].clone())
    };
    let bad = |why: &str| (json!("bad-result"), json!(why));
    assert_eq!(
        refused(" ", "It writes and sends."),
        bad("each finding names the line of the page it goes against")
    );
    assert_eq!(
        refused("A function does one job.", ""),
        bad("each finding says what is wrong")
    );
}

#[test]
fn whoever_proves_findings_wrong_gets_the_line_of_the_page_with_them() {
    let test = Test::new();
    let mut building = Building::default();
    let bug = Finding {
        rule: None,
        ..against_page("No header.")
    };
    building.look.reviews.push(Review {
        by: Reviewer::OpenAI,
        findings: vec![bug],
    });
    building.look.page_review = Some(vec![against_page("It writes and sends.")]);
    waiting_on(&test, Role::Judge, building);
    let order = agent(&test, "judge", None);
    assert_eq!(order["write_tests"], true);
    let fails = "A change has to be made twice.";
    assert_eq!(
        order["findings"],
        json!([
            {"finding": 1, "where": "export.rs:1", "what": "No header.", "fails": fails},
            {"finding": 2, "where": "export.rs:1", "what": "It writes and sends.",
                "fails": fails, "rule": "A function does one job."}
        ])
    );
}

/// A commit on another branch, and back to the one you were on.
fn commit_on(folder: &Path, branch: &str, file: &str, text: &str) {
    git(folder, &["switch", "-q", branch]);
    commit(folder, file, text);
    git(folder, &["switch", "-q", "-"]);
}

#[test]
fn coming_back_brings_in_the_epics_branch_and_leaves_a_clash_to_the_builder() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    let new = ItemBranch::new(&project, branch_name("cadence/1"), None).unwrap();
    let nothing_in_it = test.here(|here| here.look().unwrap());
    let merges_into = new.make(&nothing_in_it, &branch_name("v7")).unwrap();
    let building = Building::new(merges_into, BTreeSet::new());
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), Some(&building)).unwrap();
    let text = |file: &str| fs::read_to_string(project.join(file)).unwrap();

    commit_on(&project, "v7", "notes.txt", "two");
    branch.bring_in().unwrap();
    assert_eq!(text("notes.txt"), "two");

    // a file of yours in the way, which git won't write over
    commit_on(&project, "v7", "new.txt", "theirs");
    fs::write(project.join("new.txt"), "mine").unwrap();
    let why = branch.bring_in().unwrap_err().to_json();
    let detail = why["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("Cadence couldn't merge v7 in. Git said:\n")
            && detail.contains("untracked working tree files"),
        "{detail}"
    );
    assert_eq!(text("new.txt"), "mine");
    fs::remove_file(project.join("new.txt")).unwrap();

    commit(&project, "export.txt", "mine");
    // a hook that says no isn't a clash, so nothing stays open for the builder
    let hook = refusing_hook(&project, "pre-merge-commit");
    let why = branch.bring_in().unwrap_err().to_json();
    let detail = why["detail"].as_str().unwrap();
    assert!(detail.contains("not today"), "{detail}");
    assert!(!branch.standing().unwrap().has_clash);
    fs::remove_file(hook).unwrap();

    commit_on(&project, "v7", "export.txt", "theirs");
    branch.bring_in().unwrap();
    let standing = branch.standing().unwrap();
    assert!(standing.has_clash);
    assert_eq!(
        branch.clashing().unwrap(),
        Some(vec!["export.txt".to_owned()])
    );
    let item = Item::new(ItemType::Story, title("Write CSV"));
    let next = item.next(&Settings::default(), &standing).unwrap();
    assert_eq!(next, Step::Build(Job::Clash));
    // and it stays open for the builder, however often you come back
    branch.bring_in().unwrap();
    assert!(branch.standing().unwrap().has_clash);
    commit(&project, "export.txt", "both");

    test.here(|here| {
        here.change_item("1", |item| {
            item.tasks.add(Task::new("Write the file".into(), 1))?;
            item.unsettled = Some(Unsettled {
                building: Some(building),
                ..Unsettled::default()
            });
            Ok(())
        })
        .unwrap();
    });
    let goes_back_to = || {
        let column = "json_extract(unsettled, '$.building.merges_into')";
        test.rows(column, "backlog")[0][0].clone()
    };
    let current = || git(&project, &["branch", "--show-current"]);

    // the epic gets another branch, and the item takes that one in and goes back into it
    git(&project, &["branch", "v8", "v7"]);
    commit_on(&project, "v8", "later.txt", "from v8");
    test.panel(&agile::COMMAND, json!({"typed": "edit 1 --branch v8"}));
    go_on_with(&test, true);
    assert_eq!(goes_back_to(), json!({"": "v8"}));
    assert_eq!(text("later.txt"), "from v8");

    git(&project, &["branch", "-q", "-D", "v8"]);
    assert_eq!(asked(&go_on_with(&test, true)), ["New branch"]);
    let answers = json!({"New branch": "v9"});
    let made = test.panel(&next::COMMAND, json!({"typed": "1", "answers": answers}));
    let saved = made["saved"].as_str().unwrap();
    assert!(
        saved.starts_with("Made v9 from main\nSaved Branch: v9"),
        "{saved}"
    );
    assert_eq!(
        (current(), goes_back_to()),
        ("cadence/1".into(), json!({"": "v9"}))
    );
}

#[test]
fn an_item_is_merged_back_in_every_repository_or_in_none() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    git(&project, &["switch", "-q", "-c", "v7"]);
    knows_who(&project);
    let inner = inside(&project, "tests");
    let new = ItemBranch::new(&project, branch_name("cadence/1"), None).unwrap();
    let nothing_in_it = test.here(|here| here.look().unwrap());
    let merges_into = new.make(&nothing_in_it, &branch_name("v7")).unwrap();
    let building = Building::new(merges_into, BTreeSet::new());
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), Some(&building)).unwrap();
    commit(&project, "export.txt", "mine");
    commit(&inner, "export.test", "a test");
    let side_was_at = git(&inner, &["rev-parse", "side"]);
    let message = "Merge item 1: Write CSV";
    let refused = || {
        let why = branch.merge_back(message).unwrap_err().to_string();
        assert_eq!(standing_of(&project), ("cadence/1".into(), true));
        assert_eq!(standing_of(&inner), ("cadence/1".into(), true));
        assert_eq!(git(&inner, &["rev-parse", "side"]), side_was_at);
        why
    };

    // the one inside is merged by the time the project's switch fails
    let hook = refusing_hook(&project, "post-checkout");
    refused();
    fs::remove_file(hook).unwrap();

    commit_on(&project, "v7", "export.txt", "theirs");
    let why = refused();
    assert!(why.contains("export.txt"), "{why}");
    assert!(!project.join(".git/MERGE_HEAD").exists());

    branch.bring_in().unwrap();
    commit(&project, "export.txt", "both");
    // or git would say it went well and commit nothing
    git(
        &project,
        &["config", "branch.v7.mergeOptions", "--no-commit"],
    );
    branch.merge_back(message).unwrap();
    for (folder, back) in [(&project, "v7"), (&inner, "side")] {
        assert_eq!(standing_of(folder), (back.into(), true));
        assert_eq!(git(folder, &["log", "-1", "--format=%s"]), message);
    }
}

/// An item with a task, made ready to merge without an agent: one call makes its branch, and then it's all
/// saved as done, so the next one finishes it.
fn ready_to_merge(test: &Test, project: &Path, number: &str) {
    let request = json!({"typed": number, "isFirst": true});
    test.panel(&next::COMMAND, request);
    let at = Commits::from([(String::new(), git(project, &["rev-parse", "HEAD"]))]);
    test.here(|here| {
        here.change_item(number, |item| {
            item.tasks.all_mut()?[0].is_done = true;
            item.criteria[0].is_met = true;
            let unsettled = item.unsettled.get_or_insert_default();
            let building = unsettled.building.get_or_insert_default();
            building.suite_run = Some(SuiteRun {
                at: at.clone(),
                failing: Vec::new(),
            });
            building.last_look = Some(LastLook {
                criteria: vec!["It works".into()],
                saw: vec!["It does.".into()],
            });
            building.looking_at = at;
            Ok(())
        })
        .unwrap();
    });
}

#[test]
fn a_test_that_still_fails_after_the_fixes_is_asked_about_and_can_be_left() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    with_a_task(&test);
    ready_to_merge(&test, &project, "1");
    let slow = problem("It's slow.");
    test.here(|here| {
        here.change_item("1", |item| {
            let building = item.unsettled.as_mut().unwrap().building.as_mut();
            let run = building.unwrap().suite_run.as_mut().unwrap();
            run.failing = vec![slow.clone()];
            Ok(())
        })
        .unwrap();
    });
    let first = go_on_with(&test, true);
    assert_eq!(asked(&first), ["Left 1"]);
    assert_eq!(standing_of(&project), ("cadence/1".into(), true));
    let answer = |hash: &Value, answer: &str| {
        let answers = json!({"Left 1": answer});
        let request = json!({"typed": "1", "hash": hash, "answers": answers});
        test.panel(&next::COMMAND, request)
    };

    let fixing = answer(&first["hash"], &slow.fix);
    assert_eq!(fixing["saved"], "Fixing 1 thing in item 1.");
    assert_eq!(starts(&fixing), ["cadence:cad-executor-medium"]);
    hand_in(&test, "cad-executor", json!({"fix": 1}));
    hand_in(&test, "cad-executor", json!({"failing": [slow]}));

    // the old answer was about the last time it failed
    let again = answer(&first["hash"], &slow.fix);
    assert_eq!(asked(&again), ["Left 1"]);
    assert_eq!(starts(&again), [""; 0]);
    let merged = answer(&again["hash"], Instead::LeaveIt.choice());
    assert_eq!(
        merged["saved"],
        "Item 1 is finished and merged into v7.\nMet: It works - It does.\nLeft as it is: It's slow."
    );
}

/// A story that's ready, in an epic of its own with no branch yet.
fn ready_in_a_new_epic(test: &Test, epic: &str, story: &str) {
    test.epic(epic);
    let typed = format!("add --story --epic 2 {story}");
    test.panel(&backlog::COMMAND, json!({"typed": typed}));
    test.here(|here| {
        here.change_item("4", |item| {
            item.criteria.push(Criterion {
                text: "It works".into(),
                is_met: false,
            });
            Ok(())
        })
        .unwrap();
    });
}

#[test]
fn something_else_can_start_while_an_item_stands_on_its_branch() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV", "Pick columns", "Sign in"]);
    knows_who(&project);
    let inner = inside(&project, "tests");
    with_a_task(&test);
    go_on_with(&test, true);
    let pick = |typed: &str| next_line(&test, typed);
    let current = |folder: &Path| git(folder, &["branch", "--show-current"]);
    assert_eq!(current(&project), "cadence/1");

    // what's uncommitted there is the builder's, so only its own item gets past it
    fs::write(project.join("notes.txt"), "half").unwrap();
    assert_eq!(
        pick("2")["detail"],
        "There are uncommitted changes, so nothing was started:\nnotes.txt"
    );
    assert_eq!(pick("1")["ok"], true);
    git(&project, &["checkout", "-q", "notes.txt"]);

    commit(&project, "export.txt", "mine");
    commit_on(&project, "v7", "export.txt", "theirs");
    let _ = repository::git(&project, &["merge", "v7"]).output();
    let stopped = pick("2");
    assert_eq!(
        stopped["detail"],
        "Item 1 has a merge open in the project, so nothing was started."
    );
    assert_eq!(
        stopped["hint"],
        "/cad-next 1 goes on with it. git merge --abort there undoes it and throws away changes in the files that clash."
    );
    assert_eq!(pick("1")["ok"], true);
    git(&project, &["merge", "--abort"]);

    git(&project, &["branch", "cadence/3"]);
    let taken = pick("3");
    assert_eq!(
        (&taken["reason"], &taken["detail"]),
        (
            &json!("branch-taken"),
            &json!("cadence/3 exists already, and item 3 was never started")
        )
    );
    git(&project, &["branch", "-q", "-d", "cadence/3"]);

    // the repository inside leaves item 1's branch before anything else is read there
    let second = test.panel(&next::COMMAND, json!({"typed": "2", "isFirst": true}));
    assert_eq!(
        second["saved"],
        "Switched to v7\nSwitched tests to side\nPlanning item 2."
    );
    assert_eq!(current(&inner), "side");

    // an epic without a branch is offered the one item 1 goes back to, and a new one doesn't come off item 1
    ready_in_a_new_epic(&test, "Imports", "Read CSV");
    git(&project, &["switch", "-q", "cadence/1"]);
    git(&project, &["branch", "-q", "-D", "main"]);
    let asking = test.panel(&next::COMMAND, json!({"typed": "4", "isFirst": true}));
    let offered = question(&asking, "Branch");
    assert_eq!(offered["choices"], json!(["v7", "A new one"]));
    let reasons = offered["reasons"].as_str().unwrap();
    assert!(
        reasons.starts_with("You're on item 1's branch now, and that item goes back into v7."),
        "{reasons}"
    );
    let answers = json!({"Branch": "A new one", "New branch": "imports"});
    let made = test.panel(&next::COMMAND, json!({"typed": "4", "answers": answers}));
    let saved = made["saved"].as_str().unwrap();
    assert!(
        saved.starts_with("Made imports from v7 and switched to it\nSaved Branch: imports"),
        "{saved}"
    );
    let at = |branch: &str| git(&project, &["rev-parse", branch]);
    assert_eq!(at("imports"), at("v7"));
}

#[test]
fn a_cleared_list_is_deleted_when_what_it_is_in_is_saved() {
    let test = Test::new();
    stories(&test, &["One", "Two"]);
    save_a_task(&test, "1");
    save_a_task(&test, "2");
    let saved = || test.rows("backlog_id, description", "task");
    let before = [json!([1, "Write the file"]), json!([2, "Write the file"])];
    test.here(|here| {
        let mut item = here.look().unwrap().item("1").unwrap().unwrap();
        item.tasks.clear();
        assert!(item.tasks.all().unwrap().is_empty());
        item.tasks.add(Task::new("Measure it".into(), 1)).unwrap();
        assert_eq!(saved(), before);

        let after = [json!([2, "Write the file"]), json!([1, "Measure it"])];
        here.change(|_, db| item.save(db)).unwrap();
        assert_eq!(saved(), after);
        // and only that once, or the next save would take the new one too
        here.change(|_, db| item.save(db)).unwrap();
        assert_eq!(saved(), after);
    });
}

#[test]
fn an_item_with_a_branch_and_no_tasks_is_planned_on_that_branch() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    let new = ItemBranch::new(&project, branch_name("cadence/1"), None).unwrap();
    let nothing_in_it = test.here(|here| here.look().unwrap());
    let merges_into = new.make(&nothing_in_it, &branch_name("v7")).unwrap();
    test.here(|here| {
        here.change_item("1", |item| {
            item.unsettled = Some(Unsettled {
                building: Some(Building::new(merges_into, BTreeSet::new())),
                ..Unsettled::default()
            });
            Ok(())
        })
        .unwrap();
    });
    // the epic moves to another branch that's further on, and you're off somewhere else
    git(&project, &["switch", "-q", "v7"]);
    git(&project, &["branch", "v8"]);
    commit_on(&project, "v8", "later.txt", "from v8");
    test.panel(&agile::COMMAND, json!({"typed": "edit 1 --branch v8"}));
    let current = || git(&project, &["branch", "--show-current"]);
    let goes_back_to = || {
        let column = "json_extract(unsettled, '$.building.merges_into')";
        test.rows(column, "backlog")[0][0].clone()
    };

    let planning = go_on_with(&test, true);
    assert_eq!(planning["saved"], "Switched to cadence/1\nPlanning item 1.");
    assert_eq!(starts(&planning), ["cadence:cad-planner"]);
    assert_eq!(current(), "cadence/1");
    assert_eq!(goes_back_to(), json!({"": "v8"}));
    assert!(!project.join("later.txt").exists());

    // too big, so it's drafted there too, and written again there
    hand_in(
        &test,
        "cad-planner",
        json!({"too_big": "It's two exports."}),
    );
    let splitting = go_on_with(&test, false);
    assert_eq!(splitting["write"]["drafts"][0]["place"], "item 1");
    assert_eq!(current(), "cadence/1");
    let one = json!([draft("item 1", "Write rows")]);
    let again = answer_drafts(&test, "1", &one, json!({"Draft 1": "say which rows"}));
    assert_eq!(again["write"]["drafts"][0]["words"], "say which rows");
    assert_eq!(current(), "cadence/1");

    test.here(|here| {
        here.change_item("1", |item| {
            item.tasks.add(Task::new("Write the file".into(), 1))?;
            Ok(())
        })
        .unwrap();
    });
    let building = go_on_with(&test, true);
    assert_eq!(building["saved"], "Building item 1: 0 of 1 tasks are done.");
    assert_eq!(starts(&building), ["cadence:cad-executor-medium"]);
    assert_eq!(current(), "cadence/1");
    assert!(project.join("later.txt").exists());
}

#[test]
fn new_text_starts_a_started_item_over_and_keeps_where_its_branch_goes() {
    let fresh = || {
        let merges_into = BTreeMap::from([
            (String::new(), branch_name("v7")),
            ("tests".to_owned(), branch_name("side")),
        ]);
        let mut building = Building::new(merges_into, BTreeSet::from(["old.txt".to_owned()]));
        let named = Report {
            done: None,
            stuck: None,
            not_the_items: vec!["mine.txt".into()],
        };
        let untracked = BTreeSet::from(["mine.txt".to_owned()]);
        building
            .take(named, false, &Commits::new(), &untracked)
            .unwrap();
        building
    };
    let mut built = fresh();
    built.job = Job::Fixes;
    built.to_fix = vec![fix("No header.", None)];
    built.decided = vec!["Use commas.".into()];
    built.looking_at = Commits::from([(String::new(), "abc".into())]);
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    item.tasks
        .add(Task::new("Write the file".into(), 1))
        .unwrap();
    item.has_tasks = true;
    item.unsettled = Some(Unsettled {
        waiting_for: vec![Role::Builder],
        left_as_it_is: vec!["No check.".into()],
        dropped: vec!["No footer.".into()],
        planning: None,
        building: Some(built),
        design: Some(shown_design(1, Vec::new())),
    });
    let described = || Texts {
        description: Some("With a header".into()),
        ..Texts::default()
    };
    let criteria = Texts {
        acceptance_criteria: Some(vec!["It opens".into()]),
        ..Texts::default()
    };

    for new in [described(), criteria] {
        let over = item.with_text(&new).unwrap();
        assert!(!over.has_tasks && over.tasks.all().unwrap().is_empty());
        assert!(over.tasks.is_cleared());
        let left = Unsettled {
            building: Some(fresh()),
            ..Unsettled::default()
        };
        assert_eq!(over.unsettled, Some(left));
    }

    let renamed = item.with_text(&Texts {
        title: Some("Export".into()),
        ..Texts::default()
    });
    let renamed = renamed.unwrap();
    assert!(renamed.has_tasks && !renamed.tasks.is_cleared());
    assert_eq!(
        (&renamed.tasks, &renamed.unsettled),
        (&item.tasks, &item.unsettled)
    );

    // with no branch yet, it's as if it never started
    item.unsettled = Some(Unsettled {
        planning: Some(Planning::default()),
        ..Unsettled::default()
    });
    assert_eq!(item.with_text(&described()).unwrap().unsettled, None);
}

#[test]
fn the_question_about_new_text_says_when_the_plan_goes_with_it() {
    let test = Test::new();
    stories(&test, &["Write CSV"]);
    let project = test.here(|here| here.look().unwrap());
    let epic = &project.epics.all().unwrap()[0];
    let mut item = project.item("1").unwrap().unwrap();
    let described = Texts {
        description: Some("With a header".into()),
        ..Texts::default()
    };
    let criteria = Texts {
        acceptance_criteria: Some(vec!["It opens".into()]),
        ..Texts::default()
    };
    let renamed = Texts {
        title: Some("Export".into()),
        ..Texts::default()
    };
    let costs = |item: &Item, new: &Texts| item.downside(&item.with_text(new).unwrap());
    let words = "The old text is gone.";
    assert_eq!(epic.downside(&epic.with_text(&described).unwrap()), words);
    assert_eq!(costs(&item, &described), words);

    item.has_tasks = true;
    assert_eq!(costs(&item, &renamed), words);
    let plan_too = "The old text is gone, and so are its tasks and the rulings you've given on its plan. The next /cad-next 1 plans it again from the code on its branch.";
    assert_eq!(costs(&item, &described), plan_too);
    assert_eq!(costs(&item, &criteria), plan_too);

    item.unsettled.get_or_insert_default().design = Some(shown_design(1, Vec::new()));
    let design_too = "The old text is gone, and so are its design, its tasks and the rulings you've given on its plan. The next /cad-next 1 plans it again from the code on its branch.";
    assert_eq!(costs(&item, &described), design_too);
}

/// What the designs in these tests say.
const DESIGNED: &str = "# Exports\n\nIt writes a header row.\n\n```mermaid\nclassDiagram\n  class Export\n```\n\nThat is all.";

/// A design that waits for you, with these questions.
fn shown_design(number: u32, questions: Vec<DesignQuestion>) -> ItemDesign {
    ItemDesign {
        number,
        text: DESIGNED.into(),
        state: DesignState::Waiting {
            questions,
            was_wrong: None,
        },
    }
}

fn about_the_header() -> DesignQuestion {
    DesignQuestion {
        choice: choice("A header row?", "Yes", "No"),
        sentence: Some("It writes a header row.".into()),
    }
}

/// Put a design on item 1, as the planner will.
fn put_design(test: &Test, design: ItemDesign) {
    test.here(|here| {
        here.change_item("1", |item| {
            item.unsettled.get_or_insert_default().design = Some(design);
            Ok(())
        })
        .unwrap();
    });
}

fn design_of(test: &Test) -> Option<ItemDesign> {
    test.here(|here| here.look().unwrap().item("1").unwrap().unwrap())
        .unsettled
        .and_then(|unsettled| unsettled.design)
}

/// Note down what each window that gets opened has in its file.
fn open_windows(test: &mut Test) -> Rc<RefCell<Vec<(PathBuf, String)>>> {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let noted = opened.clone();
    test.window = Box::new(move |file| {
        let text = fs::read_to_string(file).unwrap();
        noted.borrow_mut().push((file.to_owned(), text));
        Ok(())
    });
    opened
}

#[test]
fn a_yes_with_every_pick_agrees_a_design_and_anything_else_is_kept_for_the_planner() {
    let answered = |question: DesignQuestion, answer: &str, words: Option<&str>| {
        let mut design = shown_design(1, vec![question]);
        design.answer(vec![answer.into()], words.map(str::to_owned));
        design
    };
    let taken = answered(about_the_header(), "Yes", None);
    assert_eq!(
        (taken.state, taken.text.as_str()),
        (DesignState::Agreed, DESIGNED)
    );

    let only_you = || {
        let question = "Who gets the file?".into();
        DesignQuestion {
            choice: Choice::new(question, String::new(), None, Case::Everyday).unwrap(),
            sentence: None,
        }
    };
    for (question, answer, words) in [
        (about_the_header(), "No", None),
        (only_you(), "Finance", None),
        (about_the_header(), "Yes", Some("Use tabs.")),
    ] {
        let asked = question.choice.question.clone();
        let kept = DesignState::Different {
            answers: vec![DesignAnswer {
                question: asked,
                answer: answer.into(),
            }],
            words: words.map(str::to_owned),
        };
        assert_eq!(answered(question, answer, words).state, kept);
    }
}

fn new_design(text: &str, wrong: &str) -> NewDesign {
    NewDesign::new(text.into(), Vec::new(), wrong.into()).unwrap()
}

#[test]
fn a_design_or_tasks_that_cant_be_taken_are_refused_with_why() {
    let make = |text: &str, sentence: Option<&str>| {
        let question = DesignQuestion {
            sentence: sentence.map(str::to_owned),
            ..about_the_header()
        };
        NewDesign::new(text.into(), vec![question], String::new())
    };
    assert_eq!(make(" ", None), Err(DesignNotTaken::NoText));
    for sentence in [None, Some(" "), Some("It writes a Header row.")] {
        let why = DesignNotTaken::PickNotInText("A header row?".into());
        assert_eq!(make(DESIGNED, sentence), Err(why));
    }
    let taken = make(DESIGNED, Some("It writes a header row.")).unwrap();

    let on = Settings::default();
    let off = Settings {
        shows_designs: Some(false),
        ..Settings::default()
    };
    let mut item = Item::new(ItemType::Story, title("Write CSV"));
    assert_eq!(
        item.take_design(taken.clone(), &off),
        Err(DesignNotTaken::TurnedOff)
    );
    assert_eq!(item.unsettled, None);
    item.take_design(taken.clone(), &on).unwrap();
    let unsettled = item.unsettled.get_or_insert_default();
    let tasks = || plan(&["Write the file"]);
    assert_eq!(
        unsettled.take_plan(tasks(), &on),
        Err(DesignNotTaken::NoYesYet)
    );
    // with designs turned off, one nobody said yes to is in nobody's way
    assert_eq!(unsettled.take_plan(tasks(), &off), Ok(()));

    let design = unsettled.design.as_mut().unwrap();
    design.answer(vec!["Yes".into()], None);
    assert_eq!(design.change(taken), Err(DesignNotTaken::NoReason));
    assert_eq!(design.number, 1);
}

#[test]
fn a_changed_design_in_place_of_an_agreed_one_takes_the_plan_and_keeps_the_branch() {
    let merges_into = BTreeMap::from([(String::new(), branch_name("v7"))]);
    let building = Building::new(merges_into, BTreeSet::new());
    // the same text again counts too, and an item can be without a branch
    for (text, building) in [
        ("It writes no header row.", Some(building)),
        (DESIGNED, None),
    ] {
        let mut item = Item::new(ItemType::Story, title("Write CSV"));
        item.tasks
            .add(Task::new("Write the file".into(), 1))
            .unwrap();
        item.has_tasks = true;
        item.unsettled = Some(Unsettled {
            planning: Some(Planning::default()),
            building: building.clone(),
            design: Some(ItemDesign {
                state: DesignState::Agreed,
                ..shown_design(1, Vec::new())
            }),
            ..Unsettled::default()
        });

        item.take_design(new_design(text, "No rows."), &Settings::default())
            .unwrap();

        assert!(!item.has_tasks && item.tasks.is_cleared());
        let left = Unsettled {
            building: building.map(Building::start_over),
            design: Some(ItemDesign {
                number: 2,
                text: text.into(),
                state: DesignState::Waiting {
                    questions: Vec::new(),
                    was_wrong: Some("No rows.".into()),
                },
            }),
            ..Unsettled::default()
        };
        assert_eq!(item.unsettled, Some(left));
    }
}

#[test]
fn the_planner_changes_the_design_until_you_say_yes_and_then_writes_the_tasks() {
    let mut test = Test::new();
    ready(&test, &["Write CSV"]);
    let opened = open_windows(&mut test);
    let go_on = |request: Value| test.panel(&next::COMMAND, request);
    let typed = || json!({"typed": "1"});
    let answer = |shown: &Value, answers: Value| {
        go_on(json!({"typed": "1", "hash": shown["hash"], "answers": answers}))
    };
    let header = json!({"question": "A header row?", "pick": "Yes", "others": ["No"],
        "why": "It's less code.", "downside": "It's harder to change.",
        "sentence": "It writes a header row."});
    let designed = |text: &str| json!({"design": {"text": text, "questions": [header]}});

    go_on(json!({"typed": "1", "isFirst": true}));
    let order = agent(&test, "cad-planner", None);
    assert_eq!(
        (&order["show_designs"], &order["design"]),
        (&json!(true), &Value::Null)
    );
    // a design comes on its own
    let mut both = designed(DESIGNED);
    both["tasks"] = json!(["Write the file"]);
    let refused = agent(&test, "cad-planner", Some(both));
    assert_eq!(refused["reason"], "bad-result", "{refused}");
    hand_in(&test, "cad-planner", designed(DESIGNED));

    let first = go_on(typed());
    let no = json!({"Choice 1": "Yes", "Design": "No"});
    let why_not = answer(&first, no.clone());
    assert_eq!(asked(&why_not), ["Different 1"]);
    let mut said = no.clone();
    said["Different 1"] = "Use tabs.".into();
    let changing = answer(&first, said.clone());
    assert_eq!(changing["saved"], "Changing the design of item 1.");

    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["design"], DESIGNED);
    assert_eq!(
        order["change_design"],
        json!({"answers": [{"question": "A header row?", "answer": "Yes"}], "words": "Use tabs."})
    );
    let tasks = json!({"tasks": ["Write the file"]});
    let early = agent(&test, "cad-planner", Some(tasks));
    assert_eq!(
        early["detail"],
        "the user hasn't said yes to the design, so hand in the design, not tasks"
    );
    let tabs = format!("{DESIGNED}\nIt uses tabs.");
    hand_in(&test, "cad-planner", designed(&tabs));

    let second = go_on(typed());
    assert_eq!(
        question(&second, "Design")["reasons"],
        "It's changed to what you said."
    );
    // everything said about version 1 comes along, as agile.md has Claude do
    said["Design"] = "No".into();
    let why_not = answer(&second, said.clone());
    assert_eq!(asked(&why_not), ["Different 2"]);
    said["Different 2"] = "Name the columns.".into();
    answer(&second, said);
    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["change_design"]["words"], "Name the columns.");
    hand_in(&test, "cad-planner", designed(&tabs));

    let third = go_on(typed());
    let writing = answer(&third, json!({"Choice 1": "Yes", "Design": "Yes"}));
    assert_eq!(writing["saved"], "Planning item 1.");
    assert_eq!(starts(&writing), ["cadence:cad-planner"]);
    let order = agent(&test, "cad-planner", None);
    assert_eq!(
        (&order["design"], &order["change_design"]),
        (&json!(tabs), &Value::Null)
    );
    assert_eq!(opened.borrow().len(), 3);
}

/// OpenAI is shown the design in front of the plan, and finds nothing.
fn reads_the_design(_: &Path, _: &Settings, ask: &ToReview) -> Result<Review, Unavailable> {
    let artifact = artifact_of(ask);
    assert_eq!(
        artifact,
        format!("The design the user agreed to:\n\n{DESIGNED}\n\nTask 1:\nWrite the file")
    );
    Ok(Review {
        by: ask.by,
        findings: Vec::new(),
    })
}

#[test]
fn whoever_checks_or_reviews_gets_the_agreed_design_and_the_verifier_doesnt() {
    let mut test = Test::new();
    test.review = reads_the_design;
    ready(&test, &["Write CSV"]);
    save_openai(&test);
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.design = Some(ItemDesign {
                state: DesignState::Agreed,
                ..shown_design(1, Vec::new())
            });
            let planning = unsettled.planning.get_or_insert_default();
            planning.take_plan(plan(&["Write the file"]));
            unsettled.waiting_for = vec![
                Role::PlanChecker,
                Role::Reviewer,
                Role::PageReviewer,
                Role::Verifier,
                Role::Outside,
            ];
            Ok(())
        })
        .unwrap();
    });

    let design = |role: &str| agent(&test, role, None)["design"].clone();
    assert_eq!(design("cad-plan-checker"), DESIGNED);
    assert_eq!(design("cad-reviewer"), DESIGNED);
    assert_eq!(design("page-reviewer"), DESIGNED);
    assert_eq!(design("cad-verifier"), Value::Null);
    assert_eq!(agent(&test, "outside", None)["saved"], "Saved.");

    // and so does whoever proves findings wrong
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            unsettled.waiting_for = vec![Role::Judge];
            Ok(())
        })
        .unwrap();
    });
    let judging = agent(&test, "judge", None);
    assert_eq!(
        (&judging["findings"], &judging["design"]),
        (&json!([]), &json!(DESIGNED))
    );
}

/// The builder can't get past the design.
fn stuck_on_the_design() -> Problem {
    Problem {
        what: "The host can't say that.".into(),
        fix: "Ask it another way.".into(),
        downside: "It takes two calls.".into(),
    }
}

#[test]
fn a_builder_stuck_on_the_design_sends_the_item_back_for_a_new_one() {
    let merges_into = BTreeMap::from([(String::new(), branch_name("v7"))]);
    let building = Building::new(merges_into, BTreeSet::new());
    let on = Settings::default();
    let off = Settings {
        shows_designs: Some(false),
        ..Settings::default()
    };
    let agreed = ItemDesign {
        state: DesignState::Agreed,
        ..shown_design(1, Vec::new())
    };
    let item_with = |design: Option<ItemDesign>| {
        let mut item = Item::new(ItemType::Story, title("Write CSV"));
        item.tasks
            .add(Task::new("Write the file".into(), 1))
            .unwrap();
        item.has_tasks = true;
        item.unsettled = Some(Unsettled {
            waiting_for: vec![Role::Builder],
            building: Some(building.clone()),
            design,
            ..Unsettled::default()
        });
        item
    };
    let report = |item: &mut Item, settings: &Settings| {
        let stuck = Stuck {
            problem: stuck_on_the_design(),
            about: About::Design,
        };
        let report = Report {
            done: None,
            stuck: Some(stuck),
            not_the_items: Vec::new(),
        };
        item.take(report, None, &Commits::new(), &BTreeSet::new(), settings)
    };
    for (design, settings) in [(None, &on), (Some(agreed.clone()), &off)] {
        let why = report(&mut item_with(design), settings).unwrap_err();
        assert!(matches!(why, NotTaken::Report(ReportError::NoDesign)));
    }

    let mut item = item_with(Some(agreed.clone()));
    report(&mut item, &on).unwrap();
    assert!(!item.has_tasks && item.tasks.is_cleared());
    let left = Unsettled {
        building: Some(building.clone().start_over()),
        design: Some(ItemDesign {
            state: DesignState::Wrong(stuck_on_the_design()),
            ..agreed
        }),
        ..Unsettled::default()
    };
    assert_eq!(item.unsettled, Some(left));
    assert_eq!(item.next_to_plan(&on), Step::Plan);

    let tasks = || plan(&["Write the file"]);
    let unsettled = item.unsettled.as_mut().unwrap();
    let refused = Err(DesignNotTaken::NoYesYet);
    assert_eq!(unsettled.take_plan(tasks(), &on), refused);
    // the same text, and the builder's words are reason enough
    item.take_design(new_design(DESIGNED, ""), &on).unwrap();
    let unsettled = item.unsettled.as_mut().unwrap();
    let next = ItemDesign {
        number: 2,
        text: DESIGNED.into(),
        state: DesignState::Waiting {
            questions: Vec::new(),
            was_wrong: Some("The host can't say that.".into()),
        },
    };
    assert_eq!(unsettled.design, Some(next));
    assert_eq!(unsettled.take_plan(tasks(), &on), refused);
    unsettled.design.as_mut().unwrap().answer(Vec::new(), None);
    assert_eq!(unsettled.take_plan(tasks(), &on), Ok(()));
}

#[test]
fn a_builder_stuck_on_the_design_settles_an_open_merge_first() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    let new = ItemBranch::new(&project, branch_name("cadence/1"), None).unwrap();
    let nothing_in_it = test.here(|here| here.look().unwrap());
    let merges_into = new.make(&nothing_in_it, &branch_name("v7")).unwrap();
    let building = Building::new(merges_into, BTreeSet::new());
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), Some(&building)).unwrap();
    commit(&project, "export.txt", "mine");
    commit_on(&project, "v7", "export.txt", "theirs");
    branch.bring_in().unwrap();
    test.here(|here| {
        here.change_item("1", |item| {
            item.tasks.add(Task::new("Write the file".into(), 1))?;
            item.unsettled = Some(Unsettled {
                waiting_for: vec![Role::Builder],
                building: Some(building.clone()),
                design: Some(ItemDesign {
                    state: DesignState::Agreed,
                    ..shown_design(1, Vec::new())
                }),
                ..Unsettled::default()
            });
            Ok(())
        })
        .unwrap();
    });
    assert_eq!(agent(&test, "cad-executor", None)["design"], DESIGNED);
    let problem = stuck_on_the_design();
    let report = json!({"stuck": {"what": problem.what, "would": problem.fix,
        "downside": problem.downside, "design": true, "task": 1}});
    let saved = || {
        (
            test.rows("unsettled", "backlog"),
            test.rows("id", "task").len(),
        )
    };
    let before = saved();

    let refused = agent(&test, "cad-executor", Some(report.clone()));
    assert_eq!(
        refused["detail"],
        "a merge is still open: settle the clash and commit it"
    );
    assert_eq!(saved(), before);

    commit(&project, "export.txt", "both");
    hand_in(&test, "cad-executor", report);
    assert_eq!(test.rows("id", "task").len(), 0);
    let back = test.panel(&next::COMMAND, json!({"typed": "1"}));
    assert_eq!(back["saved"], "Changing the design of item 1.");
    assert_eq!(
        agent(&test, "cad-planner", None)["change_design"],
        json!({"wrong": {"what": "The host can't say that.", "would": "Ask it another way.",
            "downside": "It takes two calls."}})
    );
}

#[test]
fn a_waiting_design_opens_in_the_window_and_only_answers_to_this_version_count() {
    let mut test = Test::new();
    ready(&test, &["Write CSV"]);
    let opened = open_windows(&mut test);
    put_design(&test, shown_design(1, vec![about_the_header()]));
    let pick = || test.panel(&next::COMMAND, json!({"typed": "1", "isFirst": true}));
    let answer = |hash: &Value| {
        let answers = json!({"Choice 1": "Yes", "Design": "Yes"});
        let request = json!({"typed": "1", "hash": hash, "answers": answers});
        test.panel(&next::COMMAND, request)
    };

    let first = pick();
    assert_eq!(
        first["saved"],
        "The design of item 1 is open in its own window."
    );
    assert_eq!(asked(&first), ["Choice 1", "Design"]);
    assert_eq!(
        question(&first, "Choice 1")["reasons"],
        "It's less code.\n\nThe design says: It writes a header row."
    );
    let whether = question(&first, "Design");
    assert_eq!(whether["reasons"], "It's made from the story and the code.");
    let file = test.cadence().join("designs/item-1.md");
    assert_eq!(*opened.borrow(), [(file, DESIGNED.to_owned())]);
    // you closed the panel, and pick it again
    assert_eq!(asked(&pick()), ["Choice 1", "Design"]);
    assert_eq!(opened.borrow().len(), 2);

    // nothing but the number tells these two apart
    put_design(&test, shown_design(2, vec![about_the_header()]));
    let second = pick();
    put_design(&test, shown_design(3, vec![about_the_header()]));
    let stale = answer(&second["hash"]);
    assert_eq!(asked(&stale), ["Choice 1", "Design"]);
    assert_eq!(
        question(&stale, "Design")["reasons"],
        "It's changed to what you said."
    );

    let third = pick();
    test.here(|here| {
        here.change_item("1", |item| {
            item.description = "With a header".into();
            Ok(())
        })
        .unwrap();
    });
    assert_eq!(asked(&answer(&third["hash"])), ["Choice 1", "Design"]);
    assert_eq!(design_of(&test).unwrap().number, 3);
    assert!(design_of(&test).unwrap().waiting().is_some());

    let count = opened.borrow().len();
    let agreed = answer(&pick()["hash"]);
    assert_eq!(agreed["saved"], "Planning item 1.");
    assert_eq!(starts(&agreed), ["cadence:cad-planner"]);
    assert_eq!(design_of(&test).unwrap().state, DesignState::Agreed);
    // the pick opened one, and answering didn't open another
    assert_eq!(opened.borrow().len(), count + 1);
}

#[test]
fn a_window_that_cant_open_stops_the_run_and_the_design_is_shown_the_next_time() {
    let mut test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    test.window = Box::new(|_| Err(DesignError::NotOpened("no screen".into())));
    put_design(&test, shown_design(1, Vec::new()));
    let request = json!({"typed": "1", "isFirst": true, "answers": {"Design": "Yes"}});
    let refused = test.send(&project, &next::COMMAND, "panel", &request.to_string());
    assert_eq!(
        refused,
        json!({"ok": false, "reason": "window", "detail": "no screen", "hint": round::FIX_IT})
    );
    assert_eq!(design_of(&test), Some(shown_design(1, Vec::new())));

    let opened = open_windows(&mut test);
    let request = json!({"typed": "1", "isFirst": true});
    let shown = test.panel(&next::COMMAND, request);
    assert_eq!(asked(&shown), ["Design"]);
    assert_eq!(opened.borrow().len(), 1);
}

#[test]
fn without_the_panel_the_designs_text_comes_with_the_question_and_no_window_opens() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    put_design(&test, shown_design(1, vec![about_the_header()]));
    let file = test.cadence().join("designs/item-1.md");
    let without = format!(
        "# Exports\n\nIt writes a header row.\n\nThe diagram isn't shown here. It's in {} on your computer.\n\nThat is all.",
        file.display()
    );
    let call = |call: &str, request: Value| {
        let answer = test.send(&project, &next::COMMAND, call, &request.to_string());
        assert_eq!(answer["ok"], true, "{answer}");
        answer
    };
    let pick = || json!({"typed": "1", "isFirst": true});

    let boxed = call("box", pick());
    assert_eq!(boxed["saved"], without);
    assert_eq!(fs::read_to_string(&file).unwrap(), DESIGNED);
    fs::remove_file(&file).unwrap();
    assert_eq!(call("print", pick())["saved"], without);
    assert_eq!(fs::read_to_string(&file).unwrap(), DESIGNED);

    let headers = |answer: &Value| -> Vec<Value> {
        let asked = answer["calls"][0]["questions"].as_array().unwrap();
        asked.iter().map(|one| one["header"].clone()).collect()
    };
    let answers = json!({"Choice 1": "Yes"});
    let request = json!({"typed": "1", "hash": boxed["hash"], "answers": answers});
    let rest = call("box", request);
    assert_eq!(rest["saved"], without);
    assert_eq!(headers(&rest), ["Design"]);

    let second = ItemDesign {
        text: "It writes no header row.".into(),
        ..shown_design(2, vec![about_the_header()])
    };
    put_design(&test, second.clone());
    for said in ["Yes", "No"] {
        let answers = json!({"Choice 1": "Yes", "Design": said});
        let request = json!({"typed": "1", "hash": boxed["hash"], "answers": answers});
        let again = call("box", request);
        assert_eq!(again["saved"], "It writes no header row.");
        assert_eq!(headers(&again), ["Choice 1", "Design"]);
        assert_eq!(again["text"], "", "{again}");
    }
    assert_eq!(design_of(&test), Some(second));
}

#[test]
fn an_items_branch_is_left_in_every_repository_on_it_or_in_none() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    git(&project, &["switch", "-q", "-c", "v7"]);
    knows_who(&project);
    let inner = inside(&project, "tests");
    let new = ItemBranch::new(&project, branch_name("cadence/1"), None).unwrap();
    let nothing_in_it = test.here(|here| here.look().unwrap());
    let merges_into = new.make(&nothing_in_it, &branch_name("v7")).unwrap();
    let building = Building::new(merges_into, BTreeSet::new());
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), Some(&building)).unwrap();
    let item = Item::new(ItemType::Story, title("Write CSV"));
    let leave = || branch.leave(&nothing_in_it, &item);
    let refused = || {
        let why = leave().unwrap_err().to_json();
        assert_eq!(standing_of(&project), ("cadence/1".into(), true));
        assert_eq!(standing_of(&inner), ("cadence/1".into(), true));
        why["detail"].as_str().unwrap().to_owned()
    };

    fs::write(inner.join("start.txt"), "half").unwrap();
    assert_eq!(
        refused(),
        "There are uncommitted changes, so nothing was dropped:\ntests/start.txt"
    );
    git(&inner, &["checkout", "-q", "start.txt"]);

    commit(&project, "export.txt", "mine");
    commit_on(&project, "v7", "export.txt", "theirs");
    let _ = repository::git(&project, &["merge", "v7"]).output();
    assert_eq!(
        refused(),
        "There's a merge open in the project, so nothing was dropped."
    );
    git(&project, &["merge", "--abort"]);

    // the project is switched by the time the one inside says no
    let hook = refusing_hook(&inner, "post-checkout");
    // git's words start with what it did before the hook spoke up
    let why = refused();
    assert!(
        why.starts_with("Cadence couldn't switch tests to side. Git said:\n")
            && why.ends_with("\nnot today"),
        "{why}"
    );
    fs::remove_file(hook).unwrap();

    let stays = "Its branch, cadence/1, stays.";
    assert_eq!(
        leave().unwrap(),
        ["Switched to v7", "Switched tests to side", stays]
    );
    assert_eq!(standing_of(&project), ("v7".into(), true));
    assert_eq!(standing_of(&inner), ("side".into(), true));

    // one that's off it already stays put, whatever's lying around there
    git(&project, &["switch", "-q", "cadence/1"]);
    fs::write(inner.join("start.txt"), "half").unwrap();
    assert_eq!(leave().unwrap(), ["Switched to v7", stays]);
    assert_eq!(standing_of(&inner), ("side".into(), true));

    for folder in [&project, &inner] {
        git(folder, &["branch", "-q", "-D", "cadence/1"]);
    }
    assert!(leave().unwrap().is_empty());
}

#[test]
fn a_started_item_is_not_dropped_or_rewritten_while_somebody_works() {
    let test = Test::new();
    stories(&test, &["Write CSV", "Pick columns"]);
    save_a_task(&test, "1");
    let send = |request: Value| {
        let mut request = request;
        request["agentsWorking"] = true.into();
        let input = request.to_string();
        test.send(&test.project(), &backlog::COMMAND, "panel", &input)
    };
    let saved = || test.rows("type_id, title", "backlog");
    for request in [
        json!({"typed": "drop 1"}),
        json!({"typed": "drop 1", "answers": {"Drop": "Yes"}}),
        json!({"typed": "edit 1"}),
        json!({"typed": "edit 1 --bug say how long"}),
        json!({"typed": "edit 1 --bug", "text": {"title": "Export"}}),
    ] {
        let answer = send(request.clone());
        assert_eq!(
            answer["detail"], "A Cadence agent is still working in this session",
            "{request}"
        );
    }
    assert_eq!(
        saved(),
        [json!([1, "Write CSV"]), json!([1, "Pick columns"])]
    );

    assert_eq!(send(json!({"typed": "edit 1 --bug"}))["done"], true);
    assert_eq!(saved()[0], json!([2, "Write CSV"]));
    // item 2 was never started, so there's nothing to be in the way of
    let written = send(json!({"typed": "edit 2 say how long"}));
    assert_eq!(written["write"]["words"], "say how long");
    send(json!({"typed": "drop 2", "answers": {"Drop": "Yes"}}));
    assert_eq!(saved(), [json!([2, "Write CSV"])]);
}

#[test]
fn dropping_a_started_item_leaves_its_branch_and_then_deletes_it() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV", "Slow page"]);
    knows_who(&project);
    let inner = inside(&project, "tests");
    save_a_task(&test, "2");
    // this is where it gets its branch
    test.panel(&next::COMMAND, json!({"typed": "2", "isFirst": true}));
    let drop = || {
        let request = json!({"typed": "drop 2", "answers": {"Drop": "Yes"}}).to_string();
        test.send(&project, &backlog::COMMAND, "panel", &request)
    };
    let left = || (test.rows("id", "backlog"), test.rows("backlog_id", "task"));
    let design_file = test.here(|here| here.write_design("2", "# Slow page").unwrap());

    fs::write(project.join("notes.txt"), "half").unwrap();
    assert_eq!(
        drop()["detail"],
        "There are uncommitted changes, so nothing was dropped:\nnotes.txt"
    );
    assert_eq!(left(), (vec![json!([1]), json!([2])], vec![json!([2])]));
    assert!(design_file.exists());
    git(&project, &["checkout", "-q", "notes.txt"]);

    assert_eq!(
        drop()["saved"],
        "Dropped item 2, \"Slow page\"\nSwitched to v7\nSwitched tests to side\nIts branch, cadence/2, stays."
    );
    assert_eq!(left(), (vec![json!([1])], Vec::new()));
    assert!(!design_file.exists());
    for (folder, back) in [(&project, "v7"), (&inner, "side")] {
        assert_eq!(git(folder, &["branch", "--show-current"]), back);
        assert!(!git(folder, &["branch", "--list", "cadence/2"]).is_empty());
    }
}

/// The design that's in these words, read from a file of the test's own.
fn design(test: &Test, words: &str) -> Design {
    let file = test.project().join("design.md");
    fs::write(&file, words).unwrap();
    Design::read(&file).unwrap()
}

#[test]
fn a_design_is_read_into_its_headings_paragraphs_and_points() {
    let test = Test::new();
    let words = "# A window\n\nIt shows a design.\n- one of them\n12. the twelfth\n";
    let read = design(&test, words);
    let [
        Block::Heading { level: 1, text },
        Block::Paragraph(paragraph),
        Block::Point {
            mark: bullet,
            text: first,
        },
        Block::Point {
            mark: number,
            text: second,
        },
    ] = &read.blocks[..]
    else {
        panic!("{} blocks", read.blocks.len());
    };
    assert_eq!(
        [text, paragraph, bullet, first, number, second],
        [
            "A window",
            "It shows a design.",
            "•",
            "one of them",
            "12.",
            "the twelfth"
        ]
    );
    assert_eq!(read.title(), "A window");
    assert_eq!(design(&test, "No heading here.").title(), "Design");
}

#[test]
fn a_line_shows_bold_in_the_bright_color_and_code_in_the_code_font() {
    let job = styled("Say **why** with `answer()`.", 900.0);
    let shown: Vec<(&str, Color32, FontFamily)> = job
        .sections
        .iter()
        .map(|part| {
            let FontId { family, .. } = part.format.font_id.clone();
            let range = part.byte_range.start.0..part.byte_range.end.0;
            (&job.text[range], part.format.color, family)
        })
        .collect();
    let plain = FontFamily::Proportional;
    assert_eq!(
        shown,
        [
            ("Say ", INK, plain.clone()),
            ("why", BRIGHT, plain.clone()),
            (" with ", INK, plain.clone()),
            ("answer()", CODE, FontFamily::Monospace),
            (".", INK, plain),
        ]
    );
}

#[test]
fn all_six_kinds_of_diagram_are_drawn() {
    // a kind that's missing from Cargo.toml only shows when one is drawn
    let sources = [
        "classDiagram\nA --> B",
        "sequenceDiagram\nA->>B: hello",
        "erDiagram\nA ||--o{ B : has",
        "flowchart TB\nA --> B",
        "swimlane-beta LR\nsubgraph You\nA[One]\nend\nsubgraph Them\nB[Two]\nend\nA --> B",
        "stateDiagram-v2\n[*] --> A\nA --> [*]",
    ];
    let words = sources.map(|source| format!("```mermaid\n{source}\n```\n"));
    let read = design(&Test::new(), &words.concat());
    assert_eq!(read.blocks.len(), sources.len());
    for (block, source) in read.blocks.iter().zip(sources) {
        let Block::Diagram(Diagram { drawn, .. }) = block else {
            panic!("{source} isn't a diagram");
        };
        assert!(drawn.is_ok(), "{source}: {:?}", drawn.as_ref().err());
    }
}

#[test]
fn a_diagram_gets_smaller_to_fit_its_room_and_never_larger() {
    let picture = vec2(1000.0, 400.0);
    assert_eq!(shown_size(picture, 425.0), vec2(425.0, 170.0));
    assert_eq!(shown_size(picture, 2000.0), vec2(850.0, 340.0));
}

#[test]
fn a_diagram_that_cant_be_drawn_keeps_mermans_words_and_what_follows_it() {
    let words = "Before.\n```mermaid\nnot a diagram\n```\nAfter.\n";
    let read = design(&Test::new(), words);
    let [
        Block::Paragraph(before),
        Block::Diagram(Diagram {
            drawn: Err(why), ..
        }),
        Block::Paragraph(after),
    ] = &read.blocks[..]
    else {
        panic!("{} blocks", read.blocks.len());
    };
    assert_eq!([before.as_str(), after], ["Before.", "After."]);
    assert_eq!(why.to_string(), "no Mermaid diagram detected");
}

#[test]
fn a_design_that_cant_be_read_is_refused_with_the_systems_words() {
    let test = Test::new();
    let missing = test.project().join("design.md");
    for file in [missing.to_str().unwrap(), ""] {
        let words = fs::read_to_string(file).unwrap_err();
        assert_eq!(
            answer("design", file).unwrap(),
            json!({
                "ok": false,
                "reason": "design",
                "detail": format!("can't read {file}: {words}"),
                "hint": round::FIX_IT,
            })
        );
    }
}

#[test]
fn a_window_that_cant_open_is_refused_with_eframes_words() {
    let error = DesignError::NoWindow(eframe::Error::AppCreation("no screen".into()));
    assert_eq!(
        round::Refusal::from(error).to_json(),
        json!({
            "ok": false,
            "reason": "window",
            "detail": "app creation error: no screen",
            "hint": round::FIX_IT,
        })
    );
}

#[test]
fn the_usage_answer_names_design_with_the_other_commands() {
    assert_eq!(
        answer("cad-nothing", "").unwrap()["detail"],
        "the commands are cad-agile, cad-backlog, cad-config, cad-next, cad-release, design, project"
    );
}

/// A project on v7 with one finished item, and its work committed there.
fn finished_project(test: &Test) -> PathBuf {
    let project = ready(test, &["Write CSV"]);
    knows_who(&project);
    commit(&project, "csv.txt", "rows");
    finish(test, &["1"]);
    project
}

/// A bare repository that this project pushes to, with its main on it.
fn with_remote(test: &Test, project: &Path, name: &str) -> PathBuf {
    let remote = test.base.join(name);
    fs::create_dir(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare"]);
    git(&remote, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let address = remote.to_str().unwrap();
    git(project, &["remote", "add", "origin", address]);
    git(project, &["push", "-q", "origin", "main"]);
    remote
}

fn main_branch(project: &Path) -> MainBranch {
    MainBranch {
        name: branch_name("main"),
        repository: Repository::at(project).unwrap().unwrap(),
    }
}

/// What typing /cad-release and this comes to.
fn release_line(test: &Test, typed: &str) -> Value {
    let request = json!({"typed": typed}).to_string();
    test.send(&test.project(), &releasing::COMMAND, "line", &request)
}

fn current_branch(folder: &Path) -> String {
    git(folder, &["branch", "--show-current"])
}

#[test]
fn main_takes_a_release_in_one_merge_commit() {
    let test = Test::new();
    let project = finished_project(&test);
    with_remote(&test, &project, "remote.git");
    let take = || {
        test.here(|here| {
            let version = Version::new("v7.0.0").unwrap();
            let release = here.look().unwrap().release(version, branch_name("v7"));
            let commit = git(&project, &["rev-parse", "v7"]);
            let mut release = release.unwrap();
            main_branch(&project)
                .take(here, &mut release, &commit)
                .unwrap();
        });
    };
    let is_taken = |on: &str| {
        let merges = git(&project, &["log", "--merges", "--format=%s", "main"]);
        assert_eq!(merges, "Release v7.0.0");
        let at = |name: &str| git(&project, &["rev-parse", name]);
        assert_eq!(at("v7.0.0^{commit}"), at("main"));
        assert_eq!(current_branch(&project), on);
        assert_eq!(git(&project, &["status", "--porcelain"]), "");
    };

    take();
    is_taken("v7");
    let tag = git(&project, &["tag", "-l", "--format=%(contents)", "v7.0.0"]);
    assert_eq!(tag, "Release v7.0.0\n\nExports\n- Write CSV");
    assert_eq!(test.rows("released_in", "backlog"), [json!(["v7.0.0"])]);

    // more work under the same version, and standing on main this time
    commit(&project, "more.txt", "more");
    git(&project, &["switch", "-q", "main"]);
    take();
    is_taken("main");
    assert!(project.join("more.txt").exists());
}

/// A reference-transaction hook that refuses a change to the refs this pattern finds, and nothing else.
fn guarding(refs: &str) -> String {
    format!(
        "#!/bin/sh\nif [ \"$1\" = prepared ] && grep -q '{refs}'; then echo 'not today' >&2; exit 1; fi\n"
    )
}

#[test]
fn a_refused_release_leaves_everything_as_it_was() {
    let mut test = Test::new();
    let project = finished_project(&test);
    commit(&project, "package.json", "0.9.0");
    test.set("git.release_files=true");
    test.script = Box::new(|folder, name, args, _| {
        assert_eq!(
            (name, args),
            ("release-files.mjs", &["--version", "7.0.0"][..])
        );
        fs::write(folder.join("package.json"), "7.0.0").unwrap();
        json!({"ok": true, "changed": ["package.json"]})
    });
    git(&project, &["switch", "-q", "main"]);
    commit(&project, "csv.txt", "other rows");
    git(&project, &["switch", "-q", "v7"]);
    let as_it_is = || {
        (
            git(&project, &["for-each-ref"]),
            current_branch(&project),
            git(&project, &["status", "--porcelain"]),
            fs::read_to_string(project.join("csv.txt")).unwrap(),
            test.rows("released_in", "backlog"),
        )
    };
    let refused = |what: &str, words: &str| {
        let before = as_it_is();
        let answer = release_line(&test, "v7.0.0");
        let detail = answer["detail"].as_str().unwrap();
        let start = format!(
            "Nothing has been released yet. Git couldn't {what}, and this is what it said:"
        );
        assert!(detail.starts_with(&start), "{detail}");
        assert!(detail.contains(words), "{detail}");
        assert!(detail.ends_with("Once that's sorted, run /cad-release again."));
        assert_eq!(as_it_is(), before);
    };

    refused("merge v7 into main", "CONFLICT");
    git(&project, &["branch", "-q", "-f", "main", "main~1"]);
    let hook = refusing_hook(&project, "pre-commit");
    refused("commit the new version on v7", "not today");
    fs::remove_file(hook).unwrap();
    let hook = refusing_hook(&project, "reference-transaction");
    fs::write(&hook, guarding(" refs/tags/")).unwrap();
    refused("tag v7.0.0", "not today");
    // main is the last to move, and takes the rest back with it
    fs::write(&hook, guarding(" refs/heads/main$")).unwrap();
    refused("merge v7 into main", "not today");

    fs::remove_file(hook).unwrap();
    let released = release_line(&test, "v7.0.0");
    assert_eq!(released["done"], true, "{released}");
    assert_eq!(test.rows("released_in", "backlog"), [json!(["v7.0.0"])]);
    assert_eq!(git(&project, &["show", "v7.0.0:package.json"]), "7.0.0");
    assert_eq!(
        git(&project, &["log", "-1", "--format=%s", "v7"]),
        "chore: set release v7.0.0 files"
    );
}

#[test]
fn main_catches_up_unless_it_has_commits_of_its_own() {
    let test = Test::new();
    let project = finished_project(&test);
    let remote = with_remote(&test, &project, "remote.git");
    let other = test.base.join("other");
    git(&test.base, &["clone", "-q", "remote.git", "other"]);
    knows_who(&other);
    commit(&other, "theirs.txt", "theirs");
    git(&other, &["push", "-q", "origin", "main"]);

    let main = main_branch(&project);
    assert!(main.own_commits(None).unwrap().is_empty());
    // standing on main, your files follow
    git(&project, &["switch", "-q", "main"]);
    main.catch_up().unwrap();
    assert!(project.join("theirs.txt").exists());
    assert_eq!(current_branch(&project), "main");
    assert_eq!(git(&project, &["status", "--porcelain"]), "");

    commit(&project, "mine.txt", "mine");
    let mine = git(&project, &["log", "-1", "--format=%h %s"]);
    git(&project, &["switch", "-q", "v7"]);
    let at = git(&project, &["rev-parse", "main"]);
    let own = Stop::OwnCommits(vec![mine]);
    assert_eq!(release_line(&test, "v7.0.0")["detail"], own.text());
    assert_eq!(git(&project, &["rev-parse", "main"]), at);

    // a remote without a main has none of yours
    git(&remote, &["update-ref", "-d", "refs/heads/main"]);
    let all = git(&project, &["rev-list", "--count", "main"]);
    assert_eq!(main.own_commits(None).unwrap().len().to_string(), all);
}

#[test]
fn every_ending_says_what_was_agreed() {
    let epic = Epic::new(
        title("Exports"),
        String::new(),
        EpicKind::Finishes(None),
        None,
    );
    let item = Item::new(ItemType::Story, title("Write CSV"));
    let release = || Release {
        version: Version::new("v7.0.0").unwrap(),
        branch: branch_name("v7"),
        items: vec![(epic.clone(), item.clone())],
    };
    let said = [
        (
            Ending::NoRemote(release()),
            "v7.0.0 has been released. This project doesn't have a remote, so it is only local.\n\nExports\n- Write CSV",
        ),
        (
            Ending::Stopped(Stop::NoMain),
            "Cadence couldn't tell which branch is your main one. Set git.base_branch with /cad-config, then run /cad-release again.",
        ),
        (
            Ending::Stopped(Stop::OwnCommits(files(&[
                "1a2b3c4 Fix it",
                "5d6e7f8 And that",
            ]))),
            "Nothing has been released yet, because your main branch has commits that aren't on the remote:\n1a2b3c4 Fix it\n5d6e7f8 And that\nPush them or move them to another branch, then run /cad-release again.",
        ),
        (
            Ending::Stopped(Stop::Unreachable("fatal: no route".into())),
            "Nothing has been released yet, because Cadence couldn't reach the remote. Git said:\nfatal: no route\nRun /cad-release again once that's working.",
        ),
        (
            Ending::NothingFinished,
            "There's nothing finished on this branch to release yet. Switch to the branch you want to release, or run /cad-next to build the next item.",
        ),
        (
            Ending::Stopped(Stop::Unclean(Unclean::OpenMerge)),
            "There's a merge open in the project, so nothing was released.",
        ),
        (
            Ending::Stopped(Stop::Unclean(Unclean::Uncommitted(files(&[
                "a.txt", "b.txt",
            ])))),
            "Nothing has been released yet, because you have uncommitted changes:\na.txt\nb.txt\nCommit or stash them, then run /cad-release again.",
        ),
        (
            Ending::Stopped(Stop::GitRefused {
                what: "merge v7 into main".into(),
                words: "CONFLICT".into(),
            }),
            "Nothing has been released yet. Git couldn't merge v7 into main, and this is what it said:\nCONFLICT\nOnce that's sorted, run /cad-release again.",
        ),
        (
            Ending::Stopped(Stop::Files {
                detail: "CHANGELOG.md has no entries for 7.0.0".into(),
                hint: "Add them under Unreleased and commit them".into(),
            }),
            "Nothing has been released yet, because CHANGELOG.md has no entries for 7.0.0. Add them under Unreleased and commit them, then run /cad-release again.",
        ),
        (
            Ending::Released(release()),
            "v7.0.0 has been released, and everything is up to date on the remote.\n\nExports\n- Write CSV",
        ),
        (
            Ending::Stopped(Stop::OtherVersion(Version::new("v7.0.0").unwrap())),
            "v7.0.0 has not been released yet, so let's finish that one first. Run /cad-release and it'll pick up where it left off.",
        ),
        (
            Ending::NeedsRequest(Version::new("v7.0.0").unwrap()),
            "v7.0.0 is merged and tagged on your machine. Your main branch needs a request, and for now Cadence can only handle that on GitHub. Open one yourself and merge it with a merge commit, then run /cad-release again and it'll push the tag.",
        ),
        (
            Ending::PushFailed {
                version: Version::new("v7.0.0").unwrap(),
                words: "fatal: no access".into(),
            },
            "v7.0.0 has not been released. Git couldn't push it, and this is what it said:\nfatal: no access\nOnce that's sorted, run /cad-release again and it'll pick up from there.",
        ),
        (
            Ending::OnItsWay(Version::new("v7.0.0").unwrap()),
            "v7.0.0 is on its way, and you can follow it in the panel. Closing the panel doesn't stop the release.",
        ),
        (
            Ending::CheckFailed {
                version: version("v7.0.0"),
                branch: branch_name("v7"),
                job: HostJob {
                    link: Some("https://github.com/team/app/actions/runs/5/job/9".into()),
                    ..HostJob::new("self-verify", JobState::Failed)
                },
            },
            "v7.0.0 has not been released because self-verify failed. You can look at the run here:\nhttps://github.com/team/app/actions/runs/5/job/9",
        ),
        (
            Ending::HostRefused {
                version: version("v7.0.0"),
                words: "Merge commits are not allowed".into(),
            },
            "v7.0.0 has not been released. GitHub wouldn't merge it, and this is what it said:\nMerge commits are not allowed\nOnce that's sorted, run /cad-release again and it'll pick up from there.",
        ),
        (
            Ending::JobFailed {
                version: version("v7.0.0"),
                job: HostJob {
                    link: Some("https://github.com/team/app/actions/runs/7/job/3".into()),
                    ..HostJob::new("guard", JobState::Failed)
                },
            },
            "v7.0.0 is on the remote, but its release job failed at guard. You can see what happened and rerun it here:\nhttps://github.com/team/app/actions/runs/7/job/3",
        ),
        (
            Ending::NoGh(version("v7.0.0")),
            "v7.0.0 has not been released. Your main branch needs a pull request, and Cadence needs GitHub's gh command for that. Install it and sign in with gh auth login, then run /cad-release again and it'll pick up from there.",
        ),
    ];
    for (ending, text) in said {
        assert_eq!(ending.text(), text);
    }

    // bringing a released patch into the working branch
    let patch = || branch_name("patch-6.0.3");
    let into = |names: &[&str]| {
        names
            .iter()
            .map(|&name| branch_name(name))
            .collect::<Vec<_>>()
    };
    let not_in = |why| Ending::NotBroughtIn {
        patch: patch(),
        branches: into(&["v7"]),
        why,
    };
    let clash = || Clash {
        patch: patch(),
        branch: branch_name("v7"),
        files: files(&["a.txt", "b.txt"]),
        back: "patch-6.0.3".into(),
    };
    let said = [
        (
            Ending::BroughtIn {
                patch: patch(),
                branches: into(&["v7"]),
            },
            "patch-6.0.3 is in v7 now.",
        ),
        (
            Ending::BroughtIn {
                patch: patch(),
                branches: into(&["v7", "v8", "v9"]),
            },
            "patch-6.0.3 is in v7, v8 and v9 now.",
        ),
        (
            not_in(NotIn::NotNow),
            "patch-6.0.3 isn't in v7 yet. Merge it yourself, or run /cad-release on patch-6.0.3 and it asks again.",
        ),
        (
            Ending::NotBroughtIn {
                patch: patch(),
                branches: into(&["v7", "v8"]),
                why: NotIn::NotNow,
            },
            "patch-6.0.3 isn't in v7 or v8 yet. Merge it yourself, or run /cad-release on patch-6.0.3 and it asks again.",
        ),
        (
            not_in(NotIn::Unclean(Unclean::OpenMerge)),
            "There's a merge open in the project, so patch-6.0.3 isn't in v7 yet.",
        ),
        (
            not_in(NotIn::Unclean(Unclean::Uncommitted(files(&[
                "a.txt", "b.txt",
            ])))),
            "patch-6.0.3 isn't in v7 yet, because you have uncommitted changes:\na.txt\nb.txt\nCommit or stash them, then run /cad-release on patch-6.0.3.",
        ),
        (
            not_in(NotIn::GitRefused("fatal: no".into())),
            "patch-6.0.3 isn't in v7 yet. Git couldn't merge it, and this is what it said:\nfatal: no\nOnce that's sorted, run /cad-release on patch-6.0.3.",
        ),
        (
            Ending::ClaudeSettles(clash()),
            "patch-6.0.3 and v7 clash, and Claude is settling it now.",
        ),
        (
            Ending::YouSettle(clash()),
            "The merge of patch-6.0.3 is open on v7, and these files clash:\na.txt\nb.txt\nSettle them and commit, and it's in.",
        ),
    ];
    for (ending, text) in said {
        assert_eq!(ending.text(), text);
    }

    // and nothing gets put behind one that stops a release
    let test = Test::new();
    let project = finished_project(&test);
    let stops = |stop: Stop| {
        let answer = release_line(&test, "v7.0.0");
        assert_eq!(
            (&answer["detail"], &answer["hint"]),
            (&json!(stop.text()), &json!(""))
        );
    };
    git(&project, &["branch", "-q", "-m", "main", "trunk"]);
    stops(Stop::NoMain);
    git(&project, &["branch", "-q", "-m", "trunk", "main"]);
    git(&project, &["switch", "-q", "main"]);
    commit(&project, "csv.txt", "other rows");
    git(&project, &["switch", "-q", "v7"]);
    let _ = repository::git(&project, &["merge", "main"]).output();
    stops(Stop::Unclean(Unclean::OpenMerge));
    git(&project, &["merge", "--abort"]);
    git(&project, &["remote", "add", "origin", "../nowhere"]);
    let words = main_branch(&project).own_commits(None).unwrap_err();
    stops(Stop::Unreachable(GitError::from(words).to_string()));
}

#[test]
fn a_release_asks_only_for_its_version() {
    let test = Test::new();
    let ask = |typed: &str, answers: Value| {
        let request = json!({"typed": typed, "answers": answers});
        test.panel(&releasing::COMMAND, request)
    };
    assert_eq!(
        ask("", json!({}))["text"],
        "There's no project here yet. /cad-agile adds your first epic."
    );
    let project = ready(&test, &["Write CSV"]);
    knows_who(&project);
    assert_eq!(ask("", json!({}))["text"], Ending::NothingFinished.text());
    commit(&project, "csv.txt", "rows");
    finish(&test, &["1"]);
    inside(&project, "tests");
    git(&project, &["tag", "v6.0.2", "main"]);

    let first = ask("", json!({}));
    assert_eq!(asked(&first), ["Version"]);
    let version = question(&first, "Version");
    assert_eq!(
        version["ask"],
        "These finished items on v7 will ship:\n- 1  story  Write CSV  1 Exports\n\nThe last tag on main is v6.0.2.\n\ntests/ is its own repository, so its commits aren't part of this release.\n\nWhat version is this release?"
    );
    assert_eq!(
        version["reasons"],
        "Once it's out, Cadence can't take it back."
    );

    for (version, why) in [
        (
            "7 0",
            "Git can't use \"7 0\" as a tag. Use letters, digits, dots, dashes, underscores and plus signs, such as v7.0.0.",
        ),
        (
            "v6.0.2",
            "There's already a tag called v6.0.2, so pick another version.",
        ),
        (
            "v7",
            "There's already a branch called v7, and git would mix the two up, so pick another version.",
        ),
    ] {
        for answer in [
            ask(version, json!({})),
            ask("", json!({"Version": version})),
        ] {
            assert_eq!(
                question(&answer, "Version")["reasons"],
                format!("{why}\n\nOnce it's out, Cadence can't take it back.")
            );
        }
    }

    let working = json!({"typed": "v7.0.0", "agentsWorking": true}).to_string();
    let busy = test.send(&project, &releasing::COMMAND, "panel", &working);
    assert_eq!(
        busy["hint"],
        "wait for it to finish, then try again; nothing was released"
    );
    fs::write(project.join("csv.txt"), "more rows").unwrap();
    let refused = test.send(&project, &releasing::COMMAND, "panel", "{}");
    assert_eq!(
        refused["detail"],
        Stop::Unclean(Unclean::Uncommitted(files(&["csv.txt"]))).text()
    );
    assert!(git(&project, &["tag", "-l", "v7.0.0"]).is_empty());
}

/// A remote that won't take anything on its main.
fn guarded(remote: &Path) -> PathBuf {
    let hook = remote.join("hooks/pre-receive");
    let script =
        "#!/bin/sh\nif grep -q ' refs/heads/main$'; then echo 'not today' >&2; exit 1; fi\n";
    write_hook(&hook, script);
    hook
}

fn version(text: &str) -> Version {
    Version::new(text).unwrap()
}

#[test]
fn a_push_says_how_it_ended() {
    let test = Test::new();
    let project = finished_project(&test);
    let remote = with_remote(&test, &project, "remote.git");
    let repository = Repository::at(&project).unwrap().unwrap();
    let old = git(&project, &["rev-parse", "main"]);
    let to_main = |what: &str| repository.push(&format!("{what}:refs/heads/main"));

    assert!(matches!(to_main("v7"), Ok(Pushed::Done)));
    assert!(matches!(to_main(&old), Ok(Pushed::Behind)));
    guarded(&remote);
    commit(&project, "more.txt", "more");
    let Ok(Pushed::HostRefuses(words)) = to_main("v7") else {
        panic!("the host didn't refuse it");
    };
    assert!(words.contains("not today"), "{words}");
    git(&project, &["remote", "set-url", "origin", "../nowhere"]);
    assert!(to_main("v7").is_err());
}

/// What a look saw of a release whose tag is on commit abc.
fn seen(has_remote: bool, is_on_main: bool, has_tag: bool) -> Progress {
    Progress {
        has_remote,
        commit: "abc".into(),
        is_on_main,
        has_tag,
        ..Progress::default()
    }
}

/// An open request for that commit, which GitHub has checked.
fn open_request() -> PullRequest {
    PullRequest {
        number: 481,
        commit: "abc".into(),
        is_checked: true,
        ..PullRequest::default()
    }
}

/// The same, on the way to main through this request and these checks.
fn through(request: Option<PullRequest>, checks: &[(&str, JobState)]) -> Progress {
    let check = |&(name, state): &(&str, JobState)| HostJob::new(name, state);
    Progress {
        needs_request: true,
        request,
        checks: checks.iter().map(check).collect(),
        ..seen(true, false, false)
    }
}

#[test]
fn what_comes_next_follows_from_what_was_seen() {
    let next = |has_remote, is_on_main, has_tag| seen(has_remote, is_on_main, has_tag).next();
    assert_eq!(next(false, false, false), ReleaseStep::End);
    assert_eq!(next(true, false, false), ReleaseStep::Push);
    // main goes first, even when the tag is out already
    assert_eq!(next(true, false, true), ReleaseStep::Push);
    assert_eq!(next(true, true, false), ReleaseStep::PushTag);
    assert_eq!(next(true, true, true), ReleaseStep::End);

    let passed = [("test", JobState::Passed)];
    let asked =
        |request: Option<PullRequest>, checks: &[(&str, JobState)]| through(request, checks).next();
    assert_eq!(asked(None, &[]), ReleaseStep::OpenRequest);
    // one for another commit, or one that's merged already, won't do
    for stale in [
        PullRequest {
            commit: "old".into(),
            ..open_request()
        },
        PullRequest {
            is_merged: true,
            ..open_request()
        },
    ] {
        assert_eq!(asked(Some(stale), &passed), ReleaseStep::OpenRequest);
    }
    let behind = PullRequest {
        is_behind: true,
        ..open_request()
    };
    assert_eq!(asked(Some(behind), &passed), ReleaseStep::MergeAgain);
    let failed = [("test", JobState::Running), ("lint", JobState::Failed)];
    assert_eq!(asked(Some(open_request()), &failed), ReleaseStep::End);
    for going in [JobState::Running, JobState::Waiting] {
        let checks = [("lint", JobState::Passed), ("test", going)];
        assert_eq!(asked(Some(open_request()), &checks), ReleaseStep::Wait);
    }
    let unchecked = PullRequest {
        is_checked: false,
        ..open_request()
    };
    assert_eq!(asked(Some(unchecked), &passed), ReleaseStep::Wait);
    for checks in [&passed[..], &[]] {
        let next = asked(Some(open_request()), checks);
        assert_eq!(next, ReleaseStep::MergeRequest);
    }

    // the release job only counts once the tag is there
    let early = Progress {
        release_job: Some(release_job(None, None)),
        ..seen(true, true, false)
    };
    assert_eq!(early.next(), ReleaseStep::PushTag);
    let after = |jobs: Option<&[JobState]>, since| {
        let seen = Progress {
            release_job: Some(release_job(jobs, Some(since))),
            ..seen(true, true, true)
        };
        seen.next()
    };
    assert_eq!(after(None, 59), ReleaseStep::Wait);
    // the run never comes
    assert_eq!(after(None, 60), ReleaseStep::End);
    for going in [
        [JobState::Passed, JobState::Running],
        [JobState::Failed, JobState::Waiting],
    ] {
        assert_eq!(after(Some(&going), 600), ReleaseStep::Wait);
    }
    for over in [[JobState::Passed; 2], [JobState::Failed, JobState::Passed]] {
        assert_eq!(after(Some(&over), 0), ReleaseStep::End);
    }
}

/// A release job of guard and publish, with these states once there's a run.
fn release_job(jobs: Option<&[JobState]>, since_push: Option<u64>) -> ReleaseJob {
    let job = |(name, &state)| HostJob::new(name, state);
    ReleaseJob {
        names: files(&["guard", "publish"]),
        jobs: jobs.map(|states| {
            ["guard", "publish"]
                .into_iter()
                .zip(states)
                .map(job)
                .collect()
        }),
        since_push,
    }
}

#[test]
fn the_lines_say_what_is_coming_and_then_what_is_done() {
    let lines = |has_remote, is_on_main, has_tag| seen(has_remote, is_on_main, has_tag).lines();
    let read = |all: Vec<Line>| all.iter().map(Line::in_chat).collect::<Vec<_>>();
    let merged = "✓ Merged into main and tagged here";
    let (to_merge, to_tag) = ("○ Merge the pull request", "○ Push the tag");
    assert_eq!(
        read(through(None, &[]).lines()),
        [merged, "○ Open a pull request", to_merge, to_tag]
    );
    let opened = "✓ Opened pull request #481";
    let mut checks = vec![
        ("typecheck", JobState::Passed),
        ("docs", JobState::Waiting),
        ("test (22)", JobState::Running),
        ("test (24)", JobState::Running),
    ];
    checks.extend((1..=11).map(|_| ("lint", JobState::Passed)));
    assert_eq!(
        read(through(Some(open_request()), &checks).lines()),
        [
            merged,
            opened,
            "● Checks: 12 of 15 passed",
            "    ● test (22)",
            "    ● test (24)",
            "    ○ docs  waiting to start",
            "    ✓ typecheck",
            "    ✓ lint",
            "    ✓ 10 more",
            to_merge,
            to_tag,
        ]
    );
    // every failed and running one is named, however many there are
    let many = [("e2e", JobState::Running); 6];
    let mut checks = vec![
        ("self-verify", JobState::Failed),
        ("docs", JobState::Waiting),
    ];
    checks.extend(many);
    let failed = read(through(Some(open_request()), &checks).lines());
    assert_eq!(failed[2], "✗ Checks: self-verify failed");
    assert_eq!(failed[3], "    ✗ self-verify");
    assert_eq!(failed[4..10], ["    ● e2e"; 6]);
    assert_eq!(failed[10], "    ○ 1 more");
    let all_passed = [("test", JobState::Passed), ("lint", JobState::Passed)];
    let over = Progress {
        is_on_main: true,
        request: Some(PullRequest {
            is_merged: true,
            ..open_request()
        }),
        ..through(None, &all_passed)
    };
    assert_eq!(
        read(over.lines()),
        [
            merged,
            opened,
            "✓ Checks: all 2 passed",
            "✓ Merged the pull request",
            to_tag,
        ]
    );

    let after = |jobs: Option<&[JobState]>, since| {
        let seen = Progress {
            release_job: Some(release_job(jobs, since)),
            ..seen(true, true, since.is_some())
        };
        read(seen.lines()).split_off(2)
    };
    assert_eq!(after(None, None), ["○ Release job: guard, publish"]);
    assert_eq!(after(None, Some(1)), ["○ Release job: guard, publish"]);
    // a run that never comes gets no line, so every line that's left is done
    assert!(after(None, Some(60)).is_empty());
    assert_eq!(
        after(Some(&[JobState::Running, JobState::Waiting]), Some(1)),
        [
            "● Release job: guard, publish",
            "    ● guard",
            "    ○ publish  waiting to start",
        ]
    );
    assert_eq!(
        after(Some(&[JobState::Passed; 2]), Some(1)),
        ["✓ Release job: guard, publish"]
    );
    assert_eq!(
        after(Some(&[JobState::Failed, JobState::Passed]), Some(1)),
        [
            "✗ Release job: guard, publish",
            "    ✗ guard",
            "    ✓ publish",
        ]
    );
    assert_eq!(read(lines(false, false, false)), [merged]);
    for coming in [lines(true, false, false), lines(true, true, false)] {
        assert_eq!(read(coming), [merged, "○ Push main and the tag"]);
    }
    let done = lines(true, true, true);
    assert_eq!(
        json!(done),
        json!([
            {"mark": "✓", "text": "Merged into main and tagged here"},
            {"mark": "✓", "text": "Pushed main and the tag"},
        ])
    );
}

#[test]
fn an_unpublished_release_goes_on_wherever_you_are() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV", "Pick columns"]);
    knows_who(&project);
    commit(&project, "csv.txt", "rows");
    finish(&test, &["1"]);
    let remote = with_remote(&test, &project, "remote.git");
    let hook = guarded(&remote);
    let needs_request = Ending::NeedsRequest(version("v7.0.0")).text();
    let first = release_line(&test, "v7.0.0");
    assert_eq!(
        (&first["text"], &first["done"]),
        (&json!(needs_request), &json!(true))
    );
    assert_eq!(
        release_line(&test, "v8")["detail"],
        Stop::OtherVersion(version("v7.0.0")).text()
    );

    // nothing new on v7, so nothing gets switched and what's uncommitted doesn't matter
    git(&project, &["switch", "-q", "-c", "elsewhere"]);
    fs::write(project.join("csv.txt"), "mine").unwrap();
    let tag = || git(&project, &["rev-parse", "v7.0.0"]);
    let was = tag();
    assert_eq!(release_line(&test, "")["text"], needs_request);
    assert_eq!(tag(), was);
    assert_eq!(current_branch(&project), "elsewhere");

    // with something new there it's taken again, with what was finished since
    git(&project, &["checkout", "-q", "csv.txt"]);
    git(&project, &["switch", "-q", "v7"]);
    commit(&project, "columns.txt", "two");
    finish(&test, &["2"]);
    git(&project, &["switch", "-q", "elsewhere"]);
    assert_eq!(release_line(&test, "")["text"], needs_request);
    assert_ne!(tag(), was);
    assert_eq!(
        test.rows("released_in", "backlog"),
        [json!(["v7.0.0"]), json!(["v7.0.0"])]
    );
    assert_eq!(current_branch(&project), "elsewhere");

    fs::remove_file(hook).unwrap();
    let out = release_line(&test, "");
    assert_eq!(
        out["text"],
        "v7.0.0 has been released, and everything is up to date on the remote.\n\nExports\n- Write CSV\n- Pick columns"
    );
    let tagged = git(&project, &["rev-parse", "v7.0.0^{commit}"]);
    assert_eq!(git(&remote, &["rev-parse", "main"]), tagged);
    assert_eq!(git(&remote, &["rev-parse", "v7.0.0"]), tag());
    assert_eq!(git(&project, &["rev-parse", "main"]), tagged);

    // without a remote there's nothing to go on with, so the next one takes a new version
    let test = Test::new();
    let project = finished_project(&test);
    assert_eq!(release_line(&test, "v1")["done"], true);
    test.panel(&backlog::COMMAND, json!({"typed": "add --story Second"}));
    commit(&project, "two.txt", "two");
    finish(&test, &["2"]);
    assert_eq!(
        release_line(&test, "v2")["text"],
        "v2 has been released. This project doesn't have a remote, so it is only local.\n\nExports\n- Second"
    );
    let merges = git(&project, &["log", "--merges", "--format=%s", "main"]);
    assert_eq!(merges, "Release v2\nRelease v1");
}

const APP_LINK: &str = "https://github.test/team/app/actions/runs/5/job";

/// What main asks for on GitHub, as its API answers: a ruleset, and the older protection where
/// `is_protected`.
fn rules_answer(path: &str, is_protected: bool) -> Result<Value, GitHubError> {
    let context = |name: &str| json!({"context": name});
    Ok(match path {
        "repos/team/app/rules/branches/main" => json!([
            {"type": "pull_request"},
            {"type": "required_status_checks", "parameters":
                {"required_status_checks": [context("self-verify"), context("test")]}},
        ]),
        "repos/team/app/branches/main" => json!({"protected": is_protected, "protection":
            {"required_status_checks": {"contexts": ["test", "old"]}}}),
        "repos/team/app/branches/main/protection" => {
            return Err(GitHubError::of(Some(1), "Not Found (HTTP 404)"));
        }
        _ => panic!("{path}"),
    })
}

/// A check as gh pr checks prints it.
fn check(name: &str, bucket: &str, state: &str, job: u64) -> Value {
    json!({"name": name, "bucket": bucket, "state": state, "link": format!("{APP_LINK}/{job}"),
        "startedAt": "2026-12-28T10:00:00Z", "completedAt": "0001-01-01T00:00:00Z"})
}

/// A job of a run as the API lists it, which is on this step when it has one.
fn run_job(job: u64, name: &str, status: &str, conclusion: Option<&str>, step: &str) -> Value {
    json!({"name": name, "status": status, "conclusion": conclusion,
    "html_url": format!("{APP_LINK}/{job}"), "steps": [
        {"name": "Set up job", "status": "completed", "conclusion": "success"},
        {"name": step, "status": status, "conclusion": conclusion},
    ]})
}

#[test]
fn github_says_what_main_needs_and_how_the_jobs_stand() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let kept = calls.clone();
    let gh = move |_: &Path, args: &[&str]| -> Result<String, GitHubError> {
        kept.borrow_mut().push(args.join(" "));
        let answer = match args {
            [
                "run",
                "list",
                "--workflow",
                "release.yml",
                "--event",
                "push",
                "--branch",
                "v7.0.0",
                "--commit",
                "abc",
                ..,
            ] => json!([{"databaseId": 7, "status": "in_progress"}]),
            ["run", "list", ..] => json!([]),
            ["api", "--hostname", "github.com", path] if path.contains("/runs/7/") => {
                json!({"jobs": [
                    run_job(3, "guard", "completed", Some("success"), "Check the tag"),
                    run_job(4, "publish (linux)", "in_progress", None, "Publish"),
                ]})
            }
            ["api", "--hostname", "github.com", path] if path.contains("/runs/") => {
                json!({"jobs": [
                    run_job(1, "test", "in_progress", None, "Run the tests"),
                    run_job(2, "build", "completed", Some("cancelled"), "Build it"),
                ]})
            }
            ["api", "--hostname", "github.com", path] => rules_answer(path, true)?,
            ["pr", "list", ..] => {
                let listed = |number: u64, state: &str| {
                    json!({"number": number, "headRefOid": "abc", "body": "Release v7.0.0",
                        "state": state, "mergeable": "UNKNOWN", "mergeStateStatus": "DIRTY"})
                };
                json!([listed(3, "CLOSED"), listed(1, "MERGED"), listed(2, "OPEN")])
            }
            ["pr", "checks", "2", ..] => json!([
                check("test", "pending", "IN_PROGRESS", 1),
                check("lint", "skipping", "SKIPPED", 3),
                check("build", "cancel", "CANCELLED", 2),
            ]),
            ["pr", "checks", ..] => {
                let words = "no required checks reported on the 'x' branch";
                return Err(GitHubError::of(Some(1), words));
            }
            _ => panic!("{args:?}"),
        };
        Ok(answer.to_string())
    };
    let at = |host: Option<&CodeHost>, address: &str| {
        GitHub::of(&gh, Path::new("."), host, address).is_some()
    };
    let elsewhere = "git@git.example.com:team/app.git";
    assert!(at(None, "git@github.com:team/app.git"));
    assert!(!at(None, elsewhere));
    assert!(at(Some(&CodeHost::GitHub { repository: None }), elsewhere));
    assert!(!at(Some(&CodeHost::NoHost), "git@github.com:team/app.git"));

    let github = GitHub::of(&gh, Path::new("."), None, "git@github.com:team/app.git").unwrap();
    assert_eq!(
        github.main_rules(&branch_name("main")).unwrap(),
        MainRules {
            needs_request: true,
            checks: files(&["self-verify", "test", "old"]),
        }
    );

    let release = Release {
        version: version("v7.0.0"),
        branch: branch_name("v7"),
        items: Vec::new(),
    };
    let request = github.find_request(&release).unwrap().unwrap();
    assert_eq!(
        (
            request.number,
            request.is_merged,
            request.is_behind,
            request.is_checked
        ),
        (2, false, true, false)
    );
    let jobs = github
        .checks(&request, &files(&["test", "lint", "build", "docs"]))
        .unwrap();
    let stand: Vec<(&str, JobState, Option<&str>)> = jobs
        .iter()
        .map(|job| (job.name.as_str(), job.state, job.step.as_deref()))
        .collect();
    assert_eq!(
        stand,
        [
            ("test", JobState::Running, Some("Run the tests")),
            ("lint", JobState::Passed, None),
            ("build", JobState::Failed, Some("Build it")),
            // the rules name it, and GitHub doesn't list it yet
            ("docs", JobState::Waiting, None),
        ]
    );
    assert_eq!(jobs[0].ended_at, None);
    assert_eq!(
        jobs[2].log_command().as_deref(),
        Some(
            "gh api --hostname github.test repos/team/app/actions/jobs/2/logs --allow-escape-sequences"
        )
    );
    assert_eq!(HostJob::new("docs", JobState::Waiting).log_command(), None);
    let unlisted = PullRequest {
        number: 9,
        ..request
    };
    let none = github.checks(&unlisted, &files(&["test"])).unwrap();
    assert_eq!(none, [HostJob::new("test", JobState::Waiting)]);

    let text = "on:\n  push:\n    tags: ['v*']\njobs:\n  publish:\n    runs-on: x\n  guard:\n    runs-on: x\n  sign:\n    name: Sign it\n";
    let workflow = Workflow::read(".github/workflows/release.yml", text).unwrap();
    assert!(workflow.runs_on_tags);
    let named: Vec<&str> = workflow.jobs.iter().map(String::as_str).collect();
    assert_eq!(named, ["Sign it", "guard", "publish"]);
    for without_tags in [
        "on: push",
        "on: [push, pull_request]",
        "on:\n  push:\n  pull_request:",
        "on:\n  push:\n    branches: [main]",
        "name: nothing starts it",
    ] {
        let workflow = Workflow::read("test.yml", without_tags).unwrap();
        assert!(!workflow.runs_on_tags, "{without_tags}");
    }
    assert!(Workflow::read("notes.md", text).is_none());
    assert!(Workflow::read("broken.yml", "on: [").is_none());

    let release_job = |workflow: Workflow| {
        let jobs = github.release_job(&release.version, "abc", &[workflow]);
        jobs.unwrap().map(|jobs| {
            let stand = jobs.into_iter();
            stand
                .map(|job| (job.name, job.state, job.step))
                .collect::<Vec<_>>()
        })
    };
    let step = |step: &str| Some(step.to_owned());
    assert_eq!(
        release_job(workflow),
        Some(vec![
            // the file has it, and the run doesn't list it yet
            ("Sign it".into(), JobState::Waiting, None),
            ("guard".into(), JobState::Passed, None),
            ("publish (linux)".into(), JobState::Running, step("Publish")),
        ])
    );
    let other = Workflow::read("other.yml", text).unwrap();
    assert_eq!(release_job(other), None);

    let asked = calls.borrow();
    for call in asked.iter().filter(|call| call.starts_with("pr ")) {
        assert!(call.ends_with("--repo github.com/team/app"), "{call}");
    }
    // one call for the run, however many of its jobs are going or have failed
    let runs = asked.iter().filter(|call| call.contains("/runs/5/"));
    assert_eq!(
        runs.collect::<Vec<_>>(),
        ["api --hostname github.com repos/team/app/actions/runs/5/jobs?per_page=100"]
    );

    let is = |code: i32, words: &str| GitHubError::of(Some(code), words);
    assert!(matches!(is(4, ""), GitHubError::NoGh));
    for words in [
        "error connecting to api.github.com",
        "Post \"https://api.github.com\": dial tcp: i/o timeout",
    ] {
        assert!(matches!(is(1, words), GitHubError::Unreachable));
    }
    assert!(matches!(is(1, "HTTP 422"), GitHubError::Refused(words) if words == "HTTP 422"));

    goes_through_a_request();
}

/// What the stand-in for GitHub knows about the one release it's asked about.
#[derive(Default)]
struct OnGitHub {
    is_signed_in: bool,
    /// Its rules name no check, the way an older protection nobody may see looks.
    hides_rules: bool,
    is_passing: bool,
    is_opened: bool,
    is_merged: bool,
    /// The commit of the request's branch, as it was last seen.
    head: String,
}

/// Make this project's origin an address on a GitHub that doesn't exist, whose git calls land in this bare
/// repository.
fn on_github(test: &Test, project: &Path, remote: &Path) {
    let ssh = test.base.join("ssh");
    let script = format!(
        "#!/bin/sh\nfor last; do :; done\nexec sh -c \"$(printf %s \"$last\" | sed \"s#'team/app.git'#'{}'#\")\"\n",
        remote.display()
    );
    write_hook(&ssh, &script);
    git(
        project,
        &[
            "remote",
            "set-url",
            "origin",
            "git@github.test:team/app.git",
        ],
    );
    git(
        project,
        &["config", "core.sshCommand", ssh.to_str().unwrap()],
    );
    git(project, &["config", "ssh.variant", "simple"]);
    let github = r#"UPDATE project SET settings = json_set(settings, '$.host', json('{"github":{"repository":null}}'))"#;
    behind(test, github);
}

/// The whole way through a request, until the tag is out.
fn goes_through_a_request() {
    let mut test = Test::new();
    let project = finished_project(&test);
    fs::create_dir_all(project.join(".github/workflows")).unwrap();
    let workflow = "on:\n  push:\n    tags: ['v*']\njobs:\n  guard:\n    runs-on: x\n";
    commit(&project, ".github/workflows/release.yml", workflow);
    let remote = with_remote(&test, &project, "remote.git");
    on_github(&test, &project, &remote);
    // main only takes a request
    let hook = remote.join("hooks/pre-receive");
    let only_requests = "#!/bin/sh\nif grep -q ' refs/heads/main$'; then\n  echo 'Changes must be made through a pull request.' >&2\n  exit 1\nfi\n";
    write_hook(&hook, only_requests);
    let merger = test.base.join("merger");
    git(&test.base, &["clone", "-q", "remote.git", "merger"]);
    knows_who(&merger);

    let state = Rc::new(RefCell::new(OnGitHub {
        hides_rules: true,
        ..OnGitHub::default()
    }));
    let (there, kept, hook_there) = (remote.clone(), state.clone(), hook.clone());
    test.gh = Box::new(move |_, args| {
        let mut state = kept.borrow_mut();
        if !state.is_signed_in {
            return Err(GitHubError::of(Some(4), "gh auth login"));
        }
        let head = "refs/heads/cadence/publish-v7.0.0";
        if let Ok(head) = repository::said(&mut repository::git(&there, &["rev-parse", head])) {
            state.head = head;
        }
        let answer = match args {
            ["run", "list", ..] => json!([{"databaseId": 8, "status": "completed"}]),
            ["api", _, _, path] if path.contains("/runs/8/") => json!({"jobs": [
                run_job(3, "guard", "completed", Some("failure"), "Check the tag"),
            ]}),
            ["api", _, _, path] if path.contains("/runs/") => json!({"jobs": [
                run_job(9, "self-verify", "completed", Some("failure"), "Run it"),
            ]}),
            ["api", ..] if state.hides_rules => match args[3] {
                "repos/team/app/rules/branches/main" => json!([]),
                _ => json!({"protected": false}),
            },
            ["api", _, _, path] => rules_answer(path, false)?,
            ["pr", "list", ..] if !state.is_opened => json!([]),
            ["pr", "list", ..] => json!([{"number": 481, "headRefOid": state.head,
                "body": "", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN",
                "state": if state.is_merged { "MERGED" } else { "OPEN" }}]),
            ["pr", "create", ..] => {
                state.is_opened = true;
                json!(null)
            }
            ["pr", "edit", ..] => json!(null),
            ["pr", "checks", ..] => json!([if state.is_passing {
                check("self-verify", "pass", "SUCCESS", 9)
            } else {
                check("self-verify", "fail", "FAILURE", 9)
            }]),
            [
                "pr",
                "merge",
                "481",
                "--merge",
                "--match-head-commit",
                commit,
                ..,
            ] => {
                assert_eq!(*commit, state.head);
                let _ = fs::remove_file(&hook_there);
                git(&merger, &["fetch", "-q", "origin"]);
                git(
                    &merger,
                    &["merge", "-q", "--no-ff", "-m", "Merge pull request", commit],
                );
                git(&merger, &["push", "-q", "origin", "HEAD:main"]);
                state.is_merged = true;
                json!(null)
            }
            _ => panic!("{args:?}"),
        };
        Ok(answer.to_string())
    });

    // without gh, the refusal is how you hear of it
    let needs_gh = Ending::NoGh(version("v7.0.0")).text();
    assert_eq!(release_line(&test, "v7.0.0")["text"], needs_gh);

    state.borrow_mut().is_signed_in = true;
    let failed = release_line(&test, "");
    assert_eq!(
        failed["text"],
        format!(
            "v7.0.0 has not been released because self-verify failed. You can look at the run here:\n{APP_LINK}/9"
        )
    );
    assert_eq!(
        failed["failed"],
        json!({"branch": "v7", "log":
            "gh api --hostname github.test repos/team/app/actions/jobs/9/logs --allow-escape-sequences"})
    );
    let said = |answer: &Value| {
        let lines = answer["lines"].as_array().unwrap().iter();
        let one = |line: &Value| format!("{} {}", line["mark"], line["text"]).replace('"', "");
        lines.map(one).collect::<Vec<_>>()
    };
    assert_eq!(
        said(&failed)[1..],
        [
            "✓ Opened pull request #481",
            "✗ Checks: self-verify failed",
            "✗ self-verify",
            "○ Merge the pull request",
            "○ Push the tag",
            "○ Release job: guard",
        ]
    );
    assert_eq!(failed["lines"][3]["note"], "Run it");

    // the fix moves the tag, and the same request takes it
    commit(&project, "fix.txt", "fixed");
    state.borrow_mut().is_passing = true;
    state.borrow_mut().hides_rules = false;
    state.borrow_mut().is_opened = true;
    let out = release_line(&test, "");
    // one of the required checks never turns up, so it waits
    assert_eq!(said(&out)[2], "● Checks: 1 of 2 passed", "{out}");
    state.borrow_mut().hides_rules = true;
    let out = release_line(&test, "");
    assert_eq!(
        out["text"],
        format!(
            "v7.0.0 is on the remote, but its release job failed at guard. You can see what happened and rerun it here:\n{APP_LINK}/3"
        ),
        "{out}"
    );
    let tagged = git(&project, &["rev-parse", "v7.0.0^{commit}"]);
    git(&remote, &["merge-base", "--is-ancestor", &tagged, "main"]);
    assert_eq!(git(&remote, &["rev-parse", "v7.0.0^{commit}"]), tagged);
    assert_eq!(git(&remote, &["branch", "--list", "cadence/*"]), "");
    assert_eq!(
        git(&project, &["rev-parse", "main"]),
        git(&remote, &["rev-parse", "main"])
    );
}

/// A remote that takes main and puts it straight back, so there's always something to wait for.
const PUTS_MAIN_BACK: &str = "#!/bin/sh
while read old new ref; do
  if [ \"$ref\" = refs/heads/main ]; then git update-ref $ref $old; fi
done
";

#[test]
fn a_call_with_follow_only_looks() {
    let mut test = Test::new();
    let project = finished_project(&test);
    let remote = with_remote(&test, &project, "remote.git");
    let undo = remote.join("hooks/post-receive");
    write_hook(&undo, PUTS_MAIN_BACK);
    let follow = json!({"follow": {"version": "v7.0.0"}});
    let look = |test: &Test, call: &str| {
        let input = follow.to_string();
        test.send(&test.project(), &releasing::COMMAND, call, &input)
    };
    let in_chat = "✓ Merged into main and tagged here\n○ Push main and the tag";

    let first = release_line(&test, "v7.0.0");
    assert_eq!(
        first["text"],
        Ending::OnItsWay(version("v7.0.0")).text(),
        "{first}"
    );
    assert_eq!(
        (&first["done"], &first["needs"]),
        (&json!(null), &json!(null))
    );
    assert_eq!(first["follow"], follow["follow"]);
    assert_eq!(first["lines"].as_array().unwrap().len(), 2);
    // Claude gets the lines in the text, and no word of a panel
    assert_eq!(look(&test, "box")["text"], in_chat);

    // a look that couldn't ask the remote has nothing new to show
    let address = git(&project, &["remote", "get-url", "origin"]);
    git(&project, &["remote", "set-url", "origin", "../nowhere"]);
    let blind = look(&test, "line");
    assert_eq!(
        (&blind["lines"], &blind["text"], &blind["follow"]),
        (&json!(null), &json!(null), &follow["follow"])
    );
    // and Claude's call stays, and tries again
    let folder = project.clone();
    test.wait = Box::new(move || {
        git(&folder, &["remote", "set-url", "origin", &address]);
        let _ = fs::remove_file(&undo);
        true
    });
    let out = look(&test, "box");
    assert_eq!(out["done"], true, "{out}");
    assert!(
        out["text"]
            .as_str()
            .unwrap()
            .starts_with("v7.0.0 has been released")
    );

    // somebody else gets to main first, so it has to be merged again
    let test = Test::new();
    let project = finished_project(&test);
    let remote = with_remote(&test, &project, "remote.git");
    let hook = guarded(&remote);
    release_line(&test, "v7.0.0");
    fs::remove_file(hook).unwrap();
    let other = test.base.join("other");
    git(&test.base, &["clone", "-q", "remote.git", "other"]);
    knows_who(&other);
    commit(&other, "theirs.txt", "theirs");
    git(&other, &["push", "-q", "origin", "main"]);
    let looked = || look(&test, "panel")["text"].as_str().unwrap().to_owned();

    fs::write(project.join("csv.txt"), "mine").unwrap();
    assert_eq!(
        looked(),
        Stop::Unclean(Unclean::Uncommitted(files(&["csv.txt"]))).text()
    );
    git(&project, &["checkout", "-q", "csv.txt"]);
    git(&project, &["switch", "-q", "main"]);
    commit(&project, "mine.txt", "mine");
    let mine = git(&project, &["log", "-1", "--format=%h %s"]);
    git(&project, &["switch", "-q", "v7"]);
    assert_eq!(looked(), Stop::OwnCommits(vec![mine]).text());
    git(&project, &["branch", "-q", "-f", "main", "main~1"]);

    // what came on the branch since waits for the next run
    commit(&project, "later.txt", "later");
    assert!(looked().starts_with("v7.0.0 has been released"));
    let there = git(&remote, &["ls-tree", "--name-only", "main"]);
    assert!(
        there.contains("theirs.txt") && !there.contains("later.txt"),
        "{there}"
    );
    assert_eq!(
        git(&remote, &["rev-parse", "main"]),
        git(&project, &["rev-parse", "v7.0.0^{commit}"])
    );
}

#[test]
fn a_version_is_a_name_git_can_use_as_a_tag() {
    let long = "a".repeat(64);
    for good in ["v7.0.0", "7", "1.0.0-rc.1+build_5", &long] {
        assert!(Version::new(good).is_some(), "{good}");
        let name = format!("refs/tags/{good}");
        git(Path::new("."), &["check-ref-format", &name]);
    }
    let too_long = "a".repeat(65);
    let bad = [
        "", " ", "7 0", "-7", ".7", "7..0", "7.", "7.lock", "v7/1", "v7~1", "é", &too_long,
    ];
    for bad in bad {
        assert!(Version::new(bad).is_none(), "{bad}");
    }
    let number = |version: &str| Version::new(version).unwrap().number().to_owned();
    assert_eq!(
        [number("v7.0.0"), number("7.0.0"), number("vv7")],
        ["7.0.0", "7.0.0", "v7"]
    );
    assert!(serde_json::from_str::<Version>("\"7 0\"").is_err());
}

/// Finish the items with these numbers, the way the last step of a build does.
fn finish(test: &Test, numbers: &[&str]) {
    test.here(|here| {
        for number in numbers {
            let finished = here.change_item(number, |item| {
                item.finish();
                Ok(())
            });
            finished.unwrap();
        }
    });
}

/// Put a version on what's finished on a branch, save it, and give back the release.
fn release(test: &Test, version: &str, branch: &str) -> Release {
    test.here(|here| {
        let mut project = here.look().unwrap();
        let version = Version::new(version).unwrap();
        let release = project.release(version, branch_name(branch));
        let mut release = release.unwrap();
        here.change(|_, db| release.save(db)).unwrap();
        release
    })
}

/// The titles of a release's items.
fn shipped(release: &Release) -> Vec<String> {
    let items = release.items.iter();
    items.map(|(_, item)| item.title.to_string()).collect()
}

/// Change the database behind Cadence's back.
fn behind(test: &Test, change: &str) {
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    database.execute(change, []).unwrap();
}

#[test]
fn a_release_takes_what_is_finished_on_its_branch_and_never_twice() {
    let test = Test::new();
    ready(&test, &["One", "Two", "Three"]);
    test.epic("Logins");
    test.panel(
        &backlog::COMMAND,
        json!({"typed": "add --story --epic 2 Elsewhere"}),
    );
    behind(&test, "UPDATE epic SET branch = 'side' WHERE id = 2");
    finish(&test, &["2", "1", "4"]);

    let waiting = || {
        test.here(|here| {
            let project = here.look().unwrap();
            let finished = project.finished_on(&branch_name("v7")).unwrap();
            let titles = finished.iter().map(|(_, item)| item.title.to_string());
            titles.collect::<Vec<_>>()
        })
    };
    assert_eq!(waiting(), ["One", "Two"]);
    assert_eq!(shipped(&release(&test, "v7.0.0", "v7")), ["One", "Two"]);
    assert!(waiting().is_empty());
    // saving it didn't open them again
    let states = test.rows("state_id, released_in", "backlog");
    assert_eq!(states[0], json!([2, "v7.0.0"]));
    assert_eq!(states[2], json!([1, null]));
    assert_eq!(states[3], json!([2, null]));

    finish(&test, &["3"]);
    let again = release(&test, "v7.0.0", "v7");
    assert_eq!(shipped(&again), ["One", "Two", "Three"]);
    assert!(shipped(&release(&test, "v7.1.0", "v7")).is_empty());
    let read = |version: &str| {
        test.here(|here| {
            let project = here.look().unwrap();
            let release = project.release_in(&Version::new(version).unwrap());
            release
                .unwrap()
                .map(|release| (release.branch.to_string(), shipped(&release)))
        })
    };
    assert_eq!(
        read("v7.0.0"),
        Some((
            "v7".into(),
            vec!["One".into(), "Two".into(), "Three".into()]
        ))
    );
    assert_eq!(read("v7.1.0"), None);
}

/// Turn an item into a bug that goes in a patch on this branch. `came_from` has a place and the branch it
/// was on before.
fn in_patch(test: &Test, number: &str, name: &str, came_from: &[(&str, &str)]) {
    let came_from = came_from.iter();
    let patch = PatchBranch {
        name: branch_name(name),
        came_from: came_from
            .map(|&(place, branch)| (place.to_owned(), branch_name(branch)))
            .collect(),
    };
    test.here(|here| {
        let changed = here.change_item(number, |item| {
            item.item_type = ItemType::Bug;
            item.goes_in = Some(GoesIn::Patch(patch));
            Ok(())
        });
        changed.unwrap();
    });
}

#[test]
fn a_patch_bug_ships_with_its_patch_branch_and_never_with_its_epic() {
    let test = Test::new();
    ready(&test, &["Broken", "Wanted", "Turned"]);
    in_patch(&test, "1", "patch-6.0.3", &[]);
    // one that's turned into a story is its epic's again
    in_patch(&test, "3", "patch-6.0.3", &[]);
    turn_into(&test, "3", ItemType::Story);
    finish(&test, &["1", "2", "3"]);

    let waiting = |branch: &str| {
        test.here(|here| {
            let project = here.look().unwrap();
            let finished = project.finished_on(&branch_name(branch)).unwrap();
            let titles = finished.iter().map(|(_, item)| item.title.to_string());
            titles.collect::<Vec<_>>()
        })
    };
    assert_eq!(waiting("patch-6.0.3"), ["Broken"]);
    assert_eq!(waiting("v7"), ["Wanted", "Turned"]);
    assert_eq!(
        shipped(&release(&test, "v7.0.0", "v7")),
        ["Wanted", "Turned"]
    );
    assert_eq!(waiting("patch-6.0.3"), ["Broken"]);
    assert_eq!(
        shipped(&release(&test, "v6.0.3", "patch-6.0.3")),
        ["Broken"]
    );
    assert!(waiting("patch-6.0.3").is_empty());
    let branch_in = |version: &str| {
        test.here(|here| {
            let project = here.look().unwrap();
            let release = project.release_in(&Version::new(version).unwrap());
            release.unwrap().map(|release| release.branch)
        })
    };
    assert_eq!(branch_in("v6.0.3"), Some(branch_name("patch-6.0.3")));
    assert_eq!(branch_in("v7.0.0"), Some(branch_name("v7")));
}

fn turn_into(test: &Test, number: &str, item_type: ItemType) {
    test.here(|here| {
        let turned = here.change_item(number, |item| {
            item.item_type = item_type;
            Ok(())
        });
        turned.unwrap();
    });
}

/// A project on v7 with `tests` inside it on side. Each has a main that the branch it's on is ahead of.
fn two_mains(test: &Test, titles: &[&str]) -> (PathBuf, PathBuf) {
    let project = ready(test, titles);
    knows_who(&project);
    let inner = inside(&project, "tests");
    // main ignores tests/ too
    git(&project, &["branch", "-f", "main", "v7"]);
    commit(&project, "seven.txt", "only on v7");
    git(&inner, &["branch", "main"]);
    commit(&inner, "side.txt", "only on side");
    (project, inner)
}

/// Item 1 as a bug on patch-6.0.3, which the project and `tests` both have. Before it, `tests` was on side.
fn patched(test: &Test, titles: &[&str]) -> (PathBuf, PathBuf) {
    let (project, inner) = two_mains(test, titles);
    for folder in [&project, &inner] {
        git(folder, &["branch", "patch-6.0.3", "main"]);
    }
    in_patch(test, "1", "patch-6.0.3", &[("tests", "side")]);
    (project, inner)
}

/// The same project, with that many bugs that nobody has been asked about.
fn bugs(test: &Test, count: usize) -> (PathBuf, PathBuf) {
    let titles = ["Broken", "Also broken", "Broken too"];
    let folders = two_mains(test, &titles[..count]);
    for number in 1..=count {
        turn_into(test, &number.to_string(), ItemType::Bug);
    }
    folders
}

/// What picking this item with these answers comes to.
fn answer_pick(test: &Test, number: &str, answers: Value) -> Value {
    let request = json!({"typed": number, "answers": answers}).to_string();
    test.send(&test.project(), &next::COMMAND, "panel", &request)
}

/// The same, answering that it goes in a patch on a new branch of this name.
fn name_patch(test: &Test, number: &str, name: &str) -> Value {
    let answers = json!({"Release": "A patch release", "Patch branch": name});
    answer_pick(test, number, answers)
}

/// Each repository's branches with the commits they're on, and the one it's on.
fn branches(folders: [&Path; 2]) -> Vec<(String, String)> {
    let listed = |folder: &Path| {
        let format = "--format=%(refname:short) %(objectname)";
        let all = git(folder, &["for-each-ref", format, "refs/heads"]);
        (current_branch(folder), all)
    };
    folders.into_iter().map(listed).collect()
}

/// Give a bare remote one commit on its main that isn't on any branch here.
fn ahead_on_remote(folder: &Path) {
    let on = current_branch(folder);
    git(folder, &["switch", "-q", "-c", "ahead", "main"]);
    commit(folder, "ahead.txt", "from somebody else");
    git(folder, &["push", "-q", "origin", "ahead:main"]);
    git(folder, &["switch", "-q", &on]);
    git(folder, &["branch", "-q", "-D", "ahead"]);
}

#[test]
fn a_picked_bug_is_asked_which_release_it_goes_in_before_anything_else() {
    let test = Test::new();
    let project = ready(&test, &["Broken", "Unclear", "Wanted", "Built", "Answered"]);
    for number in ["1", "2", "4", "5"] {
        turn_into(&test, number, ItemType::Bug);
    }
    test.here(|here| {
        let changed = here.change_item("2", |item| {
            item.criteria.clear();
            Ok(())
        });
        changed.unwrap();
        let changed = here.change_item("5", |item| {
            item.goes_in = Some(GoesIn::ThisRelease);
            Ok(())
        });
        changed.unwrap();
    });
    git(&project, &["switch", "-q", "main"]);

    let typed = next_line(&test, "1");
    assert_eq!(
        (&typed["needs"], &typed["title"], current_branch(&project)),
        (&json!("claude"), &json!("Item 1"), "main".into())
    );
    for number in ["1", "2"] {
        let asking = pick_item(&test, number);
        assert_eq!(asked(&asking), ["Release"], "{asking}");
        let shown = question(&asking, "Release");
        assert_eq!(
            (
                &shown["ask"],
                &shown["choices"],
                &shown["reasons"],
                &shown["downside"]
            ),
            (
                &json!("Does this go in this release, or do we need to make this a patch release?"),
                &json!(["This release", "A patch release"]),
                &json!("A patch interrupts what you're working on."),
                &json!("Whoever hits this bug keeps hitting it until the release.")
            )
        );
        assert_eq!(current_branch(&project), "main");
    }

    let answered = answer_pick(&test, "1", json!({"Release": "This release"}));
    assert_eq!(
        answered["saved"],
        "Item 1 goes in this release.\nSwitched to v7\nPlanning item 1."
    );
    assert_eq!(
        test.rows("goes_in", "backlog")[0],
        json!(["\"ThisRelease\""])
    );
    for number in ["1", "3", "5"] {
        let picked = pick_item(&test, number);
        assert!(asked(&picked).is_empty(), "{picked}");
    }
    save_a_task(&test, "4");
    let started = pick_item(&test, "4");
    assert!(asked(&started).is_empty(), "{started}");
    assert_eq!(current_branch(&project), "cadence/4");
}

#[test]
fn the_first_patch_bug_names_the_branch_and_the_next_goes_on_it_until_it_is_released() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 3);
    let main_of = |folder: &Path| git(folder, &["rev-parse", "main"]);
    let mains = (main_of(&project), main_of(&inner));

    let naming = answer_pick(&test, "1", json!({"Release": "A patch release"}));
    assert_eq!(asked(&naming), ["Patch branch"]);
    let shown = question(&naming, "Patch branch");
    assert_eq!(
        (&shown["ask"], &shown["reasons"], &shown["required"]),
        (
            &json!("What should the patch branch be called?"),
            &json!(
                "It comes off main, and bug fixes collect there until you release it. Don't give it the name of the version, because git would mix the two up."
            ),
            &json!(true)
        )
    );
    assert_eq!(both_on(&project, &inner), pair("v7", "side"));

    let made = name_patch(&test, "1", "patch-6.0.3");
    assert_eq!(
        made["saved"],
        "Made patch-6.0.3 from main\nItem 1 goes in the patch on patch-6.0.3.\nPlanning item 1."
    );
    assert_eq!(
        both_on(&project, &inner),
        pair("patch-6.0.3", "patch-6.0.3")
    );
    let patch_of = |folder: &Path| git(folder, &["rev-parse", "patch-6.0.3"]);
    assert_eq!((patch_of(&project), patch_of(&inner)), mains);
    let goes_in = test.rows("json(goes_in)", "backlog")[0][0].clone();
    assert_eq!(
        goes_in,
        json!({"Patch": {"name": "patch-6.0.3", "came_from": {"tests": "side"}}})
    );

    let next = answer_pick(&test, "2", json!({"Release": "A patch release"}));
    assert_eq!(
        next["saved"],
        "Item 2 goes in the patch on patch-6.0.3.\nPlanning item 2."
    );
    finish(&test, &["1", "2"]);
    release(&test, "v6.0.3", "patch-6.0.3");
    let after = answer_pick(&test, "3", json!({"Release": "A patch release"}));
    assert_eq!(asked(&after), ["Patch branch"], "{after}");
}

#[test]
fn a_patch_branch_comes_off_mains_that_were_brought_up_to_date() {
    for is_main_here in [true, false] {
        let test = Test::new();
        let (project, inner) = bugs(&test, 1);
        for (folder, remote) in [(&project, "remote.git"), (&inner, "tests.git")] {
            with_remote(&test, folder, remote);
            ahead_on_remote(folder);
            if !is_main_here {
                git(folder, &["branch", "-q", "-D", "main"]);
            }
        }

        let made = name_patch(&test, "1", "patch-6.0.3");
        assert_eq!(made["ok"], true, "{made}");
        for folder in [&project, &inner] {
            for branch in ["patch-6.0.3", "main"] {
                let file = format!("{branch}:ahead.txt");
                assert_eq!(git(folder, &["show", &file]), "from somebody else");
            }
        }
    }
}

/// Both ways of asking for a new patch give this, nothing changes, and the next pick asks again.
fn no_patch_branch(test: &Test, project: &Path, inner: &Path, is_it: impl Fn(&str) -> bool) {
    let folders = [project, inner];
    let was = (
        branches(folders),
        test.rows("goes_in, unsettled", "backlog"),
    );
    for refused in [
        answer_pick(test, "1", json!({"Release": "A patch release"})),
        name_patch(test, "1", "patch-6.0.3"),
    ] {
        let detail = refused["detail"].as_str().unwrap_or_default();
        assert!(is_it(detail), "{refused}");
        assert_eq!(refused["hint"], "", "{refused}");
    }
    let now = (
        branches(folders),
        test.rows("goes_in, unsettled", "backlog"),
    );
    assert_eq!(now, was);
    assert_eq!(asked(&pick_item(test, "1")), ["Release"]);
}

#[test]
fn without_a_name_for_a_main_no_patch_branch_is_made() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 1);
    git(&project, &["branch", "-m", "main", "trunk"]);
    no_patch_branch(&test, &project, &inner, |detail| {
        detail
            == "Cadence couldn't tell which branch is your main one, so it can't make a patch branch. Set git.base_branch with /cad-config, then pick it again."
    });
    git(&project, &["branch", "-m", "trunk", "main"]);
    git(&inner, &["branch", "-q", "-D", "main"]);
    no_patch_branch(&test, &project, &inner, |detail| {
        detail
            == "Cadence couldn't tell which branch is the main one in tests/, so it can't make a patch branch. Give it a branch called main or master, then pick it again."
    });
}

#[test]
fn a_remote_that_cant_be_reached_stops_a_patch_branch() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 1);
    for (folder, at) in [(&project, "the project"), (&inner, "tests/")] {
        let nowhere = test.base.join("nowhere.git");
        git(
            folder,
            &["remote", "add", "origin", nowhere.to_str().unwrap()],
        );
        no_patch_branch(&test, &project, &inner, |detail| {
            let start = format!(
                "Cadence couldn't reach the remote of {at}, so it can't make a patch branch. Git said:\n"
            );
            detail.starts_with(&start) && detail.ends_with("\nPick it again once that's working.")
        });
        git(folder, &["remote", "remove", "origin"]);
    }
}

#[test]
fn a_main_with_commits_of_its_own_stops_a_patch_branch() {
    for (at, remote) in [("the project", "remote.git"), ("tests/", "tests.git")] {
        let test = Test::new();
        let (project, inner) = bugs(&test, 1);
        let folder = if at == "tests/" { &inner } else { &project };
        with_remote(&test, folder, remote);
        commit_on(folder, "main", "own.txt", "not pushed");
        let own = git(folder, &["log", "-1", "--format=%h %s", "main"]);
        let text = format!(
            "main in {at} has commits that aren't on the remote, so Cadence can't make a patch branch from it yet:\n{own}\nPush them or move them to another branch, then pick it again."
        );
        no_patch_branch(&test, &project, &inner, |detail| detail == text);
    }
}

#[test]
fn a_main_that_is_nowhere_stops_a_patch_branch() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 1);
    let head = "refs/remotes/origin/HEAD";
    git(&inner, &["symbolic-ref", head, "refs/remotes/origin/trunk"]);
    no_patch_branch(&test, &project, &inner, |detail| {
        detail
            == "There's no branch trunk in tests/ or on its remote, so Cadence can't make a patch branch from it. Make that branch, then pick it again."
    });
    git(&inner, &["symbolic-ref", "-d", head]);
    test.set("git.base_branch=trunk");
    no_patch_branch(&test, &project, &inner, |detail| {
        detail
            == "There's no branch trunk in the project or on its remote, so Cadence can't make a patch branch from it. Make that branch or set git.base_branch with /cad-config, then pick it again."
    });
}

#[test]
fn a_patch_name_that_is_taken_is_asked_again_and_nothing_is_made() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 1);
    for (folder, remote) in [(&project, "remote.git"), (&inner, "tests.git")] {
        with_remote(&test, folder, remote);
        ahead_on_remote(folder);
    }
    git(&project, &["branch", "in-the-project"]);
    git(&inner, &["branch", "in-tests"]);
    // all but main, which was brought up to date
    let others = || {
        let of_each = branches([&project, &inner]).into_iter();
        let others = of_each.map(|(on, all)| {
            let lines = all.lines().filter(|line| !line.starts_with("main "));
            (on, lines.collect::<Vec<_>>().join("\n"))
        });
        others.collect::<Vec<_>>()
    };
    let was = (others(), test.rows("goes_in, unsettled", "backlog"));

    for name in ["in-the-project", "in-tests"] {
        let again = name_patch(&test, "1", name);
        assert_eq!(asked(&again), ["Patch branch"], "{again}");
        let reasons = question(&again, "Patch branch")["reasons"].clone();
        let reasons = reasons.as_str().unwrap();
        assert!(reasons.contains("already exists"), "{reasons}");
        assert_eq!((others(), test.rows("goes_in, unsettled", "backlog")), was);
    }
}

#[test]
fn a_new_patch_never_has_the_name_of_an_earlier_one() {
    let test = Test::new();
    let (project, inner) = bugs(&test, 2);
    name_patch(&test, "1", "hotfix");
    finish(&test, &["1"]);
    release(&test, "v6.0.3", "hotfix");
    git(&project, &["switch", "-q", "v7"]);
    git(&inner, &["switch", "-q", "side"]);
    for folder in [&project, &inner] {
        git(folder, &["branch", "-q", "-D", "hotfix"]);
    }
    let was = branches([&project, &inner]);

    let again = name_patch(&test, "2", "hotfix");
    assert_eq!(asked(&again), ["Patch branch"], "{again}");
    let reasons = question(&again, "Patch branch")["reasons"].clone();
    let reasons = reasons.as_str().unwrap();
    assert!(
        reasons.starts_with("There was a patch on hotfix already, so pick another name."),
        "{reasons}"
    );
    assert_eq!(branches([&project, &inner]), was);
    assert_eq!(test.rows("goes_in", "backlog")[1], json!([null]));
}

#[test]
fn once_the_answer_is_saved_no_refusal_says_that_nothing_was_saved() {
    let test = Test::new();
    let (project, _) = bugs(&test, 1);
    git(&project, &["switch", "-q", "main"]);
    // yours, and in the way of v7's own
    fs::write(project.join("seven.txt"), "mine").unwrap();
    let this = json!({"Release": "This release"});

    let refused = answer_pick(&test, "1", this.clone());
    let detail = refused["detail"].as_str().unwrap();
    assert!(
        detail.starts_with(
            "Item 1 goes in this release.\nCadence couldn't switch to v7, the branch for epic 1, Exports. Git said:\n"
        ),
        "{refused}"
    );
    let ends = |refused: &Value| {
        let hint = refused["hint"].as_str().unwrap();
        assert!(hint.ends_with("nothing else was saved"), "{refused}");
    };
    ends(&refused);
    // the next call of the run still has the answer
    ends(&answer_pick(&test, "1", this));
    let next = pick_item(&test, "1");
    assert_eq!(next["ok"], false);
    assert!(asked(&next).is_empty(), "{next}");
    fs::remove_file(project.join("seven.txt")).unwrap();
    assert_eq!(
        pick_item(&test, "1")["saved"],
        "Switched to v7\nPlanning item 1."
    );
}

#[test]
fn the_same_goes_when_tests_cant_be_switched() {
    let test = Test::new();
    let (project, inner) = two_mains(&test, &["Broken", "Patched"]);
    turn_into(&test, "1", ItemType::Bug);
    git(&inner, &["branch", "patch-6.0.3", "main"]);
    git(&inner, &["branch", "v7", "main"]);
    commit_on(&inner, "v7", "seven.test", "theirs");
    in_patch(&test, "2", "patch-6.0.3", &[("tests", "side")]);
    git(&inner, &["switch", "-q", "patch-6.0.3"]);
    fs::write(inner.join("seven.test"), "mine").unwrap();

    let refused = answer_pick(&test, "1", json!({"Release": "This release"}));
    let detail = refused["detail"].as_str().unwrap();
    assert!(
        detail.starts_with(
            "Item 1 goes in this release.\nCadence couldn't switch tests to v7. Git said:\n"
        ),
        "{refused}"
    );
    let hint = refused["hint"].as_str().unwrap();
    assert!(hint.ends_with("nothing else was saved"), "{refused}");
    assert_eq!(both_on(&project, &inner), pair("v7", "patch-6.0.3"));
}

/// What picking this item comes to.
fn pick_item(test: &Test, number: &str) -> Value {
    let request = json!({"typed": number, "isFirst": true}).to_string();
    test.send(&test.project(), &next::COMMAND, "panel", &request)
}

/// What a yes to dropping this item comes to.
fn drop_yes(test: &Test, number: &str) -> Value {
    let typed = format!("drop {number}");
    let request = json!({"typed": typed, "answers": {"Drop": "Yes"}}).to_string();
    test.send(&test.project(), &backlog::COMMAND, "panel", &request)
}

/// The branch each of the two is on.
fn both_on(project: &Path, inner: &Path) -> (String, String) {
    (current_branch(project), current_branch(inner))
}

fn pair(project: &str, inner: &str) -> (String, String) {
    (project.into(), inner.into())
}

#[test]
fn a_patch_bug_is_planned_and_built_on_its_patch_branch_and_merged_back_there() {
    let test = Test::new();
    let (project, inner) = patched(&test, &["Broken", "Wanted"]);
    let v7_was_at = git(&project, &["rev-parse", "v7"]);

    assert_eq!(
        pick_item(&test, "1")["saved"],
        "Switched to patch-6.0.3\nSwitched tests to patch-6.0.3\nPlanning item 1."
    );
    with_a_task(&test);
    assert_eq!(
        pick_item(&test, "1")["saved"],
        "Made cadence/1 and switched to it\nBuilding item 1: 0 of 1 tasks are done."
    );
    let item = test.here(|here| here.look().unwrap().item("1").unwrap().unwrap());
    let building = item.building();
    let back = branch_name("patch-6.0.3");
    assert_eq!(
        building.merges_into,
        BTreeMap::from([(String::new(), back.clone()), ("tests".to_owned(), back)])
    );
    commit(&project, "fix.txt", "fixed");
    commit(&inner, "fix.test", "a test");
    let branch = ItemBranch::new(&project, branch_name("cadence/1"), Some(&building)).unwrap();
    branch.merge_back("Merge item 1: Broken").unwrap();
    finish(&test, &["1"]);
    assert_eq!(git(&project, &["show", "patch-6.0.3:fix.txt"]), "fixed");
    assert_eq!(git(&project, &["rev-parse", "v7"]), v7_was_at);

    assert_eq!(
        pick_item(&test, "2")["saved"],
        "Switched to v7\nSwitched tests to side\nPlanning item 2."
    );
    git(&inner, &["branch", "v7"]);
    git(&inner, &["switch", "-q", "patch-6.0.3"]);
    assert_eq!(
        pick_item(&test, "2")["saved"],
        "Switched tests to v7\nPlanning item 2."
    );
}

#[test]
fn a_patch_branch_is_never_offered_as_an_epics() {
    let test = Test::new();
    let (project, _) = patched(&test, &["Broken", "Two", "Three"]);
    ready_in_a_new_epic(&test, "Imports", "Read CSV");
    git(&project, &["switch", "-q", "patch-6.0.3"]);
    assert_eq!(asked(&pick_item(&test, "4")), ["New branch"]);

    with_a_task(&test);
    pick_item(&test, "1");
    assert_eq!(current_branch(&project), "cadence/1");
    assert_eq!(asked(&pick_item(&test, "4")), ["New branch"]);
}

#[test]
fn a_patch_branch_that_is_gone_is_never_made_again_or_asked_for() {
    let test = Test::new();
    let (project, inner) = patched(&test, &["Broken", "Also broken"]);
    in_patch(&test, "2", "patch-6.0.3", &[("tests", "side")]);
    save_a_task(&test, "2");
    pick_item(&test, "2");
    assert_eq!(current_branch(&project), "cadence/2");
    for folder in [&project, &inner] {
        git(folder, &["switch", "-q", "--detach"]);
        git(folder, &["branch", "-q", "-D", "patch-6.0.3"]);
    }
    git(&project, &["switch", "-q", "v7"]);

    for number in ["1", "2"] {
        let refused = pick_item(&test, number);
        let detail = refused["detail"].as_str().unwrap();
        assert!(
            detail.starts_with(
                "Cadence couldn't switch to patch-6.0.3, the patch branch. Git said:\n"
            ) && detail.ends_with("\nSort that out, then pick it again."),
            "{refused}"
        );
        assert_eq!(current_branch(&project), "v7");
        for folder in [&project, &inner] {
            assert!(git(folder, &["branch", "--list", "patch-6.0.3"]).is_empty());
        }
    }
}

#[test]
fn dropping_the_only_bug_of_a_patch_before_it_starts_takes_tests_off_the_patch_branch() {
    let test = Test::new();
    let (project, inner) = patched(&test, &["Broken", "Wanted"]);
    git(&inner, &["switch", "-q", "patch-6.0.3"]);
    let request = json!({"typed": "drop 1", "answers": {"Drop": "Yes"}, "agentsWorking": true});
    let busy = test.send(&project, &backlog::COMMAND, "panel", &request.to_string());
    assert_eq!(
        busy["detail"],
        "A Cadence agent is still working in this session"
    );
    assert_eq!(both_on(&project, &inner), pair("v7", "patch-6.0.3"));

    assert_eq!(
        drop_yes(&test, "1")["saved"],
        "Dropped item 1, \"Broken\"\nSwitched tests to side"
    );
    assert_eq!(both_on(&project, &inner), pair("v7", "side"));
    save_a_task(&test, "2");
    pick_item(&test, "2");
    let item = test.here(|here| here.look().unwrap().item("2").unwrap().unwrap());
    assert_eq!(item.building().merges_into["tests"], branch_name("side"));
}

#[test]
fn dropping_the_only_bug_of_a_patch_once_started_happens_whole_or_not_at_all() {
    let test = Test::new();
    let (project, inner) = patched(&test, &["Broken"]);
    with_a_task(&test);
    pick_item(&test, "1");
    let on_it = pair("cadence/1", "cadence/1");
    assert_eq!(both_on(&project, &inner), on_it);
    let refused = || {
        let refused = drop_yes(&test, "1");
        assert_eq!(test.rows("id", "backlog"), [json!([1])], "{refused}");
        assert_eq!(both_on(&project, &inner), on_it, "{refused}");
        refused["detail"].as_str().unwrap().to_owned()
    };
    for (folder, file, named) in [
        (&project, "notes.txt", "notes.txt"),
        (&inner, "start.txt", "tests/start.txt"),
    ] {
        fs::write(folder.join(file), "half").unwrap();
        assert_eq!(
            refused(),
            format!("There are uncommitted changes, so nothing was dropped:\n{named}")
        );
        git(folder, &["checkout", "-q", file]);
        let hook = refusing_hook(folder, "post-checkout");
        let why = refused();
        assert!(why.ends_with("\nnot today"), "{why}");
        fs::remove_file(hook).unwrap();
    }

    assert_eq!(
        drop_yes(&test, "1")["saved"],
        "Dropped item 1, \"Broken\"\nSwitched to patch-6.0.3\nSwitched tests to side\nIts branch, cadence/1, stays."
    );
    assert_eq!(both_on(&project, &inner), pair("patch-6.0.3", "side"));
    assert!(!git(&inner, &["branch", "--list", "patch-6.0.3"]).is_empty());
}

#[test]
fn a_patch_with_other_bugs_left_keeps_tests_on_its_branch() {
    let test = Test::new();
    let (project, inner) = patched(&test, &["Broken", "Also broken", "Broken too"]);
    for number in ["2", "3"] {
        in_patch(&test, number, "patch-6.0.3", &[("tests", "side")]);
    }
    with_a_task(&test);
    pick_item(&test, "1");

    assert_eq!(
        drop_yes(&test, "3")["saved"],
        "Dropped item 3, \"Broken too\""
    );
    assert_eq!(both_on(&project, &inner), pair("cadence/1", "cadence/1"));
    assert_eq!(
        drop_yes(&test, "1")["saved"],
        "Dropped item 1, \"Broken\"\nSwitched to patch-6.0.3\nSwitched tests to patch-6.0.3\nIts branch, cadence/1, stays."
    );
    assert_eq!(
        both_on(&project, &inner),
        pair("patch-6.0.3", "patch-6.0.3")
    );
}

#[test]
fn a_patch_is_still_known_once_its_only_bug_is_a_story() {
    let test = Test::new();
    let (_, inner) = patched(&test, &["Broken"]);
    git(&inner, &["switch", "-q", "patch-6.0.3"]);
    turn_into(&test, "1", ItemType::Story);
    test.here(|here| {
        let project = here.look().unwrap();
        let patch = project.patch_called(&branch_name("patch-6.0.3")).unwrap();
        assert!(patch.is_some());
    });
    assert_eq!(
        pick_item(&test, "1")["saved"],
        "Switched tests to side\nPlanning item 1."
    );
}

/// On patch-6.0.3: item 1, a bug that's fixed there and finished. On v7: item 2, a story still to build.
/// Item 3 is a bug nobody has fixed yet.
fn patch_to_ship(test: &Test) -> PathBuf {
    let project = ready(test, &["Broken", "Wanted", "Also broken"]);
    knows_who(&project);
    commit(&project, "seven.txt", "only on v7");
    git(&project, &["switch", "-q", "-c", "patch-6.0.3", "main"]);
    in_patch(test, "1", "patch-6.0.3", &[]);
    commit(&project, "fix.txt", "fixed");
    finish(test, &["1"]);
    project
}

/// What a call of /cad-release with these answers comes to, with `follow` when there is one.
fn release_call(test: &Test, typed: &str, answers: Value, follow: &Value) -> Value {
    let mut request = json!({"typed": typed, "answers": answers});
    if !follow.is_null() {
        request["follow"] = follow.clone();
    }
    let request = request.to_string();
    test.send(&test.project(), &releasing::COMMAND, "panel", &request)
}

fn out(version: &str) -> Value {
    json!({"version": version, "is_out": true})
}

/// How many commits of the patch branch another one doesn't have.
fn lacks(project: &Path, branch: &str) -> String {
    let range = format!("{branch}..patch-6.0.3");
    git(project, &["rev-list", "--count", &range])
}

/// Every branch with its commit, the one you're on and what isn't committed.
fn state_of(project: &Path) -> (Vec<(String, String)>, String) {
    let status = git(project, &["status", "--porcelain"]);
    (branches([project, project]), status)
}

fn has_open_merge(project: &Path) -> bool {
    project.join(".git/MERGE_HEAD").exists()
}

const NOTHING_FINISHED: &str = "There's nothing finished on this branch to release yet. Switch to the branch you want to release, or run /cad-next to build the next item.";
const NOT_NOW_IT_IS_NOT: &str = "patch-6.0.3 isn't in v7 yet. Merge it yourself, or run /cad-release on patch-6.0.3 and it asks again.";

#[test]
fn a_released_patch_is_asked_about_until_a_yes_brings_it_into_the_working_branch() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    let out = out("v6.0.3");

    let line = release_line(&test, "v6.0.3");
    assert_eq!(
        (&line["needs"], &line["unsaved"], &line["follow"]),
        (
            &json!("questions"),
            &json!("patch-6.0.3 isn't in v7 yet"),
            &out
        ),
        "{line}"
    );
    let saved = line["saved"].as_str().unwrap();
    assert!(
        saved.starts_with("v6.0.3 has been released. This project doesn't have a remote")
            && saved.ends_with("- Broken"),
        "{saved}"
    );
    let asking = release_call(&test, "v6.0.3", json!({}), &out);
    let shown = question(&asking, "Bring in");
    assert_eq!(
        (
            &shown["ask"],
            &shown["choices"],
            &shown["reasons"],
            &shown["downside"]
        ),
        (
            &json!("Do you want to bring patch-6.0.3 into v7 now?"),
            &json!(["Yes", "Not now"]),
            &json!("v7 doesn't have these fixes yet."),
            &json!("The two can clash, and then you have that to settle first.")
        )
    );
    assert_eq!(asking["saved"], "");

    let v7_was_at = git(&project, &["rev-parse", "v7"]);
    let later = release_call(&test, "v6.0.3", json!({"Bring in": "Not now"}), &out);
    assert_eq!(later["text"], NOT_NOW_IT_IS_NOT);
    assert_eq!(git(&project, &["rev-parse", "v7"]), v7_was_at);

    let again = release_call(&test, "", json!({}), &Value::Null);
    assert_eq!(
        (asked(&again), &again["follow"]),
        (vec!["Bring in".to_owned()], &out)
    );
    let yes = release_call(&test, "", json!({"Bring in": "Yes"}), &out);
    assert_eq!(
        (&yes["text"], &yes["done"]),
        (&json!("patch-6.0.3 is in v7 now."), &json!(true)),
        "{yes}"
    );
    assert_eq!(lacks(&project, "v7"), "0");
    assert_eq!(current_branch(&project), "patch-6.0.3");
    let after = release_line(&test, "");
    assert_eq!(after["text"], NOTHING_FINISHED);

    finish(&test, &["2"]);
    git(&project, &["switch", "-q", "v7"]);
    let seven = release_line(&test, "v7.0.0");
    assert_eq!(
        (&seven["done"], &seven["follow"]),
        (&json!(true), &Value::Null),
        "{seven}"
    );
}

#[test]
fn the_answer_about_a_patch_works_from_another_branch_and_without_the_remote() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    let remote = with_remote(&test, &project, "remote.git");
    let line = release_line(&test, "v6.0.3");
    assert_eq!(line["follow"], out("v6.0.3"), "{line}");

    git(&project, &["switch", "-q", "main"]);
    fs::remove_dir_all(remote).unwrap();
    let yes = release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out("v6.0.3"));
    assert_eq!(yes["text"], "patch-6.0.3 is in v7 now.", "{yes}");
    assert_eq!(current_branch(&project), "main");
    assert_eq!(lacks(&project, "v7"), "0");
}

#[test]
fn only_what_shipped_is_brought_in() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    release_line(&test, "v6.0.3");
    // a second fix is merged while the question is open
    in_patch(&test, "3", "patch-6.0.3", &[]);
    commit(&project, "more.txt", "fixed too");
    finish(&test, &["3"]);

    release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out("v6.0.3"));
    assert_eq!(git(&project, &["show", "v7:fix.txt"]), "fixed");
    assert_eq!(lacks(&project, "v7"), "1");
    assert_eq!(
        git(&project, &["log", "-1", "--format=%s", "v7"]),
        "Merge branch 'patch-6.0.3' into v7"
    );

    let line = release_line(&test, "v6.0.4");
    assert_eq!(line["follow"], out("v6.0.4"), "{line}");
    assert_eq!(line["needs"], "questions");
}

#[test]
fn a_patch_that_shipped_twice_is_asked_about_for_its_newest_version() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    // item 1 is opened again, so it ships last, after item 3
    behind(&test, "UPDATE backlog SET state_id = 1 WHERE id = 1");
    in_patch(&test, "3", "patch-6.0.3", &[]);
    finish(&test, &["3"]);
    release_line(&test, "v6.0.3");
    finish(&test, &["1"]);
    commit(&project, "more.txt", "fixed too");
    release_line(&test, "v6.0.4");

    let line = release_line(&test, "");
    assert_eq!(line["follow"], out("v6.0.4"), "{line}");
}

#[test]
fn a_clash_is_undone_before_its_asked_about_and_each_answer_does_what_it_says() {
    let clash = json!({"patch": "patch-6.0.3", "branch": "v7", "files": ["fix.txt"],
        "back": "patch-6.0.3"});
    for (answer, said, is_open) in [
        (
            "Have Claude settle it",
            "patch-6.0.3 and v7 clash, and Claude is settling it now.",
            true,
        ),
        (
            "I'll settle it myself",
            "The merge of patch-6.0.3 is open on v7, and these files clash:\nfix.txt\nSettle them and commit, and it's in.",
            true,
        ),
        ("Not now", NOT_NOW_IT_IS_NOT, false),
    ] {
        let test = Test::new();
        let project = patch_to_ship(&test);
        commit_on(&project, "v7", "fix.txt", "theirs");
        release_line(&test, "v6.0.3");
        let v7_was_at = git(&project, &["rev-parse", "v7"]);
        let out = out("v6.0.3");

        let yes = json!({"Bring in": "Yes"});
        let asking = release_call(&test, "v6.0.3", yes, &out);
        let shown = question(&asking, "Clash");
        assert_eq!(
            (
                &shown["ask"],
                &shown["choices"],
                &shown["reasons"],
                &shown["downside"]
            ),
            (
                &json!(
                    "patch-6.0.3 and v7 clash in these files:\nfix.txt\nWhat do you want to do?"
                ),
                &json!(["Have Claude settle it", "I'll settle it myself", "Not now"]),
                &json!("Claude keeps what both sides changed and commits the merge."),
                &json!("Nobody reviews that merge, so look it over yourself.")
            )
        );
        assert!(!has_open_merge(&project));
        assert_eq!(current_branch(&project), "patch-6.0.3");

        let other = json!({"Bring in": "Yes", "Clash": "Later"});
        assert_eq!(
            asked(&release_call(&test, "v6.0.3", other, &out)),
            ["Clash"]
        );
        assert!(!has_open_merge(&project));

        let chosen = json!({"Bring in": "Yes", "Clash": answer});
        let done = release_call(&test, "v6.0.3", chosen, &out);
        assert_eq!(
            (&done["text"], &done["done"]),
            (&json!(said), &json!(true)),
            "{done}"
        );
        assert_eq!(has_open_merge(&project), is_open);
        let on = if is_open { "v7" } else { "patch-6.0.3" };
        assert_eq!(current_branch(&project), on);
        assert_eq!(git(&project, &["rev-parse", "v7"]), v7_was_at);
        let for_claude = if answer == "Have Claude settle it" {
            clash.clone()
        } else {
            Value::Null
        };
        assert_eq!(done["clash"], for_claude);
    }
}

#[test]
fn a_patch_that_cant_be_merged_now_says_why_and_changes_nothing() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    release_line(&test, "v6.0.3");
    git(&project, &["branch", "other", "main"]);
    let out = out("v6.0.3");
    let yes = json!({"Bring in": "Yes"});
    let refused = || {
        let was = state_of(&project);
        let answer = release_call(&test, "v6.0.3", yes.clone(), &out);
        assert_eq!(state_of(&project), was, "{answer}");
        assert_eq!(answer["done"], true, "{answer}");
        answer["text"].as_str().unwrap().to_owned()
    };

    let request = json!({"typed": "v6.0.3", "answers": yes, "follow": out, "agentsWorking": true});
    let was = state_of(&project);
    let busy = test.send(&project, &releasing::COMMAND, "panel", &request.to_string());
    assert_eq!(
        (&busy["detail"], &busy["hint"]),
        (
            &json!("A Cadence agent is still working in this session"),
            &json!("wait for it to finish, then try again; patch-6.0.3 isn't in v7 yet")
        )
    );
    assert_eq!(state_of(&project), was);

    commit_on(&project, "other", "notes.txt", "theirs");
    commit(&project, "notes.txt", "mine");
    let _ = repository::git(&project, &["merge", "other"]).output();
    assert_eq!(
        refused(),
        "There's a merge open in the project, so patch-6.0.3 isn't in v7 yet."
    );
    git(&project, &["merge", "--abort"]);

    fs::write(project.join("notes.txt"), "half").unwrap();
    assert_eq!(
        refused(),
        "patch-6.0.3 isn't in v7 yet, because you have uncommitted changes:\nnotes.txt\nCommit or stash them, then run /cad-release on patch-6.0.3."
    );
    git(&project, &["checkout", "-q", "notes.txt"]);

    refusing_hook(&project, "pre-merge-commit");
    let why = refused();
    assert!(
        why.starts_with(
            "patch-6.0.3 isn't in v7 yet. Git couldn't merge it, and this is what it said:\n"
        ) && why.contains("not today")
            && why.ends_with("\nOnce that's sorted, run /cad-release on patch-6.0.3."),
        "{why}"
    );
}

/// The same patch, with a second working branch, v8.
fn patch_and_two_branches(test: &Test) -> PathBuf {
    let project = patch_to_ship(test);
    test.epic("Reports");
    let typed = "add --story --epic 2 Chart";
    test.panel(&backlog::COMMAND, json!({"typed": typed}));
    behind(test, "UPDATE epic SET branch = 'v8' WHERE id = 2");
    git(&project, &["branch", "v8", "v7"]);
    project
}

#[test]
fn two_working_branches_are_both_named_and_a_yes_does_both() {
    let test = Test::new();
    let project = patch_and_two_branches(&test);
    let line = release_line(&test, "v6.0.3");
    assert_eq!(line["unsaved"], "patch-6.0.3 isn't in v7 or v8 yet");
    let out = out("v6.0.3");
    let asking = release_call(&test, "v6.0.3", json!({}), &out);
    let shown = question(&asking, "Bring in");
    assert_eq!(
        (&shown["ask"], &shown["reasons"]),
        (
            &json!("Do you want to bring patch-6.0.3 into v7 and v8 now?"),
            &json!("v7 and v8 don't have these fixes yet.")
        )
    );
    let yes = release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out);
    assert_eq!(yes["text"], "patch-6.0.3 is in v7 and v8 now.", "{yes}");
    for branch in ["v7", "v8"] {
        assert_eq!(lacks(&project, branch), "0");
    }
    assert_eq!(current_branch(&project), "patch-6.0.3");
}

#[test]
fn a_branch_git_refuses_stays_as_it_was_and_the_other_keeps_the_patch() {
    let test = Test::new();
    let project = patch_and_two_branches(&test);
    release_line(&test, "v6.0.3");
    let eight = test.base.join("eight");
    git(
        &project,
        &["worktree", "add", "-q", eight.to_str().unwrap(), "v8"],
    );
    let v8_was_at = git(&project, &["rev-parse", "v8"]);

    let yes = release_call(&test, "v6.0.3", json!({"Bring in": "Yes"}), &out("v6.0.3"));
    let text = yes["text"].as_str().unwrap();
    assert!(
        text.starts_with(
            "patch-6.0.3 is in v7 now.\npatch-6.0.3 isn't in v8 yet. Git couldn't merge it, and this is what it said:\n"
        ) && text.ends_with("\nOnce that's sorted, run /cad-release on patch-6.0.3."),
        "{text}"
    );
    assert_eq!(lacks(&project, "v7"), "0");
    assert_eq!(git(&project, &["rev-parse", "v8"]), v8_was_at);
    assert!(!has_open_merge(&project));
    assert_eq!(current_branch(&project), "patch-6.0.3");
}

#[test]
fn a_release_is_still_out_when_git_fails_looking_for_the_working_branch() {
    let test = Test::new();
    let project = patch_to_ship(&test);
    // v7 names a commit that isn't there
    let nowhere = format!("{}\n", "1".repeat(40));
    fs::write(project.join(".git/refs/heads/v7"), nowhere).unwrap();

    let line = release_line(&test, "v6.0.3");
    assert_eq!(
        (&line["ok"], &line["done"], &line["follow"]),
        (&json!(true), &json!(true), &Value::Null),
        "{line}"
    );
    let text = line["text"].as_str().unwrap();
    assert!(
        text.starts_with("v6.0.3 has been released.")
            && text.contains("refs/heads/v7")
            && text.ends_with("\nOnce that's sorted, run /cad-release on patch-6.0.3.")
            && !text.contains("nothing was released"),
        "{text}"
    );
}

#[test]
fn the_notes_list_the_items_under_their_epics() {
    let test = Test::new();
    ready(&test, &["Write CSV"]);
    test.epic("Logins");
    for typed in [
        "add --story --epic 2 # Sign in",
        "add --story --epic 1 Pick columns",
    ] {
        test.panel(&backlog::COMMAND, json!({"typed": typed}));
    }
    behind(&test, "UPDATE epic SET branch = 'v7'");
    finish(&test, &["3", "2", "1"]);
    let release = release(&test, "v7.0.0+hotfix", "v7");
    assert_eq!(release.title(), "Release v7.0.0+hotfix");
    assert_eq!(
        release.notes(),
        "Release v7.0.0+hotfix\n\nExports\n- Write CSV\n- Pick columns\n\nLogins\n- # Sign in"
    );
    assert_eq!(
        release.request_branch(),
        branch_name("cadence/publish-v7.0.0-hotfix")
    );
}

fn stretch(file: &str, first: u32, last: u32) -> Lines {
    Lines {
        file: file.to_owned(),
        first,
        last,
    }
}

#[test]
fn a_branch_says_which_lines_it_changed_and_a_renamed_file_has_none() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    let docs = inside(&project, "docs");
    for (file, text) in [
        (".gitattributes", "app.js -diff\n"),
        ("app.js", "one();\ntwo();\n"),
        ("dé jà.txt", "x\ny\n"),
        ("grows.txt", "1\n2\n"),
        ("old.txt", "same\nas\nbefore\n"),
        ("shrinks.txt", "1\n2\n3\n4\n5\n6\n"),
    ] {
        commit(&project, file, text);
    }
    // a setting of yours that would pass a copied file off as one without changes
    git(&project, &["config", "diff.renames", "copies"]);
    git(&project, &["switch", "-q", "-c", "cadence/1"]);
    git(&project, &["mv", "old.txt", "renamed.txt"]);
    commit(&project, "app.js", "uno();\ntwo();\n");
    commit(&project, "copy.txt", "1\n2\n");
    commit(&project, "dé jà.txt", "x\nz\n");
    commit(&project, "grows.txt", "1\n2\n3\n4\n");
    commit(&project, "shrinks.txt", "1\n2\n5\n6\n");
    git(&docs, &["switch", "-q", "-c", "cadence/1"]);
    commit(&docs, "start.txt", "two");

    let own = Repository::at(&project).unwrap().unwrap();
    let changed = own.changed_lines(&branch_name("main"), &branch_name("cadence/1"));
    let gone = stretch("shrinks.txt", 3, 2);
    assert_eq!(
        changed.unwrap(),
        [
            stretch("app.js", 1, 1),
            stretch("copy.txt", 1, 2),
            stretch("dé jà.txt", 2, 2),
            stretch("grows.txt", 3, 4),
            gone.clone(),
        ]
    );
    let docs = Repository::placed(&project, "docs");
    let changed = docs.changed_lines(&branch_name("side"), &branch_name("cadence/1"));
    assert_eq!(changed.unwrap(), [stretch("docs/start.txt", 1, 1)]);

    assert!(gone.meets(&stretch("shrinks.txt", 1, 4)));
    assert!(!gone.meets(&stretch("shrinks.txt", 1, 2)));
    assert!(!gone.meets(&stretch("shrinks.txt", 3, 4)));
}

#[test]
fn the_diff_of_a_branch_has_a_deleted_file_by_name_only_and_names_files_from_the_project() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    let docs = inside(&project, "docs");
    commit(&docs, "old.md", "what was in it\n");
    git(&docs, &["config", "color.diff", "always"]);
    git(&docs, &["config", "diff.external", "echo"]);
    git(&docs, &["config", "diff.submodule", "diff"]);
    git(&docs, &["switch", "-q", "-c", "cadence/1"]);
    let submodule = format!("160000,{},lib", "1".repeat(40));
    git(&docs, &["update-index", "--add", "--cacheinfo", &submodule]);
    git(&docs, &["rm", "-q", "old.md"]);
    commit(&docs, "start.txt", "two\n");

    let docs = Repository::placed(&project, "docs");
    let diff = docs.diff(&branch_name("side"), &branch_name("cadence/1"));
    let diff = diff.unwrap();
    for part in [
        "diff --git a/docs/old.md b/docs/old.md\ndeleted file mode",
        "+++ b/docs/start.txt\n",
        "\n+two",
        "\n+Subproject commit 111",
    ] {
        assert!(diff.contains(part), "{diff}");
    }
    assert!(!diff.contains("what was in it"), "{diff}");
}

#[test]
fn the_files_git_has_leave_out_links_and_what_cant_be_opened() {
    let test = Test::new();
    let project = test.project();
    on_main(&project);
    #[cfg(unix)]
    std::os::unix::fs::symlink("notes.txt", project.join("link.txt")).unwrap();
    // macOS refuses a name like this one
    #[cfg(target_os = "linux")]
    {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        fs::write(project.join(OsStr::from_bytes(b"odd\xff.txt")), "one").unwrap();
    }
    fs::write(project.join("sparse.txt"), "one").unwrap();
    git(&project, &["add", "."]);
    git(&project, &["commit", "-q", "-m", "more"]);
    // the way a sparse checkout marks what it keeps off the disk
    git(&project, &["update-index", "--skip-worktree", "sparse.txt"]);
    fs::remove_file(project.join("sparse.txt")).unwrap();
    fs::write(project.join("new.txt"), "one").unwrap();

    let repository = Repository::at(&project).unwrap().unwrap();
    assert_eq!(repository.tracked().unwrap(), ["notes.txt"]);
}

/// The code of a project with these files in it.
fn project_code(test: &Test, files: &[(&str, &str)]) -> ProjectCode {
    let project = test.project();
    for (file, text) in files {
        let path = project.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let names: Vec<String> = files.iter().map(|(file, _)| (*file).to_owned()).collect();
    ProjectCode::read(&project, &names).unwrap()
}

/// The two places of each pair, the changed one first.
fn places(pairs: &[Pair]) -> Vec<(Lines, Lines)> {
    let both = pairs
        .iter()
        .map(|pair| (pair.changed.clone(), pair.other.clone()));
    let mut places: Vec<_> = both.collect();
    places.sort();
    places
}

#[test]
fn a_few_lines_copied_out_of_a_longer_function_are_found() {
    let test = Test::new();
    let export = r#"fn export(rows: &[Row]) -> Result<String, Error> {
    let mut out = String::new();
    out.push_str("header");
    open_file(&out)?;
    for row in rows {
        let name = row.name.trim();
        let total = row.price * row.count;
        out.push_str(&format!("{name},{total}"));
    }
    export_done(out.len());
    Ok(out)
}
"#;
    let report = r#"fn report(limit: usize, rows: &[Row], out: &mut String) {
    trim(out);
    while out.len() > limit {
        out.pop();
    }
    for row in rows {
        let name = row.name.trim();
        let total = row.price * row.count;
        out.push_str(&format!("{name},{total}"));
    }
    flush(out);
}
"#;
    // something else that's copied, and nobody touched
    let settings = "
def load_settings(path):
    with open(path) as handle:
        values = json.load(handle)
    return {key: value for key, value in values.items() if value is not None}
";
    let code = project_code(
        &test,
        &[
            ("src/export.rs", export),
            ("src/report.rs", report),
            ("tools/settings.py", settings),
            ("tools/defaults.py", settings),
        ],
    );

    let pairs = code.alike(&[stretch("src/report.rs", 7, 8)]);
    assert_eq!(
        places(&pairs),
        [(
            stretch("src/report.rs", 6, 10),
            stretch("src/export.rs", 5, 9)
        )]
    );
}

#[test]
fn a_copy_on_one_line_is_found() {
    let test = Test::new();
    let line = "const total = items.reduce((sum, item) => sum + item.price * item.count, 0);";
    let cart = format!("open(cart);\n{line}\nshow(total);\n");
    let order = format!("if (order) {{\n{line}\nsend(order);\n}}\n");
    let code = project_code(&test, &[("cart.js", &cart), ("order.js", &order)]);

    let pairs = code.alike(&[stretch("order.js", 2, 2)]);
    assert_eq!(
        places(&pairs),
        [(stretch("order.js", 2, 2), stretch("cart.js", 2, 2))]
    );
    assert_eq!(pairs[0].tokens, 26);
}

#[test]
fn languages_that_are_compared_with_each_other_leave_tests_out() {
    let test = Test::new();
    let script = "const total = items.reduce((sum, item) => sum + item.price * item.count, 0);\n";
    let c =
        "int area(int width, int height) { if (width < 0) { return 0; } return width * height; }\n";
    let code = project_code(
        &test,
        &[
            ("cart.js", script),
            ("order.ts", script),
            ("tests/cart.js", script),
            ("area.h", c),
            ("shape.cpp", c),
        ],
    );

    let changed = [
        "cart.js",
        "order.ts",
        "tests/cart.js",
        "area.h",
        "shape.cpp",
    ];
    let changed = changed.map(|file| stretch(file, 1, 1));
    assert_eq!(
        places(&code.alike(&changed)),
        [
            (stretch("area.h", 1, 1), stretch("shape.cpp", 1, 1)),
            (stretch("cart.js", 1, 1), stretch("order.ts", 1, 1)),
        ]
    );
}

#[test]
fn tests_in_the_same_rust_file_as_the_code_are_left_out() {
    let test = Test::new();
    let body = "    let mut sum = 0;
    for row in rows {
        sum += row.price * row.count;
    }
    sum
";
    let function = format!("fn total(rows: &[Row]) -> u32 {{\n{body}}}\n");
    // a cfg that only mentions test is code
    let sums = format!(
        "#[cfg(any(test, unix))]
{function}
#[cfg( test )]
mod tests {{
    // one of the helpers
    {function}}}

#[tokio::test]
// with a comment in between
async fn adds_up() {{
{body}}}
"
    );
    let carts = format!(
        "#[test]
fn starts_empty() {{
    assert_eq!(total(&[]), 0);
}} {function}"
    );
    let code = project_code(&test, &[("sums.rs", &sums), ("carts.rs", &carts)]);

    let changed = ["sums.rs", "carts.rs"].map(|file| stretch(file, 1, 100));
    assert_eq!(
        places(&code.alike(&changed)),
        [(stretch("carts.rs", 4, 10), stretch("sums.rs", 2, 8))]
    );
}

#[test]
fn the_page_reviewers_order_lists_what_looks_alike_or_says_why_it_cant() {
    let test = Test::new();
    let merges_into = BTreeMap::from([(String::new(), branch_name("v7"))]);
    let building = Building::new(merges_into, BTreeSet::new());
    waiting_on(&test, Role::PageReviewer, building);
    let project = test.project();
    let load = "
def load_settings(path):
    with open(path) as handle:
        values = json.load(handle)
    return {key: value for key, value in values.items() if value is not None}
";
    commit(&project, "load.py", load);
    commit(&project, "reload.py", load);
    let lines = "    let mut sum = 0;
    for row in rows {
        sum += row.price * row.count;
    }
";
    let totals =
        format!("fn totals(rows: &[Row]) -> u32 {{\n    check(rows);\n{lines}    log(sum)\n}}\n");
    commit(&project, "totals.rs", &totals);
    git(&project, &["switch", "-q", "-c", "cadence/1"]);
    let cart = format!(
        "fn cart(rows: &[Row]) {{\n    if rows.is_empty() {{\n        return;\n    }}\n{lines}    show(sum)\n}}\n"
    );
    commit(&project, "cart.rs", &cart);

    let order = agent(&test, "page-reviewer", None);
    assert_eq!(
        order["look_alike"],
        json!([["cart.rs:5-8", "totals.rs:3-6"]]),
        "{order}"
    );
    assert_eq!(order.get("more_look_alike"), None);

    fs::remove_file(project.join("load.py")).unwrap();
    let refused = agent(&test, "page-reviewer", None);
    assert_eq!(
        (&refused["ok"], &refused["reason"]),
        (&json!(false), &json!("file"))
    );
    let detail = refused["detail"].as_str().unwrap();
    assert!(detail.starts_with("can't read load.py: "), "{detail}");
    assert_eq!(refused.get("look_alike"), None);
}

#[test]
fn a_reviewer_gets_the_longest_100_pairs_and_how_many_more_there_were() {
    let pairs = (20..=120).map(|tokens| Pair {
        changed: stretch("new.rs", tokens, tokens),
        other: stretch("old.rs", tokens, tokens),
        tokens: tokens as usize,
    });
    let alike = LookAlikes::of(pairs.collect()).unwrap();
    let tokens: Vec<usize> = alike.pairs.iter().map(|pair| pair.tokens).collect();
    assert_eq!(tokens, (21..=120).rev().collect::<Vec<_>>());
    assert_eq!(alike.left_out, 1);
}
