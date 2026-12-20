// review.rs - what a review and a risk check need on their own: the shape of what a review holds, and that each of them belongs to one owner
use serde_json::{Map, Value};

use crate::Refusal;
use crate::kinds::{Places, SEVERITIES, exactly, is_commit_or_empty, is_repo_path, is_whole, kind};
use crate::records::{MAX_NUMBER, NOTHING_SAVED};
use crate::store::{self, Ctx};

const RULINGS: [&str; 4] = ["", "survived", "downgraded", "refuted"];

fn texts(o: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter().all(|k| o[*k].is_string())
}

/// A review's `voices`: the voices that ran, each `{voice, model}` as text.
pub fn is_voices(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of {voice, model}, the name of each voice that ran and its model as text";
    let entries = v.as_array().ok_or(shape)?;
    if entries.iter().all(|e| exactly(e, &["voice", "model"], &[]).is_some_and(|o| texts(o, &["voice", "model"]))) { Ok(Vec::new()) } else { Err(shape.to_string()) }
}

/// A review's `citations`: `{checked: true}`, or `{checked: false, reason}` when they couldn't be checked.
pub fn is_citations(v: &Value) -> Result<Places, String> {
    let shape = "must be {checked: true}, or {checked: false, reason} with the reason as text";
    let held = exactly(v, &["checked"], &["reason"]).is_some_and(|o| match o["checked"].as_bool() {
        Some(true) => o.len() == 1,
        Some(false) => o.get("reason").is_some_and(Value::is_string),
        None => false,
    });
    if held { Ok(Vec::new()) } else { Err(shape.to_string()) }
}

/// A commit a fix names, which may be abbreviated: 7 to 40 hex characters.
fn is_fix_commit(v: &Value) -> bool {
    v.as_str().is_some_and(|c| (7..=40).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// What is wrong with one entry of `entries`, or None: every key the script writes, and the keys that are there only when they apply.
fn entry_problem(e: &Value) -> Option<&'static str> {
    const ALWAYS: [&str; 11] = ["voice", "model", "file", "line", "severity", "claim", "failure_scenario", "ruling", "convergent", "base_id", "head_id"];
    const WHEN: [&str; 5] = ["counter_evidence", "citation_missing", "overridden", "fix_commit", "fix_file"];
    let Some(o) = exactly(e, &ALWAYS, &WHEN) else {
        return Some("holds a key that isn't an entry's, or lacks one");
    };
    let one_of = |k: &str, words: &[&str]| o[k].as_str().is_some_and(|w| words.contains(&w));
    if !texts(o, &["voice", "model", "file", "claim", "failure_scenario"]) {
        return Some("holds a voice, model, file, claim or failure_scenario that isn't text");
    }
    if !is_whole(&o["line"]) {
        return Some("holds a line that isn't a whole number from 1");
    }
    if !one_of("severity", &SEVERITIES) {
        return Some("holds a severity that isn't blocker, high, medium or low");
    }
    if !one_of("ruling", &RULINGS) {
        return Some("holds a ruling that isn't survived, downgraded, refuted or empty");
    }
    if !o["convergent"].is_boolean() || !is_commit_or_empty(&o["base_id"]) || !is_commit_or_empty(&o["head_id"]) {
        return Some("holds a convergent that isn't true or false, or a base_id or head_id that isn't a full commit ID or empty");
    }
    if ["citation_missing", "overridden"].iter().any(|k| o.get(*k).is_some_and(|b| !b.is_boolean())) {
        return Some("holds a citation_missing or overridden that isn't true or false");
    }
    if o.get("fix_commit").is_some_and(|c| !is_fix_commit(c)) || o.get("fix_file").is_some_and(|f| !is_repo_path(f)) {
        return Some("holds a fix_commit that isn't 7 to 40 hex characters, or a fix_file that isn't a path inside the repository");
    }
    let evidence = o.get("counter_evidence").map(|c| exactly(c, &["file"], &["line", "note"]).filter(|c| c["file"].is_string() && c.get("line").is_none_or(is_whole) && c.get("note").is_none_or(Value::is_string)));
    if evidence.is_some_and(|c| c.is_none()) {
        return Some("holds a counter_evidence that isn't {file} and at most line and note");
    }
    None
}

/// A review's `entries`: one for each finding each voice raised, with its ruling, which is empty for a finding nobody has ruled on.
pub fn is_entries(v: &Value) -> Result<Places, String> {
    let shape = "must be a list of entries, each holding voice, model, file, line, severity, claim, failure_scenario, ruling, convergent, base_id and head_id, \
                 and at most counter_evidence, citation_missing, overridden, fix_commit and fix_file";
    for (at, e) in v.as_array().ok_or(shape)?.iter().enumerate() {
        if let Some(problem) = entry_problem(e) {
            return Err(format!("{shape}, and entry {} {problem}", at + 1));
        }
    }
    Ok(Vec::new())
}

/// What is wrong with one survivor of a report, or None: the six headings, and at most a root cause and the mark a later check made.
fn survivor_problem(s: &Value) -> Option<&'static str> {
    const HEADINGS: [&str; 6] = ["what_breaks", "why_care", "what_triggers", "what_proves", "what_uncertain", "recommendation"];
    let mut always = vec!["file", "line", "severity", "voices"];
    always.extend(HEADINGS);
    let Some(o) = exactly(s, &always, &["root_cause", "recheck"]) else {
        return Some("holds a key that isn't a survivor's, or lacks one");
    };
    if !texts(o, &["file"]) || !texts(o, &HEADINGS) || o.get("root_cause").is_some_and(|c| !c.is_string()) {
        return Some("holds a file, a heading or a root_cause that isn't text");
    }
    if !is_whole(&o["line"]) || !o["severity"].as_str().is_some_and(|w| SEVERITIES.contains(&w)) {
        return Some("holds a line that isn't a whole number from 1, or a severity that isn't blocker, high, medium or low");
    }
    if !o["voices"].as_array().is_some_and(|v| !v.is_empty() && v.iter().all(Value::is_string)) {
        return Some("holds voices that aren't a list of at least one voice as text");
    }
    let mark = o.get("recheck").map(|r| exactly(r, &["ruling", "found"], &[]).is_some_and(|r| r["found"].is_string() && ["refuted", "proved"].iter().any(|w| r["ruling"] == *w)));
    if mark == Some(false) {
        return Some("holds a recheck that isn't {ruling, found}, the ruling refuted or proved");
    }
    None
}

