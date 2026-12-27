//! One test for each acceptance criterion.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::{Value, json};

use crate::{
    agile,
    repository::{self, GitError, Repository, Who, WhoPart},
    round::{self, Lookups},
    settings::Reviewer,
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
            route: &|_, _| panic!("no agent was expected"),
            review: &|_, _, _| panic!("no outside review was expected"),
            sessions: &|| None,
            session: None,
            clear_point: None,
            script: &self.script,
        };
        run(&outside)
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

fn every_reviewer(answer: impl Fn(Reviewer) -> Value) -> Lookups {
    let answered = |&reviewer| (reviewer, answer(reviewer));
    Reviewer::ALL.iter().map(answered).collect()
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
