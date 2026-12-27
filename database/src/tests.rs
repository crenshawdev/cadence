//! One test for each acceptance criterion.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::{Value, json};

use crate::{
    agile, backlog, branch, database, next,
    project::{self, Who},
    release,
    round::{self, Lookups},
};

/// A test's own folders: a project to type in, and a database beside it.
struct Test {
    base: PathBuf,
    /// What git says about who commits.
    who: fn(&Path) -> Option<Who>,
    /// What the reviewers answer.
    reviewers: fn(&str) -> Lookups,
    /// What route.mjs says about an agent.
    route: fn(&Path, &str) -> Value,
    /// What an outside model finds.
    review: fn(&Path, &[&str], &str) -> Value,
    /// The Claude Code sessions there are.
    sessions: Vec<Value>,
    /// Where Headroom reads a safe point from, while its auto-clear is on.
    clear_point: Option<PathBuf>,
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
            who: |_| None,
            reviewers: no_keys,
            route: routed,
            review: unreviewed,
            sessions: Vec::new(),
            clear_point: None,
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
            route: &self.route,
            review: &self.review,
            sessions: &|| Some(self.sessions.clone()),
            session: Some("own".into()),
            clear_point: self.clear_point.clone(),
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

    /// Put something in the database, as this folder's project.
    fn put(
        &self,
        folder: &Path,
        make: fn(&rusqlite::Transaction, &Value) -> database::Answer,
        mut request: Value,
    ) -> Value {
        let places = project::places(folder);
        request["places"] = places["places"].clone();
        request["new_project"] = places["new_project"].clone();
        database::changed(&self.cadence(), &request, make).unwrap()
    }

    /// An epic and, in it, items of these types and titles.
    fn epic(&self, folder: &Path, title: &str, items: &[(&str, &str)]) -> Value {
        let epic = json!({"title": title, "description": "", "catch_all": false});
        let epic = self.put(folder, database::add_epic, json!({"epic": epic}))["epic"].clone();
        for (kind, title) in items {
            let item = json!({"title": title, "type": kind, "epic": epic});
            self.put(folder, database::add_item, json!({"item": item}));
        }
        epic
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// Every role has an agent, on the session's model.
fn routed(_: &Path, role: &str) -> Value {
    json!({"ok": true, "agent_type": format!("cadence:{role}"), "model": null,
        "reviewer_tiers": {"plan": "balanced", "diff": "flagship"},
        "reviewer_efforts": {"plan": "high", "diff": "high"}})
}

/// No outside model is there to be asked.
fn unreviewed(_: &Path, args: &[&str], _: &str) -> Value {
    panic!("no outside review was expected: {args:?}")
}

/// OpenAI reads the plan and finds one thing, and Gemini's key is refused.
fn one_reviews(_: &Path, args: &[&str], work: &str) -> Value {
    assert!(
        work.contains("Write CSV") && work.contains("Write the file"),
        "{work}"
    );
    match args[2] {
        "openai" => {
            assert_eq!(args[3..], ["--model", "mid-1", "--effort", "high"]);
            json!({"ok": true, "findings": [{"file": "plan", "line": 1, "severity": "low",
                "claim": "No header.", "failure_scenario": "The columns have no names."}]})
        }
        _ => {
            // it has no model of the kind a plan review takes, so it gets the one it has
            assert_eq!(args[4], "g-1");
            failed("http", json!({"status": 401, "body": "bad key"}))
        }
    }
}

fn every_reviewer(answer: impl Fn(&str) -> Value) -> Lookups {
    round::REVIEWERS
        .map(|name| (name, answer(name)))
        .into_iter()
        .collect()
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
        "openai" => openai_models(),
        "gemini" => failed(
            "http",
            json!({"status": 400, "body": "reason: API_KEY_INVALID"}),
        ),
        "deepseek" => failed("no-key", json!(null)),
        _ => failed("http", json!({"status": 503, "body": "down for repairs"})),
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
        "key-check" => json!({"ok": true, "has_key": name == "openai"}),
        _ => failed("transport", json!("getaddrinfo ENOTFOUND")),
    })
}

/// A repository on this branch with one commit and someone to make more.
fn repository_on(folder: &Path, branch: &str) {
    repository(folder, None);
    git(
        folder,
        &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
    );
    git(folder, &["config", "user.name", "t"]);
    git(folder, &["config", "user.email", "t@example.com"]);
    git(folder, &["commit", "-q", "--allow-empty", "-m", "start"]);
}

/// Make the folder a repository, with an address when one is given.
fn repository(folder: &Path, address: Option<&str>) {
    fs::create_dir_all(folder).unwrap();
    let git = |args: &[&str]| assert!(project::git(folder, args).unwrap().status.success());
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
fn the_backlog_is_printed_top_first_and_says_when_it_is_empty() {
    let test = Test::new();
    let project = test.project();
    let print = || test.send(&project, &backlog::COMMAND, "print", "{}")["text"].clone();
    let empty = "The backlog is empty. /cad-backlog add and your line adds an item.";
    assert_eq!(print(), empty);

    let other = test.base.join("other");
    fs::create_dir(&other).unwrap();
    test.epic(&other, "Not ours", &[("story", "Not ours either")]);
    assert_eq!(print(), empty);

    test.epic(&project, "Exports", &[("story", "One"), ("spike", "Two")]);
    test.put(&project, database::move_item, json!({"id": 3, "place": 1}));
    assert_eq!(
        print(),
        "3  spike  Two  2 Exports\n2  story  One  2 Exports"
    );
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
    assert_eq!(settings[0][0]["git.forge_provider"], "github");
    assert_eq!(settings[0][0]["git.forge_repo"], "team/app");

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
    assert_eq!(settings[1][0]["git.forge_provider"], "none");
    let again = test.panel_in(&other, &agile::COMMAND, json!({}));
    assert!(!asked(&again).contains(&"Code host".to_owned()));
}

#[test]
fn when_git_cannot_say_who_commits_its_reason_comes_with_the_question() {
    let mut test = Test::new();
    test.who = |_| {
        Some(Who {
            problem: "fatal: no email was given".into(),
            missing: vec!["name", "email"],
        })
    };
    let inside = test.panel(&agile::COMMAND, json!({}));
    for name in ["Git name", "Git email"] {
        assert_eq!(
            question(&inside, name)["reasons"],
            "Git can't say who commits here: `fatal: no email was given`"
        );
    }

    // the real look at git, in a folder that's no repository
    test.who = project::who;
    let plain = test.panel(&agile::COMMAND, json!({}));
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
        settings(&test),
        json!({
            "review.reviewers": ["claude-subagent", "openai"],
            "review.providers.openai.tiers.flagship": "big-2",
            "review.providers.openai.tiers.balanced": "mid-1",
            "review.providers.openai.tiers.cheap": "small-1",
        })
    );

    let keyless = Test::new();
    let first = keyless.panel(&agile::COMMAND, json!({}));
    assert!(!asked(&first).contains(&"Reviewers".to_owned()));
    keyless.panel(&agile::COMMAND, json!({"answers": {}}));
    assert_eq!(
        settings(&keyless),
        json!({"review.reviewers": ["claude-subagent"]})
    );

    let mut unreached = Test::new();
    unreached.reviewers = offline;
    unreached.panel(&agile::COMMAND, json!({"answers": {}}));
    assert_eq!(settings(&unreached), json!({}));
}

