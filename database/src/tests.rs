//! One test for each acceptance criterion.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use eframe::egui::{Color32, FontFamily, FontId, vec2};
use serde_json::{Value, json};

use crate::{
    agile, answer, backlog,
    branch::ItemBranch,
    building::{
        About, Answered, Building, Commits, Done, Fix, Instead, Job, LastLook, Reply, Report,
        ReportError, SentReport, SentStuck, Standing, Stuck, SuiteRun, WhatFor,
    },
    database::{ItemId, Save, SaveError},
    design::{BRIGHT, Block, CODE, Design, DesignError, Diagram, INK, shown_size, styled},
    epic::{Epic, EpicKind},
    item::{CantStart, Criterion, Item, ItemType, NotTaken, Stage},
    look::{
        CriterionCheck, Finding, LeftOut, Look, PlanCheck, Problem, Review, Role, Unavailable,
        Verdict,
    },
    next,
    outside::{NoRoute, Route, Session, ToReview},
    plan::{AddChoiceError, Choice, Pick, PickError, Plan},
    planning::{Open, Planning, Ruled, Step, Unsettled},
    project::{MoveError, Place, Places, Project},
    repository::{self, GitError, Repository, Who, WhoPart},
    round::{self, Here, Lookups},
    settings::{OutsideReviewer, Reviewer, Settings},
    task::Task,
    text::{BranchName, Editable, Texts, Title},
};

/// A test's own folders: a project to type in, and a database beside it.
struct Test {
    base: PathBuf,
    /// What git says about who commits.
    who: fn(&Repository) -> Result<Option<Who>, GitError>,
    /// What the reviewers answer.
    reviewers: fn(&str) -> Lookups,
    /// What the plugin's scripts print.
    script: Box<round::Script>,
    /// Where Headroom looks for a safe point.
    clear_point: Option<PathBuf>,
    /// What an outside model finds.
    review: fn(&Path, &ToReview) -> Result<Review, Unavailable>,
    /// The Claude Code sessions there are.
    sessions: Vec<Session>,
}

/// A settings file with nothing set, which is all most tests ask about.
fn unset(_: &Path, name: &str, args: &[&str], _: Option<&str>) -> Value {
    assert_eq!(name, "config.mjs", "{args:?}");
    json!({"ok": true, "values": {}})
}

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
            script: Box::new(unset),
            clear_point: None,
            review: |_, _| panic!("no outside review was expected"),
            sessions: Vec::new(),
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
            settings: &self.base.join("config.json"),
            reviewers: &self.reviewers,
            route: &routed,
            review: &self.review,
            sessions: &|| Some(self.sessions.clone()),
            session: None,
            clear_point: self.clear_point.clone(),
            script: &self.script,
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

/// Every role has an agent, on the session's model.
fn routed(_: &Path, role: Role) -> Result<Route, NoRoute> {
    let agent_type = format!("cadence:{}", role.name());
    Route::read(json!({"ok": true, "agent_type": agent_type, "model": null,
        "reviewer_tiers": {"plan": "balanced"}, "reviewer_efforts": {"plan": "high"}}))
}

fn every_reviewer(answer: impl Fn(Reviewer) -> Value) -> Lookups {
    let answered = |reviewer| (reviewer, answer(reviewer));
    Reviewer::OUTSIDE.into_iter().map(answered).collect()
}

