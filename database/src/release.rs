//! What belongs to /cad-release: putting the branch you're on into main under a version.

use std::path::Path;

use rusqlite::Transaction;
use serde_json::{Value, json};

use crate::{
    branch, database,
    list::{item_line, one_line},
    next::NO_PROJECT,
    round::{
        Asked, Command, Doubts, Here, Outcome, Question, Refusal, Round, answered, paragraphs,
        still_open,
    },
};

pub const COMMAND: Command = Command {
    names: &[&["Version"]],
    numbered: &[],
    takes_agents: false,
    takes_picks: false,
    unsaved: |_, _| "nothing was released",
    round,
};

const NOTHING_FINISHED: &str = "There's nothing finished on this branch to release yet. Switch to the branch you want to release, or run /cad-next to build the next item.";
const NO_MAIN: &str = "Cadence couldn't tell which branch is your main one. Set git.base_branch with /cad-config, then run /cad-release again.";

fn round(here: &Here, asked: Asked) -> Outcome<Round> {
    if asked.looked["has_project"] != true {
        return Ok(Round::saying(NO_PROJECT));
    }
    let project = here.project_folder(&asked.looked);
    let Some(main) = branch::main_of(here.outside, &project, "") else {
        return Err(Refusal::new("no-main", NO_MAIN, "").into());
    };
    let on = branch::current(&project);
    let mut items = here.shipped("")?;
    items.retain(|item| item["epic"]["branch"] == on.as_str());
    if items.is_empty() {
        return Ok(Round::saying(NOTHING_FINISHED));
    }
    let mut answers = asked.given.unwrap_or_default();
    let typed = asked.typed.trim();
    if !typed.is_empty() {
        answers
            .entry("Version".into())
            .or_insert_with(|| typed.to_owned());
    }
    let question = version_question(&project, &on, &main, &items);
    let open = still_open(vec![question], &answers, &Doubts::new());
    if !open.is_empty() {
        return Ok(Round {
            title: "Release".into(),
            questions: open,
            is_done: false,
            ..Round::done()
        });
    }
    let version = answered(&answers, "Version");
    release(here, &project, &on, &main, version, &items)?;
    Ok(Round::done())
}

fn version_question(project: &Path, on: &str, main: &str, items: &[Value]) -> Question {
    let listed: Vec<String> = items
        .iter()
        .map(|item| format!("- {}", item_line(item)))
        .collect();
    let items = format!(
        "These finished items on {on} will ship:\n{}",
        listed.join("\n")
    );
    let last = branch::last_tag(project, main).map_or_else(
        || format!("There's no tag on {main} yet."),
        |tag| format!("The last tag on {main} is {tag}."),
    );
    let left_out = left_out(&branch::repositories(project));
    let ask = paragraphs([&items, &last, &left_out, "What version is this release?"]);
    Question {
        required: true,
        reasons: Some("Once it's out, Cadence can't take it back.".into()),
        ..Question::new("Version", ask)
    }
}

/// Names the repositories inside the project, which aren't released with it.
fn left_out(repos: &[String]) -> String {
    let inner: Vec<String> = repos
        .iter()
        .filter(|repo| !repo.is_empty())
        .map(|repo| format!("{repo}/"))
        .collect();
    let Some((last, rest)) = inner.split_last() else {
        return String::new();
    };
    if rest.is_empty() {
        return format!(
            "{last} is its own repository, so its commits aren't part of this release."
        );
    }
    let rest = rest.join(", ");
    format!(
        "{rest} and {last} are their own repositories, so their commits aren't part of this release."
    )
}

/// The tag's message: the version, then each epic with what it got.
fn notes(version: &str, items: &[Value]) -> String {
    let title = |value: &Value| one_line(value["title"].as_str().unwrap_or_default());
    let epics = items.chunk_by(|one, next| one["epic"]["id"] == next["epic"]["id"]);
    let epics = epics.map(|items| {
        let listed: Vec<String> = items
            .iter()
            .map(|item| format!("- {}", title(item)))
            .collect();
        format!("{}\n{}", title(&items[0]["epic"]), listed.join("\n"))
    });
    paragraphs([format!("Release {version}")].into_iter().chain(epics))
}

/// Merge a branch into main, tag it and save the version with these items, then go back to the
/// branch.
pub fn release(
    here: &Here,
    project: &Path,
    released: &str,
    main: &str,
    version: &str,
    items: &[Value],
) -> Outcome<()> {
    let into = [(String::new(), main.to_owned())].into();
    let message = format!("Release {version}");
    branch::merge_back(project, &into, released, &message)?;
    let ids: Vec<&Value> = items.iter().map(|item| &item["id"]).collect();
    let save = |transaction: &Transaction, request: &Value| {
        database::ship(transaction, request)?;
        // last, so the items and the tag can't go without each other
        branch::tag(project, main, version, &notes(version, items))?;
        Ok(())
    };
    here.change(save, json!({"items": ids, "version": version}))?;
    // it's released by now, so a switch that fails undoes nothing
    let _ = branch::switch_back(project, released);
    Ok(())
}
