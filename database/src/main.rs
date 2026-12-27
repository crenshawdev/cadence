mod agents;
mod agile;
mod backlog;
mod branch;
mod database;
mod edit;
mod list;
mod next;
mod project;
mod release;
mod review;
mod round;
mod run;
mod setup;

#[cfg(test)]
mod tests;

use std::{
    env, io,
    path::PathBuf,
    process::{Command, ExitCode},
    time::Duration,
};

use serde_json::Value;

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

/// One call of one command, such as cad-backlog panel.
fn answer(command: &str, call: &str) -> Value {
    let command = match command {
        "cad-agile" => &agile::COMMAND,
        "cad-backlog" => &backlog::COMMAND,
        "cad-next" => &next::COMMAND,
        "cad-release" => &release::COMMAND,
        _ => {
            let commands = ["cad-agile", "cad-backlog", "cad-next", "cad-release"];
            return round::usage("commands", &commands);
        }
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
        review: &|project, args, work| setup::provider(project, &settings, args, Some(work)),
        sessions: &|| {
            let mut command = Command::new("claude");
            command.args(["agents", "--json"]);
            let run = project::within(&mut command, None, Duration::from_secs(5));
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
            let args = ["resolve", "--role", role];
            setup::run_script(project, "route.mjs", &args, None, setup::LOOKUP)
        },
    };
    round::answer(&outside, command, call, io::stdin())
}