/// A review's `report`: `{}` before the file is written, then `{raised, survivors}`.
pub fn is_report(v: &Value) -> Result<Places, String> {
    let shape = "must be {} before the review is written, and then {raised, survivors}, how many findings were raised and each survivor";
    if v.as_object().is_some_and(Map::is_empty) {
        return Ok(Vec::new());
    }
    let report = exactly(v, &["raised", "survivors"], &[]).filter(|r| r["raised"].as_u64().is_some_and(|n| n <= MAX_NUMBER as u64)).ok_or(shape)?;
    for (at, s) in report["survivors"].as_array().ok_or(shape)?.iter().enumerate() {
        if let Some(problem) = survivor_problem(s) {
            return Err(format!("{shape}, and survivor {} {problem}", at + 1));
        }
    }
    Ok(Vec::new())
}

/// Whether a settled review's report may go from the saved one to the sent one: the same, or with a mark added by a later check to a survivor that had none.
/// A report saved as `{}` may still be written, once.
pub fn report_only_gains_a_recheck(saved: &Value, sent: &Value) -> bool {
    if saved == sent || saved.as_object().is_some_and(Map::is_empty) {
        return true;
    }
    let (Some(then), Some(now)) = (saved["survivors"].as_array(), sent["survivors"].as_array()) else {
        return false;
    };
    let gained = |was: &Value, is: &Value| {
        let mut bare = is.clone();
        bare.as_object_mut().expect("a survivor is an object").remove("recheck");
        was == is || (was.get("recheck").is_none() && is.get("recheck").is_some() && *was == bare)
    };
    saved["raised"] == sent["raised"] && then.len() == now.len() && then.iter().zip(now).all(|(was, is)| gained(was, is))
}

/// What is wrong with the owner of a review or a risk check as it stands, or None: exactly one of a sprint and a task, and a story only beside a sprint.
fn owner_problem(r: &Value) -> Option<&'static str> {
    let filled = |field: &str| r[field] != "";
    match (filled("sprint"), filled("task")) {
        (false, false) => Some("belongs to no sprint, build or task"),
        (true, true) => Some("belongs to both a sprint and a task"),
        (false, true) if filled("story") => Some("names a story but no sprint"),
        _ => None,
    }
}

/// Each record of this type the request sent is checked as it stands once the save is made, since an update may send only one of its fields.
pub fn check_owners(ctx: &Ctx, name: &str) -> Result<(), Refusal> {
    let k = kind(name).expect("a described type");
    for s in ctx.of(name) {
        let stands = store::rows(ctx.tx, ctx.project, k, Some(&s.key), false)?;
        let Some((_, record)) = stands.first() else {
            continue;
        };
        if let Some(problem) = owner_problem(record) {
            let id = k.id_of(&s.key);
            return Err(Refusal::new(
                "invalid-record",
                format!("{name} {id} {problem}, once this save is made"),
                format!("send the sprint, the story and the task that make it belong to one place, and none of the others; {NOTHING_SAVED}"),
            ));
        }
    }
    Ok(())
}

pub fn check(ctx: &Ctx) -> Result<(), Refusal> {
    check_owners(ctx, "review")
}
