mod database;

use std::{env, error::Error, io, process::ExitCode};

use database::{
    add_epic, add_item, change, drop_item, edit, look, make_database, move_item, save_settings,
};
use serde_json::{Value, json};

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("cadence-database: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), Box<dyn Error>> {
    let home = env::home_dir().ok_or("can't find your home folder")?;
    let folder = home.join(".claude/cadence");
    let call = env::args().nth(1).unwrap_or_default();
    let request: Value = serde_json::from_reader(io::stdin())
        .map_err(|error| format!("the request isn't JSON: {error}"))?;
    let open = || {
        make_database(&folder)
            .map_err(|error| format!("can't make the database in {}: {error}", folder.display()))
    };
    let answer = match call.as_str() {
        // Looking saves nothing, so it doesn't make the database either.
        "look" if !folder.join("cadence.db").exists() => {
            json!({"has_project": false, "settings": {}, "initiatives": [], "epics": [], "items": []})
        }
        "look" => look(&open()?, &request)?,
        "save-settings" => change(&mut open()?, &request, save_settings)?,
        "add-epic" => change(&mut open()?, &request, add_epic)?,
        "add-item" => change(&mut open()?, &request, add_item)?,
        "move-item" => change(&mut open()?, &request, move_item)?,
        "drop-item" => change(&mut open()?, &request, drop_item)?,
        "edit" => change(&mut open()?, &request, edit)?,
        _ => return Err(format!("{call} isn't a call this program knows").into()),
    };
    println!("{answer}");
    Ok(())
}
