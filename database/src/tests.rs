//! One test for each acceptance criterion.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::{Value, json};

use crate::{
    agile, backlog,
    database::{ItemId, Save, SaveError},
    epic::{Epic, EpicKind},
    item::{CantStart, Criterion, Item, ItemType, Stage},
    look::{Finding, LeftOut, PlanCheck, Problem, Review, Role, Unavailable, Verdict},
    next,
    outside::{NoRoute, Route, Session, ToReview},
    plan::{AddChoiceError, Choice, Pick, PickError, Plan},
    planning::{Open, Planning, Ruled, Step, Unsettled},
    project::{MoveError, Place, Places, Project},
    repository::{self, GitError, Repository, Who, WhoPart},
    round::{self, Here, Lookups},
    settings::{OutsideReviewer, Reviewer, Settings},
    text::{Editable, Texts, Title},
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
    assert_eq!(saved["saved"], "Saved 1 task for item 1.");
    assert_eq!(saved["done"], true);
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
