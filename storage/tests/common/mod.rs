// What the three test files share: a fresh home, the built program started as a separate process, and the checks on its one line of JSON.
// HOME and USERPROFILE are set to the fresh folder, so nothing here touches the real ~/.claude
// CADENCE_GLOBAL_CONFIG is the home's settings path when a test gave one, and is removed otherwise, so the machine's own never counts
#![allow(dead_code)] // each test file uses only some of these helpers
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

pub struct Home {
    pub home: PathBuf,
    /// The settings file CADENCE_GLOBAL_CONFIG names in every run; None leaves the program its default one in the home.
    pub settings: Option<PathBuf>,
}

/// What a run of the program gives back: its exit code, its stdout as one JSON object and its stderr.
pub type Run = (i32, Value, String);

impl Home {
    pub fn new(name: &str) -> Home {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&home);
        // a .git folder of its own, so these tests behave the same when this repository is itself checked out as a worktree
        fs::create_dir_all(home.join(".git")).unwrap();
        Home { home, settings: None }
    }

    /// A folder in this home, made now.
    pub fn folder(&self, name: &str) -> PathBuf {
        let dir = self.home.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn db(&self) -> PathBuf {
        self.home.join(".claude").join("cadence").join("cadence.db")
    }

    pub fn run_in(&self, dir: &Path, args: &[&str], stdin: &str) -> Run {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cadence-storage"));
        match &self.settings {
            Some(file) => command.env("CADENCE_GLOBAL_CONFIG", file),
            None => command.env_remove("CADENCE_GLOBAL_CONFIG"),
        };
        let mut child = command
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
        assert_eq!(stdout.matches('\n').count(), 1, "one line of output: {stdout:?}");
        (out.status.code().unwrap(), answer, String::from_utf8(out.stderr).unwrap())
    }

    /// A save that works; gives back the ID of each record, null for the backlog.
    pub fn save_in(&self, dir: &Path, records: Value) -> Value {
        let (code, answer, stderr) = self.run_in(dir, &["save"], &json!({"records": records}).to_string());
        assert_eq!((code, &answer["ok"], stderr.as_str()), (0, &json!(true), ""), "{answer}");
        assert_eq!(answer.as_object().unwrap().len(), 2, "only ok and ids: {answer}");
        answer["ids"].clone()
    }

    pub fn read_in(&self, dir: &Path, asked: Value) -> Run {
        self.run_in(dir, &["read"], &json!({"records": asked}).to_string())
    }

    /// The folder a test's project lives in.
    pub fn project(&self) -> PathBuf {
        self.folder("project")
    }

    /// Runs the program in the project folder.
    pub fn run(&self, args: &[&str], stdin: &str) -> Run {
        self.run_in(&self.project(), args, stdin)
    }

    /// A save that works; gives back the ID of each record, null for one with none.
    pub fn save(&self, records: Value) -> Value {
        self.save_in(&self.project(), records)
    }

    /// A save the program refuses; gives back the refusal.
    pub fn refused(&self, records: Value) -> Value {
        refusal(self.run(&["save"], &json!({"records": records}).to_string()))
    }

    /// A read, whatever comes back.
    pub fn ask(&self, asked: Value) -> Run {
        self.read_in(&self.project(), asked)
    }

    /// The record of this type with this ID, as a read gives it.
    pub fn record(&self, kind: &str, id: Value) -> Value {
        worked(self.ask(json!([{"kind": kind, "id": id}])))[0]["record"].clone()
    }

    /// The epic isn't saved: asking for it is refused.
    pub fn lacks_epic(&self, id: &str) {
        assert_eq!(refusal(self.ask_epic_in(&self.project(), id))["reason"], "no-record");
    }

    /// Asks for the epic with this ID, whatever comes back.
    pub fn ask_epic_in(&self, dir: &Path, id: &str) -> Run {
        self.read_in(dir, json!([{"kind": "epic", "id": id}]))
    }

    /// Asks for the items and the order, whatever comes back.
    pub fn ask_backlog_in(&self, dir: &Path) -> Run {
        self.read_in(dir, json!([{"kind": "item"}, {"kind": "backlog"}]))
    }

    /// A read that works; gives back the epic.
    pub fn epic_in(&self, dir: &Path, id: &str) -> Value {
        worked(self.ask_epic_in(dir, id))[0]["record"].clone()
    }

    /// A read that works; gives back the order and the items together as {"order": [...], "items": [...]}.
    pub fn backlog_in(&self, dir: &Path) -> Value {
        let records = worked(self.ask_backlog_in(dir));
        let of = |kind: &str| -> Vec<Value> { records.as_array().unwrap().iter().filter(|r| r["kind"] == kind).map(|r| r["record"].clone()).collect() };
        json!({"order": of("backlog")[0]["order"], "items": of("item")})
    }
}