/// No reviewer has a key.
fn no_keys(call: &str) -> Lookups {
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

/// One reviewer answers, and each of the others fails in its own way.
fn one_answers(_call: &str) -> Lookups {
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

fn none_answers(call: &str) -> Lookups {
    let mut lookups = one_answers(call);
    lookups[0].1 = failed("http", json!({"status": 401, "body": "bad key"}));
    lookups[3].1 = failed("transport", json!("getaddrinfo ENOTFOUND"));
    lookups
}

/// OpenAI has a key, and it can't be reached.
fn offline(call: &str) -> Lookups {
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
    assert_eq!(asked(&first), ["Reviewers", "Code host", "Tests"]);

    let answers = json!({"Reviewers": "Claude alone", "Code host": "Forgejo", "Forgejo address": "git.example.com", "Tests": "Yes"});
    let answered = test.panel(&agile::COMMAND, json!({"answers": answers}));
    assert_eq!(
        answered["saved"],
        "Saved Reviewers: Claude alone\nSaved Code host: Forgejo\nSaved Forgejo address: git.example.com\nSaved Tests: Yes"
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
        json!([{"name": "openai", "models": [
            {"tier": "flagship", "id": "big-2"},
            {"tier": "balanced", "id": "mid-1"},
            {"tier": "cheap", "id": "small-1"},
        ]}])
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
    assert_eq!(asked(&add("add --epic 1 Slow page")), ["Type"]);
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
    assert_eq!(asked(&first), ["Code host", "Tests"]);

    let mut answers = json!({"Code host": "None", "Tests": "Yes"});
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
    let new = Place {
        repository: None,
        folder: String::new(),
    };
    Project::new(&Places {
        from_here_up: Vec::new(),
        new,
    })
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
    for (typed, why) in [
        ("2", "Item 2 is a spike, and a spike can't run yet"),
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

    let write = test.panel(&next::COMMAND, json!({"typed": "2"}))["write"].clone();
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
    let file = test.base.join("clear.json");
    test.clear_point = Some(file.clone());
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
    assert_eq!(
        start("None for now")["saved"],
        "Nothing was started. /cad-next 1 starts the first one."
    );
    assert!(!file.exists());
    assert_eq!(start("3")["done"], true);
    let marked = fs::read_to_string(&file).unwrap();
    assert_eq!(marked, r#"{"next":"/cadence:cad-next 3"}"#);
    assert_eq!(test.rows("id", "backlog").len(), 3);
}

fn plan(tasks: &[&str]) -> Plan {
    Plan::new(tasks.iter().map(|&text| text.to_owned()).collect()).unwrap()
}

fn choice(question: &str, pick: &str, other: &str) -> Choice {
    let pick = Pick::new(pick, &[other.into()], "It's harder to change.".into()).unwrap();
    Choice::new(question.into(), "It's less code.".into(), Some(pick)).unwrap()
}

fn problem(what: &str) -> Problem {
    Problem {
        what: what.into(),
        fix: "Write the header.".into(),
        downside: "One more line.".into(),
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
    let with = |why: &str, pick| Choice::new("Which separator?".into(), why.into(), pick);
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
    planning.look.check = Some(PlanCheck {
        wrong: Vec::new(),
        left_out: Vec::new(),
    });
    planning.look.reviews.push(Review {
        by: Reviewer::Claude,
        findings: Vec::new(),
    });
    assert_eq!(planning.next(&settings), Step::Look(vec![Role::Outside]));
    planning.look.unavailable.push(Unavailable {
        by: Reviewer::OpenAI,
        why: "no key".into(),
    });
    assert_eq!(planning.next(&settings), Step::CloseLook);
    planning.close_look();
    assert_eq!(planning.next(&settings), Step::SaveTasks);
}

#[test]
fn what_the_first_look_finds_goes_to_the_planner_and_what_a_later_one_finds_to_you() {
    let settings = Settings::default();
    let mut planning = Planning::default();
    planning.take_plan(plan(&["Write the file", "Add the button"]));
    let header = choice("A header row?", "Yes", "No");
    planning.look.check = Some(PlanCheck {
        wrong: vec![problem("Task 2 has no check.")],
        left_out: vec![LeftOut {
            task: 2,
            choice: header.clone(),
        }],
    });
    let finding = |what: &str| Finding {
        place: "Task 1".into(),
        what: what.into(),
        fails: "The columns have no names.".into(),
        verdict: None,
    };
    planning.look.reviews.push(Review {
        by: Reviewer::Claude,
        findings: vec![finding("No rows."), finding("No\nheader.")],
    });
    assert_eq!(planning.next(&settings), Step::Judge);
    planning.look.judge(vec![
        Verdict::ProvedWrong,
        Verdict::Holds {
            fix: "Write the header.".into(),
            downside: "One more line.".into(),
        },
    ]);
    assert_eq!(planning.next(&settings), Step::CloseLook);
    planning.close_look();
    assert_eq!(planning.next(&settings), Step::Plan);
    let to_fix = [
        problem("Task 1: No header. The columns have no names."),
        problem("Task 2 has no check."),
    ];
    assert_eq!(planning.to_fix, to_fix);

    // the planner forgets the choice that was left out, and has one task now
    planning.take_plan(plan(&["Write the file with a header"]));
    assert_eq!(planning.look.asked_for, to_fix);
    assert_eq!(
        planning.next(&settings),
        Step::Look(vec![Role::PlanChecker])
    );
    planning.look.check = Some(PlanCheck {
        wrong: vec![problem("Task 1 has no check.")],
        left_out: Vec::new(),
    });
    planning.close_look();
    let wrong = problem("Task 1 has no check.");
    let open = vec![Open::Choice(header), Open::StillWrong(wrong.clone())];
    assert_eq!(planning.next(&settings), Step::Ask(open));

    let mut left = Vec::new();
    let yes = Ruled::Choice {
        question: "A header row?".into(),
        ruling: "Yes".into(),
    };
    planning.rule(vec![yes, Ruled::LeaveIt(wrong)], &mut left);
    assert_eq!(left, ["Task 1 has no check."]);
    assert_eq!(planning.next(&settings), Step::SaveTasks);
}

#[test]
fn a_ruling_that_is_not_the_pick_changes_the_plan_and_stays_ruled_in_the_new_one() {
    let settings = Settings::default();
    let header = || choice("A header row?", "Yes", "No");
    let mut first = plan(&["Write the file"]);
    first.add(1, header()).unwrap();
    let mut planning = Planning::default();
    planning.take_plan(first);
    planning.close_look();
    let ruled = Ruled::Choice {
        question: "A header row?".into(),
        ruling: "only when asked".into(),
    };
    planning.rule(vec![ruled], &mut Vec::new());
    assert_eq!(planning.next(&settings), Step::Plan);

    let mut second = plan(&["Add a tick box", "Write the file"]);
    second.add(2, header()).unwrap();
    planning.take_plan(second);
    planning.close_look();
    assert_eq!(planning.next(&settings), Step::SaveTasks);
    let task = &planning.plan.unwrap().tasks[1];
    assert_eq!(
        task.with_rulings(),
        "Write the file\n\nRulings:\n- A header row? only when asked"
    );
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

/// OpenAI finds one thing in the plan.
fn no_header(_: &Path, ask: &ToReview) -> Result<Review, Unavailable> {
    assert_eq!((ask.model.as_str(), ask.effort), ("mid-1", Some("high")));
    let work: Value = serde_json::from_str(ask.work).unwrap();
    assert_eq!(work["artifact"], "Task 1:\nWrite the file");
    let finding = Finding {
        place: "plan:1".into(),
        what: "No header.".into(),
        fails: "The columns have no names.".into(),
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
    test.here(|here| {
        here.change(|project, db| {
            project.settings = with_openai();
            project.save(db)
        })
        .unwrap();
    });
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
        ["cadence:cad-plan-checker", "cadence:cad-reviewer"]
    );
    let run = looking["run"].as_str().unwrap();
    assert!(run.contains(r#"{"role":"outside","typed":"1"}"#), "{run}");
    let nothing = || json!({"wrong": [], "choices": []});
    hand_in(&test, "cad-plan-checker", nothing());
    hand_in(&test, "cad-reviewer", json!({"findings": []}));
    assert_eq!(agent(&test, "outside", None)["saved"], "Saved.");
    let judging = go_on(typed());
    assert_eq!(judging["saved"], "Trying to prove 1 finding wrong.");
    let order = agent(&test, "cad-reviewer", None);
    assert_eq!(order["findings"][0]["what"], "No header.");
    let verdict = json!({"finding": 1, "wrong": false, "would": "Write the header.",
        "downside": "One more line."});
    hand_in(&test, "cad-reviewer", json!({"verdicts": [verdict]}));

    let fixing = go_on(typed());
    assert_eq!(fixing["saved"], "Changing the plan of item 1.");
    let order = agent(&test, "cad-planner", None);
    assert_eq!(order["fix"][0]["would"], "Write the header.");
    let separator = json!({"question": "Which separator?", "pick": "A comma", "others": ["A tab"],
        "why": "It's the default.", "downside": "Commas get quoted.", "task": 1});
    let changed = json!({"tasks": ["Write the file with a header"], "choices": [separator]});
    hand_in(&test, "cad-planner", changed);
    assert_eq!(starts(&go_on(typed())), ["cadence:cad-plan-checker"]);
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
    assert_eq!(starts(&saved), ["cadence:cad-executor"]);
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
    let busy = json!({"pid": 7, "sessionId": "other", "cwd": project, "status": "busy"});
    test.sessions = vec![serde_json::from_value(busy).unwrap()];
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
    let only_you = Choice::new("Who gets the file?".into(), why.into(), None);
    plan.add(1, only_you.unwrap()).unwrap();
    test.here(|here| {
        here.change_item("1", |item| {
            let unsettled = item.unsettled.get_or_insert_default();
            let planning = unsettled.planning.get_or_insert_default();
            planning.take_plan(plan);
            planning.close_look();
            Ok(())
        })
        .unwrap();
    });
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
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho 'not today' >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    hook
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
    let (taken, unsettled) =
        with_building(item, building, |item| item.take(report, commits, untracked));
    match taken {
        Ok(()) => Ok(unsettled.waiting_for.is_empty()),
        Err(NotTaken::Report(why)) => Err(why),
        Err(why) => panic!("{why:?}"),
    }
}

fn fix(what: &str, what_for: WhatFor) -> Fix {
    Fix {
        problem: problem(what),
        what_for,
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
fn what_is_left_is_asked_one_thing_at_a_time_and_a_criterion_cannot_be_left() {
    let mut item = built();
    let standing = all_committed("abc");
    let header = fix("No header.", WhatFor::Finding);
    let unmet = fix("Not met: It works", WhatFor::Criterion("It works".into()));
    let slow = fix("It's slow.", WhatFor::Test);
    let mut building = Building {
        still_wrong: vec![header.clone(), unmet.clone(), slow.clone()],
        ..Building::default()
    };
    let reword = || Instead::Reword("It works".into());
    let open = vec![
        Open::Left(header.clone(), Instead::LeaveIt),
        Open::Left(unmet.clone(), reword()),
        Open::Left(slow.clone(), Instead::LeaveIt),
    ];
    assert_eq!(next_of(&mut item, &building, &standing), Step::Ask(open));
    assert_eq!(reword().choice(), "Change the criterion");

    let answers = vec![
        Answered::StillWrong(header.clone(), Reply::LeaveIt),
        Answered::StillWrong(unmet.clone(), Reply::Reword("It writes a file".into())),
        Answered::StillWrong(slow, Reply::Do("Cache it.".into())),
    ];
    let ((), ruled) = with_building(&mut item, &mut building, |item| item.rule(answers));
    assert_eq!(ruled.left_as_it_is, ["No header."]);
    assert_eq!(item.criteria[0].text, "It writes a file");
    assert_eq!(building.decided, ["It's slow. Do this: Cache it."]);
    assert_eq!(building.to_fix[0].problem.fix, "Cache it.");
    assert!(building.still_wrong.is_empty());
    assert_eq!(
        next_of(&mut item, &building, &standing),
        Step::Build(Job::Fixes)
    );

    // the builder says it's stuck, which comes before anything else
    item.criteria[0].text = "It works".into();
    let stuck = |fix, task| {
        Some(SentStuck {
            what: "No key.".into(),
            would: "Skip\nit.".into(),
            downside: "It isn't run.".into(),
            task,
            fix,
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
    let mut building = Building {
        to_fix: vec![unmet.clone(), header.clone()],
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

fn holds(look: &mut Look) {
    look.judge(vec![Verdict::Holds {
        fix: "Write the rows.".into(),
        downside: "It takes longer.".into(),
    }]);
}

#[test]
fn the_builder_goes_first_then_the_look_one_round_of_fixes_and_then_you() {
    let mut item = built();
    item.tasks.all_mut().unwrap()[0].is_done = false;
    let mut building = Building::default();
    let both = || Step::Look(vec![Role::Reviewer, Role::Verifier]);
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
    assert_eq!(next_of(&mut item, &building, &one), both());
    look_at_code(&mut item, &mut building.look, &["No header."], false);
    assert_eq!(next_of(&mut item, &building, &one), Step::Judge);
    holds(&mut building.look);
    assert_eq!(next_of(&mut item, &building, &one), Step::CloseLook);

    // the first look's findings go to the builder without asking
    with_building(&mut item, &mut building, Item::close_look);
    assert_eq!(building.to_fix.len(), 2);
    assert!(building.still_wrong.is_empty());
    assert_eq!(next_of(&mut item, &building, &one), build(Job::Fixes));
    for fix in &mut building.to_fix {
        fix.is_done = true;
    }
    let two = all_committed("two");
    assert_eq!(next_of(&mut item, &building, &two), build(Job::Suite));
    suite(&mut item, &mut building, &two);
    assert_eq!(next_of(&mut item, &building, &two), both());
    look_at_code(&mut item, &mut building.look, &[], false);
    assert_eq!(next_of(&mut item, &building, &two), Step::CloseLook);
    with_building(&mut item, &mut building, Item::close_look);
    let unmet = fix("Not met: It works", WhatFor::Criterion("It works".into()));
    assert_eq!(building.still_wrong, std::slice::from_ref(&unmet));
    let open = vec![Open::Left(
        unmet.clone(),
        Instead::Reword("It works".into()),
    )];
    assert_eq!(next_of(&mut item, &building, &two), Step::Ask(open));

    // you have it fixed, and with no new commit and no finding, only the check looks again
    let answer = Answered::StillWrong(unmet, Reply::Do("Write the rows.".into()));
    with_building(&mut item, &mut building, |item| item.rule(vec![answer]));
    assert_eq!(next_of(&mut item, &building, &two), build(Job::Fixes));
    building.to_fix[0].is_done = true;
    let check = Step::Look(vec![Role::Verifier]);
    assert_eq!(next_of(&mut item, &building, &two), check);
    building.look.criteria = Some(vec![CriterionCheck {
        saw: "It wrote the rows.".into(),
        problem: None,
    }]);
    item.criteria[0].is_met = true;
    assert_eq!(next_of(&mut item, &building, &two), Step::CloseLook);
    with_building(&mut item, &mut building, Item::close_look);
    assert_eq!(next_of(&mut item, &building, &two), Step::Merge);

    // and new commits start a look again
    let three = all_committed("three");
    suite(&mut item, &mut building, &three);
    assert_eq!(next_of(&mut item, &building, &three), both());
}

#[test]
fn finishing_an_item_closes_it_and_gives_back_what_it_came_to() {
    let mut item = built();
    item.criteria[0].is_met = true;
    let commits = all_committed("abc").commits;
    let mut building = Building {
        last_look: Some(LastLook {
            at: commits.clone(),
            criteria: vec!["It works".into()],
            saw: vec!["It wrote the rows.".into()],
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
        finished.met,
        [("It works".to_owned(), "It wrote the rows.".to_owned())]
    );
    assert_eq!(finished.left_as_it_is, ["No header."]);
    assert_eq!(finished.new_files, ["notes.txt"]);
    assert!(item.is_finished);
    assert_eq!(item.unsettled, None);
}

/// The outside model reads what was built, in both repositories, and finds nothing.
fn reads_the_code(_: &Path, ask: &ToReview) -> Result<Review, Unavailable> {
    let work: Value = serde_json::from_str(ask.work).unwrap();
    let artifact = work["artifact"].as_str().unwrap();
    for part in [
        "Task 1:\nWrite the file",
        "+rows",
        "In the repository tests/:\n",
        "+a test",
    ] {
        assert!(artifact.contains(part), "{artifact}");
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
    test.here(|here| {
        here.change(|project, db| {
            project.settings = with_openai();
            project.save(db)
        })
        .unwrap();
    });

    let building = go_on_with(&test, true);
    assert_eq!(
        building["saved"],
        "Made cadence/1 and switched to it\nBuilding item 1: 0 of 1 tasks are done."
    );
    assert_eq!(starts(&building), ["cadence:cad-executor"]);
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
        ["cadence:cad-reviewer", "cadence:cad-verifier"]
    );
    let diff = |folder: &Path| format!("git -C '{}' diff", folder.display());
    assert_eq!(
        order("cad-reviewer"),
        json!({"ok": true, "saved": "", "item": item, "epic": epic,
            "tasks": ["Write the file"], "settled": [],
            "commands": [format!("{} v7...cadence/1", diff(&project.join(""))),
                format!("{} side...cadence/1", diff(&inner))],
            "hand_in": hand_in_hint})
    );
    let mut numbered = item.clone();
    numbered["acceptance_criteria"] = json!([{"criterion": 1, "text": "It works"}]);
    assert_eq!(
        order("cad-verifier"),
        json!({"ok": true, "saved": "", "item": numbered, "epic": epic,
            "tasks": ["Write the file"], "settled": [], "hand_in": hand_in_hint})
    );
    hand_in(&test, "cad-reviewer", json!({"findings": []}));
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
    fs::remove_file(hook).unwrap();

    let end = go_on_with(&test, true);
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
        detail.starts_with("Cadence couldn't merge the epic's branch in. Git said:\n")
            && detail.contains("untracked working tree files"),
        "{detail}"
    );
    assert_eq!(text("new.txt"), "mine");
    fs::remove_file(project.join("new.txt")).unwrap();

    commit(&project, "export.txt", "mine");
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
    branch.merge_back(message).unwrap();
    for (folder, back) in [(&project, "v7"), (&inner, "side")] {
        assert_eq!(standing_of(folder), (back.into(), true));
        assert_eq!(git(folder, &["log", "-1", "--format=%s"]), message);
    }
}

#[test]
fn a_finished_item_marks_where_headroom_goes_on() {
    let mut test = Test::new();
    let file = test.base.join("clear.json");
    test.clear_point = Some(file.clone());
    let project = ready(&test, &["Write CSV", "Pick columns"]);
    knows_who(&project);
    save_a_task(&test, "1");
    save_a_task(&test, "2");
    // no agents: one call makes its branch, then it's all saved as done, and the next one finishes it
    let finish = |number: &str| {
        let request = json!({"typed": number, "isFirst": true});
        test.panel(&next::COMMAND, request.clone());
        let at = Commits::from([(String::new(), git(&project, &["rev-parse", "HEAD"]))]);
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
                    at: at.clone(),
                    criteria: vec!["It works".into()],
                    saw: vec!["It does.".into()],
                });
                building.looking_at = at;
                Ok(())
            })
            .unwrap();
        });
        test.panel(&next::COMMAND, request);
        fs::read_to_string(&file).unwrap()
    };

    assert_eq!(finish("1"), r#"{"next":"/cadence:cad-backlog"}"#);
    assert_eq!(finish("2"), r#"{"next":"/cadence:cad-next"}"#);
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
    assert_eq!(starts(&building), ["cadence:cad-executor"]);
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
    built.to_fix = vec![fix("No header.", WhatFor::Finding)];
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
        planning: None,
        building: Some(built),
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
    let leave = || branch.leave(&nothing_in_it);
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

    fs::write(project.join("notes.txt"), "half").unwrap();
    assert_eq!(
        drop()["detail"],
        "There are uncommitted changes, so nothing was dropped:\nnotes.txt"
    );
    assert_eq!(left(), (vec![json!([1]), json!([2])], vec![json!([2])]));
    git(&project, &["checkout", "-q", "notes.txt"]);

    assert_eq!(
        drop()["saved"],
        "Dropped item 2, \"Slow page\"\nSwitched to v7\nSwitched tests to side\nIts branch, cadence/2, stays."
    );
    assert_eq!(left(), (vec![json!([1])], Vec::new()));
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
            answer("design", file),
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
        answer("cad-nothing", "")["detail"],
        "the commands are cad-agile, cad-backlog, cad-next, design"
    );
}
