// release.rs - what a release and a landing need on their own: the rules of what a release shipped
use serde_json::{Map, Value};

use crate::kinds::{Places, is_requirement};

/// The object holds exactly these keys.
fn exactly<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Map<String, Value>> {
    v.as_object().filter(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}

/// A release's `epics`: one `{id, name, stories}` for each epic, an empty id and name for the stories that belong to none, each story `{id, delivers, requirements}`.
/// The IDs of the epics and stories are links, as they are anywhere a record names another one.
pub fn is_epics(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {id, name, stories}, an epic ID or empty, the epic's name as text, and its stories as {id, delivers, requirements}";
    let story = "must be a list of {id, name, stories}, each story {id, delivers, requirements}, an ID, text, and a list of requirement IDs like STORE-01";
    let mut places = Vec::new();
    for (at, e) in v.as_array().ok_or(shape)?.iter().enumerate() {
        let epic = exactly(e, &["id", "name", "stories"]).filter(|o| o["name"].is_string()).ok_or(shape)?;
        let stories = epic["stories"].as_array().ok_or(shape)?;
        if epic["id"] != "" {
            places.push((format!("/{at}/id"), "epic"));
        }
        for (n, s) in stories.iter().enumerate() {
            let held = exactly(s, &["id", "delivers", "requirements"]).filter(|o| o["delivers"].is_string());
            if !held.is_some_and(|o| o["requirements"].as_array().is_some_and(|r| r.iter().all(is_requirement))) {
                return Err(story.to_string());
            }
            places.push((format!("/{at}/stories/{n}/id"), "story"));
        }
    }
    Ok(places)
}
