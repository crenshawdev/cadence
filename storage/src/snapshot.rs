// snapshot.rs - what a snapshot needs on its own: the rule of its paths, and that its try is one the story has reached
use rusqlite::{Connection, params};
use serde_json::Value;

use crate::Refusal;
use crate::kinds::{Places, exactly, kind};
use crate::records::{Key, NOTHING_SAVED};
use crate::release;
use crate::store::Ctx;

/// A snapshot's `paths`: one `{path, tracked, hash}` for each path the working tree held, the path and the hash as text that isn't empty.
/// A path isn't checked as a repository path: a user's own file may have a name that check refuses.
pub fn is_paths(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {path, tracked, hash}, a path and a hash as text that isn't empty and tracked as true or false";
    let text = |t: &Value| t.as_str().is_some_and(|t| !t.is_empty());
    let entries = v.as_array().ok_or(shape)?;
    if entries.iter().all(|e| exactly(e, &["path", "tracked", "hash"], &[]).is_some_and(|o| text(&o["path"]) && text(&o["hash"]) && o["tracked"].is_boolean())) {
        Ok(Vec::new())
    } else {
        Err(shape.to_string())
    }
}

/// How many tries the story has had, and whether the last is still open.
fn tries_of(conn: &Connection, project: i64, number: i64) -> Result<(i64, bool), Refusal> {
    let (built, open): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(b.outcome IS NULL), 0) FROM build b JOIN story s ON s.id = b.story_id WHERE s.project_id = ?1 AND s.number = ?2",
        params![project, number],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((built, open > 0))
}

/// A snapshot is taken before its build has a commit, so it may be of the open try, or of the next when none is open; no further.
/// It runs after the story's own `keep`, because one request may end a try and bring the next one's snapshot.
pub fn keep(ctx: &Ctx) -> Result<(), Refusal> {
    let story = kind("story").expect("a described type");
    for s in ctx.of("snapshot") {
        let (Key::Number(number), Some(asked)) = (&s.key, s.whole("try")) else {
            continue;
        };
        let (built, open) = tries_of(ctx.tx, ctx.project, *number)?;
        let last = built + i64::from(!open);
        if asked > last {
            let id = story.id_of(&s.key);
            let state = if open { "the last one still open" } else { "none of them open" };
            return Err(Refusal::new(
                "unknown-try",
                format!("snapshot {id} is of try {asked}, and story {id} has had {built} {}, {state}, so a snapshot can be of try {last} at most", if built == 1 { "try" } else { "tries" }),
                format!("send the try the story is on, {last} at most, or send what ends its last try in the same request; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(())
}

/// Every snapshot of the story of this row, oldest first, each as the snapshot reads, with the number of its try.
pub fn history(conn: &Connection, row: i64) -> Result<Value, Refusal> {
    release::tries(conn, "snapshot", row)
}
