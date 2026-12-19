// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
// Git is the real one: the worktrees and clones these tests use are made by it.
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::Connection;
use serde_json::{Value, json};

use common::{Home, Run, refusal, says};

/// What a test sends the program to see whether it asks about a moved folder.
#[derive(Clone, Copy, Debug)]
enum Ask<'a> {
    Save,
    Epic(&'a str),
    Backlog,
    /// Any other command, such as the answer to the question about a moved folder.
    Words(&'a [&'a str]),
}

const SAVE_AN_EPIC: &str = r#"{"records": [{"kind": "epic", "record": {"name": "E", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}}]}"#;

impl Home {
    fn ask_in(&self, dir: &Path, ask: Ask) -> Run {
        match ask {
            Ask::Words(args) => self.run_in(dir, args, ""),
            Ask::Save => self.run_in(dir, &["save"], SAVE_AN_EPIC),
            Ask::Epic(id) => self.ask_epic_in(dir, id),
            Ask::Backlog => self.ask_backlog_in(dir),
        }
    }

    /// A command that is refused, with the reason it names; gives back the answer.
    fn refused_in(&self, dir: &Path, ask: Ask, reason: &str) -> Value {
        let answer = refusal(self.ask_in(dir, ask));
        assert_eq!(answer["reason"], reason, "{ask:?}: {answer}");
        answer
    }

    /// The command that is answered with `{"ok":true}` and nothing else.
    fn answered_in(&self, dir: &Path, args: &[&str]) {
        let (code, answer, _) = self.run_in(dir, args, "");
        assert_eq!((code, answer), (0, json!({"ok": true})));
    }

    /// Every row of every table, as text, so a test can tell that nothing changed.
    fn dump(&self) -> Vec<String> {
        let db = Connection::open(self.db()).unwrap();
        let mut rows = Vec::new();
        for table in ["project", "epic", "item", "backlog_entry", "counter"] {
            let mut stmt = db.prepare(&format!("SELECT * FROM {table} ORDER BY rowid")).unwrap();
            let width = stmt.column_count();
            let found = stmt
                .query_map([], |r| Ok((0..width).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect::<Vec<_>>().join("|")))
                .unwrap();
            rows.extend(found.map(|r| format!("{table}: {}", r.unwrap())));
        }
        rows
    }

    /// The stored folder of every project, in the order they were added.
    fn folders(&self) -> Vec<String> {
        let db = Connection::open(self.db()).unwrap();
        let mut stmt = db.prepare("SELECT folder FROM project ORDER BY id").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    /// Runs real git in `dir`, without the caller's GIT_* variables, without signing and with an identity on the command line.
    fn git(&self, dir: &Path, args: &[&str]) {
        let mut git = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                git.env_remove(name);
            }
        }
        let out = git
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(dir)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// A main checkout holding a folder `app`, and a worktree of it beside it.
    fn repo(&self) -> (PathBuf, PathBuf) {
        let main = self.folder("main");
        self.git(&main, &["init", "-q"]);
        fs::create_dir_all(main.join("app")).unwrap();
        fs::write(main.join("app").join("file.txt"), "x").unwrap();
        self.git(&main, &["add", "app"]);
        self.git(&main, &["commit", "-q", "-m", "x"]);
        let wt = self.home.join("wt");
        self.git(&main, &["worktree", "add", "-q", wt.to_str().unwrap()]);
        (main, wt)
    }
}

fn canonical(dir: &Path) -> String {
    fs::canonicalize(dir).unwrap().to_str().unwrap().to_string()
}

fn text(answer: &Value, field: &str) -> String {
    answer[field].as_str().unwrap().to_string()
}

fn item(name: &str) -> Value {
    json!({"kind": "item", "record": {"name": name, "epic": "", "done_when": [], "outcome": "", "requirements": [], "spine_decisions": []}})
}