/// A new item with this name and nothing else filled in.
pub fn item(name: &str) -> Value {
    json!({"kind": "item", "record": {"name": name, "epic": "", "done_when": [], "outcome": "", "requirements": [], "spine_decisions": []}})
}

/// A new story whose fields are all filled in with these values; `acceptance` is its lines.
pub fn story(delivers: &str, acceptance: &[&str]) -> Value {
    json!({
        "delivers": delivers, "acceptance": acceptance, "files": ["src/a.rs", "tests/a.rs"], "builds_on": [], "epic": "", "size": "M", "item": "",
        "plan": "A plan", "planned": false, "status": "backlog", "held": "", "requirements": ["STORE-01"],
        "range": [], "no_commit": false, "result": "", "went_back": [],
    })
}

/// One entry of a request: a record of this kind.
pub fn record(kind: &str, record: &Value) -> Value {
    json!({"kind": kind, "record": record})
}

/// A sprint with these stories, its other fields empty.
pub fn sprint(number: Value, stories: &[&str], status: &str) -> Value {
    json!({
        "number": number, "epic": "", "stories": stories, "status": status, "review": "", "branch": "", "done_when": [],
    })
}

/// A retrospective of sprint `number` with nothing in it but one line of what went well.
pub fn retro(number: u64) -> Value {
    json!({
        "sprint": number, "evidence": {"sprint": number, "stories": []}, "went_well": ["it worked"], "do_better": [], "change_next": [],
    })
}

