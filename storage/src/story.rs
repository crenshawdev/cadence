// story.rs - what a story keeps beyond plain columns: every version of each acceptance line, and every try at building it with its checks
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::Refusal;
use crate::kinds::kind;
use crate::records::NOTHING_SAVED;
use crate::store::{Ctx, Saved};

/// The moment as a text that sorts the way time does; SQLite makes it, so the program reads no clock.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

/// Makes the story's acceptance lines the new ones, position by position: a changed line is retired and its new text is the next version, a line past the new end is retired, and a line that is the same gets no row.
fn acceptance(tx: &Connection, story: i64, lines: &[Value]) -> Result<(), Refusal> {
    let mut stmt = tx.prepare("SELECT id, body FROM acceptance_line WHERE story_id = ?1 AND retired_at IS NULL ORDER BY position")?;
    let current = stmt.query_map(params![story], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    let retire = |row: i64| tx.execute(&format!("UPDATE acceptance_line SET retired_at = {NOW} WHERE id = ?1"), params![row]);
    for (at, text) in lines.iter().enumerate() {
        let text = text.as_str().expect("checked as text when the request was read");
        let position = at as i64 + 1;
        if let Some((row, body)) = current.get(at) {
            if body == text {
                continue;
            }
            retire(*row)?;
        }
        tx.execute(
            "INSERT INTO acceptance_line (story_id, position, version, body) VALUES (?1, ?2, \
             (SELECT coalesce(max(version), 0) + 1 FROM acceptance_line WHERE story_id = ?1 AND position = ?2), ?3)",
            params![story, position, text],
        )?;
    }
    for (row, _) in current.iter().skip(lines.len()) {
        retire(*row)?;
    }
    Ok(())
}

/// The try that is still open: its row, its sprint's number and whether its last check still shows.
struct Open {
    id: i64,
    sprint: i64,
    shown: bool,
    range: Value,
    no_commit: bool,
}

fn open_try(tx: &Connection, story: i64) -> Result<Option<Open>, Refusal> {
    let found = tx
        .query_row(
            "SELECT b.id, s.number, b.shown, b.range, b.no_commit FROM build b JOIN sprint s ON s.id = b.sprint_id WHERE b.story_id = ?1 AND b.outcome IS NULL",
            params![story],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, String>(3)?, r.get::<_, i64>(4)? != 0)),
        )
        .optional()?;
    Ok(found.map(|(id, sprint, shown, range, no_commit)| Open { id, sprint, shown, range: serde_json::from_str(&range).expect("kept as valid JSON"), no_commit }))
}

/// The text of a try's last check while its mark is on, and empty otherwise.
fn shown_result(tx: &Connection, build: i64, shown: bool) -> Result<String, Refusal> {
    if !shown {
        return Ok(String::new());
    }
    let last = tx.query_row("SELECT result FROM build_check WHERE build_id = ?1 ORDER BY id DESC LIMIT 1", params![build], |r| r.get(0)).optional()?;
    Ok(last.unwrap_or_default())
}

/// The tries that were sent back, in order, as the story's `went_back` holds them.
fn went_back(tx: &Connection, story: i64) -> Result<Vec<Value>, Refusal> {
    let mut stmt = tx.prepare(
        "SELECT b.id, s.number, b.range, b.no_commit, b.shown FROM build b JOIN sprint s ON s.id = b.sprint_id WHERE b.story_id = ?1 AND b.outcome = 'sent-back' ORDER BY b.id",
    )?;
    let tries = stmt
        .query_map(params![story], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)? != 0, r.get::<_, i64>(4)? != 0)))?
        .collect::<Result<Vec<_>, _>>()?;
    tries
        .into_iter()
        .map(|(id, sprint, range, no_commit, shown)| {
            let range: Value = serde_json::from_str(&range).expect("kept as valid JSON");
            Ok(json!({"sprint": sprint, "range": range, "no_commit": no_commit, "result": shown_result(tx, id, shown)?}))
        })
        .collect()
}

/// A check of a try: kept whole with the time, and with the versions of the acceptance lines in use now unless nobody can say which it judged.
fn add_check(tx: &Connection, build: i64, story: i64, text: &str, judged: bool) -> Result<(), Refusal> {
    tx.execute(&format!("INSERT INTO build_check (build_id, at, result) VALUES (?1, {NOW}, ?2)"), params![build, text])?;
    if judged {
        tx.execute(
            "INSERT INTO check_line (build_check_id, acceptance_line_id) SELECT ?1, id FROM acceptance_line WHERE story_id = ?2 AND retired_at IS NULL ORDER BY position",
            params![tx.last_insert_rowid(), story],
        )?;
    }
    tx.execute("UPDATE build SET shown = 1 WHERE id = ?1", params![build])?;
    Ok(())
}

/// A new try ends, or goes on: `text` is the result it shows now, an empty one turning its mark off and a non-empty one being a new check.
fn show(tx: &Connection, build: i64, story: i64, text: &str, judged: bool) -> Result<(), Refusal> {
    if text.is_empty() {
        tx.execute("UPDATE build SET shown = 0 WHERE id = ?1", params![build])?;
        return Ok(());
    }
    add_check(tx, build, story, text, judged)
}

