// project.rs - finds the project a command belongs to by the path of its main folder, and takes the user's answer when a folder has moved; reads only the small text files a worktree has, never runs git
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

use crate::Refusal;
use crate::db;

/// The folder a command's project is known by.
pub struct Folder {
    pub path: String,
    /// False only for a subfolder of a worktree that the main checkout doesn't have; no project may be stored under it.
    on_disk: bool,
}

fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}

/// A path as one argument of a command the user pastes into a shell: single quotes expand nothing, and a single quote inside is written '\''.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A stored folder is canonical, so a project's folder is still there only when it canonicalizes to itself, which a symlink left at the old path doesn't.
fn still_there(folder: &str) -> bool {
    fs::canonicalize(folder).is_ok_and(|p| p.to_str() == Some(folder) && p.is_dir())
}

fn read_text(file: &Path) -> std::io::Result<String> {
    let mut text = fs::read_to_string(file)?;
    // only the line ending goes: a folder name can end in a space
    if text.ends_with('\n') {
        text.pop();
    }
    if text.ends_with('\r') {
        text.pop();
    }
    Ok(text)
}

fn broken_worktree(top: &Path, detail: String, hint: &str) -> Refusal {
    Refusal::new("worktree-unusable", format!("{} is a git worktree, and {detail}", top.display()), format!("{hint}; nothing was changed"))
}

/// The main checkout of the worktree whose top folder is `top`, or None when `top`'s `.git` is a submodule's.
fn main_checkout(top: &Path, git_file: &Path) -> Result<Option<PathBuf>, Refusal> {
    let text = read_text(git_file).map_err(|e| {
        broken_worktree(
            top,
            format!("its .git file can't be read: {e}"),
            &format!("fix {} or name the project's main folder with --dir <folder>", git_file.display()),
        )
    })?;
    let Some(named) = text.strip_prefix("gitdir: ").filter(|n| !n.is_empty()) else {
        return Err(broken_worktree(
            top,
            "its .git file doesn't hold `gitdir: <folder>`".to_string(),
            &format!("fix {} or name the project's main folder with --dir <folder>", git_file.display()),
        ));
    };
    let repair = "run `git worktree repair` in the main checkout, or name the main checkout with --dir <folder>";
    let git_dir = fs::canonicalize(top.join(named)).ok().filter(|d| d.is_dir()).ok_or_else(|| {
        broken_worktree(top, format!("the folder its .git file names, {named}, is gone, which means the main checkout was moved"), repair)
    })?;
    let commondir = git_dir.join("commondir");
    let shared = match read_text(&commondir) {
        Ok(text) => text,
        // a submodule's git folder has no commondir: it is a project of its own
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(broken_worktree(top, format!("{} can't be read: {e}", commondir.display()), "fix that file or name the main checkout with --dir <folder>"));
        }
    };
    let shared = fs::canonicalize(git_dir.join(&shared)).ok().filter(|d| d.is_dir()).ok_or_else(|| {
        broken_worktree(top, format!("the shared git folder it names, {shared}, is gone, which means the main checkout was moved"), repair)
    })?;
    match (shared.file_name().is_some_and(|n| n == ".git"), shared.parent()) {
        (true, Some(main)) => Ok(Some(main.to_path_buf())),
        _ => Err(broken_worktree(
            top,
            format!("its shared git folder {} isn't a .git folder, so the repository is bare and has no main checkout", shared.display()),
            "keep the project in a repository that has a main checkout, since this program knows a project by its main checkout's folder",
        )),
    }
}

/// The project's folder: the --dir folder or the current one, or the same place in the main checkout when that is a worktree.
pub fn project_folder(dir: Option<&str>) -> Result<Folder, Refusal> {
    let given = match dir {
        Some(d) => PathBuf::from(d),
        None => std::env::current_dir().map_err(|e| {
            Refusal::new(
                "bad-dir",
                format!("the current folder can't be read: {e}"),
                "run the command from a folder that exists, or name the project's folder with --dir <folder>".to_string(),
            )
        })?,
    };
    let bad = |why: String| {
        Refusal::new(
            "bad-dir",
            format!("{} {why}", given.display()),
            "name the project's main folder with --dir <folder>, a folder that exists".to_string(),
        )
    };
    let canonical = fs::canonicalize(&given).map_err(|e| bad(format!("can't be used as the project folder: {e}")))?;
    if !canonical.is_dir() {
        return Err(bad("is not a folder".to_string()));
    }
    let text = |p: &Path| p.to_str().map(str::to_string).ok_or_else(|| bad("has a name that isn't text, so no project can be known by it".to_string()));
    for top in canonical.ancestors() {
        let git = top.join(".git");
        match fs::metadata(&git) {
            Ok(m) if m.is_dir() => break,
            Ok(_) => {
                let Some(main) = main_checkout(top, &git)? else { break };
                let below = canonical.strip_prefix(top).expect("an ancestor is a prefix");
                let wanted = if below.as_os_str().is_empty() { main } else { main.join(below) };
                return Ok(match fs::canonicalize(&wanted).ok().filter(|p| p.is_dir()) {
                    Some(there) => Folder { path: text(&there)?, on_disk: true },
                    None => Folder { path: text(&wanted)?, on_disk: false },
                });
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                return Err(broken_worktree(top, format!("its .git can't be read: {e}"), "name the project's main folder with --dir <folder>"));
            }
        }
    }
    Ok(Folder { path: text(&canonical)?, on_disk: true })
}

