// Starts the built program as a separate process, with HOME and USERPROFILE set to a fresh folder, so nothing here touches the real ~/.claude
// Git is the real one: the worktrees and clones these tests use are made by it.
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rusqlite::Connection;
use serde_json::{Value, json};

struct Home {
    home: PathBuf,
}

impl Home {
    fn new(name: &str) -> Home {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&home);
        // a .git folder of its own, so these tests behave the same when this repository is itself checked out as a worktree
        fs::create_dir_all(home.join(".git")).unwrap();
        Home { home }
    }

    /// A folder in this home, made now.
    fn folder(&self, name: &str) -> PathBuf {
        let dir = self.home.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn db(&self) -> PathBuf {
        self.home.join(".claude").join("cadence").join("cadence.db")
    }

    /// Runs the program in `dir`; returns its exit code and its stdout as one JSON object.
    fn run_in(&self, dir: &Path, args: &[&str], stdin: &str) -> (i32, Value) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cadence-storage"))
            .args(args)
            .current_dir(dir)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let answer: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("stdout is not one JSON object ({e}): {stdout:?}"));
        (out.status.code().unwrap(), answer)
    }

    /// A save that works; gives back the ID of each record.
    fn save_in(&self, dir: &Path, records: Value) -> Value {
        let (code, answer) = self.run_in(dir, &["save"], &json!({"records": records}).to_string());
        assert_eq!((code, &answer["ok"]), (0, &json!(true)), "{answer}");
        answer["ids"].clone()
    }

    fn read_in(&self, dir: &Path, args: &[&str]) -> Value {
        let (code, answer) = self.run_in(dir, &[&["read"], args].concat(), "");
        assert_eq!((code, &answer["ok"]), (0, &json!(true)), "{answer}");
        answer["record"].clone()
    }

    /// A command that is refused, with the reason it names; gives back the answer.
    fn refused_in(&self, dir: &Path, args: &[&str], reason: &str) -> Value {
        let stdin = if args == ["save"] { r#"{"records": [{"kind": "epic", "record": {"name": "E", "outcome": "", "status": "open", "requirements": [], "spine_decisions": [], "source": ""}}]}"# } else { "" };
        let (code, answer) = self.run_in(dir, args, stdin);
        assert_eq!((code, &answer["ok"], &answer["reason"]), (1, &json!(false), &json!(reason)), "{args:?}: {answer}");
        for field in ["detail", "hint"] {
            assert!(answer[field].as_str().is_some_and(|s| !s.is_empty()), "{field} of {answer}");
        }
        answer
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

fn says(answer: &Value, field: &str, parts: &[&str]) {
    let said = text(answer, field);
    for part in parts {
        assert!(said.contains(part), "{field} should hold {part:?}: {answer}");
    }
}

fn item(name: &str) -> Value {
    json!({"kind": "item", "record": {"name": name, "epic": "", "done_when": [], "outcome": "", "requirements": [], "spine_decisions": []}})
}

fn item_names(backlog: &Value) -> Vec<String> {
    backlog["items"].as_array().unwrap().iter().map(|i| text(i, "name")).collect()
}

#[test]
fn a_record_saved_in_a_worktree_is_read_in_the_main_checkout_and_the_other_way_round() {
    let h = Home::new("worktree-shares");
    let (main, wt) = h.repo();

    h.save_in(&wt, json!([item("from the worktree")]));
    assert_eq!(item_names(&h.read_in(&main, &["backlog"])), ["from the worktree"]);
    h.save_in(&main, json!([item("from the main checkout")]));
    assert_eq!(item_names(&h.read_in(&wt, &["backlog"])), ["from the worktree", "from the main checkout"]);

    // a subfolder both have is a project of its own, shared the same way, and the top's records don't reach it
    h.save_in(&wt.join("app"), json!([item("app, from the worktree")]));
    assert_eq!(item_names(&h.read_in(&main.join("app"), &["backlog"])), ["app, from the worktree"]);
    h.save_in(&main.join("app"), json!([item("app, from the main checkout")]));
    assert_eq!(item_names(&h.read_in(&wt.join("app"), &["backlog"])), ["app, from the worktree", "app, from the main checkout"]);
    assert_eq!(item_names(&h.read_in(&main, &["backlog"])).len(), 2);

    assert_eq!(h.folders(), [canonical(&main), canonical(&main.join("app"))]);
}

#[test]
fn a_worktree_whose_main_checkout_cannot_be_found_is_refused_with_no_row_added() {
    let h = Home::new("worktree-refused");
    let (main, wt) = h.repo();
    h.save_in(&main, json!([item("kept")]));
    let before = h.dump();
    let refuse_both = |dir: &Path, detail: &[&str], hint: &[&str]| {
        for args in [&["save"][..], &["read", "backlog"][..], &["read", "epic", "E-01"][..]] {
            let answer = h.refused_in(dir, args, "worktree-unusable");
            says(&answer, "detail", detail);
            says(&answer, "hint", hint);
            assert_eq!(h.dump(), before, "{args:?} changed the database");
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
    assert_eq!(item_names(&h.read_in(&wt, &["backlog"])), ["kept"]);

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
    let answer = h.refused_in(&wt.join("extra"), &["read", "backlog"], "folder-not-in-main-checkout");
    says(&answer, "hint", &["main checkout", "--dir"]);
    assert!(!h.home.join(".claude").exists());

    h.save_in(&main, json!([item("kept")]));
    let before = h.dump();
    for args in [&["save"][..], &["read", "backlog"][..], &["read", "epic", "E-01"][..]] {
        let answer = h.refused_in(&wt.join("extra"), args, "folder-not-in-main-checkout");
        says(&answer, "detail", &[&canonical(&main), "extra"]);
        assert_eq!(h.dump(), before, "{args:?} changed the database");
    }

    // a project already known at that path is still used, since the main checkout may be on a branch without the folder
    fs::create_dir_all(main.join("extra")).unwrap();
    h.save_in(&wt.join("extra"), json!([item("in extra")]));
    fs::remove_dir(main.join("extra")).unwrap();
    assert_eq!(item_names(&h.read_in(&wt.join("extra"), &["backlog"])), ["in extra"]);
}
