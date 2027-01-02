mod agents;
mod agile;
mod all_projects;
mod backlog;
mod branch;
mod building;
mod cadence_folder;
mod case;
mod clearing;
mod config;
mod database;
mod design;
mod edit;
mod epic;
mod github;
mod initiative;
mod item;
mod item_design;
mod list;
mod look;
mod next;
mod outside;
mod plan;
mod planning;
mod program;
mod progress;
mod project;
mod project_code;
mod refine;
mod release;
mod releasing;
mod repository;
mod round;
mod run;
mod settings;
mod settings_window;
mod setup;
mod spike;
mod task;
mod text;

#[cfg(test)]
mod tests;

use std::{
    env, io,
    path::Path,
    process::{Command, ExitCode},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::{cadence_folder::CadenceFolder, clearing::Fill, design::Design};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let Some(answer) = answer(&command, &args.next().unwrap_or_default()) else {
        return ExitCode::SUCCESS;
    };
    println!("{answer}");
    if answer["ok"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// How full something is, by this environment variable. None when it isn't set.
fn fill_in(variable: &str) -> Option<Fill> {
    env::var(variable)
        .ok()
        .and_then(|percent| Fill::read(&percent))
}

/// What a call asks the database.
enum Asks {
    Command(&'static round::Command),
    /// The guard's question, which has no round.
    WhichProject,
    /// The plugin's question about an item's builder, which has none either.
    Doing,
}

impl Asks {
    /// The folder it works in: the copy named here for an agent's commands, and otherwise your own.
    fn works_in(&self, call: &str, own: CadenceFolder, named: &Path) -> CadenceFolder {
        match self {
            // an agent asks for its order and hands in its result with that one
            Self::Command(_) if call != "agent" => own.or_copy(named),
            Self::Command(_) | Self::WhichProject | Self::Doing => own,
        }
    }
}

/// One call of one command, such as cad-backlog panel, design with its file, doing with an item's number,
/// or project with a folder.
/// None means a design's window already said its piece.
fn answer(command: &str, call: &str) -> Option<Value> {
    let asks = match command {
        "cad-agile" => Asks::Command(&agile::COMMAND),
        "cad-backlog" => Asks::Command(&backlog::COMMAND),
        "cad-config" => Asks::Command(&config::COMMAND),
        "cad-next" => Asks::Command(&next::COMMAND),
        "cad-release" => Asks::Command(&releasing::COMMAND),
        "doing" => Asks::Doing,
        "project" if !call.is_empty() => Asks::WhichProject,
        "project" => {
            let hint = "name it, as in cadence-database project <folder>";
            return Some(round::Refusal::new("usage", "project takes a folder", hint).to_json());
        }
        // a design needs no home folder and no database, so it's answered right here
        "design" => {
            let shown = Design::read(Path::new(call)).and_then(Design::show);
            return shown.err().map(|why| round::Refusal::from(why).to_json());
        }
        _ => {
            let known = [
                "cad-agile",
                "cad-backlog",
                "cad-config",
                "cad-next",
                "cad-release",
                "design",
                "doing",
                "project",
            ];
            return Some(round::usage("commands", &known));
        }
    };
    let (Some(home), Ok(mut folder)) = (env::home_dir(), env::current_dir()) else {
        let detail = "can't find your home folder";
        return Some(round::Refusal::new("database", detail, round::FIX_IT).to_json());
    };
    if matches!(asks, Asks::WhichProject) {
        // a command can name a folder it only makes when it runs
        let named = folder.join(call);
        let is_there = named.ancestors().find(|folder| folder.is_dir());
        folder = is_there.map_or_else(|| named.clone(), Path::to_path_buf);
    }
    // hooks/agents.tsx sets it while one of Cadence's agents is at work
    let named = env::var_os("CADENCE_COPY").unwrap_or_default();
    let own = CadenceFolder::in_home(&home);
    let began = Instant::now();
    let outside = round::Outside {
        folder: &folder,
        gh: &github::gh,
        window: &design::open,
        // five seconds between looks, until the call has run as long as an outside review gets
        wait: &move || {
            let is_on = began.elapsed() < setup::REVIEW;
            if is_on {
                thread::sleep(Duration::from_secs(5));
            }
            is_on
        },
        cadence: asks.works_in(call, own, Path::new(&named)),
        who: &repository::Repository::who,
        reviewers: &|settings, call| setup::ask_providers(&folder, settings, call),
        review: &setup::review,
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
        // panel.tsx sets it before each of Claude's calls
        fill: fill_in("CADENCE_SESSION_FILL"),
        // hooks/agents.tsx sets it after each of a builder's answers
        builder_fill: fill_in("CADENCE_BUILDER_FILL"),
        // clear.ts sets it before it starts the item again
        is_after_clear: env::var_os("CADENCE_AFTER_CLEAR").is_some(),
    };
    Some(match asks {
        Asks::Command(command) => round::answer(&outside, command, call, io::stdin()),
        Asks::WhichProject => round::which_project(&outside),
        Asks::Doing => round::doing(&outside, call),
    })
}
