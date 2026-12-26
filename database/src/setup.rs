//! The questions a project is asked once, and saving their answers.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::{
    database,
    project::{self, Who},
    round::{Answers, Here, Outcome, Question, SETUP_NAMES, Setup, choices},
};

/// What a code host is called here and in the settings.
const HOSTS: [(&str, &str); 4] = [
    ("GitHub", "github"),
    ("GitLab", "gitlab"),
    ("Forgejo", "forgejo"),
    ("None", "none"),
];

/// Why a refused answer was refused, by the question's name.
type Refused = BTreeMap<&'static str, String>;

/// Save the setup answers, then work out which setup questions are left.
pub fn set_up(here: &Here, looked: &Value, given: Option<&Answers>) -> Outcome<Setup> {
    let mut settings = looked["settings"].as_object().cloned().unwrap_or_default();
    let mut refused = Refused::new();
    let mut saved = Vec::new();
    if let Some(answers) = given {
        save(here, &mut settings, answers, &mut refused, &mut saved)?;
    }
    let none = Answers::new();
    let mut setup = open(here, &settings, given.unwrap_or(&none), &refused);
    setup.saved = saved;
    Ok(setup)
}

/// Save the answers and what needs no question. A refused answer doesn't stop the rest.
fn save(
    here: &Here,
    settings: &mut Map<String, Value>,
    answers: &Answers,
    refused: &mut Refused,
    saved: &mut Vec<String>,
) -> Outcome<()> {
    let folder = here.outside.folder;
    let address = project::address(folder);
    let mut changes = Map::new();
    let mut keep = |changes: &mut Map<String, Value>, name: &str, shown: &str, next: Value| {
        let next = next.as_object().cloned().unwrap_or_default();
        // every answer comes back each round, so only a new one is told
        if next
            .iter()
            .any(|(key, value)| settings.get(key) != Some(value))
        {
            saved.push(format!("Saved {name}: {shown}"));
        }
        changes.extend(next);
    };
    for name in SETUP_NAMES {
        let Some(answer) = answers.get(name) else {
            continue;
        };
        match read(name, answer, &address) {
            Ok(next) => keep(&mut changes, name, answer, next),
            Err(why) => {
                refused.insert(name, format!("{why}."));
            }
        }
    }
    let is_open =
        !settings.contains_key("git.forge_provider") && !changes.contains_key("git.forge_provider");
    if let Some(forge) = project::origin(&address).forge().filter(|_| is_open) {
        let (label, _) = HOSTS
            .iter()
            .find(|(_, id)| *id == forge)
            .expect("a known host");
        let next = host_settings(forge, &address);
        keep(&mut changes, "Code host", label, next);
    }
    here.change(database::save_settings, json!({"settings": &changes}))?;
    settings.extend(changes);
    for (what, name) in [("name", "Git name"), ("email", "Git email")] {
        let Some(answer) = answers.get(name) else {
            continue;
        };
        let key = format!("user.{what}");
        let now = project::said(project::git(folder, &["config", "--local", &key]));
        if now.as_ref() == Some(answer) {
            continue;
        }
        let run = project::git(folder, &["config", "--local", &key, answer]);
        match run {
            Some(run) if run.status.success() => saved.push(format!("Saved {name}: {answer}")),
            run => {
                let said = run.map(|run| String::from_utf8_lossy(&run.stderr).trim().to_owned());
                let why = format!("Git couldn't save it: {}", said.unwrap_or_default());
                refused.insert(name, why);
            }
        }
    }
    Ok(())
}

/// The settings an answer saves, or why it can't be used.
fn read(name: &str, answer: &str, address: &str) -> Result<Value, String> {
    match name {
        "Code host" => match HOSTS.iter().find(|(label, _)| *label == answer) {
            Some((_, forge)) => Ok(host_settings(forge, address)),
            None => Err(format!("\"{answer}\" isn't a host Cadence knows")),
        },
        "Forgejo address" if is_forge_host(answer) => Ok(json!({"git.forge_host": answer})),
        "Forgejo address" => Err(format!("\"{answer}\" isn't a host name, or host:port")),
        "Tests" if ["Yes", "No"].contains(&answer) => {
            Ok(json!({"testing.write_tests": answer == "Yes"}))
        }
        "Tests" => Err(format!("\"{answer}\" isn't Yes or No")),
        // git keeps the name and email, not the settings
        _ => Ok(json!({})),
    }
}

/// What gets saved for a host, with what the repository's address says about it.
fn host_settings(forge: &str, address: &str) -> Value {
    let origin = project::origin(address);
    let mut settings = json!({"git.forge_provider": forge});
    if let Some(repository) = origin.slug.filter(|slug| is_forge_slug(slug)) {
        settings["git.forge_repo"] = repository.into();
    }
    let is_https = address
        .get(..6)
        .is_some_and(|start| start.eq_ignore_ascii_case("https:"));
    if let (Some(host), Some(port)) = (origin.host, origin.port) {
        let web = if port == "443" {
            host
        } else {
            format!("{host}:{port}")
        };
        if forge == "forgejo" && is_https && is_forge_host(&web) {
            settings["git.forge_host"] = web.into();
        }
    }
    settings
}