fn item_names(backlog: &Value) -> Vec<String> {
    backlog["items"].as_array().unwrap().iter().map(|i| text(i, "name")).collect()
}

/// An epic, three items and an order that leaves one of the items out.
fn fill(h: &Home, dir: &Path) {
    let epic = json!({"kind": "epic", "record": {"id": "E-02", "name": "Epic", "outcome": "It works", "status": "open", "requirements": ["STORE-03"], "spine_decisions": [], "source": ""}});
    let record = |id: &str, epic: &str| json!({"kind": "item", "record": {"id": id, "name": format!("Item {id}"), "epic": epic, "done_when": ["it saves"], "outcome": "", "requirements": [], "spine_decisions": []}});
    let order = json!({"kind": "backlog", "record": {"order": ["BL-3", "BL-1", "BL-2"]}});
    h.save_in(dir, json!([epic, record("BL-1", "E-02"), record("BL-2", ""), record("BL-3", ""), order]));
    h.save_in(dir, json!([{"kind": "backlog", "record": {"order": ["BL-3", "BL-1"]}}]));
}

#[test]
fn a_record_saved_in_a_worktree_is_read_in_the_main_checkout_and_the_other_way_round() {
    let h = Home::new("worktree-shares");
    let (main, wt) = h.repo();

    h.save_in(&wt, json!([item("from the worktree")]));
    assert_eq!(item_names(&h.backlog_in(&main)), ["from the worktree"]);
    h.save_in(&main, json!([item("from the main checkout")]));
    assert_eq!(item_names(&h.backlog_in(&wt)), ["from the worktree", "from the main checkout"]);

    // a subfolder both have is a project of its own, shared the same way, and the top's records don't reach it
    h.save_in(&wt.join("app"), json!([item("app, from the worktree")]));
    assert_eq!(item_names(&h.backlog_in(&main.join("app"))), ["app, from the worktree"]);
    h.save_in(&main.join("app"), json!([item("app, from the main checkout")]));
    assert_eq!(item_names(&h.backlog_in(&wt.join("app"))), ["app, from the worktree", "app, from the main checkout"]);
    assert_eq!(item_names(&h.backlog_in(&main)).len(), 2);

    assert_eq!(h.folders(), [canonical(&main), canonical(&main.join("app"))]);
}

#[test]
fn a_worktree_whose_main_checkout_cannot_be_found_is_refused_with_no_row_added() {
    let h = Home::new("worktree-refused");
    let (main, wt) = h.repo();
    h.save_in(&main, json!([item("kept")]));
    let before = h.dump();
    let refuse_both = |dir: &Path, detail: &[&str], hint: &[&str]| {
        for ask in [Ask::Save, Ask::Backlog, Ask::Epic("E-01")] {
            let answer = h.refused_in(dir, ask, "worktree-unusable");
            says(&answer, "detail", detail);
            says(&answer, "hint", hint);
            assert_eq!(h.dump(), before, "{ask:?} changed the database");
        }
    };

    // a bare repository's worktree has no main checkout
    h.git(&main, &["clone", "-q", "--bare", ".", "../bare.git"]);
    let bare = h.home.join("bare.git");
    let bare_wt = h.home.join("bare-wt");
    h.git(&bare, &["worktree", "add", "-q", "--detach", bare_wt.to_str().unwrap()]);
    refuse_both(&bare_wt, &["bare"], &["main checkout"]);

    // a .git file that isn't `gitdir: <folder>`, and one that is empty after it
    let original = fs::read_to_string(wt.join(".git")).unwrap();
    for broken in ["not a git file\n", "gitdir: \n"] {
        fs::write(wt.join(".git"), broken).unwrap();
        refuse_both(&wt, &["gitdir"], &["fix"]);
    }
    fs::write(wt.join(".git"), &original).unwrap();
    assert_eq!(item_names(&h.backlog_in(&wt)), ["kept"]);

    // a .git that can't be read as text
    fs::write(wt.join(".git"), [0xff, 0xfe, 0xfd]).unwrap();
    refuse_both(&wt, &["can't be read"], &["fix"]);
    fs::write(wt.join(".git"), &original).unwrap();

    // a main checkout that was moved
    let moved = h.home.join("main-moved");
    fs::rename(&main, &moved).unwrap();
    refuse_both(&wt, &["gone", "moved"], &["git worktree repair"]);
}

