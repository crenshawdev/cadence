// cadence-storage - saves and reads Cadence's records in one SQLite database; every run prints one JSON object
mod backlog;
mod db;
mod kinds;
mod project;
mod records;
mod store;

use std::io::{Read, Write};
use std::panic;
use std::process::ExitCode;

use serde_json::{Value, json};

/// A refusal: what it is, what was wrong and what to do next, as Cadence's scripts refuse.
pub struct Refusal {
    pub reason: String,
    pub detail: String,
    pub hint: String,
}

impl Refusal {
    pub fn new(reason: &str, detail: String, hint: String) -> Self {
        Refusal { reason: reason.to_string(), detail, hint }
    }

    fn to_json(&self) -> Value {
        json!({"ok": false, "reason": self.reason, "detail": self.detail, "hint": self.hint})
    }
}

impl From<rusqlite::Error> for Refusal {
    fn from(e: rusqlite::Error) -> Self {
        Refusal::new(
            "database-error",
            format!("the database refused: {e}"),
            "look at the detail, fix what it names and run the command again; a save that failed left nothing from its call in the database".to_string(),
        )
    }
}

const USAGE: &str = "cadence-storage [--dir <folder>] save | read epic <E-NN> | read backlog | project same <old folder> | project new";

fn bad_arguments(detail: String) -> Refusal {
    Refusal::new("bad-arguments", detail, format!("run one of: {USAGE}; nothing was saved"))
}

fn run(args: Vec<String>) -> Result<Value, Refusal> {
    let mut dir = None;
    let mut words = Vec::new();
    let mut rest = args.into_iter();
    while let Some(a) = rest.next() {
        if a == "--dir" {
            let Some(d) = rest.next() else {
                return Err(bad_arguments("--dir needs a folder after it".to_string()));
            };
            if dir.replace(d).is_some() {
                return Err(bad_arguments("--dir is given twice".to_string()));
            }
        } else if a.starts_with("--") {
            return Err(bad_arguments(format!("{a} is not an option this command knows")));
        } else {
            words.push(a);
        }
    }
    let dir = dir.as_deref();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["save"] => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input).map_err(|e| {
                Refusal::new(
                    "bad-input",
                    format!("stdin can't be read as text: {e}"),
                    "send one JSON object on stdin; nothing was saved".to_string(),
                )
            })?;
            store::save(dir, &input)
        }
        ["read", "epic", id] => backlog::read_epic(dir, id),
        ["read", "backlog"] => backlog::read_backlog(dir),
        ["project", "same", old] => project::same(dir, old),
        ["project", "new"] => project::new_project(dir),
        [] => Err(bad_arguments("no command was given".to_string())),
        other => Err(bad_arguments(format!("`{}` is not a command this program knows", other.join(" ")))),
    }
}

fn main() -> ExitCode {
    // a panic is answered like any failure, never printed bare
    panic::set_hook(Box::new(|_| {}));
    let args: Result<Vec<String>, _> = std::env::args_os().skip(1).map(|a| a.into_string()).collect();
    let outcome = match args {
        Ok(args) => panic::catch_unwind(|| run(args)).unwrap_or_else(|_| {
            Err(Refusal::new(
                "internal-error",
                "the program stopped on a fault of its own".to_string(),
                "run the command again, and report it if it keeps happening; nothing was saved".to_string(),
            ))
        }),
        Err(_) => Err(bad_arguments("an argument isn't text".to_string())),
    };
    let (answer, code) = match outcome {
        Ok(v) => (v, ExitCode::SUCCESS),
        Err(r) => (r.to_json(), ExitCode::FAILURE),
    };
    let _ = writeln!(std::io::stdout(), "{answer}");
    code
}