#[test]
fn an_item_is_saved_as_typed_a_bug_on_top_and_only_what_is_missing_is_asked() {
    let test = Test::new();
    let add = |typed: &str| test.panel(&backlog::COMMAND, json!({"typed": typed}));
    test.epic(&test.project(), "Exports", &[]);
    let spike = add("add --spike Look into CSV");
    let saved = spike["saved"].as_str().unwrap();
    assert!(saved.ends_with("Saved Epic: 1, Exports (the only open one)"));

    test.epic(&test.project(), "Logins", &[]);
    let line = r#"Reset "links"  expire --bug \ $(too) early "#;
    let bug = add(&format!("add --epic 2 --bug {line}"));
    assert_eq!((asked(&bug), bug["item"].clone()), (vec![], json!(2)));
    add("add --story --epic 1 Export to CSV");
    assert_eq!(
        test.rows(r#"title, epic_id, "order""#, "backlog"),
        [
            json!(["Look into CSV", 1, 2]),
            json!([line, 2, 1]),
            json!(["Export to CSV", 1, 3]),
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

/// A project with one epic and these stories in it, numbered from 1.
fn filled(test: &Test, titles: &[&str]) {
    let items: Vec<(&str, &str)> = titles.iter().map(|&title| ("story", title)).collect();
    test.epic(&test.project(), "Exports", &items);
}

/// A line that can't change anything, and why.
fn refused(test: &Test, typed: &str, because: &str) {
    let input = json!({"typed": typed}).to_string();
    let answer = test.send(&test.project(), &backlog::COMMAND, "line", &input);
    assert_eq!(answer["ok"], false, "{typed}");
    let detail = answer["detail"].as_str().unwrap();
    assert!(detail.contains(because), "{typed}: {detail}");
    let hint = answer["hint"].as_str().unwrap();
    assert!(hint.contains("no change was saved") || hint.starts_with("Nothing was changed"));
}

#[test]
fn one_line_moves_an_item_or_says_why_it_changes_nothing() {
    let test = Test::new();
    filled(&test, &["One", "Two", "Three", "Four"]);
    let other = test.base.join("other");
    fs::create_dir(&other).unwrap();
    test.epic(&other, "Not ours", &[("story", "Not ours either")]);
    let line = |typed: &str| {
        test.send(
            &test.project(),
            &backlog::COMMAND,
            "line",
            &json!({"typed": typed}).to_string(),
        )
    };
    let order = || {
        let items = line("")["items"].as_array().unwrap().clone();
        items
            .iter()
            .map(|item| item["id"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };

    for (typed, saved, after) in [
        ("3 to top", "Moved item 3 to place 1: Three", [3, 1, 2, 4]),
        ("3 to 3", "Moved item 3 to place 3: Three", [1, 2, 3, 4]),
        ("4 before 2", "Moved item 4 to place 2: Four", [1, 4, 2, 3]),
        ("1 after 2", "Moved item 1 to place 3: One", [4, 2, 1, 3]),
    ] {
        assert_eq!(line(typed)["saved"], saved, "{typed}");
        assert_eq!(order(), after, "{typed}");
    }
    refused(&test, "5 to top", "5 isn't an open item of this project");
    refused(&test, "1 before 5", "5 isn't an open item of this project");
    refused(&test, "1 to 5", "no place 5");
    refused(
        &test,
        "1 to 99999999999999999999",
        "no place 99999999999999999999,",
    );
    refused(&test, "1 after 1", "itself");
    refused(&test, "1 up a bit", "I can't read \"1 up a bit\"");
    assert_eq!(order(), [4, 2, 1, 3]);
}

#[test]
fn drop_shows_the_title_and_deletes_only_after_a_yes_with_the_tasks_of_a_started_item() {
    let test = Test::new();
    let project = on_v7(&test);
    filled(&test, &["Reset links expire too early", "Slow page"]);
    let drop = |typed: &str, answers: Value| {
        let request = json!({"typed": typed, "answers": answers});
        test.panel(&backlog::COMMAND, request)
    };
    let left = || test.rows("id", "backlog");

    let first = drop("drop 1", json!({}));
    assert_eq!(
        question(&first, "Drop")["ask"],
        "Drop item 1, \"Reset links expire too early\"? This deletes it."
    );
    drop("drop 1", json!({"Drop": "No"}));
    assert_eq!(left(), [json!([1]), json!([2])]);
    drop("drop 1", json!({"Drop": "Yes"}));
    assert_eq!(left(), [json!([2])]);

    change(
        &test,
        "INSERT INTO task (backlog_id, state_id, \"order\", description) VALUES (2, 1, 1, 'Measure it')",
    );
    // half built, with a repository inside the project on its branch too
    let inner = inside(&project, "tests");
    for folder in [&project, &inner] {
        git(folder, &["switch", "-q", "-c", "cadence/2"]);
    }
    change(
        &test,
        r#"UPDATE backlog SET unsettled = '{"branches":{"":"v7","tests":"side"}}' WHERE id = 2"#,
    );
    let asked = drop("drop 2", json!({}));
    assert_eq!(
        question(&asked, "Drop")["ask"],
        "Drop item 2, \"Slow page\"? It's planned or partly built, and its tasks go too. This deletes it."
    );
    // not while it's being built
    let input = json!({"typed": "drop 2", "answers": {"Drop": "Yes"}, "agentsWorking": true});
    let answer = test.send(&project, &backlog::COMMAND, "line", &input.to_string());
    assert_eq!(
        answer["detail"],
        "A Cadence agent is still working in this session"
    );
    assert_eq!(left(), [json!([2])]);
    // nor while leaving its branch would take something nobody committed along
    fs::write(inner.join("start.txt"), "mine").unwrap();
    let input = json!({"typed": "drop 2", "answers": {"Drop": "Yes"}}).to_string();
    let answer = test.send(&project, &backlog::COMMAND, "line", &input);
    assert_eq!(
        answer["detail"],
        "There are uncommitted changes, so nothing was dropped:\ntests/start.txt"
    );
    assert_eq!(left(), [json!([2])]);
    git(&inner, &["checkout", "-q", "start.txt"]);

    let dropped = drop("drop 2", json!({"Drop": "Yes"}));
    assert_eq!(
        dropped["saved"],
        "Dropped item 2, \"Slow page\"\nSwitched to v7\nSwitched tests to side\nIts branch, cadence/2, stays."
    );
    assert!(left().is_empty());
    assert!(test.rows("id", "task").is_empty());
    // the next item starts where this one did, and this one's branch is still there
    for (folder, back) in [(&project, "v7"), (&inner, "side")] {
        assert_eq!(git(folder, &["branch", "--show-current"]), back);
        assert_eq!(git(folder, &["branch", "--list", "cadence/2"]), "cadence/2");
    }
}

#[test]
fn an_edit_saves_its_flags_at_once_and_new_text_only_after_a_yes_to_what_was_shown() {
    let test = Test::new();
    filled(&test, &["Reset links expire too early"]);
    test.epic(&test.project(), "Logins", &[]);
    let database = || rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let change = |statement: &str| database().execute(statement, []).unwrap();
    let ask = |command: &round::Command, request: Value| test.panel(command, request);
    let item = || {
        test.rows(
            "type_id, epic_id, description, json(acceptance_criteria)",
            "backlog",
        )[0]
        .clone()
    };

    let flagged = ask(
        &backlog::COMMAND,
        json!({"typed": "edit 1 --spike --epic 2"}),
    );
    assert_eq!(flagged["done"], true);
    assert_eq!((item()[0].clone(), item()[1].clone()), (json!(3), json!(2)));
    let flagged = ask(
        &agile::COMMAND,
        json!({"typed": "edit 1 --catch-all yes --review 2027-03-01"}),
    );
    assert_eq!(flagged["done"], true);
    assert_eq!(
        test.rows("catch_all, review_date", "epic")[0],
        json!([1, "2027-03-01"])
    );

    change(r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It lasts a day","met":true}]'"#);
    let typed = "edit 1 --bug say how long";
    let written = ask(&backlog::COMMAND, json!({"typed": typed}));
    assert_eq!(
        written["write"],
        json!({"words": "say how long", "now": {"title": "Reset links expire too early",
            "description": "", "acceptance_criteria": ["It lasts a day"]}})
    );
    let text = json!({"description": "After ten minutes.",
        "acceptance_criteria": ["It lasts a day", "The mail says so"]});
    let shown = ask(&backlog::COMMAND, json!({"typed": typed, "text": text}));
    let reasons = question(&shown, "Save this")["reasons"].clone();
    for part in ["It lasts a day", "After ten minutes.", "The mail says so"] {
        assert!(reasons.as_str().unwrap().contains(part), "{reasons}");
    }
    let yes = |text: &Value, hash: &Value| {
        let request =
            json!({"typed": typed, "text": text, "hash": hash, "answers": {"Save this": "Yes"}});
        ask(&backlog::COMMAND, request)
    };
    let other = yes(&json!({"description": "Something else"}), &shown["hash"]);
    assert_eq!(asked(&other), ["Save this"]);
    change("UPDATE backlog SET description = 'From another session'");
    let again = yes(&text, &shown["hash"]);
    let reasons = question(&again, "Save this")["reasons"].clone();
    assert!(reasons.as_str().unwrap().contains("From another session"));
    assert_eq!(item()[2], "From another session");

    assert_eq!(yes(&text, &again["hash"])["done"], true);
    assert_eq!(item()[2], "After ten minutes.");
    assert_eq!(
        item()[3],
        json!([{"text": "It lasts a day", "met": true}, {"text": "The mail says so", "met": false}])
    );

    let text = json!({"title": "Sign in", "description": "Everyone gets in."});
    let request = json!({"typed": "edit 2 name it better", "text": text});
    let shown = ask(&agile::COMMAND, request.clone());
    let epic = || test.rows("title, description", "epic")[1].clone();
    assert_eq!(epic(), json!(["Logins", ""]));
    let mut yes = request;
    yes["hash"] = shown["hash"].clone();
    yes["answers"] = json!({"Save this": "Yes"});
    assert_eq!(ask(&agile::COMMAND, yes)["done"], true);
    assert_eq!(epic(), json!(["Sign in", "Everyone gets in."]));

    // new text for a started item takes its tasks, and waits while it's being built
    database()
        .execute_batch(
            r#"INSERT INTO task (backlog_id, state_id, "order", description) VALUES (1, 1, 1, 'Time it');
            UPDATE backlog SET unsettled = '{"branches":{"":"v7"},"started":["cad-executor"]}' WHERE id = 1"#,
        )
        .unwrap();
    let typed = "edit 1 say ten";
    let building = json!({"typed": typed, "agentsWorking": true});
    let answer = test.send(
        &test.project(),
        &backlog::COMMAND,
        "line",
        &building.to_string(),
    );
    assert_eq!(
        answer["detail"],
        "A Cadence agent is still working in this session"
    );
    let flags = json!({"typed": "edit 1 --story", "agentsWorking": true});
    assert_eq!(
        test.send(
            &test.project(),
            &backlog::COMMAND,
            "line",
            &flags.to_string()
        )["ok"],
        true
    );
    assert_eq!(test.rows("id", "task").len(), 1);
    let text = json!({"description": "After ten seconds."});
    let shown = ask(&backlog::COMMAND, json!({"typed": typed, "text": text}));
    let downside = question(&shown, "Save this")["downside"].clone();
    assert!(
        downside.as_str().unwrap().contains("so are its tasks"),
        "{downside}"
    );
    let yes = json!({"typed": typed, "text": text, "hash": shown["hash"],
        "answers": {"Save this": "Yes"}});
    assert_eq!(ask(&backlog::COMMAND, yes)["done"], true);
    assert!(test.rows("id", "task").is_empty());
    let kept = test.rows("json(unsettled)", "backlog")[0][0].clone();
    assert_eq!(
        (kept["branches"][""].clone(), kept["started"].clone()),
        (json!("v7"), json!([]))
    );
}

/// The open items' numbers, top first.
fn order(test: &Test) -> Vec<i64> {
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let query = "SELECT id FROM backlog ORDER BY \"order\", id";
    let mut query = database.prepare(query).unwrap();
    let ids = query.query_map([], |row| row.get(0)).unwrap();
    ids.map(Result::unwrap).collect()
}

/// A story as Claude drafts it.
fn drafted(place: &str, title: &str) -> Value {
    json!({"place": place, "title": title, "description": format!("About {title}."),
        "acceptance_criteria": [format!("{title} works")]})
}

#[test]
fn refines_an_item_and_saves_only_what_gets_a_yes_the_first_part_keeping_its_number_and_place() {
    let test = Test::new();
    let items = [("bug", "Reset links break"), ("story", "Slow page")];
    test.epic(&test.project(), "Logins", &items);
    let ask = |request: Value| test.panel(&next::COMMAND, request);
    let item =
        |id: usize| test.rows("title, description, type_id, epic_id", "backlog")[id - 1].clone();

    let write = ask(json!({"typed": "1"}))["write"].clone();
    assert_eq!(write["epic"], json!({"title": "Logins", "description": ""}));
    assert_eq!(write["other_items"], json!(["Slow page"]));
    assert_eq!(
        write["drafts"],
        json!([{"place": "item 1", "title": "Reset links break", "description": "",
            "acceptance_criteria": []}])
    );

    let split = json!([
        drafted("item 1", "Links last"),
        drafted("item 1", "Links work once"),
        drafted("item 1", "Links say why"),
    ]);
    let shown = ask(json!({"typed": "1", "drafts": split}));
    assert_eq!(asked(&shown), ["Draft 1", "Draft 2", "Draft 3"]);
    let first = question(&shown, "Draft 1");
    assert_eq!(first["ask"], "Change item 1 to this?");
    assert_eq!(first["title"], "Links last");
    let text = first["reasons"].as_str().unwrap();
    for part in [
        "Reset links break",
        "Links last",
        "About Links last.",
        "- Links last works",
    ] {
        assert!(text.contains(part), "{text}");
    }
    assert_eq!(question(&shown, "Draft 2")["ask"], "Add this as a new bug?");
    // what the panel works out for these questions, so it knows the program asked them
    assert_eq!(shown["ask"]["seal"], "67f0497e");
    assert_eq!(item(1), json!(["Reset links break", "", 2, 1]));
    assert_eq!(order(&test), [1, 2]);

    let answers = json!({"Draft 1": "Yes", "Draft 2": "say for how long", "Draft 3": "Yes"});
    let some =
        ask(json!({"typed": "1", "drafts": split, "hash": shown["hash"], "answers": answers}));
    assert_eq!(
        some["saved"],
        "Saved item 1: Links last\nSaved item 3: Links say why"
    );
    assert_eq!(some.get("done"), None);
    assert_eq!(order(&test), [1, 3, 2]);
    let mut back = drafted("before 3", "Links work once");
    back["words"] = json!("say for how long");
    assert_eq!(some["write"]["drafts"], json!([back]));

    let redraft = json!([drafted("before 3", "Links work once, for a day")]);
    let shown = ask(json!({"typed": "1", "drafts": redraft}));
    let done = ask(
        json!({"typed": "1", "drafts": redraft, "hash": shown["hash"],
        "answers": {"Draft 1": "Yes"}}),
    );
    // item 1 was saved, so it goes straight on, and there's nowhere to build it
    assert_eq!(
        done["saved"],
        "Saved item 4: Links work once, for a day\nThere's no git repository with a commit here, so nothing can be built. Make one, then /cad-next 1."
    );
    assert_eq!(order(&test), [1, 4, 3, 2]);
    assert_eq!(
        item(4),
        json!([
            "Links work once, for a day",
            "About Links work once, for a day.",
            2,
            1
        ])
    );

    // a yes to what was shown doesn't count for anything else
    let other = json!([drafted("item 1", "Something else")]);
    let again = ask(json!({"typed": "1", "drafts": other, "hash": shown["hash"],
        "answers": {"Draft 1": "Yes"}}));
    assert_eq!(asked(&again), ["Draft 1"]);
    assert_eq!(item(1), json!(["Links last", "About Links last.", 2, 1]));
}

#[test]
fn breaks_an_epic_into_stories_and_saves_each_yes_at_the_bottom_in_build_order() {
    let test = Test::new();
    test.epic(&test.project(), "Exports", &[("bug", "Old bug")]);
    test.epic(&test.project(), "Logins", &[("story", "Sign in")]);
    let ask = |request: Value| test.panel(&next::COMMAND, request);

    let write = ask(json!({"typed": "epic 1"}))["write"].clone();
    assert_eq!(write["epic"]["title"], "Exports");
    assert_eq!(write["other_items"], json!(["Old bug"]));
    assert_eq!(write["drafts"], json!([{"place": "bottom"}]));

    let drafts = json!([
        drafted("bottom", "Write CSV"),
        drafted("bottom", "Pick columns"),
        drafted("bottom", "Write PDF"),
        drafted("bottom", "Send by mail"),
    ]);
    let shown = ask(json!({"typed": "epic 1", "drafts": drafts}));
    assert_eq!(asked(&shown), ["Draft 1", "Draft 2", "Draft 3", "Draft 4"]);
    let first = question(&shown, "Draft 1");
    assert_eq!(first["ask"], "Add this as a new story?");
    let text = first["reasons"].as_str().unwrap();
    for part in ["Write CSV", "About Write CSV.", "- Write CSV works"] {
        assert!(text.contains(part), "{text}");
    }

    let answers = json!({"Draft 1": "Yes", "Draft 2": "only the three we use",
        "Draft 3": "No", "Draft 4": "Yes"});
    let some = ask(
        json!({"typed": "epic 1", "drafts": drafts, "hash": shown["hash"],
        "answers": answers}),
    );
    assert_eq!(
        some["saved"],
        "Saved item 3: Write CSV\nSaved item 4: Send by mail"
    );
    let mut back = drafted("before 4", "Pick columns");
    back["words"] = json!("only the three we use");
    assert_eq!(some["write"]["drafts"], json!([back]));

    let redraft = json!([drafted("before 4", "Pick three columns")]);
    let shown = ask(json!({"typed": "epic 1", "drafts": redraft}));
    assert_eq!(asked(&shown), ["Draft 1"]);
    let done = ask(
        json!({"typed": "epic 1", "drafts": redraft, "hash": shown["hash"],
        "answers": {"Draft 1": "Yes"}}),
    );
    assert_eq!(asked(&done), ["Start"]);
    assert_eq!(order(&test), [1, 2, 3, 5, 4]);
    let titles = test.rows("title, type_id, epic_id", "backlog");
    assert_eq!(titles[4], json!(["Pick three columns", 1, 1]));
    assert_eq!(titles.len(), 5);
}

#[test]
fn prints_what_can_be_started_in_your_order_and_says_what_to_do_when_there_is_nothing() {
    let test = Test::new();
    let project = test.project();
    let line = || test.send(&project, &next::COMMAND, "line", "{}");
    assert_eq!(
        line()["text"],
        "There's no project here yet. /cad-agile adds your first epic."
    );
    test.put(&project, database::save_settings, json!({"settings": {}}));
    assert_eq!(
        line()["text"],
        "There's nothing to start. /cad-agile adds an epic, and /cad-backlog add and your line adds an item."
    );

    test.epic(
        &project,
        "Exports",
        &[("story", "Write CSV"), ("bug", "Broken link")],
    );
    test.epic(&project, "Look around", &[("spike", "Try PDF")]);
    let catch_all = json!({"title": "Upkeep", "catch_all": true, "review_date": "2027-03-01"});
    test.put(&project, database::add_epic, json!({"epic": catch_all}));
    test.epic(&project, "Logins", &[]);
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let ready = r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It opens","met":false}]' WHERE id = 1"#;
    database.execute(ready, []).unwrap();
    assert_eq!(
        line()["text"],
        "  2  bug  Broken link  1 Exports\n\
         ✓ 1  story  Write CSV  1 Exports\n\
         ✓ 3  spike  Try PDF  2 Look around\n  \
           2  epic  Look around\n  \
           4  epic  Logins\n\
         \n\
         /cad-next 2 starts the one on top, which is recommended because it's first in your backlog."
    );
}

#[test]
fn says_why_a_pick_cannot_start_without_starting_claude() {
    let test = Test::new();
    let project = test.project();
    let items = [
        ("story", "Write CSV"),
        ("bug", "Broken link"),
        ("spike", "Try PDF"),
    ];
    test.epic(&project, "Exports", &items);
    let catch_all = json!({"title": "Upkeep", "catch_all": true, "review_date": "2027-03-01"});
    test.put(&project, database::add_epic, json!({"epic": catch_all}));
    test.epic(
        &project,
        "Logins",
        &[("story", "Sign in"), ("story", "Sign out")],
    );
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    let ready = r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It opens","met":false}]' WHERE id IN (1, 2)"#;
    database.execute(ready, []).unwrap();

    let lines = "Nothing was started. These lines work:\n/cad-next\n/cad-next 12\n/cad-next epic 3";
    for (typed, because) in [
        ("3", "Item 3 is a spike, and a spike can't run yet"),
        (
            "epic 3",
            "Epic 3 has stories already, and these are open: 4, 5",
        ),
        (
            "epic 2",
            "Epic 2 is a catch-all, so its items come one at a time",
        ),
        ("9", "9 isn't an open item of this project"),
        ("epic 9", "9 isn't an open epic of this project"),
        ("4 now", "I can't read \"4 now\""),
    ] {
        let input = json!({"typed": typed}).to_string();
        let answer = test.send(&project, &next::COMMAND, "line", &input);
        assert_eq!(
            (answer["ok"].clone(), answer["detail"].clone()),
            (json!(false), json!(because))
        );
        assert_eq!(answer.get("needs"), None, "{typed}");
        if typed == "4 now" {
            assert_eq!(answer["hint"], lines);
        }
    }
}

#[test]
fn asks_for_the_branch_once_and_switches_to_it_before_claude_reads_the_code() {
    let test = Test::new();
    let project = test.project();
    filled(&test, &["One"]);
    let git = |folder: &Path, args: &[&str]| {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let run = project::git(folder, &[&who, args].concat()).unwrap();
        assert!(run.status.success(), "{args:?}");
        String::from_utf8(run.stdout).unwrap().trim().to_owned()
    };
    let current = |folder: &Path| git(folder, &["branch", "--show-current"]);
    let ask =
        |answers: Value| test.panel(&next::COMMAND, json!({"typed": "1", "answers": answers}));
    let branch = || test.rows("branch", "epic")[0][0].clone();
    let without = ask(json!({}));
    assert_eq!(
        (asked(&without), without["write"].is_object()),
        (vec![], true)
    );

    let start = |folder: &Path| {
        repository(folder, None);
        git(folder, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(folder, &["commit", "-q", "--allow-empty", "-m", "start"]);
    };
    start(&project);
    let first = ask(json!({}));
    assert_eq!(
        (asked(&first), first.get("write")),
        (vec!["New branch".to_owned()], None)
    );
    assert_eq!(asked(&ask(json!({"New branch": "main"}))), ["New branch"]);
    let made = ask(json!({"New branch": "v7"}));
    assert_eq!(
        made["saved"],
        "Made v7 from main and switched to it\nSaved Branch: v7"
    );
    assert_eq!(
        (current(&project), branch()),
        ("v7".to_owned(), json!("v7"))
    );

    git(&project, &["switch", "-q", "main"]);
    let line = test.send(&project, &next::COMMAND, "line", r#"{"typed": "1"}"#);
    assert_eq!(
        (line["saved"].clone(), current(&project)),
        (json!("Switched to v7"), "v7".to_owned())
    );
    let again = ask(json!({}));
    assert_eq!((asked(&again), again["saved"].clone()), (vec![], json!("")));

    git(&project, &["switch", "-q", "main"]);
    git(&project, &["branch", "-q", "-D", "v7"]);
    let gone = ask(json!({}));
    assert_eq!(
        question(&gone, "New branch")["reasons"],
        "The epic's branch, v7, is gone."
    );
    git(&project, &["switch", "-q", "-c", "work"]);
    let offered = ask(json!({}));
    assert_eq!(
        question(&offered, "Branch")["choices"],
        json!(["work", "A new one"])
    );
    assert_eq!(asked(&ask(json!({"Branch": "nowhere"}))), ["Branch"]);
    assert_eq!(asked(&ask(json!({"Branch": "A new one"}))), ["New branch"]);
    assert_eq!(
        ask(json!({"Branch": "work"}))["saved"],
        "Saved Branch: work"
    );

    git(&project, &["switch", "-q", "--detach"]);
    git(&project, &["branch", "-q", "-D", "work"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "loose"]);
    let from = git(&project, &["rev-parse", "--short", "HEAD"]);
    let made = ask(json!({"New branch": "v8"}));
    assert_eq!(
        made["saved"],
        format!("Made v8 from {from} and switched to it\nSaved Branch: v8")
    );
    assert_eq!(git(&project, &["log", "-1", "--format=%s", "v8"]), "loose");

    let inner = project.join("tests");
    start(&inner);
    git(&project, &["switch", "-q", "main"]);
    let inside = test.panel_in(&inner, &next::COMMAND, json!({"typed": "1"}));
    assert_eq!(inside["saved"], "Switched to v8");
    assert_eq!(
        (current(&project), current(&inner)),
        ("v8".to_owned(), "main".to_owned())
    );

    git(&project, &["branch", "-q", "v9"]);
    let edit = |typed: &str| test.panel(&agile::COMMAND, json!({"typed": typed}));
    let missing = edit("edit 1 --branch nowhere");
    assert_eq!(
        question(&missing, "Branch")["reasons"],
        "There's no branch \"nowhere\" here or in your last fetch."
    );
    let changed = edit("edit 1 --branch v9");
    assert_eq!(
        changed["saved"],
        "Changed epic 1, \"Exports\"\nSaved Branch: v9"
    );
    assert_eq!(current(&project), "v8");
    assert_eq!(ask(json!({}))["saved"], "Switched to v9");
}

/// A repository on its own branch, v7, which the project's first epic works on.
fn on_v7(test: &Test) -> PathBuf {
    let project = test.project();
    repository_on(&project, "v7");
    project
}

/// What git says, which has to work.
fn git(folder: &Path, args: &[&str]) -> String {
    let run = project::git(folder, args).unwrap();
    assert!(run.status.success(), "{args:?}");
    String::from_utf8(run.stdout).unwrap().trim().to_owned()
}

/// Change the database by hand.
fn change(test: &Test, statement: &str) {
    let database = rusqlite::Connection::open(test.cadence().join("cadence.db")).unwrap();
    database.execute(statement, []).unwrap();
}

/// An epic on v7 with these stories in it, each with the one criterion "It works".
fn ready(test: &Test, titles: &[&str]) -> PathBuf {
    let project = on_v7(test);
    filled(test, titles);
    change(test, "UPDATE epic SET branch = 'v7'");
    change(
        test,
        r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It works","met":false}]'"#,
    );
    project
}

/// A /cad-next call of this kind, which has to work.
fn next_call(test: &Test, call: &str, request: Value) -> Value {
    let input = request.to_string();
    let answer = test.send(&test.project(), &next::COMMAND, call, &input);
    assert_eq!(answer["ok"], true, "{answer}");
    answer
}

/// The roles an answer has Claude start.
fn starts(answer: &Value) -> Vec<String> {
    let agents = answer["agents"].as_array().cloned().unwrap_or_default();
    let role = |agent: &Value| {
        let kind = agent["type"].as_str().unwrap();
        kind.trim_start_matches("cadence:").to_owned()
    };
    agents.iter().map(role).collect()
}

/// An agent of item 1 asks for its order.
fn order_of(test: &Test, role: &str) -> Value {
    next_call(test, "agent", json!({"typed": "1", "role": role}))
}

/// An agent of item 1 hands this in.
fn hand_in(test: &Test, role: &str, result: Value) {
    next_call(
        test,
        "agent",
        json!({"typed": "1", "role": role, "result": result}),
    );
}

/// A choice as the planner or the plan checker names one.
fn choice(question: &str, pick: &str, other: &str, task: usize) -> Value {
    json!({"question": question, "pick": pick, "others": [other], "why": "It's less code.",
        "downside": "It's harder to change.", "task": task})
}

#[test]
fn plans_an_item_and_saves_its_tasks_once_every_choice_is_ruled_on() {
    let test = Test::new();
    ready(&test, &["Write CSV", "Pick columns"]);
    let ask = |request: Value| next_call(&test, "panel", request);
    let tasks = || test.rows("description, state_id", "task");

    let typed = next_call(&test, "line", json!({"typed": "1"}));
    assert_eq!(typed["needs"], "claude");
    let first = ask(json!({"typed": "1", "isFirst": true}));
    assert_eq!(starts(&first), ["cad-planner"]);
    let prompt = first["agents"][0]["prompt"].as_str().unwrap();
    assert!(prompt.contains(r#"cad-next agent <<'CADENCE'"#), "{prompt}");
    assert!(
        prompt.contains(r#"{"role":"cad-planner","typed":"1"}"#),
        "{prompt}"
    );

    let order = order_of(&test, "cad-planner");
    assert_eq!(order["item"]["title"], "Write CSV");
    assert_eq!(order["item"]["acceptance_criteria"], json!(["It works"]));
    assert_eq!(order["other_items"], json!(["Pick columns"]));
    let separator = choice("Which separator?", "A comma", "A tab", 1);
    let header = choice("A header row?", "Yes", "No", 2);
    // a ruling finds its choice by the question
    let twice = json!({"tasks": ["Write the file", "Add the button"],
        "choices": [separator, choice("Which separator?", "A space", "A colon", 2)]});
    let why = refusal(&test, "cad-planner", twice);
    assert!(why.starts_with("\"Which separator?\" is already"), "{why}");
    let plan = json!({"tasks": ["Write the file", "Add the button"],
        "choices": [separator, header]});
    hand_in(&test, "cad-planner", plan);
    quiet_look(&test);

    let asked_first = ask(json!({"typed": "1"}));
    assert_eq!(asked(&asked_first), ["Choice 1", "Choice 2"]);
    let shown = question(&asked_first, "Choice 1");
    assert_eq!(shown["choices"], json!(["A comma", "A tab"]));
    assert_eq!(shown["reasons"], "It's less code.");
    assert_eq!(shown["downside"], "It's harder to change.");
    assert!(tasks().is_empty());

    let answers = json!({"Choice 1": "A comma (recommended)", "Choice 2": "only when asked"});
    let changing = ask(json!({"typed": "1", "hash": asked_first["hash"], "answers": answers}));
    assert_eq!(starts(&changing), ["cad-planner"]);
    let order = order_of(&test, "cad-planner");
    assert_eq!(order["plan"]["choices"][1]["ruling"], "only when asked");
    let quotes = choice("Quote every field?", "Yes", "Only where needed", 1);
    let plan = json!({"tasks": ["Write the file", "Add the button and a tick box"],
        "choices": [separator, header, quotes]});
    hand_in(&test, "cad-planner", plan);
    assert_eq!(starts(&ask(json!({"typed": "1"}))), ["cad-plan-checker"]);
    // and that goes for one the plan checker adds to what's there
    let header_again = choice("A header row?", "No", "Yes", 1);
    let added = json!({"wrong": [], "choices": [header_again]});
    let why = refusal(&test, "cad-plan-checker", added);
    assert!(why.starts_with("\"A header row?\" is already"), "{why}");
    hand_in(
        &test,
        "cad-plan-checker",
        json!({"wrong": [], "choices": []}),
    );

    let again = ask(json!({"typed": "1"}));
    assert_eq!(question(&again, "Choice 1")["ask"], "Quote every field?");
    assert_eq!(asked(&again), ["Choice 1"]);
    let picked = ask(json!({"typed": "1", "isFirst": true}));
    assert_eq!(questions(&picked), questions(&again));

    let answers = json!({"Choice 1": "Only where needed"});
    let changing = ask(json!({"typed": "1", "hash": again["hash"], "answers": answers}));
    assert_eq!(starts(&changing), ["cad-planner"]);
    let early = ask(json!({"typed": "1"}));
    assert_eq!(
        (starts(&early), early["waiting"].clone()),
        (vec![], json!(["cad-planner"]))
    );
    let picked = ask(json!({"typed": "1", "isFirst": true}));
    assert_eq!(starts(&picked), ["cad-planner"]);
    assert!(tasks().is_empty());

    let plan = json!({"tasks": ["Write the file", "Add the button and a tick box"],
        "choices": [separator, header, quotes]});
    hand_in(&test, "cad-planner", plan);
    quiet_recheck(&test);
    let saved = ask(json!({"typed": "1"}));
    assert_eq!(
        saved["saved"],
        "Saved 2 tasks for item 1.\nMade cadence/1 and switched to it\nBuilding item 1: 0 of 2 tasks are done."
    );
    assert_eq!(
        tasks(),
        [
            json!([
                "Write the file\n\nRulings:\n- Which separator? A comma\n- Quote every field? Only where needed",
                1
            ]),
            json!([
                "Add the button and a tick box\n\nRulings:\n- A header row? only when asked",
                1
            ]),
        ]
    );
}

/// The plan checker and the reviewer are started on a new plan, and find nothing.
fn quiet_look(test: &Test) {
    let looking = next_call(test, "panel", json!({"typed": "1"}));
    assert_eq!(starts(&looking), ["cad-plan-checker", "cad-reviewer"]);
    hand_in(
        test,
        "cad-plan-checker",
        json!({"wrong": [], "choices": []}),
    );
    hand_in(test, "cad-reviewer", json!({"findings": []}));
}

/// A changed plan gets the plan checker alone, and it finds nothing.
fn quiet_recheck(test: &Test) {
    let looking = next_call(test, "panel", json!({"typed": "1"}));
    assert_eq!(starts(&looking), ["cad-plan-checker"]);
    hand_in(
        test,
        "cad-plan-checker",
        json!({"wrong": [], "choices": []}),
    );
}

/// Something a reviewer finds.
fn finding(what: &str) -> Value {
    json!({"where": "Task 1", "what": what, "fails": "The file is empty."})
}

#[test]
fn fixes_what_holds_up_in_the_plan_before_you_see_the_choices() {
    let mut test = Test::new();
    test.review = one_reviews;
    ready(&test, &["Write CSV"]);
    let settings = json!({"review.reviewers": ["claude-subagent", "openai", "gemini"],
        "review.providers.openai.tiers.balanced": "mid-1",
        "review.providers.gemini.tiers.cheap": "g-1"});
    test.put(
        &test.project(),
        database::save_settings,
        json!({"settings": settings}),
    );
    let ask = || next_call(&test, "panel", json!({"typed": "1"}));
    next_call(&test, "panel", json!({"typed": "1", "isFirst": true}));
    hand_in(
        &test,
        "cad-planner",
        json!({"tasks": ["Write the file"], "choices": []}),
    );

    let looking = ask();
    assert_eq!(starts(&looking), ["cad-plan-checker", "cad-reviewer"]);
    let outside = looking["run"].as_str().unwrap();
    assert!(
        outside.contains(r#"{"role":"outside","typed":"1"}"#),
        "{outside}"
    );
    let header = choice("A header row?", "Yes", "No", 1);
    hand_in(
        &test,
        "cad-plan-checker",
        json!({"wrong": [], "choices": [header]}),
    );
    hand_in(
        &test,
        "cad-reviewer",
        json!({"findings": [finding("No rows.")]}),
    );
    next_call(&test, "agent", json!({"typed": "1", "role": "outside"}));

    let judging = ask();
    assert_eq!(
        judging["saved"],
        "gemini can't review: the key was refused\nTrying to prove 2 findings wrong."
    );
    assert_eq!(starts(&judging), ["cad-reviewer"]);
    let order = order_of(&test, "cad-reviewer");
    assert_eq!(order["findings"][1]["what"], "No header.");
    let verdicts = json!([
        {"finding": 1, "wrong": true},
        {"finding": 2, "wrong": false, "would": "Write the header.", "downside": "One more line."}
    ]);
    hand_in(&test, "cad-reviewer", json!({"verdicts": verdicts}));

    let fixing = ask();
    assert_eq!(starts(&fixing), ["cad-planner"]);
    assert_eq!(asked(&fixing), Vec::<String>::new());
    let order = order_of(&test, "cad-planner");
    assert_eq!(order["fix"].as_array().unwrap().len(), 1);
    assert_eq!(order["fix"][0]["would"], "Write the header.");
    assert_eq!(order["left_out"][0]["question"], "A header row?");
    let plan = json!({"tasks": ["Write the file with a header"], "choices": [header]});
    hand_in(&test, "cad-planner", plan);

    quiet_recheck(&test);
    let shown = ask();
    assert_eq!(asked(&shown), ["Choice 1"]);
    assert_eq!(question(&shown, "Choice 1")["ask"], "A header row?");
}

/// A file written and committed in a repository.
fn commit(folder: &Path, file: &str) {
    fs::write(folder.join(file), file).unwrap();
    git(folder, &["add", file]);
    git(folder, &["commit", "-q", "-m", file]);
}

/// A repository inside the project that the project ignores, standing on a branch of its own.
fn inside(project: &Path, folder: &str) -> PathBuf {
    let inner = project.join(folder);
    repository(&inner, None);
    git(&inner, &["symbolic-ref", "HEAD", "refs/heads/side"]);
    git(&inner, &["config", "user.name", "t"]);
    git(&inner, &["config", "user.email", "t@example.com"]);
    commit(&inner, "start.txt");
    fs::write(project.join(".gitignore"), format!("{folder}/\n")).unwrap();
    git(project, &["add", ".gitignore"]);
    git(project, &["commit", "-q", "-m", "ignore it"]);
    inner
}

/// Item 1 planned in these tasks, with nothing found and nothing to choose.
fn planned(test: &Test, tasks: &[&str]) {
    next_call(test, "panel", json!({"typed": "1", "isFirst": true}));
    hand_in(test, "cad-planner", json!({"tasks": tasks, "choices": []}));
    quiet_look(test);
}

/// Why what an agent of item 1 handed in was refused.
fn refusal(test: &Test, role: &str, result: Value) -> String {
    let input = json!({"typed": "1", "role": role, "result": result}).to_string();
    let answer = test.send(&test.project(), &next::COMMAND, "agent", &input);
    assert_eq!(answer["ok"], false, "{answer}");
    answer["detail"].as_str().unwrap().to_owned()
}

#[test]
fn builds_an_item_on_its_own_branch_and_goes_on_at_the_first_task_that_is_not_done() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV", "Pick columns"]);
    let inner = inside(&project, "tests");
    commit(&project, "notes.txt");
    fs::write(project.join("old.log"), "").unwrap();
    planned(&test, &["Write the file", "Add the button"]);
    let current = |folder: &Path| git(folder, &["branch", "--show-current"]);

    fs::write(project.join("notes.txt"), "mine").unwrap();
    let input = json!({"typed": "1"}).to_string();
    let stopped = test.send(&project, &next::COMMAND, "panel", &input);
    assert_eq!(stopped["reason"], "uncommitted", "{stopped}");
    assert!(stopped["detail"].as_str().unwrap().contains("notes.txt"));
    assert_eq!(test.rows("state_id", "task"), [json!([1]), json!([1])]);
    assert_eq!(current(&project), "v7");

    git(&project, &["checkout", "-q", "notes.txt"]);
    // a refusal in one repository leaves them all as they were, so the next pick just tries again
    let as_before = || {
        for (folder, branch) in [(&project, "v7"), (&inner, "side")] {
            assert_eq!(current(folder), branch);
            assert_eq!(git(folder, &["branch", "--list", "cadence/1"]), "");
        }
    };
    let refused = || {
        let pick = json!({"typed": "1", "isFirst": true});
        let why = no_pick(&test, "panel", pick);
        assert!(why.starts_with("Cadence couldn't make cadence/1."), "{why}");
        as_before();
    };
    git(&inner, &["branch", "cadence"]);
    refused();
    git(&inner, &["branch", "-d", "cadence"]);
    // this one fails after git has made the branch and switched to it
    let hook = refusing_hook(&inner, "post-checkout");
    refused();
    fs::remove_file(hook).unwrap();
    let building = next_call(&test, "panel", json!({"typed": "1", "isFirst": true}));
    assert_eq!(starts(&building), ["cad-executor"]);
    assert_eq!(
        (current(&project), current(&inner)),
        ("cadence/1".to_owned(), "cadence/1".to_owned())
    );
    let order = order_of(&test, "cad-executor");
    assert_eq!(
        order["repositories"][1],
        json!({"folder": "tests", "branch": "cadence/1"})
    );
    assert_eq!(order["tasks"][0]["done"], false);

    commit(&project, "export.txt");
    fs::write(inner.join("export.test"), "new").unwrap();
    let why = refusal(&test, "cad-executor", json!({"task": 1}));
    assert!(why.starts_with("tests/export.test is new"), "{why}");
    git(&inner, &["add", "export.test"]);
    git(&inner, &["commit", "-q", "-m", "test"]);
    hand_in(&test, "cad-executor", json!({"task": 1}));

    let again = next_call(&test, "panel", json!({"typed": "1", "isFirst": true}));
    assert_eq!(starts(&again), ["cad-executor"]);
    assert_eq!(again["saved"], "Building item 1: 1 of 2 tasks are done.");
    let order = order_of(&test, "cad-executor");
    assert_eq!(order["tasks"][0]["done"], true);
    assert_eq!(order["tasks"][1]["done"], false);
    commit(&project, "button.txt");
    // a file from before the build and one that turned up go along with what the report is about
    fs::write(project.join("stray.log"), "").unwrap();
    let why = refusal(
        &test,
        "cad-executor",
        json!({"task": 2, "not_mine": ["stray.lgo"]}),
    );
    assert!(why.starts_with("stray.lgo under not_mine"), "{why}");
    let failing = json!({"what": "It fails.", "would": "Fix it.", "downside": "It takes longer."});
    let why = refusal(
        &test,
        "cad-executor",
        json!({"suite": "passed", "failing": [failing]}),
    );
    assert!(why.starts_with("suite is"), "{why}");
    hand_in(
        &test,
        "cad-executor",
        json!({"task": 2, "not_mine": ["old.log", "stray.log"]}),
    );
    assert_eq!(test.rows("state_id", "task"), [json!([2]), json!([2])]);
    fs::write(project.join("other.log"), "").unwrap();
    let stuck = json!({"what": "No suite.", "would": "Skip it.", "downside": "Nothing runs."});
    let why = refusal(
        &test,
        "cad-executor",
        json!({"stuck": stuck, "suite": "none"}),
    );
    assert_eq!(why, "report one thing at a time");
    hand_in(
        &test,
        "cad-executor",
        json!({"stuck": stuck, "not_mine": ["other.log"]}),
    );
    assert_eq!(
        test.rows("json_extract(unsettled, '$.left_out')", "backlog")[0],
        json!([["stray.log", "other.log"]])
    );

    // the repository inside stands on item 1's branch, which nothing else comes off or reads
    let pick = |typed: &str| next_call(&test, "panel", json!({"typed": typed, "isFirst": true}));
    let go = || next_call(&test, "panel", json!({"typed": "2"}));
    let of_two = |role: &str, result: Value| {
        let request = json!({"typed": "2", "role": role, "result": result});
        next_call(&test, "agent", request)
    };
    assert_eq!(starts(&pick("2")), ["cad-planner"]);
    assert_eq!(current(&inner), "side");
    of_two(
        "cad-planner",
        json!({"tasks": ["Pick them"], "choices": []}),
    );
    go();
    of_two("cad-plan-checker", json!({"wrong": [], "choices": []}));
    of_two("cad-reviewer", json!({"findings": []}));
    assert_eq!(starts(&go()), ["cad-executor"]);
    assert_eq!(
        test.rows("json_extract(unsettled, '$.branches')", "backlog")[1],
        json!([{"": "v7", "tests": "side"}])
    );
    // and an epic without a branch yet isn't offered an item's own
    test.epic(&project, "Imports", &[("story", "Read CSV")]);
    let offered = question(&pick("3"), "Branch")["choices"].clone();
    assert_eq!(offered, json!(["v7", "A new one"]));
    // nor does a new one come off it when there's no main
    git(&project, &["switch", "-q", "cadence/1"]);
    let answers = json!({"Branch": "A new one", "New branch": "imports"});
    next_call(&test, "panel", json!({"typed": "3", "answers": answers}));
    let at = |branch: &str| git(&project, &["rev-parse", branch]);
    assert_eq!(at("imports"), at("v7"));
    // and where an item goes back to is only offered while it's there
    git(&project, &["switch", "-q", "cadence/1"]);
    git(&project, &["branch", "-q", "-D", "v7"]);
    assert_eq!(asked(&pick("2")), ["New branch"]);
}

/// What the check says of the one criterion.
fn ruled(met: bool) -> Value {
    let mut ruled = json!({"criterion": 1, "met": met, "saw": "The file is empty."});
    if !met {
        ruled["would"] = "Write the rows.".into();
        ruled["downside"] = "It takes longer.".into();
    }
    json!({"criteria": [ruled]})
}

/// The reviewer finds this, the check says no, and the finding can't be proved wrong. Gives what the
/// reviewer, the check and the one proving it wrong were each told is settled.
fn look_fails(test: &Test) -> [Value; 3] {
    let looking = next_call(test, "panel", json!({"typed": "1"}));
    assert_eq!(starts(&looking), ["cad-reviewer", "cad-verifier"]);
    let settled = |role| order_of(test, role)["settled"].clone();
    let [reviewer, check] = ["cad-reviewer", "cad-verifier"].map(settled);
    let found = json!({"findings": [finding("No header.")]});
    hand_in(test, "cad-reviewer", found);
    hand_in(test, "cad-verifier", ruled(false));
    let judging = next_call(test, "panel", json!({"typed": "1"}));
    assert_eq!(starts(&judging), ["cad-reviewer"]);
    let judge = settled("cad-reviewer");
    let verdicts = json!([{"finding": 1, "wrong": false, "would": "Write the header.",
        "downside": "One more line."}]);
    hand_in(test, "cad-reviewer", json!({"verdicts": verdicts}));
    [reviewer, check, judge]
}

#[test]
fn asks_about_what_is_left_one_thing_at_a_time_until_it_is_settled() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    planned(&test, &["Write the file", "Add the button"]);
    let ask = || next_call(&test, "panel", json!({"typed": "1"}));
    let answer = |shown: &Value, answers: Value| {
        let request = json!({"typed": "1", "hash": shown["hash"], "answers": answers});
        next_call(&test, "panel", request)
    };
    assert_eq!(starts(&ask()), ["cad-executor"]);
    commit(&project, "export.txt");
    // the task is committed and your change to its file isn't, so one report says both
    fs::write(project.join("export.txt"), "mine").unwrap();
    let stuck = json!({"what": "export.txt has your line.", "would": "Commit it.",
        "downside": "It goes in with the item."});
    hand_in(&test, "cad-executor", json!({"task": 1, "stuck": stuck}));
    assert_eq!(
        answer(&ask(), json!({"Left 1": "Commit it."}))["saved"],
        "Committing what was left of item 1."
    );
    git(&project, &["commit", "-q", "-a", "-m", "mine"]);
    hand_in(&test, "cad-executor", json!({"committed": true}));
    assert_eq!(ask()["saved"], "Building item 1: 1 of 2 tasks are done.");
    let stuck = json!({"what": "There's no place for a button.", "would": "Put it in the menu.",
        "downside": "It's harder to find.", "task": 2});
    hand_in(&test, "cad-executor", json!({"stuck": stuck}));

    let shown = ask();
    assert_eq!(
        question(&shown, "Left 1")["choices"],
        json!(["Put it in the menu.", "Leave it as it is"])
    );
    assert_eq!(
        starts(&answer(&shown, json!({"Left 1": "Leave it as it is"}))),
        ["cad-executor"]
    );
    let told = order_of(&test, "cad-executor")["told"][1].clone();
    assert!(
        told.as_str().unwrap().starts_with("Leave task 2 as it is"),
        "{told}"
    );
    // one that only commits what was left hands back, and the next one still hears it
    hand_in(&test, "cad-executor", json!({"committed": true}));
    assert_eq!(starts(&ask()), ["cad-executor"]);
    assert_eq!(order_of(&test, "cad-executor")["told"][1], told);
    hand_in(&test, "cad-executor", json!({"task": 2}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));

    // what you left and what you told the builder are settled for the ones who look, and the criterion
    // still comes up
    let settled = json!([
        "Task 2: There's no place for a button.",
        "export.txt has your line. Do this: Commit it."
    ]);
    assert_eq!(
        look_fails(&test),
        [settled.clone(), settled.clone(), settled.clone()]
    );
    assert_eq!(starts(&ask()), ["cad-executor"]);
    let order = order_of(&test, "cad-executor");
    assert_eq!(order["fix"].as_array().unwrap().len(), 2);
    assert_eq!(order["told"], json!([]));
    assert_eq!(order["settled"], settled);
    commit(&project, "header.txt");
    hand_in(&test, "cad-executor", json!({"fix": 1}));
    let stuck = json!({"what": "The suite needs a key.", "would": "Skip that test.",
        "downside": "It isn't run."});
    hand_in(&test, "cad-executor", json!({"fix": 2, "stuck": stuck}));
    answer(&ask(), json!({"Left 1": "Run it with a fake one."}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));

    // your own words count the same as taking what it would do
    assert_eq!(
        look_fails(&test)[0][2],
        "The suite needs a key. Do this: Run it with a fake one."
    );
    let left = ask();
    assert_eq!(asked(&left), ["Left 1", "Left 2"]);
    assert_eq!(
        question(&left, "Left 2")["choices"],
        json!(["Write the rows.", "Change the criterion"])
    );
    let again = next_call(&test, "panel", json!({"typed": "1", "isFirst": true}));
    assert_eq!(questions(&again), questions(&left));

    let answers = json!({"Left 1": "Leave it as it is", "Left 2": "Change the criterion"});
    let typing = answer(&left, answers.clone());
    assert_eq!(asked(&typing), ["Criterion 2"]);
    assert!(
        question(&typing, "Criterion 2")["ask"]
            .as_str()
            .unwrap()
            .ends_with("It works")
    );
    let mut answers = answers;
    answers["Criterion 2"] = "It writes a file, even an empty one".into();
    let checking = answer(&left, answers);
    assert_eq!(starts(&checking), ["cad-verifier"]);
    assert_eq!(
        test.rows("json(acceptance_criteria)", "backlog")[0][0],
        json!([{"text": "It writes a file, even an empty one", "met": false}])
    );
    hand_in(&test, "cad-verifier", ruled(true));
    let end = ask();
    let saved = end["saved"].as_str().unwrap();
    assert!(
        saved.contains("Left as it is: Task 2: There's no place for a button."),
        "{saved}"
    );
    // what you had done isn't something you left
    assert!(!saved.contains("Do this:"), "{saved}");
    assert_eq!(end["done"], true);
}

/// The one criterion is met and the reviewer finds nothing.
fn look_passes(test: &Test) {
    let looking = next_call(test, "panel", json!({"typed": "1"}));
    assert_eq!(starts(&looking), ["cad-reviewer", "cad-verifier"]);
    hand_in(test, "cad-reviewer", json!({"findings": []}));
    hand_in(test, "cad-verifier", ruled(true));
}

/// Build item 1's one task, with a file in the project and one in the repository inside it.
fn build(test: &Test, project: &Path, inner: &Path) {
    planned(test, &["Write the file"]);
    let building = next_call(test, "panel", json!({"typed": "1"}));
    assert_eq!(starts(&building), ["cad-executor"]);
    commit(project, "export.txt");
    commit(inner, "export.test");
    hand_in(test, "cad-executor", json!({"task": 1}));
    hand_in(test, "cad-executor", json!({"suite": "passed"}));
}

/// A git hook of this name in a repository, which says why and refuses.
fn refusing_hook(folder: &Path, name: &str) -> PathBuf {
    let hook = folder.join(".git/hooks").join(name);
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho 'no merging today' >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    hook
}

/// The outside model reads what was built, in both repositories, and finds nothing.
fn reads_the_code(_: &Path, args: &[&str], work: &str) -> Value {
    assert_eq!(args[4], "big-2");
    for part in [
        "Write the file",
        "+export.txt",
        "In the repository tests/",
        "+export.test",
    ] {
        assert!(work.contains(part), "{work}");
    }
    json!({"ok": true, "findings": []})
}

#[test]
fn merges_an_item_when_nothing_is_wrong() {
    let mut test = Test::new();
    test.review = reads_the_code;
    let project = ready(&test, &["Write CSV"]);
    let inner = inside(&project, "tests");
    let before = git(&inner, &["rev-parse", "side"]);
    build(&test, &project, &inner);
    let settings = json!({"review.reviewers": ["claude-subagent", "openai"],
        "review.providers.openai.tiers.flagship": "big-2"});
    test.put(
        &project,
        database::save_settings,
        json!({"settings": settings}),
    );
    look_passes(&test);
    next_call(&test, "agent", json!({"typed": "1", "role": "outside"}));
    let ask = |request: Value| next_call(&test, "panel", request);
    let current = |folder: &Path| git(folder, &["branch", "--show-current"]);

    let hook = refusing_hook(&project, "pre-merge-commit");
    let refused = ask(json!({"typed": "1"}));
    let saved = refused["saved"].as_str().unwrap();
    assert!(
        saved.contains("Item 1 isn't merged") && saved.contains("no merging today"),
        "{saved}"
    );
    assert_eq!(
        (current(&project), current(&inner)),
        ("cadence/1".to_owned(), "cadence/1".to_owned())
    );
    assert_eq!(git(&inner, &["rev-parse", "side"]), before);

    fs::remove_file(hook).unwrap();
    // and one that fails on the way to the branch, after the repository inside was merged
    let hook = refusing_hook(&project, "post-checkout");
    let refused = ask(json!({"typed": "1", "isFirst": true}));
    let saved = refused["saved"].as_str().unwrap();
    assert!(saved.contains("Item 1 isn't merged"), "{saved}");
    assert_eq!(
        (current(&project), current(&inner)),
        ("cadence/1".to_owned(), "cadence/1".to_owned())
    );
    assert_eq!(git(&inner, &["rev-parse", "side"]), before);

    fs::remove_file(hook).unwrap();
    let merged = ask(json!({"typed": "1", "isFirst": true}));
    assert_eq!(
        merged["saved"],
        "Item 1 is finished and merged into v7.\nMet: It works - The file is empty."
    );
    assert_eq!(merged["done"], true);
    assert_eq!(
        (current(&project), current(&inner)),
        ("v7".to_owned(), "side".to_owned())
    );
    for folder in [&project, &inner] {
        assert_eq!(
            git(folder, &["log", "-1", "--format=%s"]),
            "Merge item 1: Write CSV"
        );
        assert_eq!(git(folder, &["branch", "--list", "cadence/1"]), "");
    }
    assert_eq!(
        test.rows("state_id, unsettled", "backlog"),
        [json!([2, null])]
    );
}

/// The epic's branch gains an export.txt of its own, while item 1's branch has one.
fn clashes(project: &Path) {
    git(project, &["switch", "-q", "v7"]);
    fs::write(project.join("export.txt"), "theirs").unwrap();
    git(project, &["add", "export.txt"]);
    git(project, &["commit", "-q", "-m", "theirs"]);
    git(project, &["switch", "-q", "cadence/1"]);
}

#[test]
fn brings_in_the_epics_branch_first_and_the_builder_settles_a_clash() {
    let test = Test::new();
    let project = ready(&test, &["Write CSV", "Pick columns"]);
    planned(&test, &["Write the file"]);
    let ask = |request: Value| next_call(&test, "panel", request);
    let pick = json!({"typed": "1", "isFirst": true});
    assert_eq!(starts(&ask(json!({"typed": "1"}))), ["cad-executor"]);
    let file = project.join("export.txt");
    let is_merging = || project.join(".git/MERGE_HEAD").exists();
    commit(&project, "export.txt");
    clashes(&project);
    // the build is cut off with this not committed
    fs::write(&file, "half done").unwrap();

    assert_eq!(starts(&ask(pick.clone())), ["cad-executor"]);
    assert_eq!(
        order_of(&test, "cad-executor")["commit_what_was_left"],
        true
    );
    assert!(!is_merging());
    // whatever the builder names while it's at that, what isn't its own can't be left
    let stuck = json!({"what": "export.txt has your line.", "would": "Commit it.",
        "downside": "It goes in with the item.", "task": 1});
    hand_in(&test, "cad-executor", json!({"stuck": stuck}));
    let shown = ask(json!({"typed": "1"}));
    assert_eq!(
        question(&shown, "Left 1")["choices"],
        json!(["Commit it.", "Stop here"])
    );
    let answers = json!({"Left 1": "Commit it."});
    ask(json!({"typed": "1", "hash": shown["hash"], "answers": answers}));
    git(&project, &["commit", "-q", "-a", "-m", "left"]);
    hand_in(&test, "cad-executor", json!({"committed": true}));

    let clash = ask(json!({"typed": "1"}));
    assert_eq!(
        (starts(&clash), is_merging()),
        (vec!["cad-executor".to_owned()], true)
    );
    assert_eq!(
        order_of(&test, "cad-executor")["clash"],
        json!(["export.txt"])
    );
    let why = refusal(&test, "cad-executor", json!({"settled": true}));
    assert!(why.starts_with("a merge is still open"), "{why}");
    let stuck = json!({"what": "Both sides wrote export.txt.", "would": "Keep the item's.",
        "downside": "The other line is lost."});
    hand_in(&test, "cad-executor", json!({"stuck": stuck}));

    let shown = ask(json!({"typed": "1"}));
    assert_eq!(
        question(&shown, "Left 1")["choices"],
        json!(["Keep the item's.", "Stop here"])
    );
    fs::write(&file, "mine").unwrap();
    let answers = json!({"Left 1": "Stop here"});
    let stopped = ask(json!({"typed": "1", "hash": shown["hash"], "answers": answers}));
    assert_eq!(
        (stopped["done"].clone(), starts(&stopped)),
        (json!(true), vec![])
    );
    assert_eq!(
        (is_merging(), fs::read_to_string(&file).unwrap()),
        (true, "mine".to_owned())
    );
    // a merge can't be committed or stashed away, so another pick says what can be done with it
    let input = json!({"typed": "2"}).to_string();
    let other = test.send(&project, &next::COMMAND, "line", &input);
    assert_eq!(
        (other["detail"].clone(), other["hint"].clone()),
        (
            json!("Item 1 has a merge open in the project, so nothing was started."),
            json!(
                "/cad-next 1 goes on with it. git merge --abort there undoes it and throws away changes in the files that clash."
            )
        )
    );
    // one that's a spike by now can't go on
    let spike = json!({"kind": "item", "id": 1, "fields": {"type": "spike"}, "was": {}});
    test.put(&project, database::edit, spike);
    let other = test.send(&project, &next::COMMAND, "line", &input);
    assert_eq!(
        other["hint"],
        "git merge --abort there undoes it and throws away changes in the files that clash."
    );

    // what's left is on the screen when the clash turns up, and the answers are saved first
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    planned(&test, &["Write the file"]);
    let ask = |request: Value| next_call(&test, "panel", request);
    ask(json!({"typed": "1"}));
    commit(&project, "export.txt");
    hand_in(&test, "cad-executor", json!({"task": 1}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));
    look_fails(&test);
    ask(json!({"typed": "1"}));
    commit(&project, "header.txt");
    for report in [
        json!({"fix": 1}),
        json!({"fix": 2}),
        json!({"suite": "passed"}),
    ] {
        hand_in(&test, "cad-executor", report);
    }
    look_fails(&test);
    let left = ask(json!({"typed": "1"}));
    clashes(&project);
    let answers = json!({"Left 1": "Leave it as it is", "Left 2": "Write them all."});
    let clash = ask(json!({"typed": "1", "hash": left["hash"], "answers": answers}));
    assert_eq!(starts(&clash), ["cad-executor"]);
    assert!(project.join(".git/MERGE_HEAD").exists());
    let order = order_of(&test, "cad-executor");
    assert_eq!(order["fix"][0]["do"], "Write them all.");
    // what you left, and then what you said to do about the other one
    let settled = order["settled"].as_array().unwrap();
    assert_eq!(settled.len(), 2);
    assert!(
        settled[1]
            .as_str()
            .unwrap()
            .ends_with("Do this: Write them all.")
    );
    // at a clash you can only stop, also when the builder names the fix for a criterion
    let stuck = json!({"what": "Both sides wrote export.txt.", "would": "Keep the item's.",
        "downside": "The other line is lost.", "fix": 1});
    hand_in(&test, "cad-executor", json!({"stuck": stuck}));
    assert_eq!(
        question(&ask(json!({"typed": "1"})), "Left 1")["choices"],
        json!(["Keep the item's.", "Stop here"])
    );

    // the item whose merge is open goes on with it, also from another branch in the project
    let test = Test::new();
    let project = ready(&test, &["Write CSV"]);
    let inner = inside(&project, "tests");
    planned(&test, &["Write the file"]);
    let ask = |request: Value| next_call(&test, "panel", request);
    ask(json!({"typed": "1"}));
    commit(&inner, "export.txt");
    git(&inner, &["switch", "-q", "side"]);
    fs::write(inner.join("export.txt"), "theirs").unwrap();
    git(&inner, &["add", "export.txt"]);
    git(&inner, &["commit", "-q", "-m", "theirs"]);
    git(&inner, &["switch", "-q", "cadence/1"]);
    hand_in(&test, "cad-executor", json!({"task": 1}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));
    ask(json!({"typed": "1"}));
    assert!(inner.join(".git/MERGE_HEAD").exists());
    git(&project, &["switch", "-q", "v7"]);
    let again = ask(json!({"typed": "1", "isFirst": true}));
    assert_eq!(starts(&again), ["cad-executor"]);
}

/// Why a /cad-next pick was refused.
fn no_pick(test: &Test, call: &str, request: Value) -> String {
    let input = request.to_string();
    let answer = test.send(&test.project(), &next::COMMAND, call, &input);
    assert_eq!(answer["ok"], false, "{answer}");
    answer["detail"].as_str().unwrap().to_owned()
}

#[test]
fn carries_on_or_says_no_with_the_one_started_item() {
    let mut test = Test::new();
    let project = ready(&test, &["Write CSV", "Pick columns", "Sign in"]);
    commit(&project, "notes.txt");
    let line = |test: &Test| next_call(test, "line", json!({}));
    let pick = |typed: &str| json!({"typed": typed, "isFirst": true});

    next_call(&test, "panel", pick("1"));
    let typed = line(&test);
    assert_eq!(
        (typed["typed"].clone(), typed["needs"].clone()),
        (json!("1"), json!("claude"))
    );
    let carried = next_call(&test, "panel", pick(""));
    assert_eq!(
        (carried["typed"].clone(), starts(&carried)),
        (json!("1"), vec!["cad-planner".to_owned()])
    );

    // a started spike is passed over, and turned back it carries on
    let retype = |id: u8, kind: &str| {
        let change = json!({"kind": "item", "id": id, "fields": {"type": kind}, "was": {}});
        test.put(&project, database::edit, change);
    };
    retype(1, "spike");
    let listed = line(&test)["text"].as_str().unwrap().to_owned();
    assert!(listed.starts_with("▶ 1  spike  Write CSV"), "{listed}");
    assert!(!listed.contains("carries on"), "{listed}");
    next_call(&test, "panel", pick("2"));
    assert_eq!(line(&test)["typed"], "2");
    next_call(&test, "panel", pick("3"));
    let listed = line(&test)["text"].as_str().unwrap().to_owned();
    assert!(
        listed.ends_with(
            "/cad-next 2 carries on with the highest one that's started, which is recommended."
        ),
        "{listed}"
    );
    retype(1, "story");
    let listed = line(&test)["text"].as_str().unwrap().to_owned();
    assert!(listed.starts_with("▶ 1  story  Write CSV"), "{listed}");
    assert!(listed.contains("▶ 2  story  Pick columns"), "{listed}");
    assert!(listed.ends_with(
        "/cad-next 1 carries on with the highest one that's started, which is recommended."
    ));

    let running = no_pick(&test, "line", json!({"typed": "1", "agentsWorking": true}));
    assert_eq!(running, "A Cadence agent is still working in this session");
    let other = json!({"pid": 7, "sessionId": "other", "cwd": project, "status": "busy"});
    test.sessions = vec![other.clone()];
    let busy = no_pick(&test, "line", json!({"typed": "1"}));
    assert_eq!(busy, "Another Claude Code session is busy in this project");
    // the one that asks is busy asking
    test.sessions[0]["sessionId"] = "own".into();
    next_call(&test, "line", json!({"typed": "1"}));

    fs::write(project.join("notes.txt"), "mine").unwrap();
    let dirty = no_pick(&test, "panel", pick("1"));
    assert!(
        dirty.ends_with("nothing was started:\nnotes.txt"),
        "{dirty}"
    );
    git(&project, &["branch", "-q", "cadence/1"]);
    git(&project, &["switch", "-q", "cadence/1"]);
    next_call(&test, "line", json!({"typed": "1"}));

    let bare = Test::new();
    filled(&bare, &["Write CSV"]);
    change(
        &bare,
        r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It works","met":false}]'"#,
    );
    let why = no_pick(&bare, "line", json!({"typed": "1"}));
    assert_eq!(
        why,
        "There's no git repository with a commit here, so nothing can be built"
    );
}

/// The command the safe point names, which is taken away as Headroom does.
fn cleared(test: &Test) -> Option<String> {
    let file = test.base.join("clear.json");
    let text = fs::read_to_string(&file).ok()?;
    fs::remove_file(file).unwrap();
    let marked: Value = serde_json::from_str(&text).unwrap();
    Some(marked["next"].as_str().unwrap().to_owned())
}

#[test]
fn asks_which_story_to_start_after_an_epic_and_marks_the_safe_points() {
    let mut test = Test::new();
    let project = on_v7(&test);
    test.epic(&project, "Exports", &[]);
    change(&test, "UPDATE epic SET branch = 'v7'");
    let file = test.base.join("clear.json");
    test.clear_point = Some(file.clone());
    let ask = |test: &Test, request: Value| next_call(test, "panel", request);
    let drafts = json!([
        drafted("bottom", "Write CSV"),
        drafted("bottom", "Pick columns")
    ]);
    let shown = ask(&test, json!({"typed": "epic 1", "drafts": drafts}));
    let answers = json!({"Draft 1": "Yes", "Draft 2": "Yes"});
    let request = json!({"typed": "epic 1", "drafts": drafts, "hash": shown["hash"],
        "answers": answers});
    let saved = ask(&test, request);
    let which = question(&saved, "Start");
    assert_eq!(which["choices"], json!(["1", "None for now"]));
    let reasons = which["reasons"].as_str().unwrap();
    assert!(
        reasons.contains("- 1: Write CSV\n- 2: Pick columns"),
        "{reasons}"
    );

    let start = |answer: &str| json!({"typed": "epic 1", "answers": {"Start": answer}});
    let none = ask(&test, start("None for now"));
    assert_eq!(
        (none["done"].clone(), none["saved"].clone()),
        (
            json!(true),
            json!("Nothing was started. /cad-next 1 starts the first one.")
        )
    );
    assert_eq!(cleared(&test), None);
    // another open story's number works too
    let second = ask(&test, start("2"));
    assert_eq!(
        (second["done"].clone(), starts(&second)),
        (json!(true), vec![])
    );
    assert_eq!(cleared(&test).as_deref(), Some("/cadence:cad-next 2"));

    // refined stories are saved
    let item = json!({"title": "Sign in", "type": "story", "epic": 1});
    test.put(&project, database::add_item, json!({"item": item}));
    let draft = json!([drafted("item 3", "Sign in")]);
    let shown = ask(&test, json!({"typed": "3", "drafts": draft}));
    ask(
        &test,
        json!({"typed": "3", "drafts": draft, "hash": shown["hash"],
        "answers": {"Draft 1": "Yes"}}),
    );
    assert_eq!(cleared(&test).as_deref(), Some("/cadence:cad-next 3"));

    // the tasks are saved
    planned(&test, &["Write the file"]);
    assert_eq!(ask(&test, json!({"typed": "1"}))["done"], true);
    assert_eq!(cleared(&test).as_deref(), Some("/cadence:cad-next 1"));

    // without the variable the run goes on
    test.clear_point = None;
    let other = ask(&test, json!({"typed": "2", "isFirst": true}));
    assert_eq!(starts(&other), ["cad-planner"]);
    let building = ask(&test, json!({"typed": "1", "isFirst": true}));
    assert_eq!(starts(&building), ["cad-executor"]);
    commit(&project, "export.txt");
    hand_in(&test, "cad-executor", json!({"task": 1}));
    hand_in(&test, "cad-executor", json!({"suite": "passed"}));
    look_passes(&test);
    assert!(!file.exists());

    // the end of an item, with another one started
    test.clear_point = Some(file.clone());
    ask(&test, json!({"typed": "1"}));
    assert_eq!(cleared(&test).as_deref(), Some("/cadence:cad-backlog"));

    // and with none
    let mut alone = Test::new();
    let project = ready(&alone, &["Write CSV"]);
    let inner = inside(&project, "tests");
    build(&alone, &project, &inner);
    look_passes(&alone);
    alone.clear_point = Some(alone.base.join("clear.json"));
    ask(&alone, json!({"typed": "1"}));
    assert_eq!(cleared(&alone).as_deref(), Some("/cadence:cad-next"));
}

/// A repository with a remote of its own whose default branch is trunk, which git hasn't saved yet.
fn with_a_trunk(test: &Test, folder: &Path) {
    let remote = test.base.join("remote.git");
    repository_on(folder, "trunk");
    git(folder, &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git(
        folder,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(folder, &["push", "-q", "origin", "trunk"]);
    git(&remote, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    git(folder, &["branch", "main"]);
}

#[test]
fn finds_main() {
    let mut test = Test::new();
    let project = test.project();
    with_a_trunk(&test, &project);
    let main = |test: &Test, repo: &str| {
        test.outside(&project, |outside| branch::main_of(outside, &project, repo))
    };

    // the remote's trunk before a branch called main
    assert_eq!(main(&test, "").as_deref(), Some("trunk"));

    // the setting before the remote, for the project only
    let inner = project.join("inner");
    repository_on(&inner, "main");
    test.script = Box::new(|_, _, args, _| {
        assert_eq!(args, ["get", "git.base_branch"]);
        json!({"ok": true, "values": {"git.base_branch": "trunk"}})
    });
    git(&project, &["remote", "set-head", "origin", "--delete"]);
    git(&project, &["remote", "set-url", "origin", "gone"]);
    assert_eq!(main(&test, "").as_deref(), Some("trunk"));
    assert_eq!(main(&test, "inner").as_deref(), Some("main"));

    // main when the remote can't be reached
    test.script = Box::new(unset);
    assert_eq!(main(&test, "").as_deref(), Some("main"));

    // trunk is refused for an epic, and a new branch comes off it
    git(
        &project,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    filled(&test, &["Write CSV"]);
    change(
        &test,
        r#"UPDATE backlog SET acceptance_criteria = '[{"text":"It works","met":false}]'"#,
    );
    let ask = |request: Value| next_call(&test, "panel", request);
    let first = ask(json!({"typed": "1"}));
    let new = question(&first, "New branch");
    assert!(
        new["ask"].as_str().unwrap().starts_with("You're on trunk,"),
        "{new}"
    );
    let refused = ask(json!({"typed": "1", "answers": {"New branch": "trunk"}}));
    assert_eq!(
        question(&refused, "New branch")["reasons"],
        "trunk holds only what's been released, so work doesn't go on it."
    );
    let made = ask(json!({"typed": "1", "answers": {"New branch": "v8"}}));
    assert!(
        made["saved"]
            .as_str()
            .unwrap()
            .contains("Made v8 from trunk"),
        "{made}"
    );
}

/// A project on v7, with a main behind it, and these finished stories in an epic that works there.
fn finished(test: &Test, titles: &[&str]) -> PathBuf {
    let project = test.project();
    repository_on(&project, "main");
    git(&project, &["switch", "-q", "-c", "v7"]);
    commit(&project, "export.txt");
    filled(test, titles);
    change(test, "UPDATE epic SET branch = 'v7'");
    change(test, "UPDATE backlog SET state_id = 2");
    project
}

/// A /cad-release call from the panel, which has to work.
fn released(test: &Test, request: Value) -> Value {
    test.panel(&release::COMMAND, request)
}

#[test]
fn releases_a_branch() {
    let test = Test::new();
    let project = finished(&test, &["Write CSV", "#2 columns"]);
    let first = released(&test, json!({"typed": ""}));
    assert_eq!(asked(&first), ["Version"]);
    let ask = question(&first, "Version");
    assert_eq!(
        ask["ask"],
        "These finished items on v7 will ship:\n- 1  story  Write CSV  1 Exports\n- 2  story  #2 columns  1 Exports\n\nThere's no tag on main yet.\n\nWhat version is this release?"
    );
    assert_eq!(ask["reasons"], "Once it's out, Cadence can't take it back.");

    let done = released(
        &test,
        json!({"typed": "", "answers": {"Version": "v7.0.0"}}),
    );
    assert_eq!(done["done"], true, "{done}");
    assert_eq!(branch::current(&project), "v7");
    // one merge commit, with the branch in it
    assert_eq!(
        git(&project, &["log", "-1", "--format=%s", "main"]),
        "Release v7.0.0"
    );
    assert_eq!(
        git(&project, &["rev-parse", "main^2"]),
        git(&project, &["rev-parse", "v7"])
    );
    assert_eq!(
        git(&project, &["rev-parse", "v7.0.0^{commit}"]),
        git(&project, &["rev-parse", "main"])
    );
    let tag = git(&project, &["cat-file", "tag", "v7.0.0"]);
    assert!(
        tag.ends_with("\n\nRelease v7.0.0\n\nExports\n- Write CSV\n- #2 columns"),
        "{tag}"
    );
    assert_eq!(
        test.rows("released_in", "backlog"),
        [json!(["v7.0.0"]), json!(["v7.0.0"])]
    );
    let again = released(&test, json!({"typed": ""}));
    assert!(
        again["text"]
            .as_str()
            .unwrap()
            .starts_with("There's nothing finished on this branch"),
        "{again}"
    );
}