#[test]
fn a_subfolder_only_the_worktree_has_is_refused_unless_a_project_is_known_there() {
    let h = Home::new("worktree-subfolder");
    let (main, wt) = h.repo();

    // with no database, a read is refused too, and nothing is made
    fs::create_dir_all(wt.join("extra")).unwrap();
    let answer = h.refused_in(&wt.join("extra"), Ask::Backlog, "folder-not-in-main-checkout");
    says(&answer, "hint", &["main checkout", "--dir"]);
    assert!(!h.home.join(".claude").exists());

    h.save_in(&main, json!([item("kept")]));
    let before = h.dump();
    for ask in [Ask::Save, Ask::Backlog, Ask::Epic("E-01")] {
        let answer = h.refused_in(&wt.join("extra"), ask, "folder-not-in-main-checkout");
        says(&answer, "detail", &[&canonical(&main), "extra"]);
        assert_eq!(h.dump(), before, "{ask:?} changed the database");
    }

    // a project already known at that path is still used, since the main checkout may be on a branch without the folder
    fs::create_dir_all(main.join("extra")).unwrap();
    h.save_in(&wt.join("extra"), json!([item("in extra")]));
    fs::remove_dir(main.join("extra")).unwrap();
    assert_eq!(item_names(&h.backlog_in(&wt.join("extra"))), ["in extra"]);
}

#[test]
fn a_yes_gives_the_moved_folder_its_records_with_every_id_unchanged() {
    let h = Home::new("answer-yes");
    let old = h.folder("old");
    fill(&h, &old);
    let (epic, backlog) = (h.epic_in(&old, "E-02"), h.backlog_in(&old));
    let before = h.dump();
    let old_text = canonical(&old);
    let new = h.home.join("new");
    fs::rename(&old, &new).unwrap();

    // asked on every save and read, naming the old folder, and nothing changes
    for ask in [Ask::Save, Ask::Backlog, Ask::Epic("E-02")] {
        let answer = h.refused_in(&new, ask, "is-it-the-same-project");
        says(&answer, "detail", &[&old_text, &canonical(&new)]);
        says(&answer, "hint", &["project same", "project new", "--dir", &old_text, "run the first command again", "nothing was read or saved"]);
        assert_eq!(h.dump(), before, "{ask:?} changed the database");
    }
    assert_eq!(h.folders(), std::slice::from_ref(&old_text));

    h.answered_in(&new, &["project", "same", &old_text]);
    assert_eq!(h.folders(), [canonical(&new)]);
    assert_eq!(h.epic_in(&new, "E-02"), epic);
    assert_eq!(h.backlog_in(&new), backlog);
    // the dropped item's number counts as used, so the next one continues the count
    assert_eq!(h.save_in(&new, json!([item("next")])), json!(["BL-4"]));
}

#[test]
fn a_no_starts_an_empty_project_and_leaves_the_old_one_as_it_was() {
    let h = Home::new("answer-no");
    let old = h.folder("old");
    fill(&h, &old);
    let old_text = canonical(&old);
    let before = h.dump();
    let new = h.home.join("new");
    fs::rename(&old, &new).unwrap();
    h.refused_in(&new, Ask::Backlog, "is-it-the-same-project");

    h.answered_in(&new, &["project", "new"]);
    assert_eq!(h.folders(), [old_text, canonical(&new)]);
    // everything the old project held is as it was: only the new project's row was added
    let after = h.dump();
    assert_eq!(after.iter().filter(|r| !r.starts_with("project:")).collect::<Vec<_>>(), before.iter().filter(|r| !r.starts_with("project:")).collect::<Vec<_>>());
    assert_eq!(after.iter().filter(|r| r.starts_with("project:")).count(), 2);
    assert_eq!(after.iter().find(|r| r.starts_with("project: ")), before.iter().find(|r| r.starts_with("project: ")));

    // not asked again, and counting from BL-1
    assert_eq!(h.backlog_in(&new), json!({"order": [], "items": []}));
    assert_eq!(h.save_in(&new, json!([item("first")])), json!(["BL-1"]));
}