/// owner/name, with no part that could be read as a flag or a folder.
fn is_forge_slug(slug: &str) -> bool {
    let is_part = |part: &str| {
        !["", ".", ".."].contains(&part)
            && !part.starts_with('-')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    slug.len() <= 200 && slug.contains('/') && slug.split('/').all(is_part)
}

/// A host name, or host:port.
fn is_forge_host(host: &str) -> bool {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let is_label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let is_port = |port: &str| !port.starts_with(['0', '+']) && port.parse::<u16>().is_ok();
    host.len() <= 253 && name.split('.').all(is_label) && port.is_none_or(is_port)
}

fn host_question(address: &str) -> Question {
    let host = project::origin(address).host;
    let named = HOSTS
        .iter()
        .find(|(_, id)| host.as_ref().is_some_and(|host| host.contains(id)))
        .map_or("None", |(label, _)| label);
    let is_none = named == "None";
    let mut listed = vec![named];
    listed.extend(
        HOSTS
            .map(|(label, _)| label)
            .into_iter()
            .filter(|label| *label != named),
    );
    let reasons = match &host {
        None => "This repository has no address to go by yet.".to_owned(),
        Some(host) if is_none => {
            format!("The repository's address, {host}, names none of the others.")
        }
        Some(host) => format!("The repository's address, {host}, names it."),
    };
    let downside = if is_none {
        "Cadence can't open pull requests or issues without a host."
    } else {
        "Cadence works with it through its command line tool, so you need that installed."
    };
    Question {
        choices: choices(&listed),
        reasons: Some(reasons),
        downside: Some(downside),
        ..Question::new(
            "Code host",
            "Which service hosts this project's repository?",
        )
    }
}

const ADDRESS: &str = "What address do you use in a browser to reach your Forgejo instance? Type just the host name, with no https:// and no path, and add the port as host:port only if it isn't the default one. This is the address you browse to, not the one git uses over SSH.";

/// One question for each of name and email that nothing sets.
fn who_questions(who: &Who) -> impl Iterator<Item = Question> + '_ {
    who.missing.iter().map(|&what| {
        let name = if what == "name" {
            "Git name"
        } else {
            "Git email"
        };
        let ask = format!("What {what} should your commits in this project carry?");
        Question {
            reasons: Some(format!("Git can't say who commits here: `{}`", who.problem)),
            required: true,
            ..Question::new(name, ask)
        }
    })
}

fn tests_question() -> Question {
    Question {
        choices: choices(&["Yes", "No"]),
        reasons: Some("Yes means one test for each acceptance criterion and one for each bug that reached a user. They tell you when a later change breaks something.".into()),
        downside: Some("Writing and running them takes time and tokens."),
        ..Question::new("Tests", "Should Cadence write tests?")
    }
}

/// The setup questions still open, and what's missing.
fn open(here: &Here, settings: &Map<String, Value>, answers: &Answers, refused: &Refused) -> Setup {
    // from the first answer to the command's own questions on, the rest waits for the next run
    let is_begun = answers
        .keys()
        .any(|name| !SETUP_NAMES.contains(&name.as_str()));
    let can_ask = |name: &str, is_open: bool| refused.contains_key(name) || (is_open && !is_begun);
    let is_unset = |key: &str| !settings.contains_key(key);
    let folder = here.outside.folder;
    let address = project::address(folder);
    let is_host_open =
        is_unset("git.forge_provider") && project::origin(&address).forge().is_none();
    let is_address_open = settings
        .get("git.forge_provider")
        .is_some_and(|host| host == "forgejo")
        && is_unset("git.forge_host");
    let who = (here.outside.who)(folder);
    let mut questions = Vec::new();
    if can_ask("Code host", is_host_open) {
        questions.push(host_question(&address));
    }
    let is_picked = answers
        .get("Code host")
        .is_some_and(|host| host == "Forgejo");
    if can_ask("Forgejo address", is_address_open) || (is_address_open && is_picked) {
        questions.push(Question {
            required: true,
            ..Question::new("Forgejo address", ADDRESS)
        });
    }
    if let Some(who) = &who {
        questions.extend(who_questions(who).filter(|question| can_ask(question.name, true)));
    }
    if can_ask("Tests", is_unset("testing.write_tests")) {
        questions.push(tests_question());
    }
    let questions = questions
        .into_iter()
        .map(|question| match refused.get(question.name) {
            Some(why) => question.asked_again(why),
            None => question,
        })
        .collect();
    let mut missing = Vec::new();
    if let Some(who) = who.filter(|who| who.missing.is_empty()) {
        missing.push(format!("Git can't say who commits here: {}", who.problem));
    }
    Setup {
        is_begun,
        questions,
        missing: missing.join("\n"),
        saved: Vec::new(),
    }
}
