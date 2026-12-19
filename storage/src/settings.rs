// settings.rs - reads the user settings file for `database.folder`; the one place that says which folder holds the database
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Refusal;

/// The folder the database is in, and whether a save may make it: only the default folder is ever made.
pub struct Folder {
    pub path: PathBuf,
    pub make: bool,
}

/// `~/.claude/cadence`: the default database folder, and the folder of the default settings file.
fn cadence_dir() -> Result<PathBuf, Refusal> {
    match std::env::home_dir() {
        Some(home) if !home.as_os_str().is_empty() => Ok(home.join(".claude").join("cadence")),
        _ => Err(Refusal::new(
            "no-home",
            "the home folder can't be found, so there is nowhere to keep the database".to_string(),
            "set HOME (USERPROFILE on Windows) to your home folder and run the command again".to_string(),
        )),
    }
}

fn bad_settings(file: &Path, detail: String, hint: &str) -> Refusal {
    Refusal::new("bad-settings", format!("the settings file {} {detail}", file.display()), hint.to_string())
}

/// The folder that holds the database: `database.folder` in the user settings file, else the default.
pub fn database_folder() -> Result<Folder, Refusal> {
    // the same file the Node scripts read: CADENCE_GLOBAL_CONFIG when it is set and not empty, else config.json in the default folder
    let named: Option<OsString> = std::env::var_os("CADENCE_GLOBAL_CONFIG").filter(|v| !v.is_empty());
    let file = match &named {
        Some(path) => PathBuf::from(path),
        None => cadence_dir()?.join("config.json"),
    };
    let default = || cadence_dir().map(|path| Folder { path, make: true });
    let env_hint = if named.is_some() { " CADENCE_GLOBAL_CONFIG names this file; fix that variable or the file." } else { "" };
    let fix = |what: &str| format!("{what}.{env_hint} Then run the command again; nothing was saved or made");

    if named.is_some() && !file.is_absolute() {
        return Err(bad_settings(
            &file,
            "is not a full path".to_string(),
            &fix("give CADENCE_GLOBAL_CONFIG a full path, since a relative one would mean a different file in every folder"),
        ));
    }
    // with no variable, nothing at all at the default path is no settings file; a link to nothing is not, nor is a file in a folder that is one, since the drive may be unplugged
    if named.is_none() {
        let in_dead_link = file.parent().is_some_and(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_symlink()) && fs::metadata(dir).is_err());
        match fs::symlink_metadata(&file) {
            Err(e) if e.kind() == ErrorKind::NotFound && !in_dead_link => return default(),
            _ => {}
        }
    }
    let text = fs::read_to_string(&file).map_err(|e| bad_settings(&file, format!("can't be read: {e}"), &fix("connect the drive the file is on, or make the file readable")))?;
    let settings: Value = serde_json::from_str(&text)
        .map_err(|e| bad_settings(&file, format!("is not JSON: {e}"), &fix("correct the file so it holds one JSON object")))?;
    let Some(top) = settings.as_object() else {
        return Err(bad_settings(&file, "does not hold a JSON object".to_string(), &fix("correct the file so it holds one JSON object")));
    };

    let folder = match top.get("database") {
        None | Some(Value::Null) => return default(),
        Some(Value::Object(database)) => match database.get("folder") {
            None | Some(Value::Null) => return default(),
            Some(folder) => folder,
        },
        Some(other) => {
            return Err(bad_settings(&file, format!("has `database` set to {other}, which is not an object"), &fix("make `database` an object with a `folder` in it")));
        }
    };
    let path = match folder.as_str() {
        Some(text) if Path::new(text).is_absolute() => PathBuf::from(text),
        _ => {
            return Err(bad_settings(
                &file,
                format!("has `database.folder` set to {folder}, which is not a full path"),
                &fix("set `database.folder` to the full path of a folder that exists"),
            ));
        }
    };
    // a named folder is never made: an unplugged drive would get an empty database in its place
    match fs::metadata(&path) {
        Ok(m) if m.is_dir() => Ok(Folder { path, make: false }),
        found => {
            let why = match found {
                Ok(_) => "is not a folder".to_string(),
                Err(e) => format!("can't be used: {e}"),
            };
            Err(Refusal::new(
                "database-folder",
                format!("the folder {} that `database.folder` names in {} {why}", path.display(), file.display()),
                format!(
                    "connect the drive that folder is on, or correct `database.folder` in {}; make the folder only if no database was ever kept in it, \
                     since a database made in place of an unplugged drive's would start empty; nothing was saved or made",
                    file.display()
                ),
            ))
        }
    }
}