#[test]
fn an_answer_is_refused_where_it_would_make_no_sense_and_the_database_stays_as_it_was() {
    let h = Home::new("answer-refused");
    // with no database a yes has nothing to move, and nothing is made
    let here = h.folder("here");
    let answer = h.refused_in(&here, Ask::Words(&["project", "same", "/no/such/folder"]), "unknown-project");
    says(&answer, "detail", &["/no/such/folder"]);
    says(&answer, "hint", &["project new", "nothing was changed"]);
    assert!(!h.home.join(".claude").exists());

    let old = h.folder("old");
    h.save_in(&old, json!([item("kept")]));
    let (old_text, here_text) = (canonical(&old), canonical(&here));
    let before = h.dump();

    // the folder is a known project already, so nothing is being asked there
    for args in [&["project", "new"][..], &["project", "same", &old_text][..]] {
        let answer = h.refused_in(&old, Ask::Words(args), "project-known");
        says(&answer, "detail", &[&old_text, "already a known project"]);
        assert_eq!(h.dump(), before);
    }
    // no project is known at the folder named
    let answer = h.refused_in(&here, Ask::Words(&["project", "same", &format!("{old_text}-typo")]), "unknown-project");
    says(&answer, "detail", &[&format!("{old_text}-typo")]);
    // the project at that folder hasn't moved, since its folder is still there
    let answer = h.refused_in(&here, Ask::Words(&["project", "same", &old_text]), "project-not-moved");
    says(&answer, "detail", &[&old_text, "still a folder"]);
    says(&answer, "hint", &[&here_text, "project new"]);
    assert_eq!(h.dump(), before);
    assert_eq!(h.folders(), [old_text]);
}

#[test]
fn an_answer_is_refused_in_a_subfolder_the_main_checkout_does_not_have() {
    let h = Home::new("answer-subfolder");
    let (main, wt) = h.repo();
    h.save_in(&main, json!([item("kept")]));
    let before = h.dump();
    fs::create_dir_all(wt.join("extra")).unwrap();
    for args in [&["project", "new"][..], &["project", "same", &canonical(&main)][..]] {
        h.refused_in(&wt.join("extra"), Ask::Words(args), "folder-not-in-main-checkout");
        assert_eq!(h.dump(), before);
    }
}

#[test]
fn every_folder_that_is_gone_is_named_and_a_known_folder_is_used_without_asking() {
    let h = Home::new("two-gone");
    let (a, b, c) = (h.folder("a"), h.folder("b"), h.folder("c"));
    for dir in [&a, &b, &c] {
        h.save_in(dir, json!([item("kept")]));
    }
    let (a_text, b_text) = (canonical(&a), canonical(&b));
    fs::rename(&a, h.home.join("a2")).unwrap();
    fs::rename(&b, h.home.join("b2")).unwrap();

    // c is known: it's used straight away, though two other folders are gone
    assert_eq!(item_names(&h.backlog_in(&c)), ["kept"]);

    let d = h.folder("d");
    let answer = h.refused_in(&d, Ask::Backlog, "is-it-the-same-project");
    says(&answer, "detail", &[&a_text, &b_text, &canonical(&d)]);
    says(&answer, "hint", &[&format!("project same '{a_text}'"), &format!("project same '{b_text}'"), "project new"]);

    // the user says which: the other one is still gone, and still named
    h.answered_in(&d, &["project", "same", &b_text]);
    assert_eq!(item_names(&h.backlog_in(&d)), ["kept"]);
    let e = h.folder("e");
    let answer = h.refused_in(&e, Ask::Backlog, "is-it-the-same-project");
    says(&answer, "detail", &[&a_text]);
    assert!(!text(&answer, "detail").contains(&b_text), "{answer}");
}