fn history_changed(s: &Saved, detail: String) -> Refusal {
    let id = kind("story").expect("a described type").id_of(s.number);
    Refusal::new(
        "history-changed",
        format!("{id}: {detail}"),
        format!("send went_back as it was read and add entries only after them, each of the sprint the open build is in; {NOTHING_SAVED}"),
    )
}

fn sprint_row(ctx: &Ctx, number: i64) -> Result<i64, Refusal> {
    Ok(ctx.tx.query_row("SELECT id FROM sprint WHERE project_id = ?1 AND number = ?2", params![ctx.project, number], |r| r.get(0))?)
}

/// The sprint a new try is in: the one that lists the story and isn't closed (there is at most one), else the highest-numbered one that lists it.
fn sprint_of_new_try(ctx: &Ctx, s: &Saved) -> Result<i64, Refusal> {
    let found = ctx
        .tx
        .query_row(
            "SELECT s.id FROM sprint s JOIN sprint_story ss ON ss.sprint_id = s.id WHERE ss.story_id = ?1 ORDER BY s.status = 'closed', s.number DESC LIMIT 1",
            params![s.row],
            |r| r.get(0),
        )
        .optional()?;
    found.ok_or_else(|| {
        let id = kind("story").expect("a described type").id_of(s.number);
        Refusal::new(
            "no-sprint",
            format!("{id} holds a build, and no sprint lists {id}, so there is no sprint the build is in"),
            format!("list {id} in a sprint in the same request, or send the story without a build; {NOTHING_SAVED}"),
        )
    })
}

/// A build sent for a story whose open try is of a sprint that doesn't hold the story now would go into that old try, so it is refused.
fn wrong_sprint(ctx: &Ctx, s: &Saved, open: &Open) -> Result<(), Refusal> {
    let now = ctx
        .tx
        .query_row(
            "SELECT s.number FROM sprint s JOIN sprint_story ss ON ss.sprint_id = s.id WHERE ss.story_id = ?1 AND s.status <> 'closed' AND s.number <> ?2 ORDER BY s.number LIMIT 1",
            params![s.row, open.sprint],
            |r| r.get::<_, i64>(0),
        )
        .optional()?;
    let Some(now) = now else {
        return Ok(());
    };
    let id = kind("story").expect("a described type").id_of(s.number);
    Err(Refusal::new(
        "build-open",
        format!("{id} has an open build from sprint {}, and sprint {now}, which isn't closed, lists it now, so the build sent would go into the old one", open.sprint),
        format!("send range [], no_commit false and result \"\" for {id} first, then the build again; {NOTHING_SAVED}"),
    ))
}