/// The names of the items in a backlog as `Home::backlog_in` gives it.
pub fn item_names(backlog: &Value) -> Vec<String> {
    backlog["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap().to_string()).collect()
}

/// A read that works; gives back its records.
pub fn worked((code, answer, _): Run) -> Value {
    assert_eq!((code, &answer["ok"]), (0, &json!(true)), "{answer}");
    answer["records"].clone()
}

/// The check that a run was refused: exit 1, and all four fields of a refusal. Gives back the answer.
pub fn refusal((code, answer, stderr): Run) -> Value {
    assert_eq!(code, 1, "{answer}");
    assert_eq!(answer["ok"], false);
    for field in ["reason", "detail", "hint"] {
        assert!(answer[field].as_str().is_some_and(|s| !s.is_empty()), "lacks {field}: {answer}");
    }
    assert_eq!(stderr, "");
    answer
}

pub fn says(answer: &Value, field: &str, parts: &[&str]) {
    let text = answer[field].as_str().unwrap();
    for part in parts {
        assert!(text.contains(part), "{field} lacks {part:?}: {answer}");
    }
}

/// Free text with quotes, LF and CRLF line breaks, a backslash and letters that aren't English, led by a tag so two records differ.
pub fn words(tag: &str) -> String {
    format!("{tag}: It says \"saved\"\nand then\r\nreads it back, Grüße, 日本語, ñandú\\")
}

/// One line of text with quotes and letters that aren't English, led by a tag.
pub fn line(tag: &str) -> String {
    format!("{tag}: \"quoted\" Grüße, 日本語, ñandú")
}

/// The answer to the finding with this fingerprint, every field filled in; `tag` makes the text of two of them differ.
pub fn answer(fingerprint: &str, tag: &str) -> Value {
    json!({
        "fingerprint": fingerprint, "answer": "filed", "provider": words(tag), "tracker": words(&format!("{tag} tracker")),
        "title": line(tag), "date": "2026-12-19", "unconfirmed": true,
    })
}

/// A full commit ID made of one repeated digit, so each one in a test is told apart at a glance.
pub fn sha(c: char) -> String {
    c.to_string().repeat(40)
}

/// The settled-or-not review of the build of story ST-1 in sprint 1, numbered 1, with every field filled in: three voices' worth of findings, one
/// survived, one downgraded, one refuted, one survived and overridden, and one survived with a file fixed, each with the keys that apply to it.
pub fn review(tag: &str) -> Value {
    let entry = |voice: &str, severity: &str, ruling: &str, more: Value| {
        let mut made = json!({
            "voice": voice, "model": "a-model", "file": "storage/src/store.rs", "line": 12, "severity": severity, "claim": words(tag),
            "failure_scenario": words(&format!("{tag} scenario")), "ruling": ruling, "convergent": false, "base_id": sha('1'), "head_id": sha('2'),
        });
        made.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        made
    };
    let survivor = |severity: &str, more: Value| {
        let mut made = json!({
            "file": "storage/src/store.rs", "line": 12, "severity": severity, "voices": ["claude", "other"], "what_breaks": words(tag), "why_care": words(tag),
            "what_triggers": words(tag), "what_proves": words(tag), "what_uncertain": words(tag), "recommendation": words(tag),
        });
        made.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        made
    };
    json!({
        "number": 1, "sprint": 1, "story": "ST-1", "task": "", "repo": "vendor/lib", "trigger": "story", "discriminator": line(tag), "round": 2, "rearmed": true,
        "base": "main~3", "head": "HEAD", "base_id": sha('1'), "head_id": sha('2'),
        "voices": [{"voice": "claude", "model": "a-model"}, {"voice": "other", "model": "b-model"}],
        "citations": {"checked": false, "reason": words(tag)},
        "entries": [
            entry("claude", "high", "survived", json!({"convergent": true, "fix_commit": "abc1234"})),
            entry("other", "medium", "downgraded", json!({"citation_missing": true})),
            entry("claude", "low", "refuted", json!({"counter_evidence": {"file": "storage/src/db.rs", "line": 3, "note": words(tag)}})),
            entry("other", "blocker", "survived", json!({"overridden": true})),
            entry("other", "high", "survived", json!({"fix_file": "docs/notes.md"})),
        ],
        "report": {"raised": 5, "survivors": [
            survivor("high", json!({"root_cause": line(tag), "recheck": {"ruling": "proved", "found": words(tag)}})),
            survivor("blocker", json!({})),
        ]},
        "outcome": "advisory", "outcome_note": words(tag), "authorization": words(tag), "at": "2026-12-19T10:00:00Z",
    })
}

/// The risk check of the build of story ST-1 in sprint 1, numbered 1, with every field filled in.
pub fn risk_check(tag: &str) -> Value {
    json!({
        "number": 1, "sprint": 1, "story": "ST-1", "task": "", "repo": "vendor/lib", "at": "2026-12-19T10:00:00Z", "base": "main~3", "head": "HEAD",
        "base_id": sha('1'), "head_id": sha('2'), "result": "checked", "categories": ["secrets", "auth"], "matches": [line(tag), "src/a.rs: +password"],
        "inconclusive": true, "empty": false, "detail": words(tag),
    })
}

/// The snapshot of story ST-1's first try with every field filled in: a tracked path, an untracked one with a name in another language, and a deleted one.
pub fn snapshot(tag: &str) -> Value {
    json!({
        "story": "ST-1", "try": 1,
        "paths": [
            {"path": "src/a.rs", "tracked": true, "hash": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"},
            {"path": format!("notes/{} Grüße \"日本語\".txt", line(tag)), "tracked": false, "hash": "link:../ñandú"},
            {"path": "gone.md", "tracked": true, "hash": "deleted"},
        ],
    })
}
