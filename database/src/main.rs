mod agile;
mod backlog;
mod database;
mod edit;
mod project;
mod round;
mod setup;

#[cfg(test)]
mod tests;

use std::{env, error::Error, io, path::PathBuf, process::ExitCode};

use database::{add_epic, add_item, changed, drop_item, edit, looked, move_item, save_settings};
use serde_json::Value;

/// The calls cad-agile.mjs and cad-backlog.mjs make.
const OLD_CALLS: [&str; 7] = [
    "look",
    "save-settings",
    "add-epic",
    "add-item",
    "move-item",
    "drop-item",
    "edit",
];

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let first = args.next().unwrap_or_default();
    if OLD_CALLS.contains(&first.as_str()) {
        if let Err(error) = run(&first) {
            eprintln!("cadence-database: {error}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    let answer = answer(&first, &args.next().unwrap_or_default());
    println!("{answer}");
    if answer["ok"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// One call of one command, such as cad-backlog panel.
fn answer(command: &str, call: &str) -> Value {
    let command = match command {
        "cad-agile" => &agile::COMMAND,
        "cad-backlog" => &backlog::COMMAND,
        _ => return round::usage("commands", &["cad-agile", "cad-backlog"]),
    };
    let (Some(home), Ok(folder)) = (env::home_dir(), env::current_dir()) else {
        let hint = "fix what the detail names, then try again";
        return round::Refusal::new("database", "can't find your home folder", hint).to_json();
    };
    let settings = env::var_os("CADENCE_GLOBAL_CONFIG")
        .filter(|file| !file.is_empty())
        .map_or_else(|| home.join(".claude/cadence/config.json"), PathBuf::from);
    let outside = round::Outside {
        folder: &folder,
        cadence: &home.join(".claude/cadence"),
        who: &project::who,
        settings: &settings,
        reviewers: &|call| setup::ask_providers(&folder, &settings, call),
    };
    round::answer(&outside, command, call, io::stdin())
}

fn run(call: &str) -> Result<(), Box<dyn Error>> {
    let home = env::home_dir().ok_or("can't find your home folder")?;
    let folder = home.join(".claude/cadence");
    let request: Value = serde_json::from_reader(io::stdin())
        .map_err(|error| format!("the request isn't JSON: {error}"))?;
    let answer = match call {
        "look" => looked(&folder, &request)?,
        "save-settings" => changed(&folder, &request, save_settings)?,
        "add-epic" => changed(&folder, &request, add_epic)?,
        "add-item" => changed(&folder, &request, add_item)?,
        "move-item" => changed(&folder, &request, move_item)?,
        "drop-item" => changed(&folder, &request, drop_item)?,
        "edit" => changed(&folder, &request, edit)?,
        _ => return Err(format!("{call} isn't a call this program knows").into()),
    };
    println!("{answer}");
    Ok(())
}