/// Makes the story's tries what the request says: the entries of `went_back` it adds end tries as sent back, and a build left empty ends the open try as dropped.
fn tries(ctx: &Ctx, s: &Saved) -> Result<(), Refusal> {
    let tx = ctx.tx;
    let (sent_back, sent_range, sent_commit, sent_result) = (s.doc("went_back"), s.doc("range"), s.flag("no_commit"), s.text("result"));
    if sent_back.is_none() && sent_range.is_none() && sent_commit.is_none() && sent_result.is_none() {
        return Ok(());
    }
    let mut open = open_try(tx, s.row)?;
    let mut shown = match &open {
        Some(o) => shown_result(tx, o.id, o.shown)?,
        None => String::new(),
    };
    let (mut range, mut no_commit) = open.as_ref().map_or((json!([]), false), |o| (o.range.clone(), o.no_commit));
    if let Some(sent) = sent_back {
        let sent = sent.as_array().expect("checked as a list when the request was read");
        let saved = went_back(tx, s.row)?;
        if sent.len() < saved.len() || sent[..saved.len()] != saved[..] {
            return Err(history_changed(s, format!("went_back holds {} entries and doesn't begin with the {} already saved, unchanged", sent.len(), saved.len())));
        }
        let added = &sent[saved.len()..];
        for (at, e) in added.iter().enumerate() {
            let sprint = e["sprint"].as_i64().expect("a sprint number once its link is read");
            let (entry_range, entry_commit, text) = (&e["range"], e["no_commit"].as_bool().unwrap_or_default(), e["result"].as_str().unwrap_or_default());
            if let (0, Some(o)) = (at, open.take()) {
                if o.sprint != sprint {
                    return Err(history_changed(s, format!("the open build is of sprint {}, and the entry added to went_back names sprint {sprint}", o.sprint)));
                }
                tx.execute("UPDATE build SET range = ?2, no_commit = ?3, outcome = 'sent-back' WHERE id = ?1", params![o.id, entry_range.to_string(), entry_commit])?;
                if text != shown {
                    show(tx, o.id, s.row, text, false)?;
                }
                continue;
            }
            tx.execute(
                "INSERT INTO build (story_id, sprint_id, range, no_commit, shown, outcome) VALUES (?1, ?2, ?3, ?4, 0, 'sent-back')",
                params![s.row, sprint_row(ctx, sprint)?, entry_range.to_string(), entry_commit],
            )?;
            if !text.is_empty() {
                add_check(tx, tx.last_insert_rowid(), s.row, text, false)?;
            }
        }
        if !added.is_empty() {
            (range, no_commit, shown) = (json!([]), false, String::new());
        }
    }
    let range = sent_range.cloned().unwrap_or(range);
    let no_commit = sent_commit.unwrap_or(no_commit);
    if range == json!([]) && !no_commit && sent_result.unwrap_or(&shown).is_empty() {
        if let Some(o) = open {
            tx.execute("UPDATE build SET outcome = 'dropped', shown = 0 WHERE id = ?1", params![o.id])?;
        }
        return Ok(());
    }
    let sends_build = sent_range.is_some_and(|r| r != &json!([])) || sent_commit == Some(true) || sent_result.is_some_and(|t| !t.is_empty());
    if let (true, Some(o)) = (sends_build, &open) {
        wrong_sprint(ctx, s, o)?;
    }
    let build = match open {
        Some(o) => o.id,
        None => {
            tx.execute(
                "INSERT INTO build (story_id, sprint_id, range, no_commit, shown) VALUES (?1, ?2, '[]', 0, 0)",
                params![s.row, sprint_of_new_try(ctx, s)?],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute("UPDATE build SET range = ?2, no_commit = ?3 WHERE id = ?1", params![build, range.to_string(), no_commit])?;
    if let Some(text) = sent_result {
        show(tx, build, s.row, text, true)?;
    }
    Ok(())
}

/// Writes what the story keeps in tables of its own, for each story the request sent.
pub fn keep(ctx: &Ctx) -> Result<(), Refusal> {
    for s in ctx.of("story") {
        if let Some(lines) = s.doc("acceptance") {
            acceptance(ctx.tx, s.row, lines.as_array().expect("checked as a list when the request was read"))?;
        }
        tries(ctx, s)?;
    }
    Ok(())
}

/// The acceptance lines in use and the build, which is the open try's or empty, and the tries that were sent back.
pub fn read(conn: &Connection, story: i64, record: &mut Map<String, Value>) -> Result<(), Refusal> {
    let mut stmt = conn.prepare("SELECT body FROM acceptance_line WHERE story_id = ?1 AND retired_at IS NULL ORDER BY position")?;
    let lines = stmt.query_map(params![story], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    record.insert("acceptance".to_string(), json!(lines));
    let open = open_try(conn, story)?;
    let result = match &open {
        Some(o) => shown_result(conn, o.id, o.shown)?,
        None => String::new(),
    };
    record.insert("range".to_string(), open.as_ref().map_or(json!([]), |o| o.range.clone()));
    record.insert("no_commit".to_string(), json!(open.as_ref().is_some_and(|o| o.no_commit)));
    record.insert("result".to_string(), json!(result));
    record.insert("went_back".to_string(), json!(went_back(conn, story)?));
    Ok(())
}

/// Every version of every acceptance line, counted from 1, with when it was retired or empty while it is in use, and every try with its checks.
pub fn history(conn: &Connection, story: i64) -> Result<Value, Refusal> {
    let mut stmt = conn.prepare("SELECT position, version, body, retired_at FROM acceptance_line WHERE story_id = ?1 ORDER BY position, version")?;
    let versions = stmt
        .query_map(params![story], |r| {
            Ok(json!({"line": r.get::<_, i64>(0)?, "version": r.get::<_, i64>(1)?, "text": r.get::<_, String>(2)?, "retired": r.get::<_, Option<String>>(3)?.unwrap_or_default()}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare("SELECT b.id, s.number, b.outcome, b.range, b.no_commit FROM build b JOIN sprint s ON s.id = b.sprint_id WHERE b.story_id = ?1 ORDER BY b.id")?;
    let built = stmt
        .query_map(params![story], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)? != 0))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut tries = Vec::new();
    for (at, (build, sprint, outcome, range, no_commit)) in built.into_iter().enumerate() {
        let mut stmt = conn.prepare("SELECT id, at, result FROM build_check WHERE build_id = ?1 ORDER BY id")?;
        let made = stmt.query_map(params![build], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.collect::<Result<Vec<_>, _>>()?;
        let mut checks = Vec::new();
        for (check, time, result) in made {
            let mut stmt = conn.prepare(
                "SELECT a.position, a.version, a.body FROM check_line l JOIN acceptance_line a ON a.id = l.acceptance_line_id WHERE l.build_check_id = ?1 ORDER BY a.position",
            )?;
            let judged = stmt
                .query_map(params![check], |r| Ok(json!({"line": r.get::<_, i64>(0)?, "version": r.get::<_, i64>(1)?, "text": r.get::<_, String>(2)?})))?
                .collect::<Result<Vec<_>, _>>()?;
            checks.push(json!({"at": time, "result": result, "judged": judged}));
        }
        let range: Value = serde_json::from_str(&range).expect("kept as valid JSON");
        tries.push(json!({"try": at + 1, "sprint": sprint, "outcome": outcome.unwrap_or_default(), "range": range, "no_commit": no_commit, "checks": checks}));
    }
    Ok(json!({"acceptance": versions, "tries": tries}))
}
