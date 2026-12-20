// document.rs - what the types kept in the table `document` need on their own: the rules of a note's files and of the standing rules
use serde_json::Value;

use crate::kinds::{Places, is_lesson, is_object_id, is_repeats, is_repo_dir, is_repo_path};

/// A note's `files`: one `{name, text}` for each file the folder holds, the name a path inside the repository and used once, kept in the order sent.
pub fn is_files(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {name, text}, a path inside the repository and the file's text";
    let entries = v.as_array().ok_or(shape)?;
    for e in entries {
        let Some(file) = e.as_object().filter(|o| o.len() == 2 && o.get("text").is_some_and(Value::is_string)) else {
            return Err(shape.to_string());
        };
        if !file.get("name").is_some_and(is_repo_path) {
            return Err(shape.to_string());
        }
    }
    let names: Vec<&Value> = entries.iter().map(|e| &e["name"]).collect();
    if names.iter().enumerate().any(|(at, n)| names[..at].contains(n)) {
        return Err("names a file twice".to_string());
    }
    Ok(Vec::new())
}

/// The standing rules: a list of rules, each `{text, sprint, lesson, repeats, commit}` and at most the `repo` directory it belongs to, the sprint and the sprint
/// of `repeats` being links, and no two rules for the same sprint and lesson.
pub fn is_rules(v: &Value) -> Result<Places, String> {
    const KEYS: [&str; 5] = ["text", "sprint", "lesson", "repeats", "commit"];
    let entries = v.as_array().ok_or("must be a list of rules")?;
    let mut places = Vec::new();
    let mut seen: Vec<(&Value, &Value)> = Vec::new();
    for (at, e) in entries.iter().enumerate() {
        let n = at + 1;
        let Some(rule) = e.as_object().filter(|o| KEYS.iter().all(|k| o.contains_key(*k)) && o.keys().all(|k| k == "repo" || KEYS.contains(&k.as_str()))) else {
            return Err(format!("must be a list of rules, each holding text, sprint, lesson, repeats and commit and at most repo, and rule {n} doesn't"));
        };
        if rule.get("repo").is_some_and(|r| !is_repo_dir(r)) {
            return Err(format!("must name a repository by its directory, forward-slashed with no empty, . or .. segment, in rule {n}"));
        }
        if rule["text"].as_str().is_none_or(|t| t.trim().is_empty()) {
            return Err(format!("must hold text in rule {n}"));
        }
        if !is_lesson(&rule["lesson"]) {
            return Err(format!("must give rule {n} a lesson that is a whole number from 1"));
        }
        if !is_repeats(&rule["repeats"]) {
            return Err(format!("must give rule {n} the link to the lesson it repeats, {{sprint, lesson}}"));
        }
        if !is_object_id(&rule["commit"]) {
            return Err(format!("must give rule {n} a full commit ID (40 or 64 hex characters)"));
        }
        let lesson = (&rule["sprint"], &rule["lesson"]);
        if seen.contains(&lesson) {
            return Err(format!("must hold one rule for each sprint and lesson, and rule {n} is a second one for sprint {} lesson {}", lesson.0, lesson.1));
        }
        seen.push(lesson);
        places.push((format!("/{at}/sprint"), "sprint"));
        places.push((format!("/{at}/repeats/sprint"), "sprint"));
    }
    Ok(places)
}