impl Folder {
    /// Refuses a folder no project may be stored under, because it isn't on disk and would look like a project that moved.
    fn require_on_disk(&self) -> Result<(), Refusal> {
        if self.on_disk {
            return Ok(());
        }
        Err(Refusal::new(
            "folder-not-in-main-checkout",
            format!("{} is in a worktree, and the main checkout has no such folder, so no project is known there", self.path),
            format!("make the folder {} in the main checkout, or name the main checkout with --dir <folder>; nothing was changed", quoted(&self.path)),
        ))
    }
}

/// The id of the project known at exactly this path.
fn find_project(conn: &Connection, folder: &str) -> Result<Option<i64>, Refusal> {
    Ok(conn.query_row("SELECT id FROM project WHERE folder = ?1", params![folder], |r| r.get(0)).optional()?)
}

/// Refuses a folder no project is known at while some known project's folder isn't a folder on disk any more.
fn ask_if_moved(conn: &Connection, folder: &Folder) -> Result<(), Refusal> {
    let mut stmt = conn.prepare("SELECT folder FROM project ORDER BY id")?;
    let known = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    let gone: Vec<String> = known.into_iter().filter(|f| !still_there(f)).collect();
    if gone.is_empty() {
        return Ok(());
    }
    let (here, some) = (quoted(&folder.path), if gone.len() == 1 { "a known project's folder is" } else { "known projects' folders are" });
    let named = gone.iter().map(|g| quoted(g)).collect::<Vec<_>>().join(", ");
    let arg = shell_quoted(&folder.path);
    let yes = gone.iter().map(|g| format!("`cadence-storage --dir {arg} project same {}`", shell_quoted(g))).collect::<Vec<_>>().join(" or ");
    Err(Refusal::new(
        "is-it-the-same-project",
        format!("{here} isn't a project this database knows, and {some} gone: {named}. Is it the same project, moved?"),
        format!(
            "if it is, run {yes}, naming the folder it moved from; if it is a different project, run `cadence-storage --dir {arg} project new`; then run the first command again; nothing was read or saved"
        ),
    ))
}

/// The project for a save, added when its folder is new; refuses before anything else is written.
pub fn ensure_project(tx: &Transaction, folder: &Folder) -> Result<i64, Refusal> {
    if let Some(id) = find_project(tx, &folder.path)? {
        return Ok(id);
    }
    folder.require_on_disk()?;
    ask_if_moved(tx, folder)?;
    tx.execute("INSERT INTO project (folder) VALUES (?1)", params![&folder.path])?;
    Ok(tx.last_insert_rowid())
}

/// The project for a read, None when there is none; `conn` is None when there is no database yet. Nothing is matched by guessing.
pub fn read_project(conn: Option<&Connection>, folder: &Folder) -> Result<Option<i64>, Refusal> {
    let Some(conn) = conn else {
        folder.require_on_disk()?;
        return Ok(None);
    };
    if let Some(id) = find_project(conn, &folder.path)? {
        return Ok(Some(id));
    }
    folder.require_on_disk()?;
    ask_if_moved(conn, folder)?;
    Ok(None)
}

fn already_known(folder: &Folder) -> Refusal {
    Refusal::new(
        "project-known",
        format!("{} is already a known project, so there is nothing to answer there", quoted(&folder.path)),
        "run the command you meant to run; a project is only asked about when its folder isn't known; nothing was changed".to_string(),
    )
}

/// `project same <old folder>`: the known project at `old` gets this folder's path, and keeps every record and ID.
pub fn same(dir: Option<&str>, old: &str) -> Result<Value, Refusal> {
    let folder = project_folder(dir)?;
    folder.require_on_disk()?;
    let no_project = || {
        Refusal::new(
            "unknown-project",
            format!("no project is known at {}", quoted(old)),
            format!(
                "name the folder exactly as the question printed it, or if {} is a different project run `cadence-storage --dir {} project new`; nothing was changed",
                quoted(&folder.path),
                shell_quoted(&folder.path)
            ),
        )
    };
    let Some(mut conn) = db::open_for_read()? else { return Err(no_project()) };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if find_project(&tx, &folder.path)?.is_some() {
        return Err(already_known(&folder));
    }
    let Some(id) = find_project(&tx, old)? else { return Err(no_project()) };
    if still_there(old) {
        return Err(Refusal::new(
            "project-not-moved",
            format!("{} is still a folder, so that project hasn't moved", quoted(old)),
            format!(
                "if {} is a different project, run `cadence-storage --dir {} project new`; nothing was changed",
                quoted(&folder.path),
                shell_quoted(&folder.path)
            ),
        ));
    }
    tx.execute("UPDATE project SET folder = ?2 WHERE id = ?1", params![id, &folder.path])?;
    tx.commit()?;
    Ok(json!({"ok": true}))
}

/// `project new`: this folder becomes a project with no records.
pub fn new_project(dir: Option<&str>) -> Result<Value, Refusal> {
    let folder = project_folder(dir)?;
    folder.require_on_disk()?;
    let mut conn = db::open_for_save()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(db::SCHEMA)?;
    if find_project(&tx, &folder.path)?.is_some() {
        return Err(already_known(&folder));
    }
    tx.execute("INSERT INTO project (folder) VALUES (?1)", params![&folder.path])?;
    tx.commit()?;
    Ok(json!({"ok": true}))
}
