// document.rs - what the types kept in the table `document` need on their own: the rules of a note's files
use serde_json::Value;

use crate::kinds::{Places, is_repo_path};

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
