mod agents;
mod agile;
mod backlog;
mod branch;
mod building;
mod database;
mod design;
mod edit;
mod epic;
mod initiative;
mod item;
mod list;
mod look;
mod next;
mod outside;
mod plan;
mod planning;
mod program;
mod project;
mod refine;
mod repository;
mod round;
mod run;
mod settings;
mod setup;
mod task;
mod text;

#[cfg(test)]
mod tests;

use std::{
    env, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Duration,
};

use serde_json::{Value, json};

use crate::design::Design;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let answer = answer(&command, &args.next().unwrap_or_default());
    println!("{answer}");
    if answer["ok"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// One call of one command, such as cad-backlog panel, or design with its file.
fn answer(command: &str, call: &str) -> Value {
    let command = match command {
        "cad-agile" => &agile::COMMAND,
        "cad-backlog" => &backlog::COMMAND,
        "cad-next" => &next::COMMAND,
        // a design needs no home folder and no database, so it's answered right here
        "design" => {
            return match Design::read(Path::new(call)).and_then(Design::show) {
                Ok(()) => json!({"ok": true}),
                Err(error) => round::Refusal::from(error).to_json(),
            };
        }
        _ => {
            let known = ["cad-agile", "cad-backlog", "cad-next", "design"];
            return round::usage("commands", &known);
        }
    };
    let (Some(home), Ok(folder)) = (env::home_dir(), env::current_dir()) else {
        let detail = "can't find your home folder";
        return round::Refusal::new("database", detail, round::FIX_IT).to_json();
    };
    let settings = env::var_os("CADENCE_GLOBAL_CONFIG")
        .filter(|file| !file.is_empty())
        .map_or_else(|| home.join(".claude/cadence/config.json"), PathBuf::from);
    let outside = round::Outside {
        folder: &folder,
        cadence: &home.join(".claude/cadence"),
        who: &repository::Repository::who,
        settings: &settings,
        reviewers: &|call| setup::ask_providers(&folder, &settings, call),
        review: &|project, ask| setup::review(project, &settings, ask),
        sessions: &|| {
            let mut command = Command::new("claude");
            command.args(["agents", "--json"]);
            let run = program::within(&mut command, None, Duration::from_secs(5));
            serde_json::from_slice(&run.ok()??.stdout).ok()
        },
        session: env::var("CLAUDE_CODE_SESSION_ID").ok(),
        script: &|project, name, args, input| {
            setup::run_script(project, name, args, input, setup::LOOKUP)
        },
        clear_point: env::var_os("HEADROOM_CLEAR_POINT")
            .map(PathBuf::from)
            .filter(|file| file.is_absolute()),
        route: &|project, role| {
            let args = ["resolve", "--role", role.name()];
            let answer = setup::run_script(project, "route.mjs", &args, None, setup::LOOKUP);
            outside::Route::read(answer)
        },
    };
    round::answer(&outside, command, call, io::stdin())
}
