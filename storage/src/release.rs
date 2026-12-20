// release.rs - what a release and a landing need on their own: the rules of what a release shipped, and what has to fit across the fields of a landing
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::Refusal;
use crate::kinds::{Places, exactly, is_object_id, is_repo_dir, is_requirement, kind};
use crate::records::{Key, NOTHING_SAVED};
use crate::store::{self, Ctx};

/// A release's `epics`: one `{id, name, stories}` for each epic, an empty id and name for the stories that belong to none, each story `{id, delivers, requirements}`.
/// The IDs of the epics and stories are links, as they are anywhere a record names another one.
pub fn is_epics(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {id, name, stories}, an epic ID or empty, the epic's name as text, and its stories as {id, delivers, requirements}";
    let story = "must be a list of {id, name, stories}, each story {id, delivers, requirements}, an ID, text, and a list of requirement IDs like STORE-01";
    let mut places = Vec::new();
    for (at, e) in v.as_array().ok_or(shape)?.iter().enumerate() {
        let epic = exactly(e, &["id", "name", "stories"], &[]).filter(|o| o["name"].is_string()).ok_or(shape)?;
        let stories = epic["stories"].as_array().ok_or(shape)?;
        if epic["id"] != "" {
            places.push((format!("/{at}/id"), "epic"));
        }
        for (n, s) in stories.iter().enumerate() {
            let held = exactly(s, &["id", "delivers", "requirements"], &[]).filter(|o| o["delivers"].is_string());
            if !held.is_some_and(|o| o["requirements"].as_array().is_some_and(|r| r.iter().all(is_requirement))) {
                return Err(story.to_string());
            }
            places.push((format!("/{at}/stories/{n}/id"), "story"));
        }
    }
    Ok(places)
}

/// A landing's `going_back`: the stories that went back, each a link to a story.
pub fn is_going_back(v: &Value) -> Result<Places, String> {
    let entries = v.as_array().ok_or("must be a list of story IDs like ST-1")?;
    Ok((0..entries.len()).map(|at| (format!("/{at}"), "story")).collect())
}

/// A landing's `accepted`: one `{story, picks}` for each story that was accepted, the story a link and `picks` the commits picked for it.
pub fn is_accepted(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {story, picks}, a story ID like ST-1 and the full commit IDs picked for it";
    let mut places = Vec::new();
    for (at, e) in v.as_array().ok_or(shape)?.iter().enumerate() {
        if !exactly(e, &["story", "picks"], &[]).is_some_and(|o| o["picks"].as_array().is_some_and(|p| p.iter().all(is_object_id))) {
            return Err(shape.to_string());
        }
        places.push((format!("/{at}/story"), "story"));
    }
    Ok(places)
}

/// A landing's `not_moved`: one `{repo, story, commits}` for each nested repository's commits of a story that were left where they are, the story a link.
pub fn is_not_moved(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {repo, story, commits}, the repository's directory, a story ID like ST-1 and the full commit IDs not moved";
    let mut places = Vec::new();
    for (at, e) in v.as_array().ok_or(shape)?.iter().enumerate() {
        let held = exactly(e, &["repo", "story", "commits"], &[]);
        if !held.is_some_and(|o| is_repo_dir(&o["repo"]) && o["commits"].as_array().is_some_and(|c| c.iter().all(is_object_id))) {
            return Err(shape.to_string());
        }
        places.push((format!("/{at}/story"), "story"));
    }
    Ok(places)
}

/// What is wrong across the fields of a landing as it stands, or None: a branch and its base come together, a pick's tip and a pass need a branch,
/// and a pass is the pick's tip.
fn landing_problem(r: &Value) -> Option<&'static str> {
    let empty = |field: &str| r[field] == "";
    let list = |field: &str| r[field].as_array().map_or(&[][..], Vec::as_slice);
    if empty("landing_branch") != empty("landing_base") {
        return Some("must hold a landing branch and the commit it was made at together, or neither");
    }
    if empty("landing_branch") && (!empty("picked_tip") || !list("accepted").is_empty()) {
        return Some("holds picks but no landing branch");
    }
    if !empty("passed") && r["passed"] != r["picked_tip"] {
        return Some("holds a pass on a commit the pick did not record");
    }
    if !empty("failure") && (empty("picked_tip") || !empty("passed")) {
        return Some("holds a suite failure without a pick or alongside a pass");
    }
    if list("accepted").iter().any(|a| list("going_back").contains(&a["story"])) {
        return Some("lists a story as both going back and accepted");
    }
    None
}

/// Each landing the request sent is checked as it stands once the save is made, since an update may send only one of its fields.
pub fn check_landing(ctx: &Ctx) -> Result<(), Refusal> {
    let landing = kind("landing").expect("a described type");
    for s in ctx.of("landing") {
        let stands = store::rows(ctx.tx, ctx.project, landing, Some(&s.key), false)?;
        let Some((_, record)) = stands.first() else {
            continue;
        };
        if let Some(problem) = landing_problem(record) {
            let id = landing.id_of(&s.key);
            return Err(Refusal::new(
                "invalid-record",
                format!("landing {id} {problem}, once this save is made"),
                format!("send the fields that make the landing fit, or leave out the ones that don't; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(())
}

/// Every try of the record this row belongs to, for a type that keeps its tries, oldest first, each as the type reads.
pub fn tries(conn: &Connection, name: &str, row: i64) -> Result<Value, Refusal> {
    let k = kind(name).expect("a described type");
    let table = k.table();
    let (project, number): (i64, i64) = conn.query_row(&format!("SELECT project_id, {} FROM {} WHERE id = ?1", table.key, table.name), params![row], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let tries = store::rows(conn, project, k, Some(&Key::Number(number)), true)?;
    Ok(json!({"tries": tries.into_iter().map(|(_, record)| record).collect::<Vec<_>>()}))
}

/// Every try at landing the sprint of this row, oldest first, each as the landing reads.
pub fn history(conn: &Connection, row: i64) -> Result<Value, Refusal> {
    tries(conn, "landing", row)
}