#[test]
fn a_second_clone_beside_the_first_is_asked_nothing_and_starts_its_own_count() {
    let h = Home::new("two-clones");
    let (main, _) = h.repo();
    h.save_in(&main, json!([item("one"), item("two")]));
    let before = h.dump();

    h.git(&h.home, &["clone", "-q", main.to_str().unwrap(), "clone2"]);
    let clone = h.home.join("clone2");
    assert_eq!(h.backlog_in(&clone), json!({"order": [], "items": []}));
    assert_eq!(h.save_in(&clone, json!([item("first of the clone")])), json!(["BL-1"]));
    assert_eq!(item_names(&h.backlog_in(&clone)), ["first of the clone"]);
    assert_eq!(item_names(&h.backlog_in(&main)), ["one", "two"]);

    // the first clone's rows are as they were
    let after = h.dump();
    assert!(after.len() > before.len());
    for row in &before {
        assert!(after.contains(row), "{row} is gone");
    }
    assert_eq!(h.folders(), [canonical(&main), canonical(&clone)]);
}

#[cfg(unix)]
#[test]
fn a_symlink_left_at_the_old_path_does_not_make_the_old_folder_still_there() {
    let h = Home::new("symlink-left");
    let old = h.folder("old");
    fill(&h, &old);
    let (epic, backlog) = (h.epic_in(&old, "E-02"), h.backlog_in(&old));
    let before = h.dump();
    let old_text = canonical(&old);
    let new = h.home.join("new");
    fs::rename(&old, &new).unwrap();
    std::os::unix::fs::symlink(&new, &old).unwrap();

    // asked from the new folder and through the symlink alike, and nothing changes
    for dir in [&new, &old] {
        let answer = h.refused_in(dir, Ask::Backlog, "is-it-the-same-project");
        says(&answer, "detail", &[&old_text, &canonical(&new)]);
        assert_eq!(h.dump(), before);
    }

    h.answered_in(&new, &["project", "same", &old_text]);
    assert_eq!(h.folders(), [canonical(&new)]);
    assert_eq!(h.epic_in(&new, "E-02"), epic);
    assert_eq!(h.backlog_in(&old), backlog);
    assert_eq!(h.save_in(&new, json!([item("next")])), json!(["BL-4"]));
}

#[cfg(unix)]
#[test]
fn the_command_the_hint_prints_works_in_a_shell_for_a_folder_with_a_dollar_a_space_and_a_quote() {
    let h = Home::new("hint-quoting");
    let old = h.folder("old $HOME 'q'");
    h.save_in(&old, json!([item("kept")]));
    let new = h.home.join("new $x 'y'");
    fs::rename(&old, &new).unwrap();

    let answer = h.refused_in(&new, Ask::Backlog, "is-it-the-same-project");
    let hint = text(&answer, "hint");
    let command = hint.split('`').nth(1).unwrap().replacen("cadence-storage", "\"$CADENCE_STORAGE\"", 1);
    let out = Command::new("sh")
        .args(["-c", &command])
        .env("CADENCE_STORAGE", env!("CARGO_BIN_EXE_cadence-storage"))
        .env_remove("CADENCE_GLOBAL_CONFIG")
        .env("HOME", &h.home)
        .env("USERPROFILE", &h.home)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), r#"{"ok":true}"#, "{command}: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(item_names(&h.backlog_in(&new)), ["kept"]);
}
